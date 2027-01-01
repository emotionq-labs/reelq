//! Runs the real program against a fake LTX on this machine. Nothing here costs money.
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Response, Server};

const KEY: &str = "test-key-123";

#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.0.eq_ignore_ascii_case(name))
            .map(|h| h.1.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

struct Reply {
    status: u16,
    body: Vec<u8>,
    headers: Vec<(&'static str, &'static str)>,
}

fn ok(v: Value) -> Reply {
    reply(200, v)
}

fn reply(status: u16, v: Value) -> Reply {
    Reply {
        status,
        body: v.to_string().into_bytes(),
        headers: vec![],
    }
}

fn error(status: u16, kind: &str) -> Reply {
    reply(
        status,
        json!({ "type": "error", "error": { "type": kind, "message": "because" } }),
    )
}

struct Fake {
    base: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    dir: tempfile::TempDir,
}

impl Fake {
    /// `answer` gets the base address, the request, and how often this method and path came before.
    fn new(answer: impl Fn(&str, &Seen, usize) -> Reply + Send + 'static) -> Self {
        let server = Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr().to_ip().unwrap());
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let (log, url) = (seen.clone(), base.clone());
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut body = Vec::new();
                req.as_reader().read_to_end(&mut body).unwrap();
                let s = Seen {
                    method: req.method().to_string(),
                    path: req.url().to_string(),
                    headers: req
                        .headers()
                        .iter()
                        .map(|h| (h.field.to_string(), h.value.to_string()))
                        .collect(),
                    body,
                };
                let before = {
                    let mut log = log.lock().unwrap();
                    let n = log
                        .iter()
                        .filter(|o| o.method == s.method && o.path == s.path)
                        .count();
                    log.push(s.clone());
                    n
                };
                let r = answer(&url, &s, before);
                let mut resp = Response::from_data(r.body).with_status_code(r.status);
                for (k, v) in r.headers {
                    resp.add_header(Header::from_bytes(k, v).unwrap());
                }
                let _ = req.respond(resp);
            }
        });
        Fake {
            base,
            seen,
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_reelq"));
        c.args(args)
            .current_dir(self.path())
            .env("REELQ_HOME", self.path().join("home"))
            .env("REELQ_API_BASE", &self.base)
            .env("REELQ_FFPROBE", self.path().join("no-ffprobe"))
            .env("LTX_API_KEY", KEY)
            .env_remove("LTXV_API_KEY")
            .stdin(Stdio::null());
        c.output().unwrap()
    }

    /// Run with --json; returns the exit code and the object.
    fn json(&self, args: &[&str]) -> (i32, Value) {
        let mut all = vec!["--json"];
        all.extend(args);
        let out = self.run(&all);
        let text = String::from_utf8(out.stdout).unwrap();
        let v = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{e}: {text}\n{}", String::from_utf8_lossy(&out.stderr)));
        (out.status.code().unwrap(), v)
    }

    fn seen(&self, method: &str, path: &str) -> Vec<Seen> {
        let log = self.seen.lock().unwrap();
        log.iter()
            .filter(|s| s.method == method && s.path.starts_with(path))
            .cloned()
            .collect()
    }

    fn total(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    /// Change the saved record of the only job.
    fn edit_job(&self, change: impl Fn(&mut Value)) {
        let dir = self.path().join("home/jobs");
        let file = std::fs::read_dir(dir).unwrap().next().unwrap().unwrap();
        let mut v: Value = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
        change(&mut v);
        std::fs::write(file.path(), v.to_string()).unwrap();
    }
}

/// A cooperative LTX: accepts everything, is done at the second status check.
fn happy(base: &str, s: &Seen, before: usize) -> Reply {
    match (s.method.as_str(), s.path.as_str()) {
        ("POST", "/v1/upload") => ok(json!({
            "upload_url": format!("{base}/storage/{before}?sig=1"),
            "storage_uri": format!("ltx://bucket/{before}"),
            "expires_at": "2030-01-01T00:00:00Z",
            "required_headers": { "x-goog-if-generation-match": "0" }
        })),
        ("PUT", _) => ok(json!({})),
        ("POST", _) => reply(202, json!({ "id": "job1", "created_at": "x" })),
        ("GET", "/file.mp4") => Reply {
            status: 200,
            body: b"video".to_vec(),
            headers: vec![],
        },
        ("GET", _) if before == 0 => ok(json!({ "id": "job1", "status": "processing" })),
        ("GET", _) => ok(json!({
            "id": "job1", "status": "completed",
            "result": { "video_url": format!("{base}/file.mp4") }
        })),
        _ => error(404, "not_found_error"),
    }
}

