//! `reelq` — LTX video generation, editing, post-production and translation from the command line.
mod commands;
mod ui;

use clap::{Args, Parser, Subcommand};
use commands::{auth, edit, generate, jobs, models, translate};
use reelq_core::Error;
use std::path::PathBuf;
use std::process::ExitCode;

/// Exit codes (documented in the README). 2 is also what clap uses for bad arguments.
fn exit_code(e: &Error) -> u8 {
    match e {
        Error::Usage(_) => 2,
        Error::Auth(_) => 3,
        Error::JobFailed { kind, .. } if kind == "insufficient_funds_error" => 5,
        Error::JobFailed { .. } => 4,
        Error::Funds(_) => 5,
        Error::NeedsConfirmation(_) => 6,
        Error::Timeout(_) => 7,
        _ => 1,
    }
}

#[derive(Parser)]
#[command(
    name = "reelq",
    version,
    about = "Generate, edit, finish and translate video with the LTX API",
    after_help = "Paid commands show an estimated cost and ask first; scripts need --yes.\n\
                  Inputs are local files (uploaded to LTX), https:// or ltx:// addresses."
)]
struct Cli {
    /// Print one JSON object on stdout (progress stays on stderr).
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate a video from a text prompt.
    Text(generate::Text),
    /// Animate an image, optionally towards a last frame.
    Image(generate::Image),
    /// Generate a video that follows an audio track.
    Audio(generate::Audio),
    /// Regenerate a section of a video.
    Retake(edit::Retake),
    /// Make a video longer at its start or end.
    Extend(edit::Extend),
    /// Change the aspect ratio, filling the new areas.
    Reframe(edit::Reframe),
    /// Upscale a video to 1080p, 4K or 8K.
    Upscale(edit::Upscale),
    /// Convert SDR video to HDR (EXR frames plus an HLG master).
    Hdr(edit::Hdr),
    /// Extract an alpha matte and a cutout of the subject.
    Matte(edit::Matte),
    /// Blend a roughly placed element into its shot.
    Composite(edit::Composite),
    /// Carry changes from edited stills across a shot.
    ShotEdit(edit::ShotEdit),
    /// Render a 3D layout in the look of a reference image.
    Render(edit::Render),
    /// Translate the speech in a video.
    #[command(subcommand)]
    Translate(translate::Translate),
    /// List, check, continue or download jobs started on this computer.
    #[command(subcommand)]
    Jobs(jobs::Jobs),
    /// Save, check or remove the API key.
    #[command(subcommand)]
    Auth(auth::Auth),
    /// Show models with their resolutions, durations and prices.
    Models,
}

/// Options of every paid command.
#[derive(Args, Debug)]
pub struct RunArgs {
    /// Output file or folder [default: <command>-<id> in the current folder].
    #[arg(short, long)]
    pub out: Option<PathBuf>,
    /// Show the request and the estimated cost; send nothing.
    #[arg(long)]
    pub dry_run: bool,
    /// Accept the estimated cost without asking.
    #[arg(short, long)]
    pub yes: bool,
    /// With --yes: also accept a cost that cannot be estimated.
    #[arg(long)]
    pub allow_unknown_cost: bool,
    /// Return after submitting; continue later with `reelq jobs wait`.
    #[arg(long)]
    pub no_wait: bool,
    /// Replace existing output files.
    #[arg(long)]
    pub overwrite: bool,
    /// Give up waiting after this many minutes (the job keeps running).
    #[arg(long, default_value_t = 60, value_name = "MINUTES")]
    pub timeout: u64,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ui = ui::Ui::new(cli.json);
    let result = match cli.command {
        Command::Text(a) => a.run(&ui),
        Command::Image(a) => a.run(&ui),
        Command::Audio(a) => a.run(&ui),
        Command::Retake(a) => a.run(&ui),
        Command::Extend(a) => a.run(&ui),
        Command::Reframe(a) => a.run(&ui),
        Command::Upscale(a) => a.run(&ui),
        Command::Hdr(a) => a.run(&ui),
        Command::Matte(a) => a.run(&ui),
        Command::Composite(a) => a.run(&ui),
        Command::ShotEdit(a) => a.run(&ui),
        Command::Render(a) => a.run(&ui),
        Command::Translate(a) => a.run(&ui),
        Command::Jobs(a) => a.run(&ui),
        Command::Auth(a) => a.run(&ui),
        Command::Models => models::run(&ui),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            ui.error(&e);
            ExitCode::from(exit_code(&e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn arguments_are_consistent() {
        Cli::command().debug_assert();
    }
}
