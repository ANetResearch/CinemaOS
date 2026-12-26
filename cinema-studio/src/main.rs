//! cinema-studio: produces a short film from a brief. Cinema-9B writes the script, the storyboard
//! and every prompt; the media service of the inference platform makes the pictures and clips;
//! FFmpeg joins them. CinemaOS loads no model itself (docs/topics/runtime.rst).

mod gateway;
mod produce;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "cinema-studio", version, about = "Produce a short film from a brief")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Produce the film of a production directory that holds brief.json. Finished steps are kept,
    /// so running it again goes on where it stopped.
    Produce {
        /// The production directory.
        dir: PathBuf,
        /// OpenAI chat server that holds Cinema-9B.
        #[arg(long, default_value = "http://127.0.0.1:8909/v1")]
        text_url: String,
        /// Model name of Cinema-9B on that server.
        #[arg(long, default_value = "cinema-9b-v0.2")]
        model: String,
        /// Media service for pictures and video.
        #[arg(long, default_value = "http://127.0.0.1:8806/v1")]
        media_url: String,
        /// Model family descriptors.
        #[arg(long, default_value = "cinema-registry/families.yaml")]
        families: PathBuf,
        #[arg(long, default_value = "ffmpeg")]
        ffmpeg: PathBuf,
        /// Defaults to ffprobe beside the ffmpeg binary.
        #[arg(long)]
        ffprobe: Option<PathBuf>,
        /// Write the script, storyboards and prompts only; make no pictures or clips.
        #[arg(long)]
        plan_only: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Produce { dir, text_url, model, media_url, families, ffmpeg, ffprobe, plan_only } => {
            let yaml = std::fs::read_to_string(&families).with_context(|| format!("{}", families.display()))?;
            let reg = cinema_ir::registry::Registry::new("studio".into(), cinema_ir::family::load_families(&yaml)?, vec![]);
            let ffprobe = ffprobe.unwrap_or_else(|| match ffmpeg.parent() {
                Some(p) if !p.as_os_str().is_empty() => p.join("ffprobe"),
                _ => PathBuf::from("ffprobe"),
            });
            let studio = produce::Studio { text: gateway::Text::new(&text_url, &model)?, media: gateway::Media::new(&media_url)?, reg, ffmpeg, ffprobe, dir };
            studio.produce(plan_only).await
        }
    }
}