#[test]
fn text_to_file() {
    let f = Fake::new(happy);
    let (code, v) = f.json(&[
        "text",
        "a cat",
        "-m",
        "ltx-2-3-fast",
        "--yes",
        "-o",
        "cat.mp4",
    ]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(std::fs::read(f.path().join("cat.mp4")).unwrap(), b"video");
    assert_eq!(v["job"]["estimate_usd"], 0.18);
    let post = &f.seen("POST", "/v2/text-to-video")[0];
    assert_eq!(
        post.header("authorization").unwrap(),
        format!("Bearer {KEY}")
    );
    assert_eq!(
        post.json(),
        json!({
            "prompt": "a cat", "model": "ltx-2-3-fast", "duration": 6,
            "resolution": "1280x720", "fps": 24, "generate_audio": true
        })
    );
    // The key goes to the API and nowhere else, records included.
    assert!(f.seen("GET", "/file.mp4")[0]
        .header("authorization")
        .is_none());
    for e in std::fs::read_dir(f.path().join("home/jobs")).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        assert!(!text.contains(KEY));
    }
}

#[test]
fn nothing_is_sent_without_consent() {
    let f = Fake::new(happy);
    let (code, v) = f.json(&["text", "a cat"]);
    assert_eq!(
        (code, &v["error"]["code"]),
        (6, &json!("confirmation_required"))
    );
    assert_eq!(v["estimate"]["usd"], 0.54);
    let (code, v) = f.json(&["text", "a cat", "--dry-run"]);
    assert_eq!((code, &v["dry_run"]), (0, &json!(true)));
    // An unknown cost needs its own switch.
    let video = ["upscale", "https://a.example/v.mp4", "--to", "4k", "--yes"];
    let (code, v) = f.json(&video);
    assert_eq!((code, &v["estimate"]["usd"]), (6, &Value::Null));
    assert_eq!(f.total(), 0);
    let (code, _) = f.json(&[&video[..], &["--allow-unknown-cost"]].concat());
    assert_eq!(code, 0);
}

#[test]
fn existing_files_are_found_before_paying() {
    let f = Fake::new(happy);
    std::fs::write(f.path().join("cat.mp4"), "mine").unwrap();
    let args = ["text", "a cat", "--yes", "-o", "cat.mp4"];
    assert_eq!(f.json(&args).0, 2);
    assert_eq!(f.total(), 0);
    assert_eq!(f.json(&[&args[..], &["--overwrite"]].concat()).0, 0);
    assert_eq!(std::fs::read(f.path().join("cat.mp4")).unwrap(), b"video");
}

#[test]
fn uploads_use_the_signed_headers_and_no_key() {
    let f = Fake::new(happy);
    std::fs::write(f.path().join("a.png"), vec![7u8; 200_000]).unwrap();
    std::fs::write(f.path().join("b.jpg"), "last").unwrap();
    let (code, v) = f.json(&["image", "a.png", "move", "--last-frame", "b.jpg", "--yes"]);
    assert_eq!(code, 0, "{v}");
    let puts = f.seen("PUT", "/storage/");
    assert_eq!(puts.len(), 2);
    assert_eq!(puts[0].body, vec![7u8; 200_000]);
    assert_eq!(puts[0].header("content-length"), Some("200000"));
    assert_eq!(puts[0].header("content-type"), Some("image/png"));
    assert_eq!(puts[1].header("content-type"), Some("image/jpeg"));
    assert_eq!(puts[0].header("x-goog-if-generation-match"), Some("0"));
    assert!(puts[0].header("authorization").is_none());
    assert!(puts[0].header("transfer-encoding").is_none());
    let body = f.seen("POST", "/v2/image-to-video")[0].json();
    assert_eq!(body["image_uri"], "ltx://bucket/0");
    assert_eq!(body["last_frame_uri"], "ltx://bucket/1");
}

