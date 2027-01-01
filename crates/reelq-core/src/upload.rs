//! Uploading local inputs to LTX storage (kept there for 24 hours).
use crate::client::Client;
use crate::{Error, Result};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use ureq::SendBody;

pub const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

struct Counted<'a> {
    file: File,
    done: u64,
    total: u64,
    progress: &'a mut dyn FnMut(u64, u64),
}

impl Read for Counted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        self.done += n as u64;
        (self.progress)(self.done, self.total);
        Ok(n)
    }
}

/// Upload a file and return its `ltx://` address.
pub fn upload(
    client: &Client,
    path: &Path,
    mime: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<String> {
    let mut attempt = 1;
    loop {
        // A signed URL creates its object once, so each attempt needs a new one.
        match try_upload(client, path, mime, progress) {
            Err(Error::Network(_)) if attempt < 3 => {
                std::thread::sleep(client.backoff(attempt, None));
                attempt += 1;
            }
            other => return other,
        }
    }
}

fn try_upload(
    client: &Client,
    path: &Path,
    mime: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<String> {
    let file = File::open(path)?;
    let total = file.metadata()?.len();
    let slot = client.post("/v1/upload")?;
    let (Some(url), Some(uri)) = (slot["upload_url"].as_str(), slot["storage_uri"].as_str()) else {
        return Err(Error::Other(
            "unexpected reply to the upload request".into(),
        ));
    };
    client.check_storage_url(url)?;
    let mut req = client
        .storage
        .put(url)
        .header("Content-Type", mime)
        .header("Content-Length", total.to_string());
    for (k, v) in slot["required_headers"].as_object().into_iter().flatten() {
        if let Some(v) = v.as_str() {
            req = req.header(k, v);
        }
    }
    let mut body = Counted {
        file,
        done: 0,
        total,
        progress,
    };
    // Errors name the problem but not the signed URL.
    let resp = req
        .send(SendBody::from_reader(&mut body))
        .map_err(|_| Error::Network(format!("uploading {} failed", path.display())))?;
    if resp.status().is_success() {
        Ok(uri.to_string())
    } else {
        Err(Error::Network(format!(
            "uploading {} failed (HTTP {})",
            path.display(),
            resp.status().as_u16()
        )))
    }
}
