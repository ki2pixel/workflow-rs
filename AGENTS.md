# AGENTS.md

Rust rewrite of the Python `workflow_mediapipe` pipeline. Rust artifacts must
match the legacy outputs (JSON comparator tolerance `1e-6`, media/CSV as
applicable). The legacy Python repository is archived in
`/home/kidpixel/workflow_mediapipe.zip` and has been removed from the machine
(D-086); `parity/DRIFT.md` lists intentional quirks, do not "clean them up".
Start with `README.md` for scope/status, the documentation map
`docs/README.md`, `docs/guide/`, `docs/pipeline/` and `docs/crates/` for
current Rust behavior, and `docs/architecture/API-HTTP.md` for the live Axum
routes (`docs/architecture/CONTRAT-ENVIRONNEMENT.md` is the historical Python
parity contract).

## Agents, skills and memory

- Detailed rules: `.agents/rules/` (coding standards, tests, memory protocol,
  security).
- Skills: `.agents/skills/`; routing matrix in
  `.agents/rules/skills-integration.md`.
- Workflows: `.agents/workflows/`.
- Project memory: `memory-bank/`; read `activeContext.md` first.
- Memory-bank protocol: use absolute paths under
  `/home/kidpixel/workflow-rs/memory-bank/`. Relative paths such as
  `memory-bank/...`, `.` or `..` are forbidden for `fast_*` tools: the shared
  daemon would resolve them against its own cwd, not this repository.

## Layout

- `crates/workflow-core`: typed TOML config (`deny_unknown_fields`), resolved
  paths, hardware lock.
- `crates/workflow-schema`: JSON schemas and Python-compatible decimal rounding
  (`round.rs`).
- `crates/workflow-steps`: STEP1–STEP8 implementations (modules `step1` …
  `step8`) plus `template` (bypass direct SDM et archive-only LPHDF),
  `post/` (A5/A6/A7 post-traitement after STEP8: `_assist.ecproj`,
  `post.json`, `review.json`, `audit.json`, mission sidecar
  `<stem>_mission.json`), `qa/` (read-only QA) and `vision/` (shared
  inference, OCR, frame sampling and logo helpers).
- `crates/workflow-cli`: operational entrypoint for all eight steps; the
  server and scripts invoke it. There is no Python fallback.
- `crates/workflow-server`: axum server on `:5019` (moved from `:5004`, D-089). It serializes runs and
  spawns `server.workflow_cli`; it does not link step logic itself. Cache,
  stats, diagnostics and `/api/audio/*` routes were never ported from the
  legacy backend (D-015) and disappeared with its archive (D-086); do not port
  them speculatively.
- `crates/workflow-ingest`: webhook monitor, URL normalization, SQLite download
  history, resumable R2/Dropbox downloads.
- `crates/workflow-bridge`: After Effects JSON bridge (`cuts` and manifest
  modes). The CEP panel still calls Python (D-022).
- `crates/workflow-tpu`: dynamic TFLite/Edge TPU FFI plus the spike binary.
- `assets/web` is the Vuexy v10.11.1 / Bootstrap 5.3.5 dashboard (D-085); `assets/models/*` binaries and
  `vendor/*.so*` are gitignored. Only the model manifests (including
  `assets/models/native/manifest.toml` for ONNX Runtime/CUDA/cuDNN), the QA
  probe (`qa/dinov2_logo_probe.json`), the source-logo catalogue
  (`qa/source_logos.toml`) and the READMEs are versioned.
- `assets/mission_overlays` is the A7 central fallback bank: PNGs, manifest and
  README are versioned, the 2.2 GB of MOVs are gitignored (D-066).

## Commands

```sh
cargo test --workspace                                    # 904 listed (902 run + 2 ignored), no hardware
cargo test -p workflow-steps step6 --lib                  # filter one step/test
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release -p workflow-server -p workflow-cli  # required by launchers
cargo run -p workflow-cli -- config check                 # no secrets needed
./target/release/workflow-cli --config config/config.toml config verify-native # native SHA-256 manifest
python3 scripts/hash-native-libs.py --check              # manifest matches configured runtime
cargo run -p workflow-cli -- post run --folder /tmp/projet  # A5/A6/A7 only
cargo run -p workflow-cli -- email audit \
  --json-dir <emails_json> --assets <logos_overlay> [--json] # offline corpus audit
python3 scripts/audit-a7-benchmark.py <audit.json> [--split 2026-10] # Markdown
```

