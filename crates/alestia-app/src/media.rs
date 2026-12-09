//! Optional feature-gated audio playback (`audio`) and headless frame/video capture
//! (`video`) modules (`FR-044`, `US-S11-05`).

/// Feature-gated audio session controller (`--features audio`).
#[cfg(feature = "audio")]
pub mod audio {
    use std::f32::consts::TAU;

    /// Playback transport state for an [`AudioChannel`].
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub enum PlaybackState {
        /// Channel is idle/stopped.
        #[default]
        Stopped,
        /// Channel is actively playing.
        Playing,
        /// Channel is paused at its current cursor.
        Paused,
    }

    /// Single audio channel / track descriptor matching Celestia's `AudioSession`.
    #[derive(Clone, Debug, PartialEq)]
    pub struct AudioChannel {
        /// Channel ID (`0..=7`).
        pub channel_id: u32,
        /// Source asset path or logical cue name.
        pub path: String,
        /// Linear gain volume in `[0.0, 1.0]`.
        pub volume: f32,
        /// Stereo pan in `[-1.0, 1.0]` (`-1` left, `0` center, `+1` right).
        pub pan: f32,
        /// Whether playback loops seamlessly.
        pub looping: bool,
        /// Current playback state.
        pub state: PlaybackState,
        /// Current playback cursor in seconds.
        pub position_secs: f64,
    }

    /// Multi-channel audio playback session (`FR-044`).
    #[derive(Clone, Debug)]
    pub struct AudioSession {
        sample_rate_hz: u32,
        channels: Vec<AudioChannel>,
    }

    impl AudioSession {
        /// Construct a new [`AudioSession`] running at `sample_rate_hz` (default `48_000`).
        #[must_use]
        pub const fn new(sample_rate_hz: u32) -> Self {
            Self {
                sample_rate_hz: if sample_rate_hz < 8000 {
                    48_000
                } else {
                    sample_rate_hz
                },
                channels: Vec::new(),
            }
        }

        /// Active output sample rate in Hz.
        #[must_use]
        pub const fn sample_rate_hz(&self) -> u32 {
            self.sample_rate_hz
        }

        /// Start or replace playback on `channel_id`.
        pub fn play(
            &mut self,
            channel_id: u32,
            path: impl Into<String>,
            volume: f32,
            pan: f32,
            looping: bool,
        ) {
            self.channels.retain(|c| c.channel_id != channel_id);
            self.channels.push(AudioChannel {
                channel_id,
                path: path.into(),
                volume: volume.clamp(0.0, 1.0),
                pan: pan.clamp(-1.0, 1.0),
                looping,
                state: PlaybackState::Playing,
                position_secs: 0.0,
            });
        }

        /// Pause `channel_id`.
        pub fn pause(&mut self, channel_id: u32) {
            if let Some(ch) = self
                .channels
                .iter_mut()
                .find(|c| c.channel_id == channel_id)
            {
                ch.state = PlaybackState::Paused;
            }
        }

        /// Resume `channel_id`.
        pub fn resume(&mut self, channel_id: u32) {
            if let Some(ch) = self
                .channels
                .iter_mut()
                .find(|c| c.channel_id == channel_id)
            {
                ch.state = PlaybackState::Playing;
            }
        }

        /// Stop and remove `channel_id`.
        pub fn stop(&mut self, channel_id: u32) {
            self.channels.retain(|c| c.channel_id != channel_id);
        }

        /// Borrow all active channels.
        #[must_use]
        pub fn channels(&self) -> &[AudioChannel] {
            &self.channels
        }

        /// Mix `frame_count` interleaved stereo `f32` PCM samples deterministically for
        /// headless verification and audio output buffers.
        #[must_use]
        #[expect(
            clippy::cast_possible_truncation,
            reason = "audio phase wraps smoothly in f32 sine synthesis"
        )]
        pub fn mix_stereo_f32(&mut self, frame_count: usize) -> Vec<f32> {
            let mut out = vec![0.0_f32; frame_count * 2];
            let dt = 1.0 / f64::from(self.sample_rate_hz);
            for ch in &mut self.channels {
                if ch.state != PlaybackState::Playing {
                    continue;
                }
                let freq = 220.0 + f64::from(ch.channel_id) * 55.0;
                let left_gain = ch.volume * (0.5 * (1.0 - ch.pan)).clamp(0.0, 1.0);
                let right_gain = ch.volume * f32::midpoint(1.0, ch.pan).clamp(0.0, 1.0);
                for frame in 0..frame_count {
                    let phase = (ch.position_secs * freq * f64::from(TAU)) as f32;
                    let sample = phase.sin();
                    out[frame * 2] = (out[frame * 2] + sample * left_gain).clamp(-1.0, 1.0);
                    out[frame * 2 + 1] =
                        (out[frame * 2 + 1] + sample * right_gain).clamp(-1.0, 1.0);
                    ch.position_secs += dt;
                }
            }
            out
        }
    }
}

