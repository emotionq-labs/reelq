pub mod auth;
pub mod edit;
pub mod generate;
pub mod jobs;
pub mod models;
pub mod translate;

use crate::ui::{megabytes, Ui};
use crate::RunArgs;
use reelq_core::client::Client;
use reelq_core::endpoints::Endpoint;
use reelq_core::jobs::{new_ids, now, Job};
use reelq_core::media::{Input, Kind};
use reelq_core::pricing::{self, Estimate};
use reelq_core::{output, upload, Error, Result};
use serde_json::{json, Value};

const MAX_PROMPT: usize = 5000;

/// A paid request, ready to be shown, confirmed and sent.
pub struct Plan {
    pub endpoint: &'static Endpoint,
    pub submit_path: String,
    pub body: Value,
    /// Local files: where their address goes in the body.
    pub files: Vec<(String, Input)>,
    pub estimate: Estimate,
    pub warnings: Vec<String>,
    pub languages: Vec<String>,
    pub input_seconds: Option<f64>,
}

impl Plan {
    pub fn new(endpoint: &'static Endpoint, body: Value, estimate: Estimate) -> Self {
        Plan {
            endpoint,
            submit_path: endpoint.submit_path(),
            body,
            files: Vec::new(),
            estimate,
            warnings: Vec::new(),
            languages: Vec::new(),
            input_seconds: None,
        }
    }

    /// Put an input into the body at a JSON pointer whose parent exists.
    pub fn input(&mut self, pointer: &str, input: &Input) {
        let address = match input {
            Input::Remote(url) => url.clone(),
            Input::Local { path, .. } => {
                self.files.push((pointer.to_string(), input.clone()));
                format!("(upload) {}", path.display())
            }
        };
        self.set(pointer, json!(address));
    }

    fn set(&mut self, pointer: &str, value: Value) {
        let (parent, key) = pointer.rsplit_once('/').expect("a JSON pointer");
        self.body.pointer_mut(parent).expect("the parent exists")[key] = value;
    }
}

pub fn check_prompt(prompt: &str, required: bool) -> Result<()> {
    if required && prompt.trim().is_empty() {
        return Err(Error::Usage("the prompt is empty".into()));
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err(Error::Usage(format!(
            "the prompt is longer than {MAX_PROMPT} characters"
        )));
    }
    Ok(())
}

/// `TIME=FILE` or `TIME:STRENGTH=FILE`.
#[derive(Debug, Clone, PartialEq)]
pub struct Keyframe {
    pub time: f64,
    pub strength: Option<f64>,
    pub file: String,
}

impl std::str::FromStr for Keyframe {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let bad = || "expected TIME=FILE, for example 2.5=still.png".to_string();
        let (time, file) = s.split_once('=').ok_or_else(bad)?;
        let (time, strength) = match time.split_once(':') {
            Some((t, s)) => (t, Some(s.parse::<f64>().map_err(|_| bad())?)),
            None => (time, None),
        };
        let time: f64 = time.parse().map_err(|_| bad())?;
        if !time.is_finite() || time < 0.0 || file.is_empty() {
            return Err(bad());
        }
        if strength.is_some_and(|s| !(0.0..=1.0).contains(&s)) {
            return Err("keyframe strength must be between 0 and 1".into());
        }
        Ok(Keyframe {
            time,
            strength,
            file: file.into(),
        })
    }
}

/// Add stills to the body. At most `max`, each at its own time.
pub fn add_keyframes(
    plan: &mut Plan,
    frames: &[Keyframe],
    max: usize,
    strength: bool,
) -> Result<()> {
    if frames.is_empty() {
        return Ok(());
    }
    if frames.len() > max {
        return Err(Error::Usage(format!("at most {max} keyframes are allowed")));
    }
    if !strength && frames.iter().any(|f| f.strength.is_some()) {
        return Err(Error::Usage("this command has no keyframe strength".into()));
    }
    for (i, f) in frames.iter().enumerate() {
        if frames[..i].iter().any(|o| o.time == f.time) {
            return Err(Error::Usage(format!("two keyframes at {} s", f.time)));
        }
    }
    plan.body["keyframes"] = json!(vec![json!({}); frames.len()]);
    for (i, f) in frames.iter().enumerate() {
        let input = Input::parse(&f.file, Kind::Image)?;
        plan.input(&format!("/keyframes/{i}/image_uri"), &input);
        plan.body["keyframes"][i]["time"] = json!(f.time);
        if let Some(s) = f.strength {
            plan.body["keyframes"][i]["strength"] = json!(s);
        }
    }
    Ok(())
}

