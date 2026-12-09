//! `cel://` simulation state URL serializer and parser (`FR-030`).
//!
//! Format:
//! `cel://<Mode>/<Target>/<ISO-Time>?x=...&y=...&z=...&ow=...&ox=...&oy=...&oz=...&select=...&fov=...&ts=...&rf=...&lm=...`

use std::error::Error;
use std::fmt::{self, Write as _};

use alestia_astro::{Date, J2000};
use alestia_math::DQuat;

use crate::frame::CoordinateSystem;
use crate::universal_coord::UniversalCoord;

/// Errors returned while parsing a `cel://` URI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CelUrlError {
    /// URI did not start with `cel://`.
    MissingScheme,
    /// Path portion lacked a valid observer mode segment.
    InvalidMode(String),
    /// Timestamp segment could not be parsed as an ISO-8601 date.
    InvalidTimestamp(String),
    /// Base64 `R128` position coordinates (`x`, `y`, `z`) were malformed.
    InvalidPosition,
    /// Numeric query parameter (`ow`/`ox`/`oy`/`oz`/`fov`/`ts`/`rf`/`lm`) was malformed.
    InvalidParameter {
        /// Parameter key name.
        key: String,
        /// Invalid parameter value string.
        value: String,
    },
}

impl fmt::Display for CelUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingScheme => write!(f, "URL must start with 'cel://'"),
            Self::InvalidMode(m) => write!(f, "unknown cel:// mode '{m}'"),
            Self::InvalidTimestamp(ts) => write!(f, "invalid cel:// timestamp '{ts}'"),
            Self::InvalidPosition => write!(f, "invalid Base64 R128 x/y/z coordinates"),
            Self::InvalidParameter { key, value } => {
                write!(f, "invalid cel:// query parameter '{key}={value}'")
            }
        }
    }
}

impl Error for CelUrlError {}

/// Complete serialized snapshot of a Celestia/Alestia simulation state (`FR-030`).
#[derive(Clone, Debug, PartialEq)]
pub struct CelUrl {
    /// Observer reference-frame mode (`Follow`, `SyncOrbit`, `Chase`, `PhaseLock`, `Freeflight`).
    pub mode: CoordinateSystem,
    /// Target object path (e.g. `"Sol:Earth"` or `"Sol/Earth"`).
    pub target: String,
    /// Simulation epoch in Julian Date (UTC/TDB).
    pub time_jd: f64,
    /// Observer position in `R128` micro-light-years.
    pub position: UniversalCoord,
    /// Observer orientation quaternion (`(ow, ox, oy, oz)`).
    pub orientation: DQuat,
    /// Optional selected object name/path (`select`).
    pub selection: Option<String>,
    /// Vertical field of view in degrees (`fov`).
    pub fov_deg: f32,
    /// Simulation time scale multiplier (`ts`).
    pub time_scale: f64,
    /// Render flags bitmask (`rf`).
    pub render_flags: u64,
    /// Limiting faintest star magnitude (`lm`).
    pub faintest_mag: f32,
}

impl Default for CelUrl {
    fn default() -> Self {
        Self {
            mode: CoordinateSystem::Universal,
            target: String::new(),
            time_jd: J2000,
            position: UniversalCoord::ZERO,
            orientation: DQuat::IDENTITY,
            selection: None,
            fov_deg: 45.0,
            time_scale: 1.0,
            render_flags: 0,
            faintest_mag: 6.0,
        }
    }
}

impl CelUrl {
    /// Parse a `cel://` URI string into a [`CelUrl`].
    ///
    /// # Errors
    /// Returns [`CelUrlError`] on missing scheme, invalid mode, bad date, or malformed query params.
    pub fn parse(url: &str) -> Result<Self, CelUrlError> {
        let rest = url
            .strip_prefix("cel://")
            .or_else(|| url.strip_prefix("CEL://"))
            .ok_or(CelUrlError::MissingScheme)?;

        let (path_part, query_part) = rest.split_once('?').unwrap_or((rest, ""));
        let mut segments = path_part.split('/');
        let mode_str = segments.next().unwrap_or("");
        let mode = CoordinateSystem::parse_cel_mode(mode_str)
            .ok_or_else(|| CelUrlError::InvalidMode(mode_str.to_owned()))?;

        let remaining: Vec<&str> = segments.collect();
        let (target, time_jd) = match remaining.as_slice() {
            [] => (String::new(), J2000),
            [only] => {
                if let Some(d) = Date::parse(only) {
                    (String::new(), d.to_julian_date())
                } else {
                    (percent_decode(only), J2000)
                }
            }
            [prefix @ .., last] => {
                let d = Date::parse(last)
                    .ok_or_else(|| CelUrlError::InvalidTimestamp((*last).to_owned()))?;
                let joined = prefix
                    .iter()
                    .map(|s| percent_decode(s))
                    .collect::<Vec<_>>()
                    .join("/");
                (joined, d.to_julian_date())
            }
        };

        let mut out = Self {
            mode,
            target,
            time_jd,
            ..Self::default()
        };

        let mut x_str: Option<String> = None;
        let mut y_str: Option<String> = None;
        let mut z_str: Option<String> = None;
        let mut ow = 1.0_f64;
        let mut ox = 0.0_f64;
        let mut oy = 0.0_f64;
        let mut oz = 0.0_f64;

        for pair in query_part.split('&') {
            if pair.is_empty() {
                continue;
            }
            let Some((k, raw_v)) = pair.split_once('=') else {
                continue;
            };
            let v = percent_decode(raw_v);
            match k {
                "x" => x_str = Some(v),
                "y" => y_str = Some(v),
                "z" => z_str = Some(v),
                "ow" => ow = parse_f64(k, &v)?,
                "ox" => ox = parse_f64(k, &v)?,
                "oy" => oy = parse_f64(k, &v)?,
                "oz" => oz = parse_f64(k, &v)?,
                "select" => out.selection = Some(v),
                "fov" => out.fov_deg = parse_f32(k, &v)?,
                "ts" => out.time_scale = parse_f64(k, &v)?,
                "rf" => {
                    out.render_flags =
                        v.parse::<u64>()
                            .map_err(|_| CelUrlError::InvalidParameter {
                                key: k.to_owned(),
                                value: v,
                            })?;
                }
                "lm" => out.faintest_mag = parse_f32(k, &v)?,
                _ => {}
            }
        }

        if let (Some(x), Some(y), Some(z)) = (x_str, y_str, z_str) {
            out.position =
                UniversalCoord::decode_base64(&x, &y, &z).ok_or(CelUrlError::InvalidPosition)?;
        }
        out.orientation = DQuat::from_xyzw(ox, oy, oz, ow).normalize();
        Ok(out)
    }