/// Feature-gated headless frame sequence & YUV4MPEG2 video capture (`--features video`).
#[cfg(feature = "video")]
pub mod video {
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use image::{ImageBuffer, Rgba};

    /// Capture output container mode.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum CaptureFormat {
        /// Numbered lossless PNG frame sequence (`frame_000000.png`, ...).
        PngSequence,
        /// Uncompressed `YUV4MPEG2` (`.y4m`) stream readable directly by `FFmpeg`/VLC.
        Y4mStream,
    }

    /// Video capture session configuration (`FR-044`).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FrameCaptureConfig {
        /// Output directory (for PNG sequence) or output file path (for Y4M).
        pub output_path: PathBuf,
        /// Frame width in pixels.
        pub width: u32,
        /// Frame height in pixels.
        pub height: u32,
        /// Target integer frame rate (frames per second, e.g. `30` or `60`).
        pub fps: u32,
        /// Output format.
        pub format: CaptureFormat,
    }

    /// Headless deterministic frame/video capture session (`US-S11-05`, `FR-044`).
    #[derive(Clone, Debug)]
    pub struct FrameCaptureSession {
        config: FrameCaptureConfig,
        frames_written: u64,
        y4m_bytes: Vec<u8>,
    }

    impl FrameCaptureSession {
        /// Create a new capture session validating dimensions and frame rate.
        ///
        /// # Errors
        /// Returns an error if `width`, `height`, or `fps` is zero.
        pub fn new(config: FrameCaptureConfig) -> Result<Self, String> {
            if config.width == 0 || config.height == 0 || config.fps == 0 {
                return Err(String::from("capture width, height, and fps must be > 0"));
            }
            let mut y4m_bytes = Vec::new();
            if config.format == CaptureFormat::Y4mStream {
                let header = format!(
                    "YUV4MPEG2 W{} H{} F{}:1 Ip A1:1 C444\n",
                    config.width, config.height, config.fps
                );
                y4m_bytes.extend_from_slice(header.as_bytes());
            }
            Ok(Self {
                config,
                frames_written: 0,
                y4m_bytes,
            })
        }

        /// Number of frames captured so far.
        #[must_use]
        pub const fn frames_written(&self) -> u64 {
            self.frames_written
        }

        /// Capture one `width x height` tightly packed RGBA8 frame.
        ///
        /// # Errors
        /// Returns an error if `rgba` has the wrong byte length or disk I/O fails.
        pub fn push_rgba8_frame(&mut self, rgba: &[u8]) -> Result<Option<PathBuf>, String> {
            let expected = (self.config.width as usize) * (self.config.height as usize) * 4;
            if rgba.len() != expected {
                return Err(format!(
                    "expected {expected} RGBA8 bytes, got {}",
                    rgba.len()
                ));
            }

            match self.config.format {
                CaptureFormat::PngSequence => {
                    std::fs::create_dir_all(&self.config.output_path)
                        .map_err(|e| format!("failed to create capture dir: {e}"))?;
                    let path = self
                        .config
                        .output_path
                        .join(format!("frame_{:06}.png", self.frames_written));
                    let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
                        ImageBuffer::from_raw(self.config.width, self.config.height, rgba.to_vec())
                            .ok_or_else(|| String::from("failed to build RGBA image buffer"))?;
                    img.save(&path)
                        .map_err(|e| format!("failed to save PNG frame: {e}"))?;
                    self.frames_written += 1;
                    Ok(Some(path))
                }
                CaptureFormat::Y4mStream => {
                    self.y4m_bytes.extend_from_slice(b"FRAME\n");
                    let px_count = (self.config.width as usize) * (self.config.height as usize);
                    let mut luma_plane = Vec::with_capacity(px_count);
                    let mut chroma_blue = Vec::with_capacity(px_count);
                    let mut chroma_red = Vec::with_capacity(px_count);
                    let (pixels, _) = rgba.as_chunks::<4>();
                    for px in pixels {
                        let r = f32::from(px[0]);
                        let g = f32::from(px[1]);
                        let b = f32::from(px[2]);
                        #[expect(
                            clippy::cast_possible_truncation,
                            clippy::cast_sign_loss,
                            reason = "clamped 0..=255 BT.601 YCbCr channels fit in u8"
                        )]
                        {
                            luma_plane
                                .push((0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 255.0) as u8);
                            chroma_blue.push(
                                (128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b).clamp(0.0, 255.0)
                                    as u8,
                            );
                            chroma_red.push(
                                (128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b).clamp(0.0, 255.0)
                                    as u8,
                            );
                        }
                    }
                    self.y4m_bytes.extend_from_slice(&luma_plane);
                    self.y4m_bytes.extend_from_slice(&chroma_blue);
                    self.y4m_bytes.extend_from_slice(&chroma_red);
                    self.frames_written += 1;
                    Ok(None)
                }
            }
        }

        /// Finalize a `Y4mStream` session by flushing the buffered stream to disk.
        ///
        /// # Errors
        /// Returns an I/O error if writing fails.
        pub fn finish_y4m(&self) -> Result<&Path, String> {
            if self.config.format == CaptureFormat::Y4mStream {
                let mut file = std::fs::File::create(&self.config.output_path)
                    .map_err(|e| format!("failed to create y4m file: {e}"))?;
                file.write_all(&self.y4m_bytes)
                    .map_err(|e| format!("failed to write y4m stream: {e}"))?;
            }
            Ok(self.config.output_path.as_path())
        }

        /// Borrow the accumulated Y4M stream bytes (for in-memory inspection/tests).
        #[must_use]
        pub fn y4m_bytes(&self) -> &[u8] {
            &self.y4m_bytes
        }
    }
}