- There is no CI; run fmt + clippy + tests manually before finishing. This is
  a documented governance decision, not an oversight. `cargo audit` is not
  installed on the reference machine; run it manually when available before a
  release (see `docs/exploitation/DEPENDANCES-NATIVES.md`).
- MSRV is Rust 1.86 (edition 2021). Use `--release` for STEP2/3/4, STEP8 and
  the server; `config/config.toml` points the server at
  `target/release/workflow-cli`.
- `--config` is global; its default `config/config.toml` is relative to the
  current directory, so pass it explicitly when running from `/tmp`.
- Full server preflight (secrets, tools, TPU libs, native manifest via
  `workflow-cli config verify-native`) is `./scripts/switch-rust.sh check`
  after `set -a; source config/launcher.env; set +a`.
- `scripts/start-rust.sh` is interactive (generates secrets, opens Firefox,
  tails logs). For agent/non-interactive use, call
  `scripts/switch-rust.sh {check,start,stop,status}`.

## Safety rails

- Treat `runtime/` as live production data, not scratch space. It contains the
  real SQLite history, archives, logs and PID file. Do not run experiments,
  `retention apply`, `step1 run`, `step7 finalize` or `history import` against
  it unless the task is explicitly about production state.
- `config/config.toml` currently enables the real webhook (`enabled = true`,
  `dry_run = false`). Starting `workflow-server` with it polls the real webhook
  and downloads new archives. Check `[webhook]` and use a copied config with the
  monitor disabled for tests.
- Destructive defaults: STEP1 deletes processed archives, STEP7 deletes source
  projects (`--no-delete` keeps them) and writes to `/mnt/cache` by default,
  and `retention apply` deletes files. For experiments pass `--work-dir`,
  `--output-dir`, `--archives-dir` and `--logs-dir` explicitly; use
  `step7 finalize --dry-run`, `retention plan`, or no `--apply` first. STEP1
  has no dry-run mode.
- Rust is the only backend; the legacy Python monitor no longer exists (D-086).
  Do not reintroduce a second monitor or a backend-switch sync.
- STEP8 always runs the A5/A6/A7 post-traitement when it succeeds: it writes
  a second `<stem>_assist.ecproj` and `docs/post/<stem>_assist/` artifacts.
  A7 also writes `<docs>/<stem>_mission.json` when missions are available and
  `mission_overlay` is enabled. The raw project is never modified. Use
  `--no-post` to disable the post, `--no-email` to isolate the mission proxy
  and cache, or `workflow-cli post run --report-only` to compute reports
  without publishing an assisted project. Do not run either against
  `runtime/` or `/mnt/cache` for experiments.
- With `steps.step8.post.direct = true`, videos matching
  `template_prefixes` (default `M6 - SDM - ` and `SDM - `) or
  `archive_only_prefixes` (default `W9 - LPHDF`) matching the 1920×1080
  25 fps H.264 profile skip STEP2–STEP6; STEP7 synthesizes the mono-segment
  `_scenes.csv`. SDM builds the raw and A6 assist; LPHDF builds no `.ecproj`
  at all, and STEP8 skips it by name even out of profile. Do not enable it
  without `ffprobe`: the profile fallback is the normal pipeline.
- `/mnt/cache` is the shared finalized output. `retention` never deletes it;
  do not write or delete there from tests.
- `config/config.toml` is versioned and contains machine-specific absolute
  paths (`/home/kidpixel/...`, `/mnt/cache`). Do not commit experimental path
  edits. `WORKFLOW_PATHS_BASE` only changes `paths.base`; explicit
  `projects`/`archives`/`logs`/`downloads` still win, so use a full temp TOML
  for isolation.
- The server rejects a history DB outside `paths.base` and default/`dev-`
  worker tokens; a non-loopback `server.host` also requires
  `server.allow_remote = true`.
