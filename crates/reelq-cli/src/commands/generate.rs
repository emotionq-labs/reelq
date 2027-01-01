//! Text, image and audio to video.
use super::{check_prompt, execute, Plan};
use crate::ui::Ui;
use crate::RunArgs;
use clap::{Args, ValueEnum};
use reelq_core::endpoints as ep;
use reelq_core::media::{Input, Kind};
use reelq_core::models::{self, Model};
use reelq_core::pricing::Estimate;
use reelq_core::{Error, Result};
use serde_json::json;

#[derive(Debug, Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
enum Camera {
    DollyIn,
    DollyOut,
    DollyLeft,
    DollyRight,
    JibUp,
    JibDown,
    Static,
    FocusShift,
}

#[derive(Args, Debug)]
struct Look {
    /// Model: ltx-2-5-fast, ltx-2-5-pro, ltx-2-3-fast or ltx-2-3-pro.
    #[arg(short, long, default_value = "ltx-2-5-fast")]
    model: String,
    /// 720p, 1080p, 1440p, 4k or an exact size such as 1920x1080.
    #[arg(short, long, default_value = "720p")]
    resolution: String,
    /// 16:9 or 9:16; LTX-2.5 also 1:1, 3:2, 2:3 [default: closest to the image, else 16:9].
    #[arg(short, long)]
    aspect: Option<String>,
    /// Frames per second: 24, 25, 48 or 50.
    #[arg(long, default_value_t = 24)]
    fps: u32,
    /// Camera movement.
    #[arg(long)]
    camera: Option<Camera>,
}

#[derive(Debug, Clone, Copy)]
enum Length {
    Auto,
    Seconds(u32),
}

fn length(s: &str) -> std::result::Result<Length, String> {
    if s == "auto" {
        return Ok(Length::Auto);
    }
    s.parse()
        .map(Length::Seconds)
        .map_err(|_| "expected whole seconds or `auto`".into())
}

#[derive(Args, Debug)]
struct Clip {
    /// Length in seconds (6-20, see `reelq models`), or `auto` to let an LTX-2.5 model choose.
    #[arg(short, long, default_value = "6", value_parser = length)]
    duration: Length,
    /// Generate a silent video.
    #[arg(long)]
    no_audio: bool,
}

#[derive(Args, Debug)]
pub struct Text {
    /// What the video shows.
    prompt: String,
    #[command(flatten)]
    look: Look,
    #[command(flatten)]
    clip: Clip,
    #[command(flatten)]
    run: RunArgs,
}

#[derive(Args, Debug)]
pub struct Image {
    /// First frame (PNG, JPEG or WebP).
    image: String,
    /// How the image should move.
    prompt: String,
    /// Image to end on; needs a fixed --duration.
    #[arg(long, value_name = "IMAGE")]
    last_frame: Option<String>,
    #[command(flatten)]
    look: Look,
    #[command(flatten)]
    clip: Clip,
    #[command(flatten)]
    run: RunArgs,
}

#[derive(Args, Debug)]
pub struct Audio {
    /// Soundtrack (WAV, MP3, M4A or OGG), 2 to 20 seconds depending on the model.
    audio: String,
    /// What the video shows. Needed unless --image is given.
    #[arg(short, long)]
    prompt: Option<String>,
    /// First frame.
    #[arg(short, long)]
    image: Option<String>,
    /// Image to end on; needs --image.
    #[arg(long, value_name = "IMAGE", requires = "image")]
    last_frame: Option<String>,
    #[command(flatten)]
    look: Look,
    #[command(flatten)]
    run: RunArgs,
}

impl Look {
    /// Model, price tier and "WxH", following the shape of the first frame.
    fn resolve(&self, image: Option<&Input>) -> Result<(&'static Model, usize, String)> {
        let model = models::find(&self.model)?;
        model.check_fps(self.fps)?;
        let source = match image {
            Some(i) if self.aspect.is_none() => i.probe().ok().map(|m| (m.width, m.height)),
            _ => None,
        };
        let (tier, size) = model.resolve(&self.resolution, self.aspect.as_deref(), source)?;
        Ok((model, tier, size))
    }

