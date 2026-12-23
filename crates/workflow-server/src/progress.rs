//! Parsing des lignes de progression et journal HTML.
//!
//! Les motifs couvrent les sorties Rust de `workflow-cli` et les variantes
//! historiques du Python afin que le contrat de polling reste identique.

use crate::catalog::StepKey;
use crate::state::WorkflowState;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Copy)]
enum Step3Stage {
    Yamnet,
    Ecapa,
    JsonWrite,
}

/// Les 18 motifs de progression sont compilés une seule fois pour tout le
/// processus : `ProgressParser::new` n'a plus de coût `Regex` par lancement.
struct ProgressRegexes {
    total: Regex,
    numbered: Regex,
    processing: Regex,
    internal: Regex,
    internal_batches: Regex,
    yamnet: Regex,
    ecapa: Regex,
    post_total: Regex,
    post_current: Regex,
    post_progress: Regex,
    post_done: Regex,
    success: Regex,
    success_batch: Regex,
    success_finalize: Regex,
    success_extract: Regex,
    skip_no_audio: Regex,
    failure: Regex,
    failure_batch: Regex,
}

impl ProgressRegexes {
    fn new() -> Self {
        Self {
            total: Regex::new(
                r"(?:TOTAL[_ ](?:VIDEOS[_ ]TO[_ ]PROCESS|JSON_TO_REDUCE|AE_PREPROCESS)|MS_BATCH_TOTAL)\s*:\s*(\d+)",
            )
            .expect("motif total"),
            numbered: Regex::new(
                r"(?:REDUCING_JSON|PREPROCESS_AE|MS_BATCH_PROGRESS)\s*:\s*(\d+)/(\d+)\s*(?::-|:)?\s*(.*)",
            )
            .expect("motif numéroté"),
            processing: Regex::new(r"PROCESSING[_ ]VIDEO\s*:\s*(?:(\d+)/(\d+)\s*:\s*)?(.*)")
                .expect("motif processing"),
            internal: Regex::new(
                r"INTERNAL[_ ]PROGRESS\s*:\s*(\d+)/(\d+)\s*(?:items|frames|vidéos)?\s*\((\d+)%\)\s*-\s*(.*)",
            )
            .expect("motif interne"),
            internal_batches: Regex::new(r"INTERNAL[_ ]PROGRESS\s*:\s*(\d+)\s*batches\s*-\s*(.*)")
                .expect("motif batches"),
            yamnet: Regex::new(
                r"YAMNET[_ ]PROGRESS\s*:\s*(\d+)/(\d+)\s*(?:patches|fenêtres)\s*\((\d+)%\)(?:\s*-\s*(.*))?",
            )
            .expect("motif yamnet"),
            ecapa: Regex::new(
                r"ECAPA[_ ]PROGRESS\s*:\s*(\d+)/(\d+)\s*embeddings\s*\((\d+)%\)(?:\s*-\s*(.*))?",
            )
            .expect("motif ecapa"),
            post_total: Regex::new(r"^POST_TOTAL\s*:\s*(\d+)\s*$").expect("motif total post"),
            post_current: Regex::new(
                r"^POST_CURRENT\s*:\s*(\d+)/(\d+)\s*(?:-|:)?\s*(.*)$",
            )
            .expect("motif projet courant post"),
            post_progress: Regex::new(
                r"^POST_PROGRESS\s*:\s*(\d+)/(\d+)\s*(?:-|:)?\s*(.*)$",
            )
            .expect("motif progression post"),
            post_done: Regex::new(r"^POST_DONE\s*:\s*(\d+)(?:\s*-\s*(\d+))?\s*$")
                .expect("motif fin post"),
            success: Regex::new(r"^\s*Succès\s*:\s*(.*)$").expect("motif succès"),
            success_batch: Regex::new(r"MS_BATCH_OK\s*:\s*(.*)$").expect("motif succès batch"),
            success_finalize: Regex::new(r"Finalisation terminée pour '(.*?)'")
                .expect("motif finalisation"),
            success_extract: Regex::new(r"Extraction terminée pour (.*)$")
                .expect("motif extraction"),
            skip_no_audio: Regex::new(r"^\s*SKIP_NO_AUDIO\s*:\s*(.*)$")
                .expect("motif skip no audio"),
            failure: Regex::new(r"^\s*Échec\s*:\s*(.*)$").expect("motif échec"),
            failure_batch: Regex::new(r"MS_BATCH_FAIL\s*:\s*(.*)$").expect("motif échec batch"),
        }
    }
}

