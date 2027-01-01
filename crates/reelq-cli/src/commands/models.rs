//! What each model can do, offline.
use crate::ui::Ui;
use reelq_core::models::{FPS, MODELS};
use reelq_core::pricing::CHECKED;
use reelq_core::Result;
use serde_json::{json, Value};

const TIERS: [&str; 4] = ["720p", "1080p", "1440p", "4k"];

pub fn run(ui: &Ui) -> Result<()> {
    let mut text = Vec::new();
    let mut list: Vec<Value> = Vec::new();
    for m in &MODELS {
        let aspects: Vec<_> = m.aspects().collect();
        text.push(format!("{}  ({})", m.id, aspects.join(", ")));
        let mut tiers = Vec::new();
        for (t, name) in TIERS.iter().enumerate() {
            let durations = |fps| {
                let d: Vec<String> = m.durations(t, fps).iter().map(u32::to_string).collect();
                d.join(",")
            };
            let audio = m.audio_rates.map(|r| r[t]);
            let audio_text = audio.map_or(String::new(), |r| {
                format!("  audio ${r:.2}/s up to {} s", m.max_audio(t))
            });
            text.push(format!(
                "  {name:<6} ${:.2}/s  {} s at 24/25 fps, {} s at 48/50 fps{audio_text}",
                m.rates[t],
                durations(24),
                durations(48),
            ));
            let sizes: Vec<_> = m.resolutions().into_iter().filter(|r| r.0 == t).collect();
            tiers.push(json!({
                "name": name,
                "resolutions": sizes.into_iter().map(|r| r.1).collect::<Vec<_>>(),
                "usd_per_second": m.rates[t],
                "audio_usd_per_second": audio,
                "durations_24_25_fps": m.durations(t, 24),
                "durations_48_50_fps": m.durations(t, 48),
            }));
        }
        list.push(
            json!({ "id": m.id, "aspects": aspects, "auto_duration": m.v25, "tiers": tiers }),
        );
    }
    text.push(format!(
        "Prices checked on {CHECKED}: https://docs.ltx.io/pricing"
    ));
    ui.result(
        json!({ "models": list, "fps": FPS, "prices_checked": CHECKED }),
        &text.join("\n"),
    );
    Ok(())
}
