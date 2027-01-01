//! Job records on disk. A record is written before the request is sent, so an interrupted command can
//! always be continued without paying twice.
use crate::client::{self, Client};
use crate::endpoints::{valid_id, Endpoint};
use crate::{config, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// After this long, a repeated submission may no longer be recognized: LTX keeps job states for up to
/// 24 hours, but can drop them sooner.
pub const SAFE_RESUBMIT_SECS: u64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Sent or about to be sent; no job ID received yet.
    Submitting,
    /// Refused by the API; no job exists.
    Rejected,
    Running,
    Completed,
    Failed,
}

impl std::fmt::Display for State {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            State::Submitting => "submitting",
            State::Rejected => "rejected",
            State::Running => "running",
            State::Completed => "completed",
            State::Failed => "failed",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    /// Short local name.
    pub id: String,
    pub idempotency_key: String,
    pub command: String,
    pub submit_path: String,
    /// Path segment for status requests.
    pub poll: String,
    pub body: Value,
    pub created: u64,
    pub state: State,
    /// ID given by LTX.
    pub job_id: Option<String>,
    /// Where results go: a path without extension.
    pub out_stem: PathBuf,
    pub overwrite: bool,
    pub estimate_usd: Option<f64>,
    /// Length of the input video, kept to price later translation steps.
    pub input_seconds: Option<f64>,
    /// IDs returned by translation jobs.
    pub project_id: Option<String>,
    pub transcript_id: Option<String>,
    pub error: Option<String>,
    pub files: Vec<PathBuf>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A new idempotency key and the short name derived from it.
pub fn new_ids() -> (String, String) {
    let key = uuid::Uuid::new_v4().to_string();
    (key[..8].to_string(), key)
}

fn dir() -> Result<PathBuf> {
    Ok(config::home()?.join("jobs"))
}

impl Job {
    pub fn new(
        ids: (String, String),
        endpoint: &Endpoint,
        submit_path: String,
        body: Value,
        out_stem: PathBuf,
    ) -> Self {
        Job {
            id: ids.0,
            idempotency_key: ids.1,
            command: endpoint.name.into(),
            submit_path,
            poll: endpoint.poll.into(),
            body,
            created: now(),
            state: State::Submitting,
            job_id: None,
            out_stem,
            overwrite: false,
            estimate_usd: None,
            input_seconds: None,
            project_id: None,
            transcript_id: None,
            error: None,
            files: Vec::new(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let data = serde_json::to_vec_pretty(self).map_err(|e| Error::Other(e.to_string()))?;
        config::write_private(&dir()?.join(format!("{}.json", self.id)), &data)
    }

    /// Submit (or, after an interruption, submit again under the same key).
    pub fn submit(&mut self, client: &Client) -> Result<()> {
        self.save()?;
        match client.submit(&self.submit_path, &self.body, &self.idempotency_key) {
            Ok(v) => {
                let id = v["id"].as_str().filter(|id| valid_id(id));
                let id = id.ok_or_else(|| Error::Other("the API returned no job ID".into()))?;
                self.job_id = Some(id.to_string());
                self.state = State::Running;
                self.save()
            }
            Err(e) => {
                self.error = Some(e.to_string());
                if client::rejected(&e) {
                    self.state = State::Rejected;
                }
                self.save()?;
                Err(e)
            }
        }
    }

    /// Ask LTX for the current state. The reply holds fresh download addresses when completed.
    pub fn refresh(&mut self, client: &Client) -> Result<Value> {
        let id = self.job_id.as_deref().filter(|id| valid_id(id));
        let id = id.ok_or_else(|| Error::Other(format!("job {} was never accepted", self.id)))?;
        let v = client
            .get(&format!("/v2/{}/{id}", self.poll))
            .map_err(|e| match e {
                Error::Api { status: 404, .. } => Error::Other(format!(
                    "LTX no longer knows job {id}; states are kept for at most 24 hours"
                )),
                e => e,
            })?;
        match v["status"].as_str() {
            Some("completed") => {
                self.state = State::Completed;
                self.error = None;
                let text = |k: &str| v["result"][k].as_str().map(str::to_string);
                self.project_id = text("project_id").or(self.project_id.take());
                self.transcript_id = text("transcript_id").or(self.transcript_id.take());
            }
            Some("failed") => {
                self.state = State::Failed;
                self.error = v["error"]["message"].as_str().map(str::to_string);
            }
            Some("pending" | "processing") => self.state = State::Running,
            _ => {
                return Err(Error::Other(
                    "the API returned an unknown job status".into(),
                ))
            }
        }
        self.save()?;
        Ok(v)
    }

    /// Poll until the job ends. `tick` receives the status and the seconds waited so far.
    pub fn wait(
        &mut self,
        client: &Client,
        limit_secs: u64,
        tick: &mut dyn FnMut(&str, u64),
    ) -> Result<Value> {
        let start = Instant::now();
        loop {
            let v = self.refresh(client)?;
            match self.state {
                State::Completed => return Ok(v),
                State::Failed => {
                    let text = |k: &str| v["error"][k].as_str().unwrap_or("unknown").to_string();
                    return Err(Error::JobFailed {
                        kind: text("type"),
                        message: text("message"),
                    });
                }
                _ => {}
            }
            let waited = start.elapsed().as_secs();
            if waited >= limit_secs {
                return Err(Error::Timeout(format!(
                    "still running after {waited} s; continue with `reelq jobs wait {}`",
                    self.id
                )));
            }
            tick(v["status"].as_str().unwrap_or(""), waited);
            std::thread::sleep(client.poll_delay());
        }
    }
}

/// All records, newest first. Unreadable files are skipped.
pub fn list() -> Result<Vec<Job>> {
    let entries = match std::fs::read_dir(dir()?) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut jobs: Vec<Job> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    jobs.sort_by(|a, b| b.created.cmp(&a.created).then(a.id.cmp(&b.id)));
    Ok(jobs)
}

/// Find a record by local name or LTX job ID; a unique beginning is enough.
pub fn find(reference: &str) -> Result<Job> {
    let mut hits: Vec<Job> = list()?
        .into_iter()
        .filter(|j| {
            !reference.is_empty()
                && (j.id.starts_with(reference)
                    || j.job_id
                        .as_deref()
                        .is_some_and(|i| i.starts_with(reference)))
        })
        .collect();
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => Err(Error::Usage(format!(
            "no job `{reference}` on this computer; see `reelq jobs list`"
        ))),
        n => Err(Error::Usage(format!("`{reference}` matches {n} jobs"))),
    }
}
