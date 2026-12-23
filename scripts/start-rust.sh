#!/usr/bin/env bash
# Lanceur interactif du serveur Rust, utilisé par le raccourci du Bureau.
#
# Runtime Rust, verrou matériel XDG (`hardware.lock_path`) et secrets locaux
# dans config/launcher.env. Le port par défaut est 5019 et suit
# WORKFLOW_SERVER_PORT s'il est défini dans l'environnement. Le legacy Python
# est archivé (D-086) : aucun état externe n'est synchronisé au démarrage.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONFIG="${WORKFLOW_RUST_CONFIG:-$ROOT/config/config.toml}"
ENV_FILE="${WORKFLOW_RUST_ENV_FILE:-$ROOT/config/launcher.env}"
LOG_FILE="${WORKFLOW_RUST_LOG:-$ROOT/runtime/logs/workflow-server.log}"
BROWSER_CMD="${BROWSER_CMD:-firefox}"

pause_on_error() {
    if [[ -t 0 ]]; then
        read -r -p "Appuyez sur Entrée pour fermer..." _ || true
    fi
}

if [[ ! -f "$ENV_FILE" ]]; then
    echo "Création de $ENV_FILE (secrets locaux, non versionnés)..."
    umask 077
    secret="$(openssl rand -hex 32)"
    token="$(openssl rand -hex 32)"
    cat >"$ENV_FILE" <<EOF
# Secrets locaux du serveur Rust. Ne pas versionner.
WORKFLOW_SERVER_SECRET_KEY=$secret
WORKFLOW_SERVER_WORKER_TOKEN=$token
EOF
    chmod 600 "$ENV_FILE"
fi

set -a
# shellcheck disable=SC1090
source "$ENV_FILE"
set +a

URL="${WORKFLOW_RUST_URL:-http://127.0.0.1:${WORKFLOW_SERVER_PORT:-5019}}"

if [[ -z "${WORKFLOW_SERVER_WORKER_TOKEN:-}" ]]; then
    echo "WORKFLOW_SERVER_WORKER_TOKEN absent de $ENV_FILE" >&2
    pause_on_error
    exit 1
fi

if [[ ! -x "$ROOT/target/release/workflow-server" ]]; then
    echo "Binaire absent : $ROOT/target/release/workflow-server" >&2
    echo "Construire d'abord :" >&2
    echo "  cd $ROOT && cargo build --release -p workflow-server -p workflow-cli" >&2
    pause_on_error
    exit 1
fi

# Le serveur est lancé sous `setsid` par switch-rust.sh : il ne reçoit donc
# pas le SIGHUP de la fermeture du terminal et continuerait d'écouter sur 5019.
# Le trap est posé avant la vérification pour couvrir aussi une fermeture
# pendant le démarrage.
TAIL_PID=""
STOPPED=0
cleanup() {
    STOPPED=1
    # Le pty est déjà détruit quand la fenêtre se ferme : écrire sur
    # stdout/stderr renvoie EIO et, avec `set -e`, interromprait le nettoyage
    # avant l'arrêt du serveur. D'où le `|| true` ; l'arrêt passe ensuite par
    # switch-rust.sh, seule source de vérité pour le PID et les sous-processus.
    echo "Arrêt du serveur Rust..." || true
    if [[ -n "${TAIL_PID:-}" ]]; then
        kill "$TAIL_PID" 2>/dev/null || true
    fi
    "$ROOT/scripts/switch-rust.sh" stop >/dev/null 2>&1 || true
    exit 130
}
trap cleanup INT TERM HUP

echo "Vérification de la configuration Rust..."
if ! "$ROOT/scripts/switch-rust.sh" check; then
    echo "La vérification a échoué ; le serveur n'est pas démarré." >&2
    pause_on_error
    exit 1
fi

echo
echo "Démarrage du serveur Rust sur $URL ..."
# Ne pas rejouer les anciennes lignes du journal dans le terminal : elles
# peuvent contenir des erreurs webhook déjà résolues et donner l'impression
# qu'elles viennent du lancement courant.
LOG_START_LINE=1
if [[ -f "$LOG_FILE" ]]; then
    LOG_START_LINE=$(( $(wc -l < "$LOG_FILE" 2>/dev/null || echo 0) + 1 ))
fi
if ! "$ROOT/scripts/switch-rust.sh" start; then
    echo "Le serveur n'a pas démarré ; voir $LOG_FILE" >&2
    pause_on_error
    exit 1
fi

if [[ "${WORKFLOW_RUST_NO_BROWSER:-0}" != "1" ]]; then
    if command -v "$BROWSER_CMD" >/dev/null 2>&1; then
        nohup "$BROWSER_CMD" "$URL/" >/dev/null 2>&1 &
    else
        xdg-open "$URL/" >/dev/null 2>&1 || true
    fi
fi

echo
echo "Interface Rust : $URL/"
echo "Logs          : $LOG_FILE"
echo "Ctrl+C ou fermeture du terminal arrête le serveur."
echo

if [[ "${WORKFLOW_RUST_NO_TAIL:-0}" == "1" ]]; then
    exit 0
fi

SERVER_PID="$(cat "$ROOT/runtime/workflow-server.pid" 2>/dev/null || true)"
if [[ -z "$SERVER_PID" ]]; then
    echo "PID du serveur introuvable ; voir $LOG_FILE" >&2
    pause_on_error
    exit 1
fi

# `--pid` fait sortir tail dès que le serveur s'arrête, même si tail ignore
# SIGINT en tant que tâche de fond. On repart de la ligne comptée avant le
# démarrage pour n'afficher que la session courante.
tail -n +"$LOG_START_LINE" -f --pid="$SERVER_PID" "$LOG_FILE" &
TAIL_PID=$!

wait "$TAIL_PID" || true
if [[ "$STOPPED" == "0" ]]; then
    "$ROOT/scripts/switch-rust.sh" stop || true
fi
