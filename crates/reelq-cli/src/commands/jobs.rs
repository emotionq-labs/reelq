//! Jobs started on this computer.
use super::{approve, estimate_json, finish, job_json, save, submit};
use crate::ui::Ui;
use clap::Subcommand;
use reelq_core::client::Client;
use reelq_core::jobs::{self, now, Job, State, SAFE_RESUBMIT_SECS};
use reelq_core::pricing::Estimate;
use reelq_core::{Error, Result};
use serde_json::{json, Value};

#[derive(Subcommand, Debug)]
pub enum Jobs {
    /// List jobs, newest first.
    List {
        /// How many to show.
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Ask LTX for the state of a job.
    Status {
        /// Job name from `reelq jobs list`, or LTX job ID.
        job: String,
    },
    /// Wait for a job and save its files; also continues interrupted submissions.
    Wait {
        job: String,
        /// Give up waiting after this many minutes.
        #[arg(long, default_value_t = 60, value_name = "MINUTES")]
        timeout: u64,
        /// Accept that an old interrupted submission may be billed again.
        #[arg(short, long)]
        yes: bool,
    },
    /// Save the files of a finished job again (LTX keeps them for at most 24 hours).
    Download { job: String },
}

impl Jobs {
    pub fn run(self, ui: &Ui) -> Result<()> {
        match self {
            Jobs::List { limit } => {
                let all = jobs::list()?;
                let shown = &all[..limit.min(all.len())];
                let text: Vec<String> = shown.iter().map(row).collect();
                let text = if text.is_empty() {
                    "no jobs yet".into()
                } else {
                    text.join("\n")
                };
                let list: Vec<Value> = shown.iter().map(job_json).collect();
                ui.result(json!({ "jobs": list, "total": all.len() }), &text);
                Ok(())
            }
            Jobs::Status { job } => {
                let mut job = jobs::find(&job)?;
                if job.job_id.is_some() {
                    job.refresh(&Client::from_config()?)?;
                }
                let mut text = row(&job);
                if let Some(e) = &job.error {
                    text.push_str(&format!("\n{e}"));
                }
                ui.result(json!({ "job": job_json(&job) }), &text);
                Ok(())
            }
            Jobs::Wait { job, timeout, yes } => {
                let mut job = jobs::find(&job)?;
                ui.context("job", job_json(&job));
                if job.state == State::Rejected {
                    return Err(Error::Other(format!(
                        "LTX refused this request, so there is no job: {}",
                        job.error.as_deref().unwrap_or("unknown reason")
                    )));
                }
                let client = Client::from_config()?;
                if job.job_id.is_none() {
                    resubmit(ui, &client, &mut job, yes)?;
                }
                finish(ui, &client, &mut job, timeout)
            }
            Jobs::Download { job } => {
                let mut job = jobs::find(&job)?;
                ui.context("job", job_json(&job));
                let client = Client::from_config()?;
                let reply = job.refresh(&client)?;
                if job.state != State::Completed {
                    return Err(Error::Other(format!("job {} is {}", job.id, job.state)));
                }
                save(ui, &client, &mut job, reply)
            }
        }
    }
}

/// Send an interrupted submission again. LTX answers a known key with the original job.
fn resubmit(ui: &Ui, client: &Client, job: &mut Job, yes: bool) -> Result<()> {
    if now().saturating_sub(job.created) > SAFE_RESUBMIT_SECS {
        let estimate = match job.estimate_usd {
            Some(amount) => Estimate::Usd {
                amount,
                basis: "if LTX has forgotten the first request".into(),
                max: false,
            },
            None => Estimate::unknown("it was unknown when the job was started"),
        };
        ui.note(&format!(
            "This submission is old. LTX may treat it as new and bill it again: {estimate}"
        ));
        ui.context("estimate", estimate_json(&estimate));
        approve(ui, &estimate, yes, true)?;
    }
    submit(ui, client, job)
}

fn row(j: &Job) -> String {
    let age = now().saturating_sub(j.created);
    let age = match age {
        0..=119 => format!("{age} s"),
        120..=7199 => format!("{} min", age / 60),
        7200..=172_799 => format!("{} h", age / 3600),
        _ => format!("{} d", age / 86400),
    };
    let cost = j.estimate_usd.map_or("?".into(), |v| format!("${v:.2}"));
    let file = j
        .files
        .first()
        .map(|f| f.display().to_string())
        .unwrap_or_default();
    format!(
        "{}  {:<20} {:<10} {age:>7} ago  ~{cost}  {file}",
        j.id,
        j.command,
        j.state.to_string()
    )
}
