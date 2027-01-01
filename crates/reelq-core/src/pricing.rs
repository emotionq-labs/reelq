//! Cost estimates from the public price list. They are estimates: LTX decides what is billed.
//! Source: https://docs.ltx.io/pricing, checked on `CHECKED`.
use crate::media::Media;

pub const CHECKED: &str = "2026-12-26";
/// SDR-to-HDR prices double on 2027-01-01 (00:00 UTC here; the list names no time zone).
const HDR_INCREASE: u64 = 1_798_761_600;

#[derive(Debug, Clone, PartialEq)]
pub enum Estimate {
    /// `max` marks an upper bound, used when the model chooses the length.
    Usd {
        amount: f64,
        basis: String,
        max: bool,
    },
    Unknown {
        reason: String,
    },
}

impl Estimate {
    pub fn per_second(rate: f64, seconds: f64) -> Self {
        Estimate::Usd {
            amount: rate * seconds,
            basis: format!("{} s x ${rate}/s", round(seconds)),
            max: false,
        }
    }

    pub fn unknown(reason: impl Into<String>) -> Self {
        Estimate::Unknown {
            reason: reason.into(),
        }
    }

    pub fn usd(&self) -> Option<f64> {
        match self {
            Estimate::Usd { amount, .. } => Some(*amount),
            Estimate::Unknown { .. } => None,
        }
    }
}

