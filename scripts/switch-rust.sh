#!/usr/bin/env bash
# Démarrage contrôlé du serveur Rust (port 5019 par défaut, WORKFLOW_SERVER_PORT).
#
# Le legacy Python est archivé (D-086) : ce script ne sonde ni ne pilote
# aucun autre backend.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONFIG="${WORKFLOW_RUST_CONFIG:-$ROOT/config/config.toml}"
BIN="${WORKFLOW_RUST_BIN:-$ROOT/target/release/workflow-server}"
PID_FILE="${WORKFLOW_RUST_PID_FILE:-$ROOT/runtime/workflow-server.pid}"
LOG_FILE="${WORKFLOW_RUST_LOG:-$ROOT/runtime/logs/workflow-server.log}"
RUST_URL="${WORKFLOW_RUST_URL:-http://127.0.0.1:${WORKFLOW_SERVER_PORT:-5019}}"
TOKEN="${WORKFLOW_SERVER_WORKER_TOKEN:-}"

usage() {
    cat <<EOF
Usage: $0 {check|running|start|stop|status}

Environment:
  WORKFLOW_SERVER_WORKER_TOKEN   obligatoire pour check/start/status
  WORKFLOW_SERVER_SECRET_KEY     secret du serveur Rust
  WORKFLOW_RUST_CONFIG           défaut: $CONFIG
  WORKFLOW_RUST_URL              défaut: $RUST_URL
  WORKFLOW_SERVER_PORT           port utilisé si WORKFLOW_RUST_URL est vide

Le serveur Rust utilise son propre runtime, sa propre base et son verrou
matériel configuré (XDG par défaut, /tmp en dernier repli). Les secrets ne
sont jamais passés en arguments de commande.
EOF
}

require_token() {
    if [[ -z "$TOKEN" ]]; then
        echo "WORKFLOW_SERVER_WORKER_TOKEN est requis" >&2
        exit 2
    fi
}

# Fournit l'en-tête d'authentification à curl via stdin (`-K -`) afin que le
# jeton n'apparaisse pas dans /proc/<pid>/cmdline.
curl_auth_config() {
    local token="${TOKEN//\\/\\\\}"
    token="${token//\"/\\\"}"
    printf 'header = "X-Worker-Token: %s"\n' "$token"
}

ping_rust() {
    curl_auth_config | curl -fs --max-time 2 -K - "$RUST_URL/api/ping" >/dev/null 2>&1
}

pid_file_value() {
    [[ -f "$PID_FILE" ]] || return 1
    local pid
    pid="$(tr -d '[:space:]' < "$PID_FILE" 2>/dev/null || true)"
    [[ "$pid" =~ ^[0-9]+$ ]] || return 1
    printf '%s\n' "$pid"
}

