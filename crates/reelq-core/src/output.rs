//! Saving results: which files a job produces and how they are named.
use crate::client::Client;
use crate::endpoints::Endpoint;
use crate::jobs::Job;
use crate::{Error, Result};
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Turn `--out` into a path without extension. A folder (existing, or written with a trailing slash)
/// gets a default name.
pub fn stem(out: Option<&Path>, default: &str) -> Result<PathBuf> {
    let Some(out) = out else {
        return Ok(std::env::current_dir()?.join(default));
    };
    let text = out.to_string_lossy();
    let path = std::path::absolute(out)?;
    if path.is_dir() || text.ends_with('/') || text.ends_with(std::path::MAIN_SEPARATOR) {
        return Ok(path.join(default));
    }
    // Only a media extension is dropped, so `shot.v2` stays `shot.v2`.
    let media = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["mp4", "mov", "zip", "srt"].contains(&e.to_ascii_lowercase().as_str()));
    Ok(if media { path.with_extension("") } else { path })
}

fn with_suffix(stem: &Path, suffix: &str, ext: &str) -> PathBuf {
    let mut s = stem.as_os_str().to_owned();
    s.push(suffix);
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

/// `video_url` -> "", `matte_video_url` -> "-matte", `exr_frames_url` -> "-exr-frames".
fn suffix(key: &str) -> String {
    let name = key.trim_end_matches("_url").trim_end_matches("video");
    let name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let name = name.trim_matches('-');
    if name.is_empty() {
        String::new()
    } else {
        format!("-{name}")
    }
}

/// Files a finished job is expected to write.
pub fn expected(endpoint: &Endpoint, stem: &Path, languages: &[String]) -> Vec<PathBuf> {
    let mut all: Vec<_> = endpoint
        .outputs
        .iter()
        .map(|(key, ext)| with_suffix(stem, &suffix(key), ext))
        .collect();
    for l in languages {
        all.push(with_suffix(stem, &format!("-{l}"), "mp4"));
        all.push(with_suffix(stem, &format!("-{l}"), "srt"));
    }
    all
}

/// Refuse to start a job whose results would replace files.
pub fn check_free(files: &[PathBuf], overwrite: bool) -> Result<()> {
    match files.iter().find(|f| f.exists()) {
        Some(f) if !overwrite => Err(Error::Usage(format!(
            "{} already exists; choose another --out or add --overwrite",
            f.display()
        ))),
        _ => Ok(()),
    }
}

/// The job is paid for by now, so a name conflict gets a number instead of an error.
fn free_name(path: PathBuf, overwrite: bool) -> PathBuf {
    if overwrite || !path.exists() {
        return path;
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let stem = path.with_extension("");
    (1..)
        .map(|n| with_suffix(&stem, &format!("-{n}"), ext))
        .find(|p| !p.exists())
        .unwrap_or(path)
}

enum Item {
    Url { pointer: String, suffix: String },
    Text { text: String, suffix: String },
}

/// Collect what to save from a result, plus one message per translation that failed.
fn items(result: &Value) -> (Vec<Item>, Vec<String>) {
    let (mut found, mut failed) = (Vec::new(), Vec::new());
    for (key, value) in result.as_object().into_iter().flatten() {
        if let Some(obj) = value.as_object() {
            // Translation: one entry per language.
            let lang = suffix(key);
            for (k, v) in obj {
                let Some(text) = v.as_str() else { continue };
                if k == "error" {
                    failed.push(format!("{key}: {text}"));
                } else if k.ends_with("_url") {
                    found.push(Item::Url {
                        pointer: format!("/result/{key}/{k}"),
                        suffix: format!("{lang}{}", suffix(k)),
                    });
                } else if k == "subtitles_srt" {
                    found.push(Item::Text {
                        text: text.to_string(),
                        suffix: lang.clone(),
                    });
                }
            }
        } else if key.ends_with("_url") && value.is_string() {
            found.push(Item::Url {
                pointer: format!("/result/{key}"),
                suffix: suffix(key),
            });
        }
    }
    (found, failed)
}

/// Save every file of a completed job. Returns messages about languages that failed.
/// `reply` is the status reply; it is requested again when an address has expired.
pub fn save(
    client: &Client,
    job: &mut Job,
    mut reply: Value,
    progress: &mut dyn FnMut(&Path, u64, u64),
) -> Result<Vec<String>> {
    if let Some(dir) = job.out_stem.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let (items, failed) = items(&reply["result"]);
    let mut files = Vec::new();
    for item in items {
        let path = match item {
            Item::Text { text, suffix } => {
                let path = with_suffix(&job.out_stem, &suffix, "srt");
                let path = free_name(path, job.overwrite);
                std::fs::write(&path, text)?;
                path
            }
            Item::Url { pointer, suffix } => {
                let mut attempt = 1;
                loop {
                    let url = reply.pointer(&pointer).and_then(Value::as_str);
                    let url = url.ok_or_else(|| Error::Other("a result file is missing".into()))?;
                    let target = with_suffix(&job.out_stem, &suffix, extension(url));
                    match fetch(client, url, &target, job.overwrite, progress) {
                        Ok(p) => break p,
                        Err(Error::Network(_)) if attempt < 4 => {
                            std::thread::sleep(client.backoff(attempt, None));
                            attempt += 1;
                            // Addresses expire after an hour; a new status reply has new ones.
                            reply = job.refresh(client)?;
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
        };
        files.push(path);
    }
    job.files = files;
    job.save()?;
    Ok(failed)
}

fn extension(url: &str) -> &'static str {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    ["mov", "zip", "webm", "mkv"]
        .into_iter()
        .find(|e| *e == ext)
        .unwrap_or("mp4")
}

fn fetch(
    client: &Client,
    url: &str,
    target: &Path,
    overwrite: bool,
    progress: &mut dyn FnMut(&Path, u64, u64),
) -> Result<PathBuf> {
    client.check_storage_url(url)?;
    let lost = |what: &str| Error::Network(format!("downloading {} {what}", target.display()));
    let resp = client.storage.get(url).call().map_err(|_| lost("failed"))?;
    if !resp.status().is_success() {
        return Err(lost(&format!("failed (HTTP {})", resp.status().as_u16())));
    }
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut file = File::create(&part)?;
    let mut reader = resp.into_body().into_reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|_| lost("was interrupted"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        progress(target, done, total.unwrap_or(0));
    }
    file.sync_all()?;
    drop(file);
    if total.is_some_and(|t| t != done) || done == 0 {
        return Err(lost("ended early"));
    }
    let target = free_name(target.to_path_buf(), overwrite);
    std::fs::rename(&part, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::endpoints as ep;

    #[test]
    fn names() {
        let s = Path::new("/x/a.b");
        let names = |e, l: &[String]| -> Vec<String> {
            expected(e, s, l)
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(&ep::TEXT, &[]), ["a.b.mp4"]);
        assert_eq!(names(&ep::HDR, &[]), ["a.b.mp4", "a.b-exr-frames.zip"]);
        assert_eq!(names(&ep::MATTE, &[]), ["a.b-matte.mp4", "a.b-cutout.mov"]);
        assert_eq!(
            names(&ep::TRANSLATE, &["ko".into()]),
            ["a.b-ko.mp4", "a.b-ko.srt"]
        );
    }

    #[test]
    fn out_argument() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        assert_eq!(stem(Some(p), "n").unwrap(), p.join("n"));
        assert_eq!(stem(Some(&p.join("a.mp4")), "n").unwrap(), p.join("a"));
        assert_eq!(stem(Some(&p.join("a.v2")), "n").unwrap(), p.join("a.v2"));
        assert_eq!(stem(Some(&p.join("new/")), "n").unwrap(), p.join("new/n"));
    }

    #[test]
    fn url_extension() {
        assert_eq!(extension("https://a/b.mov?x=.mp4"), "mov");
        assert_eq!(extension("https://a.zip.example/b"), "mp4");
    }

    #[test]
    fn conflicts_get_a_number() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.mp4");
        std::fs::write(&p, "x").unwrap();
        assert_eq!(free_name(p.clone(), false), d.path().join("a-1.mp4"));
        assert_eq!(free_name(p.clone(), true), p);
    }
}
