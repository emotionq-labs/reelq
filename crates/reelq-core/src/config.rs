//! Where reelq keeps its files, and how it finds the API key.
use crate::{Error, Result};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const API_BASE: &str = "https://api.ltx.io";
const KEY_VARS: [&str; 2] = ["LTX_API_KEY", "LTXV_API_KEY"];

/// Data directory for credentials and job records (override with REELQ_HOME).
pub fn home() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("REELQ_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    dirs::data_dir()
        .map(|d| d.join("reelq"))
        .ok_or_else(|| Error::Other("cannot find a data directory; set REELQ_HOME".into()))
}

/// API address. REELQ_API_BASE exists for tests and only accepts this machine, so that a stray
/// variable can never send the key somewhere else.
pub fn api_base() -> Result<String> {
    match std::env::var("REELQ_API_BASE") {
        Ok(v) if !v.is_empty() => {
            let v = v.trim_end_matches('/').to_string();
            if is_loopback(&v) {
                Ok(v)
            } else {
                Err(Error::Usage(
                    "REELQ_API_BASE may only point to http://127.0.0.1:<port>".into(),
                ))
            }
        }
        _ => Ok(API_BASE.into()),
    }
}

/// True for exactly `http://127.0.0.1:<port>[/...]`.
pub fn is_loopback(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:").is_some_and(|rest| {
        let port = rest.split('/').next().unwrap_or("");
        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
    })
}

pub fn credentials_path() -> Result<PathBuf> {
    Ok(home()?.join("credentials"))
}

/// The API key and a description of where it came from.
pub fn api_key() -> Result<Option<(String, String)>> {
    for var in KEY_VARS {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                return Ok(Some((
                    check_key(&v)?,
                    format!("environment variable {var}"),
                )));
            }
        }
    }
    let path = credentials_path()?;
    match std::fs::read_to_string(&path) {
        Ok(v) if !v.trim().is_empty() => Ok(Some((check_key(&v)?, path.display().to_string()))),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn save_key(key: &str) -> Result<PathBuf> {
    let key = check_key(key)?;
    let path = credentials_path()?;
    write_private(&path, key.as_bytes())?;
    Ok(path)
}

/// Remove the saved key. Returns false when there was none.
pub fn clear_key() -> Result<bool> {
    match std::fs::remove_file(credentials_path()?) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn check_key(key: &str) -> Result<String> {
    let key = key.trim();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        // Never echo the value.
        return Err(Error::Auth(
            "the API key is empty or contains spaces or non-ASCII characters".into(),
        ));
    }
    Ok(key.to_string())
}

/// Write a file only the current user can read, replacing it in one step.
pub fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".tmp{}", std::process::id()));
    let tmp = PathBuf::from(name);
    // A leftover from a crash could have other permissions.
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_machine_may_replace_the_api() {
        assert!(is_loopback("http://127.0.0.1:8080"));
        assert!(is_loopback("http://127.0.0.1:8080/x"));
        for bad in [
            "https://api.example.com",
            "http://127.0.0.1.example.com",
            "http://127.0.0.1:80@example.com",
            "http://127.0.0.1",
            "http://127.0.0.1:",
        ] {
            assert!(!is_loopback(bad), "{bad}");
        }
    }

    #[test]
    fn key_is_trimmed_and_checked_without_echo() {
        assert_eq!(check_key(" abc\n").unwrap(), "abc");
        let e = check_key("se cret").unwrap_err().to_string();
        assert!(!e.contains("cret"));
    }

    #[cfg(unix)]
    #[test]
    fn private_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a/b");
        write_private(&p, b"1").unwrap();
        write_private(&p, b"2").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"2");
        assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}