fn regexes() -> &'static ProgressRegexes {
    static REGEXES: OnceLock<ProgressRegexes> = OnceLock::new();
    REGEXES.get_or_init(ProgressRegexes::new)
}

pub struct ProgressParser {
    step: StepKey,
    regexes: &'static ProgressRegexes,
    post_base: Option<u64>,
    completed_items: HashSet<String>,
    files_completed: u64,
    step3_item_fraction: f64,
    ecapa_seen_for_item: bool,
}

impl ProgressParser {
    pub fn new(step: StepKey) -> Self {
        Self {
            step,
            regexes: regexes(),
            post_base: None,
            completed_items: HashSet::new(),
            files_completed: 0,
            step3_item_fraction: 0.0,
            ecapa_seen_for_item: false,
        }
    }

    /// Traite une ligne brute (sans `\n`). Retourne `true` si la ligne a été
    /// ajoutée au journal.
    pub fn process(&mut self, line: &str, state: &WorkflowState) -> bool {
        if line.contains('\r') || line.contains("\u{1b}[") {
            return false;
        }
        let trimmed = line.trim();
        if trimmed.starts_with("[Progression-MultiLine]") {
            let text = trimmed
                .trim_start_matches("[Progression-MultiLine]")
                .replace(" || ", "\n");
            state.set_progress_text(self.step, html_escape(&text));
            return false;
        }

        state.append_log(self.step, format!("{}\n", html_escape(line)));

        if let Some(captures) = self.regexes.total.captures(trimmed) {
            if let Some(total) = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok())
            {
                state.set_progress_total(self.step, total);
                if self.files_completed == 0 {
                    state.set_progress(self.step, 0, Some(total), None, None);
                }
            }
        }
        if let Some(captures) = self.regexes.numbered.captures(trimmed) {
            let current = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let total = captures
                .get(2)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let text = captures.get(3).map(|value| value.as_str().trim());
            if let Some(current) = current {
                self.files_completed = current.saturating_sub(1);
                state.set_progress(
                    self.step,
                    current,
                    total,
                    text.filter(|value| !value.is_empty()).map(html_escape),
                    Some(None),
                );
            }
        }
        if let Some(captures) = self.regexes.processing.captures(trimmed) {
            let current = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let total = captures
                .get(2)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let text = captures.get(3).map(|value| value.as_str().trim());
            self.step3_item_fraction = 0.0;
            self.ecapa_seen_for_item = false;
            if let Some(text) = text.filter(|value| !value.is_empty()) {
                state.set_progress_text(self.step, html_escape(text));
            }
            if let Some(current) = current {
                self.files_completed = current.saturating_sub(1);
                state.set_progress(self.step, current, total, None, Some(None));
            } else if self.step == StepKey::Step3 {
                self.update_fractional_item(state, 0.0, None);
            }
        }
        if self.step == StepKey::Step3 {
            if let Some(captures) = self.regexes.yamnet.captures(trimmed) {
                self.apply_step3_stage(&captures, Step3Stage::Yamnet, state);
            }
            if let Some(captures) = self.regexes.ecapa.captures(trimmed) {
                self.apply_step3_stage(&captures, Step3Stage::Ecapa, state);
            }
        }
        if let Some(captures) = self.regexes.internal.captures(trimmed) {
            if self.step == StepKey::Step3 {
                self.apply_step3_stage(&captures, Step3Stage::JsonWrite, state);
            } else {
                let percent = captures
                    .get(3)
                    .and_then(|value| value.as_str().parse::<f64>().ok());
                let text = captures.get(4).map(|value| value.as_str().trim());
                let total = state.progress_total(self.step);
                if total > 0 {
                    let fractional = (self.files_completed as f64 + percent.unwrap_or(0.0) / 100.0)
                        .min(total as f64);
                    state.set_progress(
                        self.step,
                        self.files_completed.min(total),
                        Some(total),
                        text.filter(|value| !value.is_empty()).map(html_escape),
                        Some(Some(fractional)),
                    );
                }
            }
        }
        if let Some(captures) = self.regexes.internal_batches.captures(trimmed) {
            let text = captures.get(2).map(|value| value.as_str().trim());
            if let Some(text) = text.filter(|value| !value.is_empty()) {
                state.set_progress_text(self.step, html_escape(text));
            }
        }
        if let Some(captures) = self.regexes.post_total.captures(trimmed) {
            if let Some(total) = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok())
            {
                let base = self.post_base(state);
                state.set_progress_phase(self.step, Some("post".into()));
                state.set_progress(
                    self.step,
                    base,
                    Some(base + total),
                    Some(format!("Post-traitement A5/A6 : 0/{total}")),
                    Some(None),
                );
            }
        }
        if let Some(captures) = self.regexes.post_current.captures(trimmed) {
            let current = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let total = captures
                .get(2)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let label = captures
                .get(3)
                .map(|value| value.as_str().trim())
                .unwrap_or_default();
            if let (Some(current), Some(total)) = (current, total) {
                self.set_post_cursor(state, current, total, label, false);
            }
        }
        if let Some(captures) = self.regexes.post_progress.captures(trimmed) {
            let current = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let total = captures
                .get(2)
                .and_then(|value| value.as_str().parse::<u64>().ok());
            let label = captures
                .get(3)
                .map(|value| value.as_str().trim())
                .unwrap_or_default();
            if let (Some(current), Some(total)) = (current, total) {
                self.set_post_cursor(state, current, total, label, true);
            }
        }
        if let Some(captures) = self.regexes.post_done.captures(trimmed) {
            let total = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok())
                .unwrap_or(0);
            let failures = captures
                .get(2)
                .and_then(|value| value.as_str().parse::<u64>().ok())
                .unwrap_or(0);
            let base = self.post_base(state);
            let text = if failures > 0 {
                format!("Post-traitement A5/A6 : {total} projet(s), {failures} échec(s)")
            } else {
                format!("Post-traitement A5/A6 : {total} projet(s)")
            };
            state.set_progress_phase(self.step, Some("post".into()));
            state.set_progress(
                self.step,
                base + total,
                Some(base + total),
                Some(html_escape(&text)),
                Some(None),
            );
        }

        let success = self
            .regexes
            .success
            .captures(trimmed)
            .or_else(|| self.regexes.success_batch.captures(trimmed))
            .or_else(|| self.regexes.success_finalize.captures(trimmed))
            .or_else(|| self.regexes.success_extract.captures(trimmed));
        if let Some(captures) = success {
            let name = captures
                .get(1)
                .map(|value| value.as_str().trim().to_string())
                .unwrap_or_default();
            self.record_success(name, state);
        }
        if let Some(captures) = self
            .regexes
            .failure
            .captures(trimmed)
            .or_else(|| self.regexes.failure_batch.captures(trimmed))
            .or_else(|| self.regexes.skip_no_audio.captures(trimmed))
        {
            let name = captures
                .get(1)
                .map(|value| value.as_str().trim().to_string())
                .unwrap_or_default();
            if !name.is_empty() {
                self.record_success(name, state);
            }
        }
        true
    }

    fn post_base(&mut self, state: &WorkflowState) -> u64 {
        *self
            .post_base
            .get_or_insert_with(|| state.progress_total(self.step))
    }

    fn set_post_cursor(
        &mut self,
        state: &WorkflowState,
        current: u64,
        total: u64,
        label: &str,
        completed: bool,
    ) {
        let base = self.post_base(state);
        let done = if completed {
            current.min(total)
        } else {
            current.saturating_sub(1).min(total)
        };
        let text = if label.is_empty() {
            format!("Post-traitement A5/A6 : {current}/{total}")
        } else {
            format!("Post-traitement A5/A6 : {current}/{total} — {label}")
        };
        state.set_progress_phase(self.step, Some("post".into()));
        state.set_progress(
            self.step,
            base + done,
            Some(base + total),
            Some(html_escape(&text)),
            Some(None),
        );
    }

    fn parse_ratio(captures: &regex::Captures<'_>) -> f64 {
        let current = captures
            .get(1)
            .and_then(|value| value.as_str().parse::<f64>().ok());
        let total = captures
            .get(2)
            .and_then(|value| value.as_str().parse::<f64>().ok());
        let percent = captures
            .get(3)
            .and_then(|value| value.as_str().parse::<f64>().ok());
        match (current, total) {
            (Some(done), Some(all)) if all > 0.0 => (done / all).clamp(0.0, 1.0),
            _ => (percent.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0),
        }
    }

    fn stage_label(raw: Option<&str>, suffix: &str) -> Option<String> {
        let cleaned = raw.map(str::trim).unwrap_or_default();
        if cleaned.is_empty() {
            None
        } else {
            Some(format!("{} — {suffix}", html_escape(cleaned)))
        }
    }

    /// Agrège la progression intra-vidéo de STEP3 (YAMNet -> ECAPA -> JSON) de façon monotone.
    fn apply_step3_stage(
        &mut self,
        captures: &regex::Captures<'_>,
        stage: Step3Stage,
        state: &WorkflowState,
    ) {
        let ratio = Self::parse_ratio(captures);
        let (candidate, suffix) = match stage {
            Step3Stage::Yamnet => (0.10 * ratio, "VAD YAMNet"),
            Step3Stage::Ecapa => {
                self.ecapa_seen_for_item = true;
                (0.10 + 0.85 * ratio, "Diarisation ECAPA")
            }
            Step3Stage::JsonWrite => {
                let target = if self.ecapa_seen_for_item {
                    0.95 + 0.05 * ratio
                } else if self.step3_item_fraction > 0.0 {
                    0.10 + 0.90 * ratio
                } else {
                    ratio
                };
                (target, "Écriture JSON")
            }
        };
        self.step3_item_fraction = self.step3_item_fraction.max(candidate).min(1.0);
        let label = Self::stage_label(captures.get(4).map(|value| value.as_str()), suffix);
        self.update_fractional_item(state, self.step3_item_fraction, label);
    }

    fn update_fractional_item(
        &mut self,
        state: &WorkflowState,
        item_fraction: f64,
        label: Option<String>,
    ) {
        let total = state.progress_total(self.step);
        if total == 0 {
            return;
        }
        let clamped = item_fraction.clamp(0.0, 1.0);
        let fractional = (self.files_completed as f64 + clamped).min(total as f64);
        state.set_progress(
            self.step,
            self.files_completed.min(total),
            Some(total),
            label,
            Some(Some(fractional)),
        );
    }

    fn record_success(&mut self, name: String, state: &WorkflowState) {
        if !name.is_empty() && !self.completed_items.insert(name.clone()) {
            return;
        }
        self.files_completed += 1;
        self.step3_item_fraction = 0.0;
        self.ecapa_seen_for_item = false;
        let total = state.progress_total(self.step);
        let current = if total > 0 {
            self.files_completed.min(total)
        } else {
            self.files_completed
        };
        let text = (!name.is_empty()).then(|| html_escape(&name));
        state.set_progress(self.step, current, None, text, Some(None));
    }
}