# Vérifie que le PID enregistré désigne toujours notre serveur (binaire et
# configuration) avant tout signal : un PID recyclé ne doit jamais être tué.
process_matches_pid() {
    local pid="${1:-}"
    [[ "$pid" =~ ^[0-9]+$ ]] || return 1
    ((pid > 1)) || return 1
    kill -0 "$pid" 2>/dev/null || return 1
    [[ -r "/proc/$pid/cmdline" ]] || return 1
    local -a cmdline=()
    mapfile -d '' -t cmdline <"/proc/$pid/cmdline" 2>/dev/null || return 1
    ((${#cmdline[@]} >= 1)) || return 1
    local argv0="${cmdline[0]}"
    local resolved_bin resolved_argv
    resolved_bin="$(readlink -f -- "$BIN" 2>/dev/null || printf '%s' "$BIN")"
    local identity_match=0
    resolved_argv="$(readlink -f -- "$argv0" 2>/dev/null || true)"
    if [[ "$argv0" == "$BIN" || "$argv0" == "$resolved_bin" || "$resolved_argv" == "$resolved_bin" ]]; then
        identity_match=1
    fi
    if ((identity_match == 0)) && ((${#cmdline[@]} > 1)); then
        # Script exécuté via son shebang (tests, lanceur simulé) : le chemin du
        # script est passé comme premier argument à l'interpréteur.
        local argv1="${cmdline[1]}"
        local resolved_argv1
        resolved_argv1="$(readlink -f -- "$argv1" 2>/dev/null || true)"
        if [[ "$argv1" == "$BIN" || "$argv1" == "$resolved_bin" || "$resolved_argv1" == "$resolved_bin" ]]; then
            identity_match=1
        fi
    fi
    ((identity_match == 1)) || return 1
    local index config_match=0
    for ((index = 1; index + 1 < ${#cmdline[@]}; index++)); do
        if [[ "${cmdline[$index]}" == "--config" && "${cmdline[$((index + 1))]}" == "$CONFIG" ]]; then
            config_match=1
            break
        fi
    done
    ((config_match == 1)) || return 1
}

is_running() {
    local pid
    pid="$(pid_file_value)" || return 1
    process_matches_pid "$pid"
}

collect_descendants() {
    local parent="$1"
    local child
    for child in $(pgrep -P "$parent" 2>/dev/null || true); do
        echo "$child"
        collect_descendants "$child"
    done
}

# Arrête proprement un PID déjà vérifié, puis force son groupe après la grâce.
terminate_pid() {
    local pid="$1"
    local checks="${2:-20}"
    if ! process_matches_pid "$pid"; then
        return 0
    fi
    kill "$pid" 2>/dev/null || true
    local _
    for _ in $(seq 1 "$checks"); do
        if ! process_matches_pid "$pid"; then
            return 0
        fi
        sleep 0.5
    done
    echo "arrêt forcé de $pid" >&2
    local descendants
    descendants="$(collect_descendants "$pid" 2>/dev/null || true)"
    if process_matches_pid "$pid"; then
        kill -9 -- "-$pid" 2>/dev/null || kill -9 "$pid" 2>/dev/null || true
    fi
    local child pgid
    for child in $descendants; do
        [[ -n "$child" ]] || continue
        pgid="$(ps -o pgid= -p "$child" 2>/dev/null | tr -d ' ' || true)"
        if [[ -n "$pgid" ]]; then
            kill -9 -- "-$pgid" 2>/dev/null || true
        fi
        kill -9 "$child" 2>/dev/null || true
    done
}

case "${1:-}" in
    check)
        require_token
        if [[ ! -x "$BIN" ]]; then
            echo "binaire absent: $BIN (cargo build --release -p workflow-server)" >&2
            exit 1
        fi
        check_output="$(
            WORKFLOW_SERVER_WORKER_TOKEN="$TOKEN" \
                WORKFLOW_SERVER_SECRET_KEY="${WORKFLOW_SERVER_SECRET_KEY:-}" \
                "$BIN" --config "$CONFIG" --check
        )"
        printf '%s\n' "$check_output"

        check_value() {
            printf '%s\n' "$check_output" | sed -n "s/^  $1: //p" | head -n 1
        }

        cli_path="$(check_value cli)"
        if [[ -n "$cli_path" && -x "$cli_path" ]]; then
            echo "workflow-cli: $cli_path"
            "$cli_path" --config "$CONFIG" config verify-native
        else
            echo "workflow-cli absent ou non exécutable: ${cli_path:-non configuré}" >&2
        fi

        source_dir="$(check_value source_step1)"
        if [[ -n "$source_dir" && -d "$source_dir" ]]; then
            echo "source STEP1: $source_dir"
        else
            echo "source STEP1 absente: ${source_dir:-non configurée} (STEP1 échouera)" >&2
        fi

        for tool in ffmpeg ffprobe effectcraft-cli; do
            if command -v "$tool" >/dev/null 2>&1; then
                echo "outil $tool: OK"
            else
                echo "outil $tool: absent (étapes concernées en échec)" >&2
            fi
        done
        if command -v unrar >/dev/null 2>&1; then
            echo "outil unrar: OK (archives RAR)"
        else
            echo "outil unrar: absent (archives RAR en échec)" >&2
        fi

        for step in step3 step4; do
            for key in tflite edgetpu; do
                lib="$(check_value "${step}_${key}")"
                if [[ -n "$lib" && -r "$lib" ]]; then
                    echo "bibliothèque $step.$key: OK"
                else
                    echo "bibliothèque $step.$key absente: ${lib:-non configurée}" >&2
                fi
            done
        done

        if is_running && ping_rust; then
            echo "Rust répond sur $RUST_URL"
        else
            echo "Rust n'est pas démarré (normal avant start)"
        fi
        ;;
    running)
        is_running
        ;;
    start)
        require_token
        if is_running; then
            echo "workflow-server déjà démarré (PID $(pid_file_value))"
            exit 0
        fi
        # Préflight complet avec assignations shell : pas de processus `env`
        # dont les arguments exposeraient les secrets.
        WORKFLOW_SERVER_WORKER_TOKEN="$TOKEN" \
            WORKFLOW_SERVER_SECRET_KEY="${WORKFLOW_SERVER_SECRET_KEY:-}" \
            "$BIN" --config "$CONFIG" --check >/dev/null
        mkdir -p "$(dirname "$PID_FILE")" "$(dirname "$LOG_FILE")"
        rm -f "$PID_FILE"
        pid_stage="${PID_FILE}.launch.$$"
        rm -f "$pid_stage"
        # Le shell enfant écrit son propre PID après `setsid` : même si
        # `setsid` forke parce que le script est leader de groupe, le PID
        # enregistré reste celui du serveur (leader de session/groupe).
        WORKFLOW_SERVER_WORKER_TOKEN="$TOKEN" \
            WORKFLOW_SERVER_SECRET_KEY="${WORKFLOW_SERVER_SECRET_KEY:-}" \
            setsid bash -c '
                set -e
                printf "%s\n" "$$" > "$4"
                mv -f "$4" "$1"
                exec "$2" --config "$3"
            ' _ "$PID_FILE" "$BIN" "$CONFIG" "$pid_stage" >>"$LOG_FILE" 2>&1 &

        server_pid=""
        missed_identity=0
        for _ in $(seq 1 30); do
            if [[ -z "$server_pid" && -f "$PID_FILE" ]]; then
                server_pid="$(pid_file_value || true)"
            fi
            if [[ -n "$server_pid" ]] && ping_rust; then
                rm -f "$pid_stage"
                echo "workflow-server démarré sur $RUST_URL (PID $server_pid)"
                exit 0
            fi
            if [[ -n "$server_pid" ]]; then
                if process_matches_pid "$server_pid"; then
                    missed_identity=0
                else
                    missed_identity=$((missed_identity + 1))
                    if ((missed_identity >= 4)); then
                        break
                    fi
                fi
            fi
            sleep 0.5
        done
        if [[ -z "$server_pid" && -f "$PID_FILE" ]]; then
            server_pid="$(pid_file_value || true)"
        fi
        if [[ -n "$server_pid" ]] && process_matches_pid "$server_pid"; then
            terminate_pid "$server_pid" 10
        fi
        rm -f "$PID_FILE" "$pid_stage"
        echo "workflow-server n'a pas répondu; voir $LOG_FILE" >&2
        exit 1
        ;;
    stop)
        if ! is_running; then
            if [[ -f "$PID_FILE" ]]; then
                echo "PID obsolète ignoré : workflow-server n'est pas démarré"
            else
                echo "workflow-server n'est pas démarré"
            fi
            rm -f "$PID_FILE"
            exit 0
        fi
        pid="$(pid_file_value)"
        terminate_pid "$pid" 20
        rm -f "$PID_FILE"
        echo "workflow-server arrêté"
        ;;
    status)
        require_token
        if is_running; then
            echo "PID: $(pid_file_value)"
        else
            echo "PID: arrêté"
        fi
        if ping_rust; then
            echo "Rust: $RUST_URL OK"
        else
            echo "Rust: $RUST_URL indisponible"
        fi
        ;;
    *)
        usage
        exit 2
        ;;
esac