- Operational detail lives in `docs/exploitation/RETENTION.md` and
  `docs/exploitation/SWITCH-PUBLIC.md`; read the relevant one before changing
  deployed state. `docs/exploitation/SYNC-BACKENDS.md` is historical (D-086).
- No native desktop client: the Tauri/GTK/WebKit PoC was abandoned (D-028).
  The UI is `assets/web` (Vuexy v10.11.1, D-085) served by the server; do not
  reintroduce Tauri, GTK, WebKit or zbus dependencies without a new decision.

## Parity contracts

- Unit tests are inline `#[cfg(test)]`; there is no integration-test directory.
  The suite does not exercise models, GPU or Coral, so a green suite does
  **not** prove step-output parity.
- JSON output is contractual: key insertion order matters (`serde_json` uses
  `preserve_order`), `_audio.json` writes `fps`/`total_frames` before
  `frames_analysis`, and writers use temp-file + rename. Preserve these when
  touching step5/step6/step4 output.
- Use `workflow_schema::round::{round2, round4, round_to}` for Python-compatible
  rounding; `f64::round` changes half-value behavior.
- Keep documented quirks, e.g. STEP1's scan ignores `.tar.gz`/`.tar.bz2`/
  `.tar.xz` (D-016), STEP3 no-audio exits 0 with no artifact (D-002), and STEP4
  requires `<stem>.csv` and `_audio.json` by default (D-004).
- STEP1 enforces exact 1920×1080 resolution on non-preserved videos
  (`scale=1920:1080:flags=lanczos` after `yadif`/`fps` in a single GPU/CPU pass,
  hardcoded constants; preserved `.mov` stay untouched per D-010) (D-088).
- A1 applies a lateral pillarbox veto: any `apply` with a left or right bar
  ≥ `round(32 × source_height / 1080)` becomes `review` (confidence 0.4) with
  additive `details.lateral_min`; narrower bars keep the current decision
  (D-063).
- A2 `a2_logo_prior` is the spatial logo registry, default-off and enabled as
  a pilot in `config/config.toml` (D-062); it can change the A2 action
  (confirm, veto or review) within the A2 guards. `a2_logo_detector` stays
  `false` and is annotation-only. `a2_ocr` defaults to `false` in code and is
  enabled in production (D-055); D-087 enables `a2_ocr_device = "cuda"` (with
  CPU fallback), `workers = 24`, `overlap_stages = true` and
  `a2_band_threads = 64` while keeping historical defaults in `PostConfig`.
  A2 decisions carry an additive `details.reason_code` used by triage and
  emission priors; keyframed segments or heterogeneous scales short-circuit
  before any band scan, OCR frame decoding runs outside the runtime mutex, and
  the CUDA hardware lock is kept only after both OCR engines load.
  Corpus 4 post-STEP8 guards
  (`a1_native_ambiguous_guard`, `a1_66m_prior`, `a2_review_triage`,
  `a2_emission_priors`, `a7_global_fallback`) also default to off/empty in
  code and are enabled in `config/config.toml` (D-082, D-083).
- A7 mission sidecars are `schema: 2`; keep `requested`, `source` and
  `known_absent` additive. `tail_overlay` never extends the composition
  (`tail_s = 0`) and mutes the MOV audio; `d > main + 1 ms` is a review, never
  a silent clamp (D-065).
- A7 central fallback is `assets/mission_overlays`; local `docs/` always wins
  and `source` is contractual (`local_docs` / `central_fallback`, D-066).
- QA schema is `1.5.0` and cache version 13. The cache key includes the resolved
  mission sidecar (explicit, project or video-folder discovery) and hashes logo
  reference crops by catalogue path + content, not absolute root path. The
  overlay mask covers `.mov` layers with alpha (`kind: "mov"`), sampled at
  12–24 frames; unstable MOVs are skipped with a non-blocking warning
  (D-067, D-093).
- `parity/` keeps the frozen Python baseline harness and evidence: it reran
  **legacy Python** commands and compared them with frozen fixtures; it does
  not invoke the Rust binaries. Corpus/fixtures are gitignored and
  machine-local. Replaying it now requires extracting
  `/home/kidpixel/workflow_mediapipe.zip` (D-086); its venv lived at
  `../workflow_mediapipe/coral_env/bin/python`.