impl std::fmt::Display for Estimate {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Estimate::Usd { amount, basis, max } => {
                let word = if *max { "at most" } else { "about" };
                // Round up, so that a small job never looks free.
                let cents = (amount * 100.0 - 1e-6).ceil() / 100.0;
                write!(f, "{word} ${cents:.2} ({basis})")
            }
            Estimate::Unknown { reason } => write!(f, "unknown ({reason})"),
        }
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Operations billed by the length and size of the input video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoOp {
    Retake,
    Hdr,
    Reframe { short_side: u32 },
    Upscale { target: Upscale },
    Matte,
    Composite,
    ShotEdit,
    Render,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upscale {
    P1080,
    K4,
    K8,
}

/// USD per second, or `None` when the input is larger than any listed size.
pub fn video_rate(op: VideoOp, width: u32, height: u32, now: u64) -> Option<f64> {
    let short = width.min(height);
    let tier = |table: &[(u32, f64)]| table.iter().find(|t| short <= t.0).map(|t| t.1);
    match op {
        VideoOp::Retake => Some(0.10),
        VideoOp::Hdr => {
            let px = u64::from(width) * u64::from(height);
            let base = [
                (1920 * 1080, 0.20),
                (2560 * 1440, 0.40),
                (3840 * 2160, 0.80),
            ]
            .iter()
            .find(|t| px <= t.0)?
            .1;
            Some(if now >= HDR_INCREASE {
                base * 2.0
            } else {
                base
            })
        }
        VideoOp::Reframe { short_side } => Some(if short_side <= 720 { 0.10 } else { 0.20 }),
        VideoOp::Upscale { target } => Some(match target {
            Upscale::P1080 => 0.08,
            Upscale::K4 => 0.30,
            Upscale::K8 => 1.20,
        }),
        VideoOp::Matte => tier(&[(1080, 0.10), (1440, 0.25), (2160, 1.00)]),
        VideoOp::Composite => tier(&[(720, 0.20), (1080, 0.40), (1440, 0.80), (2176, 1.60)]),
        VideoOp::ShotEdit => tier(&[(720, 0.12), (1080, 0.17)]),
        VideoOp::Render => tier(&[(720, 0.15), (1080, 0.20), (1920, 0.30)]),
    }
}

pub fn video(op: VideoOp, media: Result<&Media, &str>, now: u64) -> Estimate {
    let m = match media {
        Ok(m) => m,
        Err(reason) => return Estimate::unknown(reason),
    };
    match video_rate(op, m.width, m.height, now) {
        Some(rate) => Estimate::per_second(rate, m.seconds),
        None => Estimate::unknown(format!("no listed price for {}x{}", m.width, m.height)),
    }
}

/// Extension: new seconds plus context, together at most 505 frames of the input.
pub fn extend(media: Result<&Media, &str>, duration: f64, context: Option<f64>) -> Estimate {
    let m = match media {
        Ok(m) if m.fps > 0.0 => m,
        Ok(_) => return Estimate::unknown("the input's frame rate could not be read"),
        Err(reason) => return Estimate::unknown(reason),
    };
    let cap = 505.0 / m.fps;
    let context = context.unwrap_or(f64::INFINITY).min(m.seconds);
    Estimate::per_second(0.10, (duration + context).min(cap))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Translation {
    /// One request, for this many target languages.
    Run {
        languages: usize,
        full_video: bool,
    },
    Transcript,
    Generate {
        full_video: bool,
    },
}

pub const TRANSLATION_PROJECT: f64 = 0.10;

pub fn translation(op: Translation, seconds: Result<f64, &str>) -> Estimate {
    let seconds = match seconds {
        Ok(s) => s,
        Err(reason) => return Estimate::unknown(reason),
    };
    match op {
        Translation::Run {
            languages,
            full_video,
        } => {
            let rate = if full_video { 0.0667 } else { 0.025 };
            Estimate::Usd {
                amount: rate * seconds * languages as f64,
                basis: format!("{} s x {languages} language(s) x ${rate}/s", round(seconds)),
                max: false,
            }
        }
        Translation::Transcript => Estimate::per_second(0.0075, seconds),
        Translation::Generate { full_video } => {
            Estimate::per_second(if full_video { 0.0575 } else { 0.0158 }, seconds)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = HDR_INCREASE - 1;

    fn media(width: u32, height: u32, seconds: f64, fps: f64) -> Media {
        Media {
            width,
            height,
            seconds,
            fps,
        }
    }

    fn usd(e: Estimate) -> f64 {
        round(e.usd().unwrap())
    }

    #[test]
    fn hdr_price_changes_with_the_year() {
        let m = media(1920, 1080, 10.0, 24.0);
        assert_eq!(usd(video(VideoOp::Hdr, Ok(&m), NOW)), 2.0);
        assert_eq!(usd(video(VideoOp::Hdr, Ok(&m), NOW + 1)), 4.0);
    }

    #[test]
    fn size_tiers_use_the_short_side() {
        let rate = |op, w, h| video_rate(op, w, h, NOW);
        assert_eq!(rate(VideoOp::Matte, 480, 854), Some(0.10));
        assert_eq!(rate(VideoOp::Matte, 3840, 2160), Some(1.00));
        assert_eq!(rate(VideoOp::Composite, 1080, 1920), Some(0.40));
        assert_eq!(rate(VideoOp::ShotEdit, 2560, 1440), None);
        assert_eq!(rate(VideoOp::Render, 1920, 1920), Some(0.30));
    }

    #[test]
    fn extend_bills_context_up_to_505_frames() {
        let m = media(1920, 1080, 60.0, 25.0);
        assert_eq!(usd(extend(Ok(&m), 5.0, None)), 2.02);
        assert_eq!(usd(extend(Ok(&m), 5.0, Some(2.0))), 0.70);
        let short = media(1920, 1080, 4.0, 25.0);
        assert_eq!(usd(extend(Ok(&short), 5.0, None)), 0.90);
    }

    #[test]
    fn translation_matches_the_documented_example() {
        let op = Translation::Run {
            languages: 2,
            full_video: false,
        };
        assert_eq!(usd(translation(op, Ok(25.0))), 1.25);
    }

    #[test]
    fn shown_amounts_round_up() {
        assert!(Estimate::per_second(0.0075, 0.4)
            .to_string()
            .starts_with("about $0.01"));
        assert!(Estimate::per_second(0.03, 6.0)
            .to_string()
            .starts_with("about $0.18"));
        assert!(Estimate::unknown("x").usd().is_none());
    }
}
