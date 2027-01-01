//! Generation models: which resolutions, frame rates and durations each one supports.
//! Source: https://docs.ltx.io/models/ltx-2-5 and /models/ltx-2-3, checked 2026-12-26.
use crate::{Error, Result};

pub const FPS: [u32; 4] = [24, 25, 48, 50];

#[derive(Debug)]
pub struct Model {
    pub id: &'static str,
    /// USD per second for 720p, 1080p, 1440p and 4K.
    pub rates: [f64; 4],
    /// The same for audio-to-video; `None` when the model does not offer it.
    pub audio_rates: Option<[f64; 4]>,
    /// Longest audio input in seconds for up to 1080p, and above.
    pub audio_max: (f64, f64),
    /// 6-20 s clips at up to 1080p and 24/25 fps (otherwise 6, 8 or 10 s).
    pub long: bool,
    /// LTX-2.5 features: square and 3:2 formats, automatic duration.
    pub v25: bool,
}

pub const MODELS: [Model; 4] = [
    Model {
        id: "ltx-2-5-fast",
        rates: [0.09, 0.13, 0.19, 0.30],
        audio_rates: Some([0.09, 0.13, 0.19, 0.30]),
        audio_max: (20.0, 10.0),
        long: true,
        v25: true,
    },
    Model {
        id: "ltx-2-5-pro",
        rates: [0.12, 0.17, 0.25, 0.39],
        audio_rates: Some([0.12, 0.17, 0.25, 0.39]),
        audio_max: (10.0, 10.0),
        long: false,
        v25: true,
    },
    Model {
        id: "ltx-2-3-fast",
        rates: [0.03, 0.06, 0.12, 0.24],
        audio_rates: None,
        audio_max: (0.0, 0.0),
        long: true,
        v25: false,
    },
    Model {
        id: "ltx-2-3-pro",
        rates: [0.04, 0.08, 0.16, 0.32],
        audio_rates: Some([0.06, 0.10, 0.18, 0.34]),
        audio_max: (20.0, 10.0),
        long: false,
        v25: false,
    },
];

const TIERS: [(&str, u32, u32); 4] = [
    ("720p", 720, 1280),
    ("1080p", 1080, 1920),
    ("1440p", 1440, 2560),
    ("4k", 2160, 3840),
];
const ASPECTS: [(&str, f64); 5] = [
    ("16:9", 16.0 / 9.0),
    ("9:16", 9.0 / 16.0),
    ("1:1", 1.0),
    ("3:2", 1.5),
    ("2:3", 2.0 / 3.0),
];

pub fn find(id: &str) -> Result<&'static Model> {
    MODELS.iter().find(|m| m.id == id).ok_or_else(|| {
        let ids: Vec<_> = MODELS.iter().map(|m| m.id).collect();
        Error::Usage(format!(
            "unknown model `{id}`; use one of {}",
            ids.join(", ")
        ))
    })
}

fn size(tier: usize, aspect: &str) -> (u32, u32) {
    let (_, short, long) = TIERS[tier];
    match aspect {
        "9:16" => (short, long),
        "1:1" => (short, short),
        "3:2" => (short * 3 / 2, short),
        "2:3" => (short, short * 3 / 2),
        _ => (long, short),
    }
}