    fn camera(&self, plan: &mut Plan) {
        if let Some(c) = self.camera.and_then(|c| c.to_possible_value()) {
            plan.body["camera_motion"] = json!(c.get_name());
        }
    }
}

/// The request shared by text and image input.
fn clip_plan(
    endpoint: &'static ep::Endpoint,
    prompt: &str,
    look: &Look,
    clip: &Clip,
    image: Option<&Input>,
) -> Result<Plan> {
    check_prompt(prompt, true)?;
    let (model, tier, size) = look.resolve(image)?;
    let duration = match clip.duration {
        Length::Auto => None,
        Length::Seconds(s) => Some(s),
    };
    let longest = model.check_duration(tier, look.fps, duration)?;
    let mut estimate = Estimate::per_second(model.rates[tier], f64::from(longest));
    if let Estimate::Usd { max, .. } = &mut estimate {
        *max = duration.is_none();
    }
    let body = json!({
        "prompt": prompt,
        "model": model.id,
        "duration": duration,
        "resolution": size,
        "fps": look.fps,
        "generate_audio": !clip.no_audio,
    });
    let mut plan = Plan::new(endpoint, body, estimate);
    look.camera(&mut plan);
    Ok(plan)
}

impl Text {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let plan = clip_plan(&ep::TEXT, &self.prompt, &self.look, &self.clip, None)?;
        execute(ui, &self.run, plan)
    }
}

impl Image {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let image = Input::parse(&self.image, Kind::Image)?;
        let mut plan = clip_plan(
            &ep::IMAGE,
            &self.prompt,
            &self.look,
            &self.clip,
            Some(&image),
        )?;
        plan.input("/image_uri", &image);
        if let Some(last) = &self.last_frame {
            if matches!(self.clip.duration, Length::Auto) {
                return Err(Error::Usage(
                    "--last-frame needs a fixed --duration, not auto".into(),
                ));
            }
            plan.input("/last_frame_uri", &Input::parse(last, Kind::Image)?);
        }
        execute(ui, &self.run, plan)
    }
}

impl Audio {
    pub fn run(self, ui: &Ui) -> Result<()> {
        let audio = Input::parse(&self.audio, Kind::Audio)?;
        let image = self
            .image
            .as_deref()
            .map(|i| Input::parse(i, Kind::Image))
            .transpose()?;
        let prompt = self.prompt.as_deref().unwrap_or("");
        if image.is_none() && prompt.trim().is_empty() {
            return Err(Error::Usage("give a --prompt, an --image or both".into()));
        }
        check_prompt(prompt, false)?;
        let (model, tier, size) = self.look.resolve(image.as_ref())?;
        let rates = model
            .audio_rates
            .ok_or_else(|| Error::Usage(format!("{} does not take audio input", model.id)))?;
        let estimate = match audio.probe() {
            Ok(m) => {
                let max = model.max_audio(tier);
                if m.seconds < 2.0 || m.seconds > max {
                    return Err(Error::Usage(format!(
                        "the audio is {:.1} s long; {} takes 2 to {max} s at {size}",
                        m.seconds, model.id
                    )));
                }
                Estimate::per_second(rates[tier], m.seconds)
            }
            Err(reason) => Estimate::unknown(reason),
        };
        let mut plan = Plan::new(
            &ep::AUDIO,
            json!({ "model": model.id, "resolution": size, "fps": self.look.fps }),
            estimate,
        );
        plan.input("/audio_uri", &audio);
        if !prompt.is_empty() {
            plan.body["prompt"] = json!(prompt);
        }
        if let Some(i) = &image {
            plan.input("/image_uri", i);
        }
        if let Some(last) = &self.last_frame {
            plan.input("/last_frame_uri", &Input::parse(last, Kind::Image)?);
        }
        self.look.camera(&mut plan);
        execute(ui, &self.run, plan)
    }
}