    /// Format this [`CelUrl`] into a canonical `cel://` URI string.
    #[must_use]
    pub fn to_url_string(&self) -> String {
        let mode_str = self.mode.cel_mode_name();
        let date = Date::from_julian_date(self.time_jd);
        let iso = format_iso_utc(&date);
        let [bx, by, bz] = self.position.encode_base64();
        let q = self.orientation.normalize();

        let mut url = String::from("cel://");
        url.push_str(mode_str);
        if !self.target.is_empty() {
            url.push('/');
            url.push_str(&percent_encode(&self.target));
        }
        url.push('/');
        url.push_str(&iso);
        let _ = write!(
            url,
            "?x={}&y={}&z={}&ow={}&ox={}&oy={}&oz={}&fov={}&ts={}&rf={}&lm={}",
            percent_encode(&bx),
            percent_encode(&by),
            percent_encode(&bz),
            q.w,
            q.x,
            q.y,
            q.z,
            self.fov_deg,
            self.time_scale,
            self.render_flags,
            self.faintest_mag,
        );
        if let Some(sel) = &self.selection {
            url.push_str("&select=");
            url.push_str(&percent_encode(sel));
        }
        url
    }
}

fn format_iso_utc(date: &Date) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:09.6}Z",
        date.year, date.month, date.day, date.hour, date.minute, date.seconds
    )
}

fn parse_f64(key: &str, v: &str) -> Result<f64, CelUrlError> {
    v.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| CelUrlError::InvalidParameter {
            key: key.to_owned(),
            value: v.to_owned(),
        })
}

fn parse_f32(key: &str, v: &str) -> Result<f32, CelUrlError> {
    v.parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| CelUrlError::InvalidParameter {
            key: key.to_owned(),
            value: v.to_owned(),
        })
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use alestia_math::DVec3;

    use super::*;

    #[test]
    fn roundtrips_cel_url_state_losslessly() -> Result<(), String> {
        let original = CelUrl {
            mode: CoordinateSystem::Ecliptic,
            target: String::from("Sol:Earth"),
            time_jd: J2000 + 8864.262,
            position: UniversalCoord::from_au(DVec3::new(1.0001, -0.0002, 0.0003)),
            orientation: DQuat::from_xyzw(0.1, -0.2, 0.3, 0.9).normalize(),
            selection: Some(String::from("Sol/Earth/Moon")),
            fov_deg: 32.5,
            time_scale: 100.0,
            render_flags: 0x1A2B_3C4D,
            faintest_mag: 7.25,
        };

        let encoded = original.to_url_string();
        assert!(encoded.starts_with("cel://Follow/Sol:Earth/"));
        let decoded = CelUrl::parse(&encoded).map_err(|e| e.to_string())?;

        assert_eq!(decoded.mode, original.mode);
        assert_eq!(decoded.target, original.target);
        assert!((decoded.time_jd - original.time_jd).abs() < 1e-8);
        assert_eq!(decoded.position, original.position);
        assert!(decoded.orientation.dot(original.orientation).abs() > 1.0 - 1e-12);
        assert_eq!(decoded.selection, original.selection);
        assert!((decoded.fov_deg - original.fov_deg).abs() < 1e-5);
        assert!((decoded.time_scale - original.time_scale).abs() < 1e-12);
        assert_eq!(decoded.render_flags, original.render_flags);
        assert!((decoded.faintest_mag - original.faintest_mag).abs() < 1e-5);

        assert_eq!(
            CelUrl::parse("http://example.org"),
            Err(CelUrlError::MissingScheme)
        );
        assert!(CelUrl::parse("cel://BadMode/Sol/2000-01-01T12:00:00Z").is_err());
        Ok(())
    }
}
