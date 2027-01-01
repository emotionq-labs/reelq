//! Commands that take a finished video: edits and post-production.
use super::{add_keyframes, check_prompt, execute, Keyframe, Plan};
use crate::ui::Ui;
use crate::RunArgs;
use clap::builder::PossibleValuesParser;
use clap::{Args, ValueEnum};
use reelq_core::endpoints::{self as ep, Endpoint};
use reelq_core::jobs::now;
use reelq_core::media::{Input, Kind, Media};
use reelq_core::pricing::{self, Estimate, VideoOp};
use reelq_core::{Error, Result};
use serde_json::{json, Value};

type Probe = std::result::Result<Media, String>;

/// Start a plan for a video input; `price` turns the measured video into an estimate.
fn video_plan(
    endpoint: &'static Endpoint,
    video: &str,
    body: Value,
    price: impl Fn(std::result::Result<&Media, &str>) -> Estimate,
) -> Result<(Plan, Probe)> {
    let input = Input::parse(video, Kind::Video)?;
    let probe = input.probe();
    let estimate = price(probe.as_ref().map_err(String::as_str));
    let mut plan = Plan::new(endpoint, body, estimate);
    plan.input("/video_uri", &input);
    if let Ok(m) = &probe {
        plan.input_seconds = Some(m.seconds);
    }
    Ok((plan, probe))
}

fn priced(op: VideoOp) -> impl Fn(std::result::Result<&Media, &str>) -> Estimate {
    move |m| pricing::video(op, m, now())
}

/// Published input limits. LTX has the last word, so these only warn.
fn warn(plan: &mut Plan, probe: &Probe, limits: &[(&str, bool)]) {
    if probe.is_ok() {
        for (text, broken) in limits {
            if *broken {
                plan.warnings
                    .push(format!("LTX will probably refuse this input: {text}"));
            }
        }
    }
}

fn frames(m: &Media) -> f64 {
    (m.seconds * m.fps).round()
}

fn sides(m: &Media) -> (u32, u32) {
    (m.width.min(m.height), m.width.max(m.height))
}

fn set_prompt(plan: &mut Plan, prompt: Option<&str>) -> Result<()> {
    if let Some(p) = prompt {
        check_prompt(p, false)?;
        plan.body["prompt"] = json!(p);
    }
    Ok(())
}