#[test]
fn a_failed_upload_gets_a_new_address() {
    let f = Fake::new(|base, s, before| match s.method.as_str() {
        "PUT" if s.path.starts_with("/storage/0") => error(503, "x"),
        _ => happy(base, s, before),
    });
    std::fs::write(f.path().join("a.png"), "x").unwrap();
    assert_eq!(f.json(&["image", "a.png", "move", "--yes"]).0, 0);
    let body = f.seen("POST", "/v2/image-to-video")[0].json();
    assert_eq!(body["image_uri"], "ltx://bucket/1");
}

#[test]
fn retries_repeat_the_key_and_the_body() {
    let f = Fake::new(|base, s, before| match (s.method.as_str(), before) {
        ("POST", 0) => error(500, "api_error"),
        ("POST", 1) => Reply {
            headers: vec![("Retry-After", "1")],
            ..error(429, "rate_limit_error")
        },
        _ => happy(base, s, before),
    });
    assert_eq!(f.json(&["text", "a cat", "--yes"]).0, 0);
    let posts = f.seen("POST", "/v2/text-to-video");
    assert_eq!(posts.len(), 3);
    let key = posts[0].header("idempotency-key").unwrap();
    assert_eq!(key.len(), 36);
    for p in &posts {
        assert_eq!(p.header("idempotency-key"), Some(key));
        assert_eq!(p.body, posts[0].body);
    }
}

#[test]
fn refusals_are_final() {
    for (status, kind, code) in [
        (400, "invalid_request_error", 1),
        (401, "authentication_error", 3),
        (402, "insufficient_funds_error", 5),
        (422, "idempotency_error", 1),
    ] {
        let f = Fake::new(move |_, _, _| error(status, kind));
        let (got, v) = f.json(&["text", "a cat", "--yes"]);
        assert_eq!((got, &v["error"]["code"]), (code, &json!(kind)));
        assert_eq!(f.total(), 1, "{status} must not be retried");
        assert_eq!(v["job"]["state"], "rejected");
        let id = v["job"]["id"].as_str().unwrap();
        assert_eq!(f.json(&["jobs", "wait", id]).0, 1);
        assert_eq!(f.total(), 1, "a refused request must not be sent again");
    }
}

#[test]
fn interrupted_submission_continues_with_the_same_key() {
    let f = Fake::new(|base, s, before| match s.method.as_str() {
        "POST" if before < 5 => error(502, "api_error"),
        _ => happy(base, s, before),
    });
    let (code, v) = f.json(&["text", "a cat", "--yes", "-o", "cat.mp4"]);
    assert_eq!((code, &v["job"]["state"]), (1, &json!("submitting")));
    let id = v["job"]["id"].as_str().unwrap();
    let (code, v) = f.json(&["jobs", "wait", id]);
    assert_eq!(code, 0, "{v}");
    assert!(f.path().join("cat.mp4").exists());
    let posts = f.seen("POST", "/v2/text-to-video");
    assert_eq!(posts.len(), 6);
    assert!(posts.iter().all(|p| {
        p.header("idempotency-key") == posts[0].header("idempotency-key") && p.body == posts[0].body
    }));
}

#[test]
fn old_interrupted_submission_asks_again() {
    let f = Fake::new(|base, s, before| match s.method.as_str() {
        "POST" if before < 5 => error(500, "api_error"),
        _ => happy(base, s, before),
    });
    let (_, v) = f.json(&["text", "a cat", "--yes"]);
    let id = v["job"]["id"].as_str().unwrap();
    f.edit_job(|j| j["created"] = json!(1));
    let sent = f.total();
    assert_eq!(f.json(&["jobs", "wait", id]).0, 6);
    assert_eq!(f.total(), sent);
    assert_eq!(f.json(&["jobs", "wait", id, "--yes"]).0, 0);
}