pub fn html_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regexes_are_shared_between_parsers() {
        let first = ProgressParser::new(StepKey::Step5);
        let second = ProgressParser::new(StepKey::Step8);
        assert!(std::ptr::eq(first.regexes, second.regexes));
        assert!(std::ptr::eq(first.regexes, regexes()));
    }

    #[test]
    fn total_and_numbered_lines_update_progress() {
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step5);
        parser.process("TOTAL_JSON_TO_REDUCE: 3", &state);
        parser.process("REDUCING_JSON: 2/3: 200 Camille", &state);
        let status = state.step_status(StepKey::Step5, false).unwrap();
        assert_eq!(status.progress_total, 3);
        assert_eq!(status.progress_current, 2);
        assert_eq!(status.progress_text, "200 Camille");
    }

    #[test]
    fn success_deduplicates_and_clamps_to_total() {
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step2);
        parser.process("TOTAL_VIDEOS_TO_PROCESS: 1", &state);
        parser.process("Succès: clip.csv créé avec 2 scènes", &state);
        parser.process("Succès: clip.csv créé avec 2 scènes", &state);
        let status = state.step_status(StepKey::Step2, false).unwrap();
        assert_eq!(status.progress_current, 1);
        assert_eq!(status.progress_total, 1);
    }

    #[test]
    fn internal_progress_is_fractional() {
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step2);
        parser.process("TOTAL_VIDEOS_TO_PROCESS: 2", &state);
        parser.process("INTERNAL_PROGRESS: 25/100 frames (50%) - clip.mp4", &state);
        let status = state.step_status(StepKey::Step2, false).unwrap();
        assert_eq!(status.progress_current_fractional, Some(0.5));
        assert_eq!(status.progress_text, "clip.mp4");
    }

    #[test]
    fn failure_lines_count_as_finished_items() {
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step8);
        parser.process("MS_BATCH_TOTAL: 2", &state);
        parser.process("MS_BATCH_FAIL: clip.mp4", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 1);
    }

    #[test]
    fn post_phase_extends_step8_progress() {
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step8);
        parser.process("MS_BATCH_TOTAL: 1", &state);
        parser.process("MS_BATCH_PROGRESS: 1/1 - 300 Camille", &state);
        parser.process("POST_TOTAL: 3", &state);

        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_total, 4);
        assert_eq!(status.progress_current, 1);
        assert_eq!(status.progress_text, "Post-traitement A5/A6 : 0/3");
        assert_eq!(status.progress_phase.as_deref(), Some("post"));

        parser.process("POST_CURRENT: 1/3 - clip-a", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 1);
        assert_eq!(status.progress_total, 4);
        assert_eq!(status.progress_text, "Post-traitement A5/A6 : 1/3 — clip-a");

        parser.process("POST_PROGRESS: 1/3 - clip-a", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 2);
        assert_eq!(status.progress_total, 4);

        parser.process("POST_CURRENT: 3/3 - clip-c", &state);
        parser.process("POST_PROGRESS: 3/3 - clip-c", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 4);
        assert_eq!(status.progress_total, 4);

        parser.process("POST_DONE: 3 - 0", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 4);
        assert_eq!(status.progress_total, 4);
        assert_eq!(status.progress_text, "Post-traitement A5/A6 : 3 projet(s)");
    }

    #[test]
    fn post_phase_without_effectcraft_base_starts_at_zero() {
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step8);
        parser.process("POST_TOTAL: 2", &state);
        parser.process("POST_CURRENT: 1/2 - clip-a", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 0);
        assert_eq!(status.progress_total, 2);

        parser.process("POST_PROGRESS: 1/2 - clip-a", &state);
        parser.process("POST_CURRENT: 2/2 - clip-b", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 1);

        parser.process("POST_PROGRESS: 2/2 - clip-b", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 2);

        parser.process("POST_DONE: 2 - 1", &state);
        let status = state.step_status(StepKey::Step8, false).unwrap();
        assert_eq!(status.progress_current, 2);
        assert_eq!(
            status.progress_text,
            "Post-traitement A5/A6 : 2 projet(s), 1 échec(s)"
        );
    }

    #[test]
    fn ansi_lines_are_ignored() {
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step4);
        assert!(!parser.process("\u{1b}[31mrouge", &state));
        assert!(state
            .step_status(StepKey::Step4, true)
            .unwrap()
            .log
            .unwrap()
            .is_empty());
    }

    #[test]
    fn step3_yamnet_ecapa_and_json_progress_remain_monotonic() {
        // Given: une exécution STEP3 sur 1 vidéo avec VAD YAMNet, ECAPA et écriture JSON
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step3);
        parser.process("TOTAL_VIDEOS_TO_PROCESS: 1", &state);
        parser.process("PROCESSING_VIDEO: clip.mp4", &state);

        // When: YAMNet avance à 50% puis 100%, puis ECAPA à 50% et 100%, puis JSON à 11%
        parser.process("YAMNET_PROGRESS: 50/100 patches (50%) - clip.mp4", &state);
        let status = state.step_status(StepKey::Step3, false).unwrap();
        assert!((status.progress_current_fractional.unwrap() - 0.05).abs() < 1e-9);
        assert_eq!(status.progress_text, "clip.mp4 — VAD YAMNet");

        parser.process("YAMNET_PROGRESS: 100/100 patches (100%) - clip.mp4", &state);
        parser.process(
            "ECAPA_PROGRESS: 100/200 embeddings (50%) - clip.mp4",
            &state,
        );
        let status = state.step_status(StepKey::Step3, false).unwrap();
        assert!((status.progress_current_fractional.unwrap() - 0.525).abs() < 1e-9);
        assert_eq!(status.progress_text, "clip.mp4 — Diarisation ECAPA");

        parser.process(
            "ECAPA_PROGRESS: 200/200 embeddings (100%) - clip.mp4",
            &state,
        );
        parser.process(
            "INTERNAL_PROGRESS: 500/4367 frames (11%) - clip.mp4",
            &state,
        );

        // Then: l'écriture JSON continue entre 95% et 100% sans jamais revenir à 11%
        let status = state.step_status(StepKey::Step3, false).unwrap();
        let frac = status.progress_current_fractional.unwrap();
        assert!(frac > 0.95 && frac < 0.96, "fraction inattendue: {frac}");
        assert_eq!(status.progress_text, "clip.mp4 — Écriture JSON");
    }

    #[test]
    fn step3_multi_video_and_skip_no_audio_advance_correctly() {
        // Given: deux vidéos STEP3 dont la première est muette
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step3);
        parser.process("TOTAL_VIDEOS_TO_PROCESS: 2", &state);
        parser.process("PROCESSING_VIDEO: silent.mp4", &state);
        parser.process("SKIP_NO_AUDIO: /tmp/silent.mp4", &state);

        // When: la deuxième vidéo démarre puis atteint 50% d'ECAPA
        parser.process("PROCESSING_VIDEO: voice.mp4", &state);
        let start_status = state.step_status(StepKey::Step3, false).unwrap();
        assert_eq!(start_status.progress_current, 1);
        assert!((start_status.progress_current_fractional.unwrap() - 1.0).abs() < 1e-9);

        parser.process(
            "ECAPA_PROGRESS: 50/100 embeddings (50%) - voice.mp4",
            &state,
        );

        // Then: la fraction progresse au-delà du premier palier puis termine à 2/2
        let mid_status = state.step_status(StepKey::Step3, false).unwrap();
        assert!((mid_status.progress_current_fractional.unwrap() - 1.525).abs() < 1e-9);

        parser.process(
            "Succès: voice.json créé (2 segments, 100 frames, 1.00 s)",
            &state,
        );
        let done_status = state.step_status(StepKey::Step3, false).unwrap();
        assert_eq!(done_status.progress_current, 2);
        assert_eq!(done_status.progress_total, 2);
        assert_eq!(done_status.progress_current_fractional, None);
    }

    #[test]
    fn step3_without_speech_maps_internal_progress_after_yamnet() {
        // Given: une vidéo sans parole où ECAPA est sauté après YAMNet
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step3);
        parser.process("TOTAL_VIDEOS_TO_PROCESS: 1", &state);
        parser.process("PROCESSING_VIDEO: music.mp4", &state);
        parser.process(
            "YAMNET_PROGRESS: 100/100 patches (100%) - music.mp4",
            &state,
        );

        // When: écriture JSON à 50% sans aucun ECAPA_PROGRESS préalable
        parser.process("INTERNAL_PROGRESS: 50/100 frames (50%) - music.mp4", &state);

        // Then: la fraction monte à 55% (10% + 90% * 0.5) sans redescendre
        let status = state.step_status(StepKey::Step3, false).unwrap();
        assert!((status.progress_current_fractional.unwrap() - 0.55).abs() < 1e-9);
    }

    #[test]
    fn step3_progress_before_total_does_not_mutate_fraction() {
        // Given: un parseur STEP3 avant réception de TOTAL_VIDEOS_TO_PROCESS
        let state = WorkflowState::new();
        let mut parser = ProgressParser::new(StepKey::Step3);

        // When: ECAPA_PROGRESS arrive alors que total vaut 0
        parser.process("ECAPA_PROGRESS: 32/64 embeddings (50%) - clip.mp4", &state);

        // Then: aucune fraction invalide n'est publiée
        let status = state.step_status(StepKey::Step3, false).unwrap();
        assert_eq!(status.progress_total, 0);
        assert_eq!(status.progress_current, 0);
        assert_eq!(status.progress_current_fractional, None);
    }
}
