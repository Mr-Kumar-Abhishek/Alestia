//! Command-line interface parsing and headless screenshot driver for `alestia-app`
//! (`02-SRS.md` Section 5.3).

use std::path::{Path, PathBuf};

use alestia_render::{GoldenScene, render_golden_scene};
use image::{ImageBuffer, Rgba};

/// Parsed CLI options for the `alestia-app` desktop/headless shell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliArgs {
    /// Optional path to `celestia.cfg` (`--conf <path>`).
    pub config_path: Option<PathBuf>,
    /// Additional add-on directories (`--dir <extras>`).
    pub extras_dirs: Vec<PathBuf>,
    /// Initial `cel://` URI (`--url <cel://...>`).
    pub url: Option<String>,
    /// Startup `.cel` or `.celx` script (`--script <file>`).
    pub script_path: Option<PathBuf>,
    /// Optional headless screenshot output path (`--headless-screenshot <out.png>`).
    pub headless_screenshot: Option<PathBuf>,
    /// Render width in pixels (default `640`).
    pub width: u32,
    /// Render height in pixels (default `360`).
    pub height: u32,
}

impl CliArgs {
    /// Parse CLI arguments from an iterator of strings (skipping argv\[0\]).
    ///
    /// # Errors
    /// Returns an error string if a flag is missing its value or dimensions are invalid.
    pub fn parse<I, S>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out = Self {
            width: 640,
            height: 360,
            ..Self::default()
        };
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            match arg.as_ref() {
                "--conf" => {
                    let val = iter.next().ok_or("--conf requires a path")?;
                    out.config_path = Some(PathBuf::from(val.as_ref()));
                }
                "--dir" => {
                    let val = iter.next().ok_or("--dir requires a directory path")?;
                    out.extras_dirs.push(PathBuf::from(val.as_ref()));
                }
                "--url" => {
                    let val = iter.next().ok_or("--url requires a cel:// URI")?;
                    out.url = Some(val.as_ref().to_owned());
                }
                "--script" => {
                    let val = iter.next().ok_or("--script requires a file path")?;
                    out.script_path = Some(PathBuf::from(val.as_ref()));
                }
                "--headless-screenshot" => {
                    let val = iter
                        .next()
                        .ok_or("--headless-screenshot requires an output PNG path")?;
                    out.headless_screenshot = Some(PathBuf::from(val.as_ref()));
                }
                "--width" => {
                    let val = iter.next().ok_or("--width requires a positive integer")?;
                    out.width = val
                        .as_ref()
                        .parse::<u32>()
                        .map_err(|_| format!("invalid --width '{}'", val.as_ref()))?;
                }
                "--height" => {
                    let val = iter.next().ok_or("--height requires a positive integer")?;
                    out.height = val
                        .as_ref()
                        .parse::<u32>()
                        .map_err(|_| format!("invalid --height '{}'", val.as_ref()))?;
                }
                other => return Err(format!("unrecognized argument '{other}'")),
            }
        }
        if out.width == 0 || out.height == 0 {
            return Err(String::from("width and height must be > 0"));
        }
        Ok(out)
    }
}

/// Render a deterministic headless astronomical frame and save it as a PNG file.
///
/// # Errors
/// Returns an error string if encoding or saving the PNG fails.
pub fn write_headless_screenshot(
    output_path: &Path,
    scene: GoldenScene,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let rgba = render_golden_scene(scene, width, height);
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(width, height, rgba)
        .ok_or_else(|| String::from("invalid headless RGBA frame dimensions"))?;
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    img.save(output_path)
        .map_err(|e| format!("failed to write screenshot {}: {e}", output_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_celestia_cli_flags_and_writes_headless_png() -> Result<(), String> {
        let parsed = CliArgs::parse([
            "--conf",
            "celestia.cfg",
            "--dir",
            "extras",
            "--url",
            "cel://Follow/Sol:Earth/2026-12-09T12:00:00Z?fov=45",
            "--script",
            "demo.celx",
            "--headless-screenshot",
            "out.png",
            "--width",
            "64",
            "--height",
            "64",
        ])?;
        assert_eq!(parsed.config_path, Some(PathBuf::from("celestia.cfg")));
        assert_eq!(parsed.extras_dirs, vec![PathBuf::from("extras")]);
        assert!(
            parsed
                .url
                .as_deref()
                .is_some_and(|u| u.starts_with("cel://"))
        );
        assert_eq!(parsed.script_path, Some(PathBuf::from("demo.celx")));
        assert_eq!(parsed.width, 64);

        let out_path = std::env::temp_dir().join("alestia_sprint11_headless_shot.png");
        write_headless_screenshot(&out_path, GoldenScene::EarthDayNightTerminator, 32, 32)?;
        let loaded = image::open(&out_path).map_err(|e| e.to_string())?;
        assert_eq!((loaded.width(), loaded.height()), (32, 32));
        let _ = std::fs::remove_file(&out_path);
        Ok(())
    }
}
