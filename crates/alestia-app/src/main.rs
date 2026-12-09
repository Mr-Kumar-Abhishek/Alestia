#![deny(unsafe_code)]
//! Executable entry point for the Alestia desktop and headless shell (`FR-042`).

use std::process::ExitCode;

use alestia_app::{CliArgs, write_headless_screenshot};
use alestia_render::GoldenScene;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = match CliArgs::parse(&args) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("alestia-app argument error: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(ref screenshot_path) = parsed.headless_screenshot {
        if let Err(err) = write_headless_screenshot(
            screenshot_path,
            GoldenScene::EarthDayNightTerminator,
            parsed.width,
            parsed.height,
        ) {
            eprintln!("alestia-app screenshot error: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    println!(
        "Alestia {} (core {}, render {}, script {})",
        alestia_app::CRATE_VERSION,
        alestia_core::CRATE_VERSION,
        alestia_render::CRATE_VERSION,
        alestia_script::CRATE_VERSION,
    );
    ExitCode::SUCCESS
}