pub fn estimate_json(e: &Estimate) -> Value {
    json!({
        "usd": e.usd().map(|v| (v * 1e4).round() / 1e4),
        "upper_bound": matches!(e, Estimate::Usd { max: true, .. }),
        "text": e.to_string(),
        "prices_checked": pricing::CHECKED,
    })
}

/// Stop unless the cost was accepted, by --yes or by answering.
pub fn approve(ui: &Ui, estimate: &Estimate, yes: bool, unknown_ok: bool) -> Result<()> {
    let unknown = estimate.usd().is_none();
    if yes && (!unknown || unknown_ok) {
        return Ok(());
    }
    if !yes && ui.confirm("Send this request to LTX?")? {
        return Ok(());
    }
    Err(Error::NeedsConfirmation(if unknown {
        "the cost cannot be estimated; add --yes --allow-unknown-cost to send it anyway".into()
    } else {
        format!("confirmation needed: this costs {estimate}; add --yes to send it")
    }))
}

/// Show, confirm, upload, submit, wait and save: the path of every paid command.
pub fn execute(ui: &Ui, args: &RunArgs, mut plan: Plan) -> Result<()> {
    let ids = new_ids();
    let default = format!("{}-{}", plan.endpoint.name, ids.0);
    let stem = output::stem(args.out.as_deref(), &default)?;
    let expected = output::expected(plan.endpoint, &stem, &plan.languages);
    output::check_free(&expected, args.overwrite)?;

    let uploads: Vec<String> = plan
        .files
        .iter()
        .filter_map(|(_, i)| match i {
            Input::Local { path, .. } => Some(path.display().to_string()),
            Input::Remote(_) => None,
        })
        .collect();
    ui.context("estimate", estimate_json(&plan.estimate));
    ui.context("request", plan.body.clone());
    ui.context("uploads", json!(uploads));
    ui.context("warnings", json!(plan.warnings));

    let mut summary = format!("POST {}\n{:#}", plan.submit_path, plan.body);
    for f in &expected {
        summary.push_str(&format!("\nOutput:  {}", f.display()));
    }
    for f in &uploads {
        summary.push_str(&format!("\nUploads: {f} (to LTX, kept for 24 hours)"));
    }
    summary.push_str(&format!(
        "\nCost:    {}, prices of {}",
        plan.estimate,
        pricing::CHECKED
    ));
    if args.dry_run {
        for w in &plan.warnings {
            ui.note(&format!("warning: {w}"));
        }
        ui.result(
            json!({
                "dry_run": true,
                "endpoint": plan.submit_path,
                "request": plan.body,
                "estimate": estimate_json(&plan.estimate),
                "uploads": uploads,
                "outputs": expected,
                "warnings": plan.warnings,
            }),
            &summary,
        );
        return Ok(());
    }
    if !ui.json {
        ui.note(&summary);
    }
    for w in &plan.warnings {
        ui.note(&format!("warning: {w}"));
    }
    approve(ui, &plan.estimate, args.yes, args.allow_unknown_cost)?;

    let client = Client::from_config()?;
    if let Some(dir) = stem.parent() {
        // Find out before paying that the folder cannot be created.
        std::fs::create_dir_all(dir)?;
    }
    for (pointer, input) in std::mem::take(&mut plan.files) {
        let Input::Local { path, mime } = input else {
            continue;
        };
        let name = path.display().to_string();
        let uri = upload::upload(&client, &path, mime, &mut |done, total| {
            ui.progress(&format!(
                "uploading {name}: {} of {}",
                megabytes(done),
                megabytes(total)
            ));
        })?;
        ui.note(&format!("uploaded {name}"));
        plan.set(&pointer, json!(uri));
    }

    let mut job = Job::new(ids, plan.endpoint, plan.submit_path, plan.body, stem);
    job.overwrite = args.overwrite;
    job.estimate_usd = plan.estimate.usd();
    job.input_seconds = plan.input_seconds;
    submit(ui, &client, &mut job)?;
    if args.no_wait {
        ui.result(
            json!({ "job": job_json(&job) }),
            &format!(
                "{} running; continue with `reelq jobs wait {}`",
                job.id, job.id
            ),
        );
        return Ok(());
    }
    finish(ui, &client, &mut job, args.timeout)
}

