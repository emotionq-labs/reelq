//! Video translation: in one request, or project -> transcript -> edit -> generate.
use super::{execute, Plan};
use crate::ui::Ui;
use crate::RunArgs;
use clap::{Args, Subcommand, ValueEnum};
use reelq_core::client::Client;
use reelq_core::endpoints::{self as ep, valid_id};
use reelq_core::media::{Input, Kind};
use reelq_core::pricing::{self, Estimate, Translation};
use reelq_core::{jobs, Error, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

const PROJECTS: &str = "/v2/video-translation/projects";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Language {
    En,
    Fr,
    Es,
    De,
    It,
    Ko,
    Pt,
}

impl Language {
    fn code(self) -> String {
        format!("{self:?}").to_lowercase()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Mode {
    /// New speech and matching faces (recommended).
    Faces,
    /// New speech only.
    Audio,
    /// New speech, whole frame regenerated; for faces that are hard to see. Costs more.
    FullVideo,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Faces => "audio_and_faces",
            Mode::Audio => "audio_only",
            Mode::FullVideo => "audio_and_full_video",
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum Translate {
    /// Translate a video in one request.
    Run(Run),
    /// Create, list, show or delete translation projects (kept about 7 days).
    #[command(subcommand)]
    Project(Project),
    /// Create, export, edit or delete a project's transcripts.
    #[command(subcommand)]
    Transcript(Transcript),
    /// Generate the video from a transcript as last saved.
    Generate(Generate),
}

#[derive(Args, Debug)]
pub struct Run {
    /// Video with speech (4-208 seconds).
    video: String,
    /// Target languages, comma-separated: en,fr,es,de,it,ko,pt.
    #[arg(short, long, required = true, value_delimiter = ',')]
    to: Vec<Language>,
    /// Spoken language [default: detected].
    #[arg(long)]
    from: Option<Language>,
    /// What changes in the video.
    #[arg(long, value_enum, default_value = "faces")]
    mode: Mode,
    #[command(flatten)]
    run: RunArgs,
}

#[derive(Subcommand, Debug)]
pub enum Project {
    /// Analyze a video once, for transcripts in any language ($0.10).
    Create {
        /// Video with speech (4-208 seconds).
        video: String,
        /// Spoken language [default: detected].
        #[arg(long)]
        from: Option<Language>,
        #[command(flatten)]
        run: RunArgs,
    },
    /// List projects that have not expired.
    List,
    /// Show a project and its transcripts.
    Show { project: String },
    /// Delete a project with all its transcripts.
    Delete {
        project: String,
        /// Delete without asking.
        #[arg(short, long)]
        yes: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum Transcript {
    /// Translate the dialogue of a project into one language.
    Create {
        project: String,
        #[arg(short, long)]
        to: Language,
        #[command(flatten)]
        run: RunArgs,
    },
    /// Show a transcript, or save it as JSON for editing.
    Show {
        project: String,
        transcript: String,
        /// Write the transcript to this JSON file.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Save edited `translation` and `speaker` fields from a JSON file.
    Apply {
        project: String,
        transcript: String,
        file: PathBuf,
    },
    /// Delete a transcript.
    Delete {
        project: String,
        transcript: String,
        /// Delete without asking.
        #[arg(short, long)]
        yes: bool,
    },
}

#[derive(Args, Debug)]
pub struct Generate {
    project: String,
    transcript: String,
    /// What changes in the video.
    #[arg(long, value_enum, default_value = "faces")]
    mode: Mode,
    #[command(flatten)]
    run: RunArgs,
}

fn project_path(project: &str) -> Result<String> {
    if valid_id(project) {
        Ok(format!("{PROJECTS}/{project}"))
    } else {
        Err(Error::Usage("this is not a project ID".into()))
    }
}

fn transcript_path(project: &str, transcript: &str) -> Result<String> {
    if valid_id(transcript) {
        Ok(format!(
            "{}/transcripts/{transcript}",
            project_path(project)?
        ))
    } else {
        Err(Error::Usage("this is not a transcript ID".into()))
    }
}

/// Length of a project's video: from the local record, or from LTX unless this is a dry run.
fn project_seconds(project: &str, dry_run: bool) -> Result<std::result::Result<f64, String>> {
    let known = jobs::list()?
        .into_iter()
        .filter(|j| j.project_id.as_deref() == Some(project))
        .find_map(|j| j.input_seconds);
    if let Some(s) = known {
        return Ok(Ok(s));
    }
    if dry_run {
        return Ok(Err(
            "the project was not created on this computer; a real run asks LTX for its length"
                .into(),
        ));
    }
    let p = Client::from_config()?.get(&project_path(project)?)?;
    Ok(p["video"]["duration_seconds"]
        .as_f64()
        .ok_or_else(|| "LTX reported no length".into()))
}

fn delete(ui: &Ui, path: &str, what: &str, yes: bool) -> Result<()> {
    if !yes && !ui.confirm(&format!("Delete {what}? This cannot be undone."))? {
        return Err(Error::NeedsConfirmation(format!(
            "add --yes to delete {what}"
        )));
    }
    Client::from_config()?.delete(path)?;
    ui.result(json!({ "deleted": what }), &format!("deleted {what}"));
    Ok(())
}

impl Translate {
    pub fn run(self, ui: &Ui) -> Result<()> {
        match self {
            Translate::Run(a) => a.run(ui),
            Translate::Project(a) => a.run(ui),
            Translate::Transcript(a) => a.run(ui),
            Translate::Generate(a) => a.run(ui),
        }
    }
}

impl Run {
    fn run(self, ui: &Ui) -> Result<()> {
        let mut languages: Vec<String> = Vec::new();
        for l in &self.to {
            if !languages.contains(&l.code()) {
                languages.push(l.code());
            }
        }
        let input = Input::parse(&self.video, Kind::Video)?;
        let probe = input.probe();
        let estimate = pricing::translation(
            Translation::Run {
                languages: languages.len(),
                full_video: self.mode == Mode::FullVideo,
            },
            probe.as_ref().map(|m| m.seconds).map_err(String::as_str),
        );
        let mut plan = Plan::new(
            &ep::TRANSLATE,
            json!({ "target_languages": languages, "mode": self.mode.name() }),
            estimate,
        );
        source(&mut plan, &input, self.from);
        plan.languages = languages;
        execute(ui, &self.run, plan)
    }
}

/// Video, spoken language and the published input limits.
fn source(plan: &mut Plan, input: &Input, from: Option<Language>) {
    plan.input("/video_uri", input);
    if let Some(l) = from {
        plan.body["source_language"] = json!(l.code());
    }
    if let Ok(m) = input.probe() {
        plan.input_seconds = Some(m.seconds);
        let mut warn = |text: &str| {
            plan.warnings
                .push(format!("LTX will probably refuse this input: {text}"));
        };
        if !(4.0..=208.0).contains(&m.seconds) {
            warn("it must be 4 to 208 seconds long");
        }
        if u64::from(m.width) * u64::from(m.height) > 1920 * 1080 || m.width.max(m.height) > 1920 {
            warn("it is larger than 1920x1080");
        }
    }
}

impl Project {
    fn run(self, ui: &Ui) -> Result<()> {
        match self {
            Project::Create { video, from, run } => {
                let input = Input::parse(&video, Kind::Video)?;
                let estimate = Estimate::Usd {
                    amount: pricing::TRANSLATION_PROJECT,
                    basis: "per project".into(),
                    max: false,
                };
                let mut plan = Plan::new(&ep::TRANSLATE_PROJECT, json!({}), estimate);
                plan.submit_path = PROJECTS.into();
                source(&mut plan, &input, from);
                execute(ui, &run, plan)
            }
            Project::List => {
                let v = Client::from_config()?.get(PROJECTS)?;
                let text: Vec<String> = v["projects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| {
                        format!(
                            "{}  {:.0} s  expires {}",
                            p["id"].as_str().unwrap_or("?"),
                            p["video"]["duration_seconds"].as_f64().unwrap_or(0.0),
                            p["expires_at"].as_str().unwrap_or("?")
                        )
                    })
                    .collect();
                ui.result(v, &text.join("\n"));
                Ok(())
            }
            Project::Show { project } => {
                let v = Client::from_config()?.get(&project_path(&project)?)?;
                let text = format!("{v:#}");
                ui.result(v, &text);
                Ok(())
            }
            Project::Delete { project, yes } => {
                let what = format!("project {project} and its transcripts");
                delete(ui, &project_path(&project)?, &what, yes)
            }
        }
    }
}

impl Transcript {
    fn run(self, ui: &Ui) -> Result<()> {
        match self {
            Transcript::Create { project, to, run } => {
                let path = format!("{}/transcripts", project_path(&project)?);
                let seconds = project_seconds(&project, run.dry_run)?;
                let estimate = pricing::translation(
                    Translation::Transcript,
                    seconds.as_ref().map(|s| *s).map_err(String::as_str),
                );
                let body = json!({ "target_language": to.code() });
                let mut plan = Plan::new(&ep::TRANSLATE_TRANSCRIPT, body, estimate);
                plan.submit_path = path;
                execute(ui, &run, plan)
            }
            Transcript::Show {
                project,
                transcript,
                out,
            } => {
                let path = transcript_path(&project, &transcript)?;
                if let Some(f) = out.as_ref().filter(|f| f.exists()) {
                    // It may hold edits that were not applied yet.
                    return Err(Error::Usage(format!("{} already exists", f.display())));
                }
                let v = Client::from_config()?.get(&path)?;
                let text = match out {
                    Some(f) => {
                        std::fs::write(&f, format!("{v:#}\n"))?;
                        format!("{}", std::path::absolute(f)?.display())
                    }
                    None => lines_text(&v),
                };
                ui.result(v, &text);
                Ok(())
            }
            Transcript::Apply {
                project,
                transcript,
                file,
            } => {
                let path = transcript_path(&project, &transcript)?;
                let edited: Value = serde_json::from_slice(&std::fs::read(&file)?)
                    .map_err(|e| Error::Usage(format!("{} is not JSON: {e}", file.display())))?;
                let client = Client::from_config()?;
                let changes = changed_lines(&client.get(&path)?, &edited)?;
                if !changes.is_empty() {
                    client.patch(&path, &json!({ "lines": changes }))?;
                }
                ui.result(
                    json!({ "changed_lines": changes }),
                    &format!("{} line(s) changed", changes.len()),
                );
                Ok(())
            }
            Transcript::Delete {
                project,
                transcript,
                yes,
            } => {
                let path = transcript_path(&project, &transcript)?;
                delete(ui, &path, &format!("transcript {transcript}"), yes)
            }
        }
    }
}

fn lines_text(v: &Value) -> String {
    let text = |l: &Value, k: &str| l[k].as_str().unwrap_or("").to_string();
    v["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            format!(
                "[{}] {}\n  {}\n  {}",
                text(l, "id"),
                text(l, "speaker"),
                text(l, "source_text"),
                text(l, "translation")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Only the lines that differ from what LTX has, so edits made elsewhere survive.
fn changed_lines(saved: &Value, edited: &Value) -> Result<Vec<Value>> {
    let bad = |m: String| Error::Usage(m);
    let saved = saved["lines"].as_array().map_or(&[][..], Vec::as_slice);
    let edited = edited["lines"]
        .as_array()
        .ok_or_else(|| bad("the file has no `lines` list".into()))?;
    let mut changes = Vec::new();
    for line in edited {
        let id = line["id"].as_str().unwrap_or("");
        let old = saved
            .iter()
            .find(|l| l["id"] == line["id"])
            .ok_or_else(|| bad(format!("line `{id}` is not in the transcript")))?;
        if line
            .get("source_text")
            .is_some_and(|s| *s != old["source_text"])
        {
            return Err(bad(format!("line `{id}`: source_text cannot be changed")));
        }
        let mut change = json!({ "id": id });
        for key in ["speaker", "translation"] {
            match line.get(key) {
                None => {}
                Some(v) if *v == old[key] => {}
                Some(v) if v.as_str().is_some_and(|s| !s.trim().is_empty()) => {
                    change[key] = v.clone();
                }
                Some(_) => return Err(bad(format!("line `{id}`: {key} is empty"))),
            }
        }
        if change.as_object().is_some_and(|c| c.len() > 1) {
            changes.push(change);
        }
    }
    Ok(changes)
}

impl Generate {
    fn run(self, ui: &Ui) -> Result<()> {
        let path = format!(
            "{}/generate",
            transcript_path(&self.project, &self.transcript)?
        );
        let seconds = project_seconds(&self.project, self.run.dry_run)?;
        let estimate = pricing::translation(
            Translation::Generate {
                full_video: self.mode == Mode::FullVideo,
            },
            seconds.as_ref().map(|s| *s).map_err(String::as_str),
        );
        let body = json!({ "mode": self.mode.name() });
        let mut plan = Plan::new(&ep::TRANSLATE_GENERATE, body, estimate);
        plan.submit_path = path;
        execute(ui, &self.run, plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_lines_are_sent() {
        let saved = json!({ "lines": [
            { "id": "1", "source_text": "a", "speaker": "x", "translation": "b" },
            { "id": "2", "source_text": "c", "speaker": "y", "translation": "d" }
        ]});
        let mut edited = saved.clone();
        assert!(changed_lines(&saved, &edited).unwrap().is_empty());
        edited["lines"][1]["translation"] = json!("e");
        let c = changed_lines(&saved, &edited).unwrap();
        assert_eq!(c, [json!({ "id": "2", "translation": "e" })]);
        edited["lines"][1]["translation"] = json!(" ");
        assert!(changed_lines(&saved, &edited).is_err());
        edited["lines"][1] = json!({ "id": "9" });
        assert!(changed_lines(&saved, &edited).is_err());
        edited["lines"][1] = json!({ "id": "2", "source_text": "z" });
        assert!(changed_lines(&saved, &edited).is_err());
    }
}
