//! Exécution séquentielle et résultat global.

use crate::catalog::StepKey;
use crate::runner::Runner;
use crate::state::{now_iso, SequenceId, WorkflowState};
use std::sync::Arc;
use std::time::Instant;

/// Garde RAII : si `run_sequence` panique ou est annulée avant la fin, la
/// séquence est clôturée en erreur pour libérer `sequence_running`.
struct SequenceGuard {
    state: Arc<WorkflowState>,
    sequence_id: SequenceId,
    sequence_type: String,
    completed: bool,
}

impl SequenceGuard {
    fn new(state: Arc<WorkflowState>, sequence_id: SequenceId, sequence_type: String) -> Self {
        Self {
            state,
            sequence_id,
            sequence_type,
            completed: false,
        }
    }

    fn complete(&mut self, success: bool, message: String) {
        self.state
            .complete_sequence(self.sequence_id, success, message, &self.sequence_type);
        self.completed = true;
    }
}

impl Drop for SequenceGuard {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        let message = format!(
            "Séquence {} interrompue (panique ou annulation)",
            self.sequence_type
        );
        self.state
            .complete_sequence(self.sequence_id, false, message, &self.sequence_type);
    }
}

pub async fn run_sequence(
    runner: Arc<Runner>,
    steps: Vec<StepKey>,
    sequence_type: String,
    sequence_id: crate::state::SequenceId,
) {
    let started_at = now_iso();
    let started = Instant::now();
    let mut sequence_guard =
        SequenceGuard::new(runner.state().clone(), sequence_id, sequence_type.clone());
    let step_keys = steps.iter().map(|step| step.as_str()).collect::<Vec<_>>();
    tracing::info!(
        sequence_type = %sequence_type,
        sequence_id = sequence_id.get(),
        steps = ?step_keys,
        "séquence démarrée"
    );
    let mut summary: Vec<(String, String, String)> = Vec::new();
    let mut success = true;

    if steps.is_empty() {
        sequence_guard.complete(
            true,
            format!("Séquence {sequence_type} Terminée avec succès. Détails: "),
        );
    } else {
        for step in &steps {
            if runner.state().sequence_stop_requested() {
                success = false;
                break;
            }
            let control = match runner.state().begin_sequence_step(*step) {
                Ok(control) => control,
                Err(error) => {
                    summary.push((
                        step.display_name().into(),
                        format!("Erreur ({error})"),
                        "0s".into(),
                    ));
                    success = false;
                    break;
                }
            };
            let outcome = runner.execute_reserved(*step, control).await;
            summary.push((
                step.display_name().into(),
                if outcome.success {
                    "Réussie".into()
                } else {
                    format!("Échouée ({})", outcome.status)
                },
                outcome.duration.clone(),
            ));
            if !outcome.success {
                success = false;
                break;
            }
        }

        if runner.state().sequence_stop_requested() {
            success = false;
        }
        let details = summary
            .iter()
            .map(|(name, status, duration)| format!("{name}: {status} ({duration})"))
            .collect::<Vec<_>>()
            .join(" | ");
        let overall = if success {
            "Terminée avec succès"
        } else {
            "Terminée avec erreurs"
        };
        let message = format!("Séquence {sequence_type} {overall}. Détails: {details}");
        sequence_guard.complete(success, message);
    }

    let manual_stop = runner.state().sequence_stop_requested();
    let final_success = success && !manual_stop;
    let message = runner
        .state()
        .sequence_outcome()
        .message
        .unwrap_or_else(|| format!("Séquence {sequence_type} terminée"));
    let db = runner.db().clone();
    let db_sequence_type = sequence_type.clone();
    let db_started_at = started_at.clone();
    let db_finished_at = now_iso();
    let db_message = message.clone();
    match tokio::task::spawn_blocking(move || {
        db.record_sequence(
            &db_sequence_type,
            &db_started_at,
            &db_finished_at,
            final_success,
            &db_message,
        )
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!("enregistrement de la séquence impossible: {error:#}"),
        Err(error) => tracing::warn!("enregistrement de la séquence interrompu: {error}"),
    }
    tracing::info!(
        sequence_type = %sequence_type,
        sequence_id = sequence_id.get(),
        success = final_success,
        duration_ms = started.elapsed().as_millis() as u64,
        "séquence terminée"
    );
}

/// Utilisé par les tests et le mode CLI pour un enchaînement déjà validé.
pub async fn execute_steps(
    runner: Arc<Runner>,
    steps: Vec<StepKey>,
    sequence_type: &str,
) -> Result<(), String> {
    let sequence_id = runner
        .state()
        .start_sequence(steps.clone(), sequence_type)
        .map_err(|error| error.to_string())?;
    run_sequence(runner, steps, sequence_type.into(), sequence_id).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use workflow_core::Config;

    fn runner_with_script(dir: &Path, script: &str) -> Arc<Runner> {
        let cli = dir.join("fake-workflow-cli");
        fs::write(&cli, script).unwrap();
        let mut permissions = fs::metadata(&cli).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&cli, permissions).unwrap();
        let mut config = Config::default();
        config.paths.base = dir.join("runtime");
        config.paths.projects = Some(config.paths.base.join("projets_extraits"));
        config.paths.logs = Some(config.paths.base.join("logs"));
        config.paths.history_db = Some(config.paths.base.join("history.sqlite3"));
        config.server.workflow_cli = cli;
        config.server.workdir = dir.to_path_buf();
        config.hardware.lock_path = dir.join("hardware.lock");
        Runner::new(
            config,
            dir.join("config.toml"),
            Arc::new(WorkflowState::new()),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn sequence_stops_on_first_failure() {
        let dir = tempfile::tempdir().unwrap();
        let runner = runner_with_script(
            dir.path(),
            "#!/bin/sh\necho 'TOTAL_JSON_TO_REDUCE: 1'\nexit 3\n",
        );
        execute_steps(
            runner.clone(),
            vec![StepKey::Step5, StepKey::Step6],
            "Custom",
        )
        .await
        .unwrap();
        let outcome = runner.state().sequence_outcome();
        assert_eq!(outcome.status, "error");
        assert_eq!(
            runner
                .state()
                .step_status(StepKey::Step5, false)
                .unwrap()
                .status,
            "failed"
        );
        assert_eq!(
            runner
                .state()
                .step_status(StepKey::Step6, false)
                .unwrap()
                .status,
            "idle"
        );
        assert_eq!(runner.db().sequence_run_count().unwrap(), 1);
    }

    #[test]
    fn sequence_guard_releases_running_flag_when_dropped() {
        let state = Arc::new(WorkflowState::new());
        let sequence_id = state
            .start_sequence(vec![StepKey::Step5], "Custom")
            .unwrap();
        {
            let _guard = SequenceGuard::new(state.clone(), sequence_id, "Custom".into());
        }
        assert!(!state.sequence_running());
        assert_eq!(state.sequence_outcome().status, "error");
    }

    #[test]
    fn sequence_guard_complete_publishes_outcome() {
        let state = Arc::new(WorkflowState::new());
        let sequence_id = state
            .start_sequence(vec![StepKey::Step5], "Custom")
            .unwrap();
        let mut guard = SequenceGuard::new(state.clone(), sequence_id, "Custom".into());
        guard.complete(true, "ok".into());
        drop(guard);
        assert!(!state.sequence_running());
        assert_eq!(state.sequence_outcome().status, "success");
        assert_eq!(state.sequence_outcome().message.as_deref(), Some("ok"));
    }
}