#[test]
fn no_wait_then_wait_then_download() {
    let f = Fake::new(happy);
    let (code, v) = f.json(&["text", "a cat", "--yes", "--no-wait", "-o", "cat"]);
    assert_eq!((code, &v["job"]["state"]), (0, &json!("running")));
    assert_eq!(f.total(), 1);
    // The LTX job ID works too.
    assert_eq!(f.json(&["jobs", "wait", "job1"]).0, 0);
    let (code, v) = f.json(&["jobs", "download", "job1"]);
    assert_eq!(code, 0);
    assert!(v["job"]["files"][0]
        .as_str()
        .unwrap()
        .ends_with("cat-1.mp4"));
    let (_, v) = f.json(&["jobs", "list"]);
    assert_eq!(
        (&v["total"], &v["jobs"][0]["state"]),
        (&json!(1), &json!("completed"))
    );
}

#[test]
fn waiting_can_time_out() {
    let f = Fake::new(|base, s, before| match s.method.as_str() {
        "GET" => ok(json!({ "id": "job1", "status": "pending" })),
        _ => happy(base, s, before),
    });
    let (code, v) = f.json(&["text", "a cat", "--yes", "--timeout", "0"]);
    assert_eq!((code, &v["job"]["state"]), (7, &json!("running")));
}

#[test]
fn failed_jobs() {
    for (kind, want) in [
        ("content_filtered_error", 4),
        ("insufficient_funds_error", 5),
    ] {
        let f = Fake::new(move |base, s, before| match s.method.as_str() {
            "GET" => ok(json!({
                "id": "job1", "status": "failed", "error": { "type": kind, "message": "no" }
            })),
            _ => happy(base, s, before),
        });
        let (code, v) = f.json(&["text", "a cat", "--yes"]);
        assert_eq!((code, &v["error"]["code"]), (want, &json!(kind)));
        assert_eq!(
            f.seen("POST", "/").len(),
            1,
            "a failed job must not be sent again"
        );
    }
}

#[test]
fn expired_download_address_is_renewed() {
    let f = Fake::new(|base, s, before| match s.path.as_str() {
        "/old.mp4" => error(403, "expired"),
        "/v2/text-to-video/job1" if before == 0 => ok(json!({
            "id": "job1", "status": "completed",
            "result": { "video_url": format!("{base}/old.mp4") }
        })),
        _ => happy(base, s, before),
    });
    assert_eq!(f.json(&["text", "a cat", "--yes", "-o", "cat"]).0, 0);
    assert_eq!(std::fs::read(f.path().join("cat.mp4")).unwrap(), b"video");
    assert!(!f.path().join("cat.mp4.part").exists());
}

#[test]
fn several_results() {
    let f = Fake::new(|base, s, before| match s.path.as_str() {
        "/v2/video-alpha-gen/job1" => ok(json!({
            "id": "job1", "status": "completed",
            "result": {
                "matte_video_url": format!("{base}/file.mp4"),
                "cutout_video_url": format!("{base}/c.mov?sig=a.mp4")
            }
        })),
        "/c.mov?sig=a.mp4" => ok(json!("mov")),
        _ => happy(base, s, before),
    });
    std::fs::write(f.path().join("m.png"), "x").unwrap();
    let (code, v) = f.json(&[
        "matte",
        "https://a.example/v.mp4",
        "--mask",
        "1.5=m.png",
        "--yes",
        "--allow-unknown-cost",
        "-o",
        "s",
    ]);
    assert_eq!(code, 0, "{v}");
    assert!(f.path().join("s-matte.mp4").exists());
    assert!(f.path().join("s-cutout.mov").exists());
    let body = f.seen("POST", "/v2/video-alpha-gen")[0].json();
    assert_eq!(
        body["keyframes"],
        json!([{ "image_uri": "ltx://bucket/0", "time": 1.5 }])
    );
}

#[test]
fn translation_keeps_what_succeeded() {
    let f = Fake::new(|base, s, before| match s.path.as_str() {
        "/v2/video-translation/job1" => ok(json!({
            "id": "job1", "status": "completed",
            "result": {
                "project_id": "p1",
                "ko": { "video_url": format!("{base}/file.mp4"), "subtitles_srt": "1" },
                "fr": { "error": "overloaded" },
                "original": { "subtitles_srt": "0" }
            }
        })),
        _ => happy(base, s, before),
    });
    let (code, v) = f.json(&[
        "translate",
        "run",
        "https://a.example/v.mp4",
        "--to",
        "ko,fr",
        "--yes",
        "--allow-unknown-cost",
        "-o",
        "t",
    ]);
    assert_eq!((code, &v["ok"]), (4, &json!(false)));
    assert_eq!(v["job"]["project_id"], "p1");
    for name in ["t-ko.mp4", "t-ko.srt", "t-original.srt"] {
        assert!(f.path().join(name).exists(), "{name}");
    }
}

