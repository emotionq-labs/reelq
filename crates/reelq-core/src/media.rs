//! Local media files: what they are, and (through ffprobe) how long and how large.
use crate::{Error, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Size as displayed (after rotation), length and frame rate. Audio has size and rate 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
    pub fps: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Video,
    Audio,
}

/// An input given on the command line.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// `https://` or `ltx://`: passed to LTX as is.
    Remote(String),
    Local {
        path: PathBuf,
        mime: &'static str,
    },
}

impl Input {
    pub fn parse(arg: &str, kind: Kind) -> Result<Self> {
        if arg.starts_with("https://") || arg.starts_with("ltx://") {
            return Ok(Input::Remote(arg.into()));
        }
        if arg.contains("://") || arg.starts_with("data:") {
            return Err(Error::Usage(
                "inputs must be a local file, an https:// address or an ltx:// address".into(),
            ));
        }
        let path = std::path::absolute(arg)?;
        if !path.is_file() {
            return Err(Error::Usage(format!("file not found: {}", path.display())));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mime = match (kind, ext.as_str()) {
            (Kind::Image, "png") => "image/png",
            (Kind::Image, "jpg" | "jpeg") => "image/jpeg",
            (Kind::Image, "webp") => "image/webp",
            (Kind::Video, "mp4" | "m4v") => "video/mp4",
            (Kind::Video, "mov") => "video/quicktime",
            (Kind::Video, "mkv") => "video/x-matroska",
            (Kind::Video, "webm") => "video/webm",
            (Kind::Video, "ts" | "mts" | "m2ts") => "video/mp2t",
            (Kind::Audio, "wav") => "audio/wav",
            (Kind::Audio, "mp3") => "audio/mpeg",
            (Kind::Audio, "m4a") => "audio/mp4",
            (Kind::Audio, "ogg") => "audio/ogg",
            (kind, _) => {
                let ok = match kind {
                    Kind::Image => "PNG, JPEG or WebP",
                    Kind::Video => "MP4, MOV, MKV, WebM or MPEG-TS",
                    Kind::Audio => "WAV, MP3, M4A or OGG",
                };
                return Err(Error::Usage(format!(
                    "unsupported file {}: LTX accepts {ok}",
                    path.display()
                )));
            }
        };
        Ok(Input::Local { path, mime })
    }

    /// Measure the input. The error says why that was impossible.
    pub fn probe(&self) -> std::result::Result<Media, String> {
        match self {
            Input::Remote(_) => Err("a remote input is not measured".into()),
            Input::Local { path, .. } => probe(path),
        }
    }
}

fn probe(path: &Path) -> std::result::Result<Media, String> {
    let exe = std::env::var_os("REELQ_FFPROBE").unwrap_or_else(|| "ffprobe".into());
    // The path is absolute, so it cannot be read as an option or as an ffmpeg protocol.
    let out = Command::new(exe)
        .args([
            "-v",
            "error",
            "-of",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .map_err(|_| "ffprobe is not installed".to_string())?;
    if !out.status.success() {
        return Err("ffprobe cannot read the file".into());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "bad ffprobe output")?;
    parse_probe(&v).ok_or_else(|| "ffprobe found no length".into())
}

fn parse_probe(v: &Value) -> Option<Media> {
    let num = |v: &Value| {
        v.as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .or(v.as_f64())
    };
    let streams = v["streams"].as_array()?;
    // Cover art inside an audio file is a video stream too.
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let stream = video.or_else(|| streams.iter().find(|s| s["codec_type"] == "audio"))?;
    let mut m = Media {
        width: 0,
        height: 0,
        // Still images have no duration.
        seconds: num(&stream["duration"])
            .or_else(|| num(&v["format"]["duration"]))
            .unwrap_or(0.0),
        fps: 0.0,
    };
    if let Some(s) = video {
        m.width = s["width"].as_u64()? as u32;
        m.height = s["height"].as_u64()? as u32;
        let turn = s["side_data_list"]
            .as_array()
            .and_then(|l| l.iter().find_map(|d| num(&d["rotation"])))
            .or_else(|| num(&s["tags"]["rotate"]))
            .unwrap_or(0.0);
        if (turn.abs() as u32) % 180 == 90 {
            std::mem::swap(&mut m.width, &mut m.height);
        }
        let (a, b) = s["avg_frame_rate"].as_str()?.split_once('/')?;
        let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
        m.fps = if b > 0.0 { a / b } else { 0.0 };
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rotated_video() {
        let m = parse_probe(&json!({
            "streams": [
                {"codec_type": "audio", "duration": "9.0"},
                {"codec_type": "video", "width": 1920, "height": 1080, "duration": "5.0",
                 "avg_frame_rate": "30000/1001", "side_data_list": [{"rotation": -90}]}
            ],
            "format": {"duration": "9.0"}
        }))
        .unwrap();
        assert_eq!((m.width, m.height, m.seconds), (1080, 1920, 5.0));
        assert!((m.fps - 29.97).abs() < 0.01);
    }

    #[test]
    fn audio_with_cover_art() {
        let m = parse_probe(&json!({
            "streams": [
                {"codec_type": "video", "width": 500, "height": 500, "avg_frame_rate": "0/0",
                 "disposition": {"attached_pic": 1}},
                {"codec_type": "audio", "duration": "12.5"}
            ],
            "format": {}
        }))
        .unwrap();
        assert_eq!((m.width, m.seconds), (0, 12.5));
    }

    #[test]
    fn inputs() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.PNG");
        std::fs::write(&p, "x").unwrap();
        let p = p.to_str().unwrap();
        assert!(matches!(
            Input::parse(p, Kind::Image).unwrap(),
            Input::Local {
                mime: "image/png",
                ..
            }
        ));
        assert!(Input::parse(p, Kind::Video).is_err());
        assert!(Input::parse("https://a/b", Kind::Video).is_ok());
        for bad in ["http://a/b", "data:x", "file:///a", "missing.png"] {
            assert!(Input::parse(bad, Kind::Image).is_err(), "{bad}");
        }
    }
}