/// A stand-in that breaks no limit when the video could not be measured.
fn measured(probe: &Probe) -> Media {
    probe.clone().unwrap_or(Media {
        width: 1280,
        height: 720,
        seconds: 5.0,
        fps: 24.0,
    })
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Replace {
    Audio,
    Video,
    Both,
}

#[derive(Args, Debug)]
pub struct Retake {
    /// Input video.
    video: String,
    /// Where the section starts, in seconds.
    #[arg(short, long)]
    start: f64,
    /// Length of the section in seconds (at least 2).
    #[arg(short, long)]
    duration: f64,
    /// What should happen in the section.
    #[arg(short, long)]
    prompt: Option<String>,
    /// What to regenerate.
    #[arg(long, value_enum, default_value = "both")]
    replace: Replace,
    /// Output size [default: follows the input's orientation].
    #[arg(short, long, value_parser = PossibleValuesParser::new(["1920x1080", "1080x1920"]))]
    resolution: Option<String>,
    #[command(flatten)]
    run: RunArgs,
}

impl Retake {
    pub fn run(self, ui: &Ui) -> Result<()> {
        if !(self.start >= 0.0 && self.duration >= 2.0) {
            return Err(Error::Usage(
                "--start must be 0 or more and --duration at least 2".into(),
            ));
        }
        let mode = match self.replace {
            Replace::Audio => "replace_audio",
            Replace::Video => "replace_video",
            Replace::Both => "replace_audio_and_video",
        };
        let body = json!({
            "start_time": self.start,
            "duration": self.duration,
            "mode": mode,
            "model": "ltx-2-3-pro",
        });
        let (mut plan, probe) =
            video_plan(&ep::RETAKE, &self.video, body, priced(VideoOp::Retake))?;
        set_prompt(&mut plan, self.prompt.as_deref())?;
        if let Some(r) = &self.resolution {
            plan.body["resolution"] = json!(r);
        }
        let m = measured(&probe);
        warn(
            &mut plan,
            &probe,
            &[
                ("it has fewer than 73 frames", frames(&m) < 73.0),
                ("it is larger than 4K", sides(&m).1 > 3840),
                (
                    "less than 2 seconds remain after --start",
                    m.seconds - self.start < 2.0,
                ),
                (
                    "the section is longer than 505 frames",
                    self.duration.min(m.seconds - self.start) * m.fps > 505.0,
                ),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Side {
    Start,
    End,
}

#[derive(Args, Debug)]
pub struct Extend {
    /// Input video.
    video: String,
    /// Seconds to add (2-20).
    #[arg(short, long)]
    duration: f64,
    /// What should happen in the new part.
    #[arg(short, long)]
    prompt: Option<String>,
    /// Where to add it.
    #[arg(long, value_enum, default_value = "end")]
    at: Side,
    /// Seconds of the input to use as context (1-20). Billed too; less context costs less
    /// [default: as much as fits].
    #[arg(long)]
    context: Option<f64>,
    #[command(flatten)]
    run: RunArgs,
}

impl Extend {
    pub fn run(self, ui: &Ui) -> Result<()> {
        if !(2.0..=20.0).contains(&self.duration) {
            return Err(Error::Usage("--duration must be 2 to 20 seconds".into()));
        }
        if self.context.is_some_and(|c| !(1.0..=20.0).contains(&c)) {
            return Err(Error::Usage("--context must be 1 to 20 seconds".into()));
        }
        let mode = match self.at {
            Side::Start => "start",
            Side::End => "end",
        };
        let mut body = json!({ "duration": self.duration, "mode": mode, "model": "ltx-2-3-pro" });
        if let Some(c) = self.context {
            body["context"] = json!(c);
        }
        let (mut plan, probe) = video_plan(&ep::EXTEND, &self.video, body, |m| {
            pricing::extend(m, self.duration, self.context)
        })?;
        set_prompt(&mut plan, self.prompt.as_deref())?;
        let m = measured(&probe);
        warn(
            &mut plan,
            &probe,
            &[
                ("it has fewer than 73 frames", frames(&m) < 73.0),
                ("it is larger than 4K", sides(&m).1 > 3840),
                (
                    "--duration plus --context exceed 505 frames",
                    (self.duration + self.context.unwrap_or(0.0)) * m.fps > 505.5,
                ),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

const REFRAME: [&str; 10] = [
    "720x720",
    "1080x1080",
    "720x900",
    "1080x1350",
    "900x720",
    "1350x1080",
    "720x1280",
    "1080x1920",
    "1280x720",
    "1920x1080",
];
const ANCHORS: [&str; 9] = [
    "center",
    "top",
    "bottom",
    "left",
    "right",
    "top_left",
    "top_right",
    "bottom_left",
    "bottom_right",
];

/// `X,Y,WIDTH` as fractions of the output frame.
fn rect(s: &str) -> std::result::Result<[f64; 3], String> {
    let v: Vec<f64> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    match v[..] {
        [x, y, w]
            if s.split(',').count() == 3
                && (0.0..1.0).contains(&x)
                && (0.0..1.0).contains(&y)
                && w > 0.0
                && x + w <= 1.0 + 1e-9 =>
        {
            Ok([x, y, w])
        }
        _ => Err("expected X,Y,WIDTH as fractions inside the frame, e.g. 0,0.35,1".into()),
    }
}

#[derive(Args, Debug)]
pub struct Reframe {
    /// Input video.
    video: String,
    /// Output size; it sets the aspect ratio.
    #[arg(short, long, value_parser = PossibleValuesParser::new(REFRAME))]
    resolution: String,
    /// Where the source sits in the new frame [default: center].
    #[arg(long, value_parser = PossibleValuesParser::new(ANCHORS), conflicts_with = "rect")]
    anchor: Option<String>,
    /// Exact place: left, top and width as fractions of the frame.
    #[arg(long, value_name = "X,Y,WIDTH", value_parser = rect)]
    rect: Option<[f64; 3]>,
    #[command(flatten)]
    run: RunArgs,
}

impl Reframe {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let short_side = self
            .resolution
            .split('x')
            .filter_map(|n| n.parse().ok())
            .min()
            .unwrap_or(1080);
        let mut body = json!({ "resolution": self.resolution });
        if let Some(a) = &self.anchor {
            body["placement"] = json!({ "anchor": a });
        }
        if let Some([x, y, w]) = self.rect {
            body["placement"] = json!({ "x": x, "y": y, "width": w });
        }
        let op = VideoOp::Reframe { short_side };
        let (mut plan, probe) = video_plan(&ep::REFRAME, &self.video, body, priced(op))?;
        let m = measured(&probe);
        let (short, long) = sides(&m);
        warn(
            &mut plan,
            &probe,
            &[
                (
                    "it is longer than 60 seconds or 1,800 frames",
                    m.seconds > 60.0 || frames(&m) > 1800.0,
                ),
                (
                    "each side must be 64 to 4096 pixels",
                    short < 64 || long > 4096,
                ),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Target {
    #[value(name = "1080p")]
    P1080,
    #[value(name = "4k")]
    K4,
    #[value(name = "8k")]
    K8,
}

#[derive(Args, Debug)]
pub struct Upscale {
    /// Input video.
    video: String,
    /// Output size; the aspect ratio stays.
    #[arg(long, value_enum)]
    to: Target,
    #[command(flatten)]
    run: RunArgs,
}

impl Upscale {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let (name, target, cap) = match self.to {
            Target::P1080 => ("1080p", pricing::Upscale::P1080, 2401.0),
            Target::K4 => ("4k", pricing::Upscale::K4, 601.0),
            Target::K8 => ("8k", pricing::Upscale::K8, 241.0),
        };
        let (mut plan, probe) = video_plan(
            &ep::UPSCALE,
            &self.video,
            json!({ "resolution": name }),
            priced(VideoOp::Upscale { target }),
        )?;
        let m = measured(&probe);
        warn(
            &mut plan,
            &probe,
            &[
                (
                    "it has too many frames for this output size",
                    frames(&m) > cap,
                ),
                ("its short side is under 480 pixels", sides(&m).0 < 480),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

#[derive(Args, Debug)]
pub struct Hdr {
    /// SDR input video.
    video: String,
    /// Color space of the EXR frames.
    #[arg(long, default_value = "acescg",
          value_parser = PossibleValuesParser::new(["acescg", "acescct", "srgb_linear", "aces2065-1"]))]
    colorspace: String,
    #[command(flatten)]
    run: RunArgs,
}

impl Hdr {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let (mut plan, probe) = video_plan(
            &ep::HDR,
            &self.video,
            json!({ "output_colorspace": self.colorspace }),
            priced(VideoOp::Hdr),
        )?;
        let m = measured(&probe);
        let cap = match u64::from(m.width) * u64::from(m.height) {
            0..=2_073_600 => 273.0,
            2_073_601..=3_686_400 => 193.0,
            _ => 65.0,
        };
        let (short, long) = sides(&m);
        warn(
            &mut plan,
            &probe,
            &[
                ("it has too many frames for its size", frames(&m) > cap),
                ("it is larger than 3840x2160", long > 3840 || short > 2160),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

#[derive(Args, Debug)]
pub struct Matte {
    /// Input video.
    video: String,
    /// Mask for the frame at a time (white = keep); repeat up to 5 times.
    #[arg(long = "mask", value_name = "TIME=IMAGE")]
    masks: Vec<Keyframe>,
    #[command(flatten)]
    run: RunArgs,
}

impl Matte {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let (mut plan, probe) =
            video_plan(&ep::MATTE, &self.video, json!({}), priced(VideoOp::Matte))?;
        add_keyframes(&mut plan, &self.masks, 5, false)?;
        let m = measured(&probe);
        let (short, long) = sides(&m);
        let cap = match short {
            0..=1080 => 3072.0,
            1081..=1440 => 2800.0,
            _ => 720.0,
        };
        warn(
            &mut plan,
            &probe,
            &[
                ("it has too many frames for its size", frames(&m) > cap),
                (
                    "its short side must be 480 to 2160 pixels and its long side at most 3840",
                    !(480..=2160).contains(&short) || long > 3840,
                ),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

#[derive(Args, Debug)]
pub struct Composite {
    /// Rough composite as one video.
    video: String,
    /// The finished shot: the element, its lighting, shadows and reflections.
    #[arg(short, long)]
    prompt: Option<String>,
    #[command(flatten)]
    run: RunArgs,
}

impl Composite {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let (mut plan, probe) = video_plan(
            &ep::COMPOSITE,
            &self.video,
            json!({}),
            priced(VideoOp::Composite),
        )?;
        set_prompt(&mut plan, self.prompt.as_deref())?;
        let m = measured(&probe);
        let (short, long) = sides(&m);
        let cap = match u64::from(m.width) * u64::from(m.height) {
            0..=921_600 => 1689.0,
            921_601..=2_073_600 => 761.0,
            2_073_601..=3_686_400 => 417.0,
            _ => 185.0,
        };
        warn(
            &mut plan,
            &probe,
            &[
                (
                    "it is longer than 20 seconds or has too many frames for its size",
                    m.seconds > 20.0 || frames(&m) > cap,
                ),
                (
                    "its long side must be 448 to 3840 pixels and its short side 256 to 2176",
                    !(448..=3840).contains(&long) || !(256..=2176).contains(&short),
                ),
                (
                    "the frame rate must be 20 to 60 fps",
                    !(19.9..=60.1).contains(&m.fps),
                ),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

#[derive(Args, Debug)]
pub struct ShotEdit {
    /// Source clip.
    video: String,
    /// The change shown in the stills, e.g. "Replace the mug with a glass of water".
    prompt: String,
    /// Edited still for the frame at a time; repeat up to 10 times.
    #[arg(short, long = "keyframe", value_name = "TIME=IMAGE", required = true)]
    keyframes: Vec<Keyframe>,
    /// How strongly to apply the edit (0.5-1.5).
    #[arg(long, default_value_t = 1.0)]
    strength: f64,
    #[command(flatten)]
    run: RunArgs,
}

impl ShotEdit {
    pub fn run(self, ui: &Ui) -> Result<()> {
        check_prompt(&self.prompt, true)?;
        if !(0.5..=1.5).contains(&self.strength) {
            return Err(Error::Usage("--strength must be 0.5 to 1.5".into()));
        }
        let (mut plan, probe) = video_plan(
            &ep::SHOT_EDIT,
            &self.video,
            json!({ "prompt": self.prompt, "edit_strength": self.strength }),
            priced(VideoOp::ShotEdit),
        )?;
        add_keyframes(&mut plan, &self.keyframes, 10, false)?;
        let m = measured(&probe);
        let (short, long) = sides(&m);
        warn(
            &mut plan,
            &probe,
            &[
                ("it has more than 241 frames", frames(&m) > 241.0),
                ("it is larger than 1920x1080", long > 1920 || short > 1080),
                (
                    "the frame rate must be 20 to 30 fps",
                    !(19.9..=30.1).contains(&m.fps),
                ),
            ],
        );
        execute(ui, &self.run, plan)
    }
}

#[derive(Args, Debug)]
pub struct Render {
    /// Layout video (clay render, playblast).
    video: String,
    /// The intended render: action and important details.
    prompt: String,
    /// Image with the look to apply.
    #[arg(short, long)]
    look: String,
    /// Finished still for the frame at a time; repeat up to 3 times.
    #[arg(short, long = "keyframe", value_name = "TIME[:STRENGTH]=IMAGE")]
    keyframes: Vec<Keyframe>,
    #[command(flatten)]
    run: RunArgs,
}

impl Render {
    pub fn run(self, ui: &Ui) -> Result<()> {
        check_prompt(&self.prompt, true)?;
        let (mut plan, probe) = video_plan(
            &ep::RENDER,
            &self.video,
            json!({ "prompt": self.prompt }),
            priced(VideoOp::Render),
        )?;
        plan.input("/look_uri", &Input::parse(&self.look, Kind::Image)?);
        add_keyframes(&mut plan, &self.keyframes, 3, true)?;
        let m = measured(&probe);
        let (short, long) = sides(&m);
        warn(
            &mut plan,
            &probe,
            &[
                ("it has more than 385 frames", frames(&m) > 385.0),
                (
                    "its long side must be at most 1920 pixels and its short side at least 512",
                    long > 1920 || short < 512,
                ),
                (
                    "the frame rate must be 20 to 60 fps",
                    !(19.9..=60.1).contains(&m.fps),
                ),
            ],
        );
        execute(ui, &self.run, plan)
    }
}