#[test]
fn transcript_workflow() {
    let f = Fake::new(
        |base, s, before| match (s.method.as_str(), s.path.as_str()) {
            ("GET", "/v2/video-translation/projects/p1") => {
                ok(json!({ "id": "p1", "video": { "duration_seconds": 100 } }))
            }
            (_, "/v2/video-translation/projects/p1/transcripts/t1") => ok(json!({
                "id": "t1",
                "lines": [{ "id": "1", "source_text": "a", "speaker": "s", "translation": "b" }]
            })),
            ("GET", "/v2/video-translation/job1") => ok(json!({
                "id": "job1", "status": "completed", "result": { "transcript_id": "t1" }
            })),
            ("DELETE", _) => Reply {
                status: 204,
                body: vec![],
                headers: vec![],
            },
            _ => happy(base, s, before),
        },
    );
    let (code, v) = f.json(&[
        "translate",
        "transcript",
        "create",
        "p1",
        "--to",
        "ko",
        "--yes",
    ]);
    assert_eq!((code, &v["job"]["transcript_id"]), (0, &json!("t1")), "{v}");
    assert_eq!(v["job"]["estimate_usd"], 0.75);
    let base = ["translate", "transcript"];
    let show = [&base[..], &["show", "p1", "t1", "-o", "t.json"]].concat();
    assert_eq!(f.json(&show).0, 0);
    assert_eq!(f.json(&show).0, 2, "an edited file must not be replaced");
    let apply = [&base[..], &["apply", "p1", "t1", "t.json"]].concat();
    assert_eq!(f.json(&apply).0, 0);
    assert!(f.seen("PATCH", "/").is_empty());
    let file = f.path().join("t.json");
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"b\"", "\"c\"");
    std::fs::write(&file, text).unwrap();
    assert_eq!(f.json(&apply).0, 0);
    assert_eq!(
        f.seen("PATCH", "/")[0].json(),
        json!({ "lines": [{ "id": "1", "translation": "c" }] })
    );
    let delete = ["translate", "project", "delete", "p1"];
    assert_eq!(f.json(&delete).0, 6);
    assert!(f.seen("DELETE", "/").is_empty());
    assert_eq!(f.json(&[&delete[..], &["--yes"]].concat()).0, 0);
    assert_eq!(f.json(&["translate", "project", "show", "../x"]).0, 2);
}

#[test]
fn key_storage() {
    let f = Fake::new(|_, _, _| ok(json!({ "projects": [] })));
    let run = |args: &[&str], input: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_reelq"))
            .args(args)
            .env("REELQ_HOME", f.path().join("home"))
            .env("REELQ_API_BASE", &f.base)
            .env_remove("LTX_API_KEY")
            .env_remove("LTXV_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        let _ = c.stdin.take().unwrap().write_all(input.as_bytes());
        let o = c.wait_with_output().unwrap();
        let text = [o.stdout, o.stderr].concat();
        (o.status.code().unwrap(), String::from_utf8(text).unwrap())
    };
    assert_eq!(run(&["auth", "status"], "").0, 3);
    let (code, text) = run(&["auth", "set"], "saved-key\n");
    assert_eq!(code, 0, "{text}");
    assert!(!text.contains("saved-key"));
    let (code, text) = run(&["auth", "status", "--check"], "");
    assert_eq!(code, 0, "{text}");
    assert!(!text.contains("saved-key"));
    assert_eq!(
        f.seen("GET", "/v2/")[0].header("authorization"),
        Some("Bearer saved-key")
    );
    assert_eq!(run(&["auth", "clear"], "").0, 0);
    assert_eq!(run(&["auth", "status"], "").0, 3);
}

#[test]
fn other_api_hosts_are_refused() {
    let out = Command::new(env!("CARGO_BIN_EXE_reelq"))
        .args(["text", "a", "--yes"])
        .env("REELQ_HOME", tempfile::tempdir().unwrap().path())
        .env("REELQ_API_BASE", "https://evil.example")
        .env("LTX_API_KEY", KEY)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}