- Real Rust comparisons are `scripts/shadow-step56.py`,
  `scripts/validate-lot5.py` and `scripts/validate-step1.py`. They read
  production under `/mnt/cache` (or an extracted legacy archive for STEP1) and
  write to `/tmp`; never write under `/mnt/cache`. `scripts/import-models.py`,
  `scripts/validate-step1.py` and `tools/parity/` are frozen tooling requiring
  the extracted archive.
- Do not resurrect Windows/After Effects bridge validation: production targets
  Linux and the CEP panel remains on Python (D-022).

## Prerequisites

- Models: `assets/models/` is already populated on the reference machine (its
  binaries are gitignored). For a fresh checkout, extract
  `/home/kidpixel/workflow_mediapipe.zip` and run
  `WORKFLOW_LEGACY_ROOT=<extracted> python3 scripts/import-models.py`
  (frozen tool, D-086); it rewrites the manifest.
- TFLite C API: `scripts/build-tflite-c.sh` produces
  `vendor/libtensorflowlite_c.so`. STEP3/4 also need
  `vendor/libedgetpu.so.1` and an accessible `/dev/apex_0`. STEP3 (ECAPA) loads
  `vendor/libonnxruntime.so.1.23.2`; A2 OCR CUDA uses the `transnet_cv5_env`
  (`python3.11`) GPU runtime with `vendor/libonnxruntime.so.1.23.2` as CPU
  fallback (D-087).
- STEP2 needs an ONNX Runtime 1.23 CUDA library (path in `[steps.step2]`) and a
  CUDA GPU. CPU devices are diagnostic/test paths, not the production config.
  The GPU runtime, its providers and the `nvidia/*/lib` CUDA/cuDNN libraries
  are pinned by `assets/models/native/manifest.toml` (size + SHA-256) and
  checked before `dlopen`; regenerate it with
  `python3 scripts/hash-native-libs.py --write` after changing the venv and
  never edit hashes to bypass a verification failure. `ort` is pinned to
  `=2.0.0-rc.10`; upgrading it is a dedicated lot, not a drive-by change
  (`docs/exploitation/DEPENDANCES-NATIVES.md`).
- STEP1–STEP4 need `ffmpeg`/`ffprobe`; RAR archives need `unrar`; STEP8 needs
  `effectcraft-cli` (≥ 0.13 required; 0.27.0 installed). `scripts/switch-rust.sh check` reports missing items.

## Conventions

- Project docs, code comments, logs and user-facing messages are in French;
  keep that convention when editing them.
- Add step behavior in the relevant `crates/workflow-steps/src/stepN` module
  (directory or `stepN.rs`), CLI wiring in `crates/workflow-cli/src/cli.rs`
  and `crates/workflow-cli/src/commands/*` (dispatched by `main.rs`), and
  server command mapping in `crates/workflow-server/src/catalog.rs`.
- Read the relevant `docs/pipeline/` or `docs/crates/` sheet for current
  behavior, and `docs/lots/LOT-*.md` before changing a step for the validated
  historical scope, limits and parity evidence.
- Native dependencies, `ort` RC exit plan and CI/audit governance are described
  in `docs/exploitation/DEPENDANCES-NATIVES.md`.

## MCP fast-filesystem — absolute paths required

- **All `fast_*` tools** (`fast_read_file`, `fast_search_files`, `fast_get_directory_tree`, `fast_list_directory`, `fast_read_multiple_files`, `fast_write_file`) require an **absolute path** under `/home/kidpixel/`.
- **Forbidden**: `"."`, `"./..."`, `"../..."`, or any relative path. The `fast-filesystem` daemon is shared across projects; a relative path is resolved against its own `cwd`, not this repository, and may silently read another project.
- **Targeted edits**: use `filesystem-agent.edit_file` (a separate server), not `fast-filesystem`, with an absolute path.
- **Sanity check**: if a `fast_*` result appears to come from another repository, stop, inspect the `path` field, and retry with an absolute path.
- **Expected errors**: `-32602 RELATIVE_PATH_UNSUPPORTED`, `-32602 RELATIVE_PATH_ESCAPES_WORKSPACE`, `-32000 PATH_OUTSIDE_ALLOWED_ROOT`.