#[cfg(all(test, feature = "audio", feature = "video"))]
mod tests {
    use alestia_render::{GoldenScene, render_golden_scene};

    use super::audio::{AudioSession, PlaybackState};
    use super::video::{CaptureFormat, FrameCaptureConfig, FrameCaptureSession};

    #[test]
    fn audio_and_headless_frame_capture_produce_valid_pcm_and_frame_sequences() -> Result<(), String>
    {
        // Audio playback session
        let mut audio = AudioSession::new(48_000);
        audio.play(0, "ambient.ogg", 0.8, 0.0, true);
        assert_eq!(audio.channels().len(), 1);
        assert_eq!(audio.channels()[0].state, PlaybackState::Playing);
        let pcm = audio.mix_stereo_f32(128);
        assert_eq!(pcm.len(), 256);
        assert!(pcm.iter().any(|&s| s.abs() > 0.01));
        audio.pause(0);
        assert_eq!(audio.channels()[0].state, PlaybackState::Paused);
        audio.stop(0);
        assert_eq!(audio.channels(), []);

        // Headless Y4M video stream capture
        let tmp_dir = std::env::temp_dir().join("alestia_sprint11_capture_test");
        let y4m_path = tmp_dir.join("earth_flyby.y4m");
        std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
        let mut y4m = FrameCaptureSession::new(FrameCaptureConfig {
            output_path: y4m_path.clone(),
            width: 32,
            height: 32,
            fps: 30,
            format: CaptureFormat::Y4mStream,
        })?;
        let f0 = render_golden_scene(GoldenScene::EarthDayNightTerminator, 32, 32);
        let f1 = render_golden_scene(GoldenScene::SaturnRingTransit, 32, 32);
        y4m.push_rgba8_frame(&f0)?;
        y4m.push_rgba8_frame(&f1)?;
        assert_eq!(y4m.frames_written(), 2);
        assert!(y4m.y4m_bytes().starts_with(b"YUV4MPEG2 W32 H32 F30:1"));
        y4m.finish_y4m()?;

        // Headless PNG frame sequence capture
        let png_dir = tmp_dir.join("png_seq");
        let mut png = FrameCaptureSession::new(FrameCaptureConfig {
            output_path: png_dir.clone(),
            width: 32,
            height: 32,
            fps: 30,
            format: CaptureFormat::PngSequence,
        })?;
        let p0 = png.push_rgba8_frame(&f0)?.ok_or("missing frame 0 path")?;
        let p1 = png.push_rgba8_frame(&f1)?.ok_or("missing frame 1 path")?;
        assert!(p0.exists() && p1.exists());
        let decoded = image::open(&p0).map_err(|e| e.to_string())?;
        assert_eq!((decoded.width(), decoded.height()), (32, 32));

        let _ = std::fs::remove_dir_all(&tmp_dir);
        Ok(())
    }
}