impl Model {
    pub fn aspects(&self) -> impl Iterator<Item = &'static str> {
        let n = if self.v25 { 5 } else { 2 };
        ASPECTS[..n].iter().map(|a| a.0)
    }

    /// Every resolution as (price tier, "WxH").
    pub fn resolutions(&self) -> Vec<(usize, String)> {
        (0..TIERS.len())
            .flat_map(|t| {
                self.aspects().map(move |a| {
                    let (w, h) = size(t, a);
                    (t, format!("{w}x{h}"))
                })
            })
            .collect()
    }

    /// Turn `1080p` (plus an aspect ratio) or `1920x1080` into (price tier, "WxH").
    /// `source` is the size of the input image; it picks the closest aspect ratio when none is given.
    pub fn resolve(
        &self,
        resolution: &str,
        aspect: Option<&str>,
        source: Option<(u32, u32)>,
    ) -> Result<(usize, String)> {
        let want = resolution.to_ascii_lowercase();
        if let Some(tier) = TIERS.iter().position(|t| t.0 == want) {
            let aspect = match (aspect, source) {
                (Some(a), _) => self.aspects().find(|x| *x == a).ok_or_else(|| {
                    let all: Vec<_> = self.aspects().collect();
                    Error::Usage(format!(
                        "{} does not support aspect ratio {a}; use {}",
                        self.id,
                        all.join(", ")
                    ))
                })?,
                (None, Some((w, h))) if w > 0 && h > 0 => {
                    let r = f64::from(w) / f64::from(h);
                    let dist = |a: &str| {
                        let v = ASPECTS.iter().find(|x| x.0 == a).map_or(1.0, |x| x.1);
                        (v / r).ln().abs()
                    };
                    self.aspects()
                        .min_by(|a, b| dist(a).total_cmp(&dist(b)))
                        .unwrap_or("16:9")
                }
                _ => "16:9",
            };
            let (w, h) = size(tier, aspect);
            return Ok((tier, format!("{w}x{h}")));
        }
        if aspect.is_some() {
            return Err(Error::Usage(
                "--aspect only applies to 720p, 1080p, 1440p or 4k".into(),
            ));
        }
        self.resolutions()
            .into_iter()
            .find(|(_, r)| *r == want)
            .ok_or_else(|| {
                Error::Usage(format!(
                    "{} does not support resolution {resolution}; see `reelq models`",
                    self.id
                ))
            })
    }

    pub fn durations(&self, tier: usize, fps: u32) -> &'static [u32] {
        if self.long && tier <= 1 && fps <= 25 {
            &[6, 8, 10, 12, 14, 16, 18, 20]
        } else {
            &[6, 8, 10]
        }
    }

    pub fn max_audio(&self, tier: usize) -> f64 {
        if tier <= 1 {
            self.audio_max.0
        } else {
            self.audio_max.1
        }
    }

    pub fn check_fps(&self, fps: u32) -> Result<()> {
        if FPS.contains(&fps) {
            Ok(())
        } else {
            Err(Error::Usage("--fps must be 24, 25, 48 or 50".into()))
        }
    }

    /// Check a clip length; `None` lets the model choose. Returns the longest length it can bill.
    pub fn check_duration(&self, tier: usize, fps: u32, duration: Option<u32>) -> Result<u32> {
        self.check_fps(fps)?;
        let all = self.durations(tier, fps);
        match duration {
            Some(d) if all.contains(&d) => Ok(d),
            Some(d) => Err(Error::Usage(format!(
                "{} cannot make {d} s at this resolution and {fps} fps; use one of {all:?}",
                self.id
            ))),
            None if self.v25 => Ok(all[all.len() - 1]),
            None => Err(Error::Usage(format!(
                "automatic duration needs an LTX-2.5 model, not {}",
                self.id
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolutions() {
        let m = find("ltx-2-5-fast").unwrap();
        assert_eq!(m.resolve("1080p", None, None).unwrap().1, "1920x1080");
        assert_eq!(
            m.resolve("4K", Some("2:3"), None).unwrap(),
            (3, "2160x3240".into())
        );
        assert_eq!(
            m.resolve("720p", None, Some((1000, 1010))).unwrap().1,
            "720x720"
        );
        assert_eq!(m.resolve("1620x1080", None, None).unwrap().0, 1);
        assert_eq!(m.resolutions().len(), 20);
        let old = find("ltx-2-3-fast").unwrap();
        assert!(old.resolve("720p", Some("1:1"), None).is_err());
        assert_eq!(
            old.resolve("720p", None, Some((900, 1000))).unwrap().1,
            "720x1280"
        );
        assert!(old.resolve("1080x1080", None, None).is_err());
    }

    #[test]
    fn durations() {
        let fast = find("ltx-2-5-fast").unwrap();
        assert_eq!(fast.check_duration(0, 24, Some(20)).unwrap(), 20);
        assert!(fast.check_duration(0, 48, Some(20)).is_err());
        assert!(fast.check_duration(2, 24, Some(12)).is_err());
        assert_eq!(fast.check_duration(1, 24, None).unwrap(), 20);
        assert_eq!(
            find("ltx-2-5-pro")
                .unwrap()
                .check_duration(1, 24, None)
                .unwrap(),
            10
        );
        assert!(find("ltx-2-3-pro")
            .unwrap()
            .check_duration(1, 24, None)
            .is_err());
        assert!(fast.check_duration(0, 30, Some(6)).is_err());
    }
}