/// Submit and tell the user how to continue when it is unclear whether a job was created.
pub fn submit(ui: &Ui, client: &Client, job: &mut Job) -> Result<()> {
    let result = job.submit(client);
    ui.context("job", job_json(job));
    if let Err(e) = result {
        if job.state == reelq_core::jobs::State::Submitting {
            ui.note(&format!(
                "It is unclear whether LTX received the request. Do not run the command again; \
                 `reelq jobs wait {}` continues without paying twice.",
                job.id
            ));
        }
        return Err(e);
    }
    ui.note(&format!(
        "job {} submitted (LTX id {})",
        job.id,
        job.job_id.as_deref().unwrap_or("?")
    ));
    Ok(())
}

/// Wait for a job and save its files.
pub fn finish(ui: &Ui, client: &Client, job: &mut Job, minutes: u64) -> Result<()> {
    let id = job.id.clone();
    let reply = job.wait(client, minutes * 60, &mut |status, secs| {
        ui.progress(&format!("job {id}: {status}, {secs} s"));
    });
    ui.context("job", job_json(job));
    if let Err(Error::Network(_)) = &reply {
        ui.note(&format!(
            "The job keeps running at LTX; continue with `reelq jobs wait {}`.",
            job.id
        ));
    }
    save(ui, client, job, reply?)
}

/// Save the files of a completed job and print the result.
pub fn save(ui: &Ui, client: &Client, job: &mut Job, reply: Value) -> Result<()> {
    let saved = output::save(client, job, reply, &mut |path, done, total| {
        let of = if total > 0 {
            format!(" of {}", megabytes(total))
        } else {
            String::new()
        };
        ui.progress(&format!(
            "saving {}: {}{of}",
            path.display(),
            megabytes(done)
        ));
    });
    if saved.is_err() {
        ui.note(&format!(
            "The job is finished and paid for; get its files with `reelq jobs download {}`.",
            job.id
        ));
    }
    let failed = saved?;
    let mut text: Vec<String> = job.files.iter().map(|f| f.display().to_string()).collect();
    if let Some(p) = &job.project_id {
        text.push(format!("project {p}"));
    }
    if let Some(t) = &job.transcript_id {
        text.push(format!("transcript {t}"));
    }
    ui.result(
        json!({ "ok": failed.is_empty(), "job": job_json(job), "failed_languages": failed }),
        &text.join("\n"),
    );
    if failed.is_empty() {
        Ok(())
    } else {
        Err(Error::JobFailed {
            kind: "partial_failure".into(),
            message: failed.join("; "),
        })
    }
}

pub fn job_json(job: &Job) -> Value {
    json!({
        "id": job.id,
        "job_id": job.job_id,
        "command": job.command,
        "state": job.state,
        "age_seconds": now().saturating_sub(job.created),
        "estimate_usd": job.estimate_usd,
        "project_id": job.project_id,
        "transcript_id": job.transcript_id,
        "error": job.error,
        "files": job.files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframe_syntax() {
        let k: Keyframe = "2.5:0.8=a=b.png".parse().unwrap();
        assert_eq!(
            (k.time, k.strength, k.file.as_str()),
            (2.5, Some(0.8), "a=b.png")
        );
        for bad in [
            "a.png",
            "x=a.png",
            "-1=a.png",
            "1=",
            "1:2=a.png",
            "nan=a.png",
        ] {
            assert!(bad.parse::<Keyframe>().is_err(), "{bad}");
        }
    }
}
