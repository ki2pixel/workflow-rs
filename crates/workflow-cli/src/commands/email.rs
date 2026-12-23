//! Sous-commandes `email` : cache de missions, import `.eml`, appariement et
//! audit hors ligne d'un corpus JSON.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use workflow_core::mission::{
    extract_lot, filename_key, html_to_text, ClientMission, LogoResolution, LogoResolver,
    VideoMatch,
};
use workflow_core::Config;
use workflow_ingest::email::import_eml;

use super::block_on_cli_result;
use super::cli_runtime;
use super::missions::{email_client, email_db_path, email_source_videos, open_email_store};

#[derive(Debug, Args)]
pub(crate) struct EmailArgs {
    #[command(subcommand)]
    command: EmailCommand,
}

#[derive(Debug, Subcommand)]
enum EmailCommand {
    /// Liste les missions en cache, de la plus récente à la plus ancienne.
    List {
        /// Filtre un lot.
        #[arg(long)]
        lot: Option<u32>,
        /// Nombre maximal de missions.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Affiche une mission complète (identifiant ou lot).
    Show {
        #[arg(long, conflicts_with = "lot")]
        id: Option<String>,
        #[arg(long, conflicts_with = "id")]
        lot: Option<u32>,
    },
    /// Synchronise l'index et les détails dans le cache SQLite.
    Sync {
        /// Nombre de missions demandées à l'index (max 200).
        #[arg(long)]
        limit: Option<usize>,
        /// Retélécharge les détails même lorsque `stored_at` est inchangé.
        #[arg(long)]
        force: bool,
        /// N'écrit pas dans le cache (diagnostic réseau).
        #[arg(long)]
        dry_run: bool,
    },
    /// Interroge le détail d'une mission sans écrire dans le cache.
    Test {
        #[arg(long)]
        id: String,
    },
    /// Associe les vidéos d'un dossier projet aux instructions email.
    Match {
        #[arg(long)]
        folder: PathBuf,
        /// Nom de vidéo explicite (défaut : fichiers du dossier docs).
        #[arg(long)]
        video: Option<PathBuf>,
        /// Ne pas interroger le réseau avant la comparaison.
        #[arg(long)]
        offline: bool,
    },
    /// Importe des emails `.eml` hors ligne.
    Import {
        /// Fichiers `.eml` (répétable).
        #[arg(long = "eml")]
        eml: Vec<PathBuf>,
        /// Dossier contenant des `.eml`.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Audite un corpus JSON d'emails hors ligne (parse + résolution).
    Audit {
        /// Dossier des emails `email_*.json` (format mbox-to-json).
        #[arg(long)]
        json_dir: PathBuf,
        /// Banque d'assets pour mesurer la résolution des logos.
        #[arg(long)]
        assets: Option<PathBuf>,
        /// Sortie JSON détaillée.
        #[arg(long)]
        json: bool,
    },
}

pub(crate) fn run(config: &Config, args: EmailArgs) -> Result<ExitCode> {
    match args.command {
        EmailCommand::List { lot, limit } => {
            let store = open_email_store(config)?;
            let mut missions = if let Some(lot) = lot {
                store.list_for_lot(lot)?
            } else {
                store.list(limit)?
            };
            missions.truncate(limit);
            let items: Vec<Value> = missions
                .iter()
                .map(|mission| {
                    json!({
                        "id": mission.id,
                        "lot": mission.lot,
                        "subject": mission.subject,
                        "received_at": mission.received_at,
                        "stored_at": mission.stored_at,
                        "deadline": mission.deadline,
                        "urgent": mission.urgent,
                        "videos": mission.videos.len(),
                        "warnings": mission.warnings.len(),
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "db": email_db_path(config),
                    "count": items.len(),
                    "missions": items,
                }))?
            );
        }
        EmailCommand::Show { id, lot } => {
            let store = open_email_store(config)?;
            let missions = match (id, lot) {
                (Some(id), _) => store.get(&id)?.into_iter().collect::<Vec<_>>(),
                (None, Some(lot)) => store.list_for_lot(lot)?,
                (None, None) => anyhow::bail!("passer --id ou --lot"),
            };
            if missions.is_empty() {
                anyhow::bail!("aucune mission en cache pour cette sélection");
            }
            println!("{}", serde_json::to_string_pretty(&missions)?);
        }
        EmailCommand::Sync {
            limit,
            force,
            dry_run,
        } => {
            let store = open_email_store(config)?;
            let client = email_client(config)?;
            let runtime = cli_runtime()?;
            let limit = limit.unwrap_or(config.email_proxy.index_limit);
            if dry_run {
                let entries = runtime.block_on(client.index(limit))?;
                let mut errors = Vec::new();
                let mut parsed = 0usize;
                for entry in &entries {
                    match runtime.block_on(client.detail(&entry.id)) {
                        Ok(_) => parsed += 1,
                        Err(error) => errors.push(format!("{}: {error}", entry.id)),
                    }
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "dry_run": true,
                        "index_entries": entries.len(),
                        "parsed": parsed,
                        "errors": errors,
                    }))?
                );
            } else {
                let report = runtime.block_on(client.sync(&store, limit, force))?;
                let purged = store.purge_retention(config.email_proxy.retention_days)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "db": store.path(),
                        "report": report,
                        "purged": purged,
                        "cached": store.count()?,
                    }))?
                );
            }
        }
        EmailCommand::Test { id } => {
            let client = email_client(config)?;
            let mission = block_on_cli_result(client.detail(&id))?;
            println!("{}", serde_json::to_string_pretty(&mission)?);
        }
        EmailCommand::Match {
            folder,
            video,
            offline,
        } => {
            let store = open_email_store(config)?;
            if !offline && config.email_proxy.enabled {
                let client = email_client(config)?;
                match block_on_cli_result(client.sync(
                    &store,
                    config.email_proxy.index_limit,
                    false,
                )) {
                    Ok(report) => tracing::info!(
                        "email: {} entrée(s), {} détail(s) récupéré(s), {} erreur(s)",
                        report.index_entries,
                        report.fetched,
                        report.errors.len()
                    ),
                    Err(error) => tracing::warn!("email: synchronisation impossible: {error}"),
                }
            }
            let lot = ClientMission::lot_from_folder(&folder)
                .ok_or_else(|| anyhow::anyhow!("lot introuvable dans {}", folder.display()))?;
            let missions = store.list_for_lot(lot)?;
            let videos = match video {
                Some(video) => vec![video],
                None => email_source_videos(&folder)?,
            };
            let mut results = Vec::new();
            for video in videos {
                let name = video
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                let matches: Vec<Value> = missions
                    .iter()
                    .filter_map(|mission| match mission.match_video(name) {
                        VideoMatch::Matched(instruction) => Some(json!({
                            "mission": mission.id,
                            "filename": instruction.filename,
                            "deadline": instruction.deadline,
                            "urgent": instruction.urgent,
                            "logos": instruction.logos,
                            "no_logo": instruction.no_logo,
                            "logo_unresolved": instruction.logo_unresolved,
                        })),
                        VideoMatch::Ambiguous => Some(json!({
                            "mission": mission.id,
                            "ambiguous": true,
                        })),
                        VideoMatch::NotFound => None,
                    })
                    .collect();
                results.push(json!({
                    "video": name,
                    "matches": matches,
                }));
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "folder": folder,
                    "lot": lot,
                    "missions": missions.len(),
                    "videos": results,
                }))?
            );
        }
        EmailCommand::Import { eml, dir } => {
            let store = open_email_store(config)?;
            let mut files = eml;
            if let Some(dir) = dir {
                for entry in std::fs::read_dir(&dir)
                    .with_context(|| format!("lecture de {}", dir.display()))?
                {
                    let path = entry?.path();
                    if path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("eml"))
                    {
                        files.push(path);
                    }
                }
            }
            if files.is_empty() {
                anyhow::bail!("passer au moins --eml ou --dir");
            }
            files.sort();
            let mut reports = Vec::new();
            let mut failures = 0usize;
            for path in files {
                match import_eml(&store, &path) {
                    Ok(report) => reports.push(json!(report)),
                    Err(error) => {
                        failures += 1;
                        reports.push(json!({
                            "source": path,
                            "error": format!("{error:#}"),
                        }));
                    }
                }
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "db": store.path(),
                    "imported": reports.len() - failures,
                    "failures": failures,
                    "reports": reports,
                }))?
            );
            if failures > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
        EmailCommand::Audit {
            json_dir,
            assets,
            json,
        } => {
            let report = audit_missions(&json_dir, assets.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                let number = |key: &str| report.get(key).and_then(Value::as_u64).unwrap_or(0);
                println!(
                    "emails={} html_only={} instructions={} no_logo={} logos_requis={} tokens={}",
                    number("emails"),
                    number("html_only"),
                    number("instructions"),
                    number("no_logo"),
                    number("logos_requis"),
                    number("tokens")
                );
                println!(
                    "resolved={} known_absent={} missing={} ambiguous={} unresolved={}",
                    number("resolved"),
                    number("known_absent"),
                    number("missing"),
                    number("ambiguous"),
                    number("unresolved")
                );
                if let Some(top) = report.get("top_missing").and_then(Value::as_array) {
                    if !top.is_empty() {
                        let names: Vec<String> = top
                            .iter()
                            .filter_map(|item| {
                                Some(format!(
                                    "{} ({})",
                                    item.get("name")?.as_str()?,
                                    item.get("count")?.as_u64()?
                                ))
                            })
                            .collect();
                        println!("top manquants: {}", names.join(", "));
                    }
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(Default)]
struct AuditCohort {
    emails: usize,
    html_only: usize,
    instructions: usize,
    no_logo: usize,
    with_logos: usize,
    unresolved: usize,
    tokens: usize,
    resolved: usize,
    known_absent: usize,
    missing: usize,
    ambiguous: usize,
}

/// Audite un corpus JSON d'emails sans réseau, base ou écriture.
fn audit_missions(json_dir: &Path, assets: Option<&Path>) -> Result<Value> {
    let resolver = assets.map(LogoResolver::new);
    let mut emails = 0usize;
    let mut html_only = 0usize;
    let mut instructions = 0usize;
    let mut no_logo = 0usize;
    let mut with_logos = 0usize;
    let mut unresolved = 0usize;
    let mut tokens = 0usize;
    let mut resolved = 0usize;
    let mut known_absent = 0usize;
    let mut missing = 0usize;
    let mut ambiguous = 0usize;
    let mut lots = BTreeSet::new();
    let mut cohorts: BTreeMap<String, AuditCohort> = BTreeMap::new();
    let mut format_cohorts: BTreeMap<String, AuditCohort> = BTreeMap::new();
    let mut top_missing: BTreeMap<String, usize> = BTreeMap::new();
    let mut policies: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures: Vec<Value> = Vec::new();

    let mut paths: Vec<PathBuf> = std::fs::read_dir(json_dir)
        .with_context(|| format!("lecture de {}", json_dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("email_") && name.ends_with(".json"))
        })
        .collect();
    paths.sort();
    if paths.is_empty() {
        anyhow::bail!("aucun email_*.json dans {}", json_dir.display());
    }

    for path in paths {
        let bytes =
            std::fs::read(&path).with_context(|| format!("lecture de {}", path.display()))?;
        let value: Value = serde_json::from_slice(&bytes)
            .with_context(|| format!("JSON invalide: {}", path.display()))?;
        let raw_body = value
            .get("Body")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let subject = value
            .get("Subject")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let date = value
            .get("Date")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let body = audit_body(raw_body);
        let is_html_only = !raw_body.contains("[text/plain]");
        if is_html_only {
            html_only += 1;
        }
        let lot = extract_lot(subject).unwrap_or(0);
        if lot > 0 {
            lots.insert(lot);
        }
        let id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("audit");
        let mission = ClientMission::from_body(id, lot, subject, &body);
        emails += 1;
        let cohort_key = audit_cohort(date);
        let format_key = format!(
            "{cohort_key}|{}",
            if is_html_only {
                "html_only"
            } else {
                "text_plain"
            }
        );
        let cohort = cohorts.entry(cohort_key).or_default();
        let format_cohort = format_cohorts.entry(format_key).or_default();
        cohort.emails += 1;
        format_cohort.emails += 1;
        if is_html_only {
            cohort.html_only += 1;
            format_cohort.html_only += 1;
        }

        for video in &mission.videos {
            instructions += 1;
            cohort.instructions += 1;
            format_cohort.instructions += 1;
            if video.no_logo {
                no_logo += 1;
                cohort.no_logo += 1;
                format_cohort.no_logo += 1;
                continue;
            }
            if video.logo_unresolved {
                unresolved += 1;
                cohort.unresolved += 1;
                format_cohort.unresolved += 1;
                if failures.len() < 100 {
                    failures.push(json!({
                        "email": path.file_name().and_then(|name| name.to_str()),
                        "line": video.line,
                        "reason": "logo_unresolved",
                        "video": video.filename,
                    }));
                }
                continue;
            }
            with_logos += 1;
            cohort.with_logos += 1;
            format_cohort.with_logos += 1;
            let mut index = 0usize;
            let mut seen: HashSet<String> = HashSet::new();
            while index < video.logos.len() {
                let (resolution, requested, consumed) = match &resolver {
                    Some(resolver) => resolver.resolve_sequence(&video.logos, index),
                    None => (LogoResolution::Missing, video.logos[index].clone(), 1),
                };
                index += consumed;
                let key = filename_key(&requested);
                if key.is_empty() || !seen.insert(key) {
                    continue;
                }
                tokens += 1;
                cohort.tokens += 1;
                format_cohort.tokens += 1;
                if let Some(policy) = workflow_steps::post::a7::mov_policy(&requested) {
                    *policies.entry(policy.as_str().to_string()).or_default() += 1;
                }
                if resolver.is_none() {
                    continue;
                }
                match resolution {
                    LogoResolution::Found(_) => {
                        resolved += 1;
                        cohort.resolved += 1;
                        format_cohort.resolved += 1;
                    }
                    LogoResolution::KnownAbsent(_) => {
                        known_absent += 1;
                        cohort.known_absent += 1;
                        format_cohort.known_absent += 1;
                    }
                    LogoResolution::Ambiguous(_) => {
                        ambiguous += 1;
                        cohort.ambiguous += 1;
                        format_cohort.ambiguous += 1;
                    }
                    LogoResolution::Missing => {
                        missing += 1;
                        cohort.missing += 1;
                        format_cohort.missing += 1;
                        *top_missing.entry(requested.clone()).or_default() += 1;
                    }
                }
            }
        }
    }

    let mut top: Vec<(String, usize)> = top_missing.into_iter().collect();
    top.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    let top_missing: Vec<Value> = top
        .into_iter()
        .take(20)
        .map(|(name, count)| json!({"name": name, "count": count}))
        .collect();
    let cohorts: BTreeMap<String, Value> = cohorts
        .into_iter()
        .map(|(name, cohort)| (name, audit_cohort_json(cohort)))
        .collect();
    let format_cohorts: BTreeMap<String, Value> = format_cohorts
        .into_iter()
        .map(|(name, cohort)| (name, audit_cohort_json(cohort)))
        .collect();
    let policies: BTreeMap<String, usize> = policies.into_iter().collect();

    Ok(json!({
        "json_dir": json_dir,
        "assets": assets,
        "emails": emails,
        "html_only": html_only,
        "lots": lots.len(),
        "instructions": instructions,
        "no_logo": no_logo,
        "with_logos": with_logos,
        "logos_requis": with_logos,
        "unresolved": unresolved,
        "tokens": tokens,
        "resolved": resolved,
        "known_absent": known_absent,
        "missing": missing,
        "ambiguous": ambiguous,
        "policies": policies,
        "cohorts": cohorts,
        "format_cohorts": format_cohorts,
        "top_missing": top_missing,
        "failures": failures,
    }))
}

fn audit_cohort_json(cohort: AuditCohort) -> Value {
    json!({
        "emails": cohort.emails,
        "html_only": cohort.html_only,
        "instructions": cohort.instructions,
        "no_logo": cohort.no_logo,
        "with_logos": cohort.with_logos,
        "unresolved": cohort.unresolved,
        "tokens": cohort.tokens,
        "resolved": cohort.resolved,
        "known_absent": cohort.known_absent,
        "missing": cohort.missing,
        "ambiguous": cohort.ambiguous,
    })
}

fn audit_body(raw: &str) -> String {
    if let Some((_, rest)) = raw.split_once("[text/plain]:") {
        if let Some((text, _)) = rest.split_once("[text/html]:") {
            return text.to_string();
        }
        return rest.to_string();
    }
    html_to_text(raw)
}

fn audit_cohort(date: &str) -> String {
    chrono::DateTime::parse_from_rfc2822(date)
        .map(|date| date.format("%Y-%m").to_string())
        .unwrap_or_else(|_| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn audit_missions_counts_formats_lots_and_logo_resolution() {
        let dir = tempfile::tempdir().unwrap();
        let assets = tempfile::tempdir().unwrap();
        fs::write(assets.path().join("logo.png"), b"png").unwrap();
        fs::write(
            dir.path().join("email_a.json"),
            serde_json::to_vec(&json!({
                "Subject": "Média Solution - Recadrage - Lot 300",
                "Date": "Wed, 23 Dec 2026 10:00:00 +0100",
                "Body": "[text/plain]:\nRecadrage standard à faire pour 10h00 :\n- Clip A.mp4 (Logos requis : logo.png)\n- Clip B.mp4 (Pas de logo)\n[text/html]:\n<p>html</p>"
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            dir.path().join("email_b.json"),
            serde_json::to_vec(&json!({
                "Subject": "Lot 301",
                "Date": "date invalide",
                "Body": "<p>Pas de logo.</p>"
            }))
            .unwrap(),
        )
        .unwrap();

        let report = audit_missions(dir.path(), None).unwrap();
        assert_eq!(report["emails"], 2);
        assert_eq!(report["html_only"], 1);
        assert_eq!(report["lots"], 2);
        assert_eq!(report["instructions"], 2);
        assert_eq!(report["no_logo"], 1);
        assert_eq!(report["with_logos"], 1);
        assert_eq!(report["tokens"], 1);
        assert_eq!(report["resolved"], 0);
        assert_eq!(report["missing"], 0);
        assert_eq!(report["cohorts"]["2026-12"]["instructions"], 2);
        assert_eq!(report["cohorts"]["unknown"]["html_only"], 1);
        assert_eq!(report["format_cohorts"]["2026-12|text_plain"]["tokens"], 1);

        let resolved = audit_missions(dir.path(), Some(assets.path())).unwrap();
        assert_eq!(resolved["resolved"], 1);
        assert_eq!(resolved["missing"], 0);
        assert_eq!(resolved["top_missing"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn audit_missions_rejects_an_empty_corpus() {
        let dir = tempfile::tempdir().unwrap();
        let error = audit_missions(dir.path(), None).unwrap_err();
        assert!(format!("{error:#}").contains("aucun email_*.json"));
    }
}
