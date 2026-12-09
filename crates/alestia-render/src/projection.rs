//! Rectilinear & planetarium dome `Fisheye` projection modes and Paul Bourke `.map`
//! `WarpMesh` distortion post-processing (`FR-038`, `US-S9-03`).

use std::error::Error;
use std::fmt;

use glam::{Vec2, Vec3};

/// Camera projection mode (`FR-038`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProjectionMode {
    /// Standard rectilinear perspective projection.
    #[default]
    Perspective,
    /// Equidistant azimuthal planetarium dome fisheye projection (`fov_rad` typically `PI`).
    Fisheye,
}

/// Project a camera-space direction `dir_view` (`-Z` forward, `+X` right, `+Y` up) into
/// fisheye dome NDC `[-1, 1]^2` for total dome field-of-view `fov_rad` (`0 < fov_rad <= 2*PI`).
///
/// Returns `None` if the direction lies outside the dome angular horizon (`theta > fov_rad / 2`).
#[must_use]
pub fn project_fisheye(dir_view: Vec3, fov_rad: f32) -> Option<Vec2> {
    let dir = dir_view.try_normalize()?;
    let half_fov = (fov_rad * 0.5).clamp(1.0e-4, std::f32::consts::PI);
    // Forward axis is -Z; angle from optical axis is acos(-dir.z).
    let theta = (-dir.z).clamp(-1.0, 1.0).acos();
    if theta > half_fov {
        return None;
    }
    let r_ndc = theta / half_fov;
    let xy_len = dir.x.hypot(dir.y);
    if xy_len < 1.0e-7 {
        return Some(Vec2::ZERO);
    }
    Some(Vec2::new(dir.x / xy_len * r_ndc, dir.y / xy_len * r_ndc))
}

/// Invert [`project_fisheye`] from dome NDC `[-1, 1]^2` back to a unit camera-space ray
/// (`-Z` forward). Returns `None` outside the circular dome disc (`|ndc| > 1`).
#[must_use]
pub fn unproject_fisheye(ndc: Vec2, fov_rad: f32) -> Option<Vec3> {
    let r_ndc = ndc.length();
    if !r_ndc.is_finite() || r_ndc > 1.0 + 1.0e-5 {
        return None;
    }
    let half_fov = (fov_rad * 0.5).clamp(1.0e-4, std::f32::consts::PI);
    let theta = r_ndc.min(1.0) * half_fov;
    if r_ndc < 1.0e-7 {
        return Some(-Vec3::Z);
    }
    let sin_t = theta.sin();
    let cos_t = theta.cos();
    let ux = ndc.x / r_ndc;
    let uy = ndc.y / r_ndc;
    Some(Vec3::new(ux * sin_t, uy * sin_t, -cos_t).normalize())
}

/// Errors returned while parsing a Paul Bourke `.map` spherical-mirror warp mesh file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WarpMeshError {
    /// Missing or malformed mesh type / dimension header.
    InvalidHeader(String),
    /// Malformed control-point row or unexpected EOF.
    InvalidNode {
        /// 0-based node index where parsing failed.
        index: usize,
        /// Human-readable reason.
        reason: String,
    },
}

impl fmt::Display for WarpMeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader(msg) => write!(f, "invalid Bourke .map header: {msg}"),
            Self::InvalidNode { index, reason } => {
                write!(f, "invalid Bourke .map node {index}: {reason}")
            }
        }
    }
}

impl Error for WarpMeshError {}

/// Single control-point sample in a Paul Bourke `.map` warp grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WarpMeshNode {
    /// Destination screen X coordinate (typically `[-1, 1]` or aspect-scaled).
    pub x: f32,
    /// Destination screen Y coordinate (`[-1, 1]`).
    pub y: f32,
    /// Source framebuffer texture U coordinate (`[0, 1]`).
    pub u: f32,
    /// Source framebuffer texture V coordinate (`[0, 1]`).
    pub v: f32,
    /// Luminance/vignette intensity multiplier (`[0, 1]`, `0` masks off-dome pixels).
    pub intensity: f32,
}

/// GPU vertex emitted for `shaders/post_warpmesh.wgsl` (`20` bytes = `5 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WarpMeshVertex {
    /// Clip-space position `(x, y)`.
    pub position: Vec2,
    /// Source HDR/sRGB texture UV `(u, v)`.
    pub uv: Vec2,
    /// Per-vertex intensity modulation.
    pub intensity: f32,
}

impl WarpMeshVertex {
    /// Byte stride of one packed [`WarpMeshVertex`].
    pub const BYTE_STRIDE: usize = 20;

    /// Serialize into 20 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.uv.x,
            self.uv.y,
            self.intensity,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Parsed Paul Bourke `.map` dome warp grid (`FR-038`, `US-S9-03`).
#[derive(Clone, Debug, PartialEq)]
pub struct WarpMesh {
    /// Bourke mesh format type (`1` = rectangular, `2` = polar/radial).
    pub mesh_type: u32,
    /// Number of columns (`nx >= 2`).
    pub cols: usize,
    /// Number of rows (`ny >= 2`).
    pub rows: usize,
    /// Row-major control-point nodes (`nodes.len() == cols * rows`).
    pub nodes: Vec<WarpMeshNode>,
}

impl WarpMesh {
    /// Parse a Paul Bourke `.map` warp mesh file from UTF-8 text.
    ///
    /// Format:
    /// ```text
    /// <mesh_type>
    /// <nx> <ny>
    /// <x> <y> <u> <v> <intensity>
    /// ... (nx * ny rows)
    /// ```
    ///
    /// # Errors
    /// Returns [`WarpMeshError`] if headers, grid dimensions, or node records are invalid.
    pub fn parse_bourke_map(input: &str) -> Result<Self, WarpMeshError> {
        let mut lines = input
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'));

        let type_line = lines
            .next()
            .ok_or_else(|| WarpMeshError::InvalidHeader(String::from("missing mesh type")))?;
        let mesh_type: u32 = type_line
            .parse()
            .map_err(|_| WarpMeshError::InvalidHeader(format!("bad mesh type '{type_line}'")))?;
        if mesh_type != 1 && mesh_type != 2 {
            return Err(WarpMeshError::InvalidHeader(format!(
                "unsupported Bourke mesh type {mesh_type} (expected 1 or 2)"
            )));
        }

        let dim_line = lines.next().ok_or_else(|| {
            WarpMeshError::InvalidHeader(String::from("missing nx ny dimensions"))
        })?;
        let mut dim_parts = dim_line.split_whitespace();
        let cols: usize = dim_parts
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| WarpMeshError::InvalidHeader(String::from("invalid nx")))?;
        let rows: usize = dim_parts
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| WarpMeshError::InvalidHeader(String::from("invalid ny")))?;
        if cols < 2 || rows < 2 {
            return Err(WarpMeshError::InvalidHeader(format!(
                "grid dimensions {cols}x{rows} must be at least 2x2"
            )));
        }

        let total = cols
            .checked_mul(rows)
            .ok_or_else(|| WarpMeshError::InvalidHeader(String::from("grid size overflow")))?;
        let mut nodes = Vec::with_capacity(total);

        for idx in 0..total {
            let line = lines.next().ok_or_else(|| WarpMeshError::InvalidNode {
                index: idx,
                reason: format!("unexpected EOF after {idx} of {total} nodes"),
            })?;
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 5 {
                return Err(WarpMeshError::InvalidNode {
                    index: idx,
                    reason: format!("expected 5 columns (x y u v i), found {}", parts.len()),
                });
            }
            let parse_f32 = |s: &str, name: &str| -> Result<f32, WarpMeshError> {
                let v: f32 = s.parse().map_err(|_| WarpMeshError::InvalidNode {
                    index: idx,
                    reason: format!("invalid {name} value '{s}'"),
                })?;
                if !v.is_finite() {
                    return Err(WarpMeshError::InvalidNode {
                        index: idx,
                        reason: format!("non-finite {name} value"),
                    });
                }
                Ok(v)
            };
            nodes.push(WarpMeshNode {
                x: parse_f32(parts[0], "x")?,
                y: parse_f32(parts[1], "y")?,
                u: parse_f32(parts[2], "u")?,
                v: parse_f32(parts[3], "v")?,
                intensity: parse_f32(parts[4], "intensity")?,
            });
        }

        Ok(Self {
            mesh_type,
            cols,
            rows,
            nodes,
        })
    }

    /// Borrow the control-point node at `(col, row)`.
    #[must_use]
    pub fn node(&self, col: usize, row: usize) -> Option<WarpMeshNode> {
        if col < self.cols && row < self.rows {
            self.nodes.get(row * self.cols + col).copied()
        } else {
            None
        }
    }

    /// Bilinearly evaluate `(u, v)` and `intensity` at normalized grid coordinates
    /// `(gx, gy)` in `[0.0, 1.0]^2` (mapping `0..cols-1` and `0..rows-1`).
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "clamped grid interpolation indices stay within [0, cols-1] x [0, rows-1]"
    )]
    pub fn sample_grid(&self, gx: f32, gy: f32) -> Option<(Vec2, Vec2, f32)> {
        if self.cols < 2 || self.rows < 2 {
            return None;
        }
        let fx = gx.clamp(0.0, 1.0) * ((self.cols - 1) as f32);
        let fy = gy.clamp(0.0, 1.0) * ((self.rows - 1) as f32);
        let c0 = (fx.floor() as usize).min(self.cols - 2);
        let r0 = (fy.floor() as usize).min(self.rows - 2);
        let tx = fx - (c0 as f32);
        let ty = fy - (r0 as f32);

        let n00 = self.node(c0, r0)?;
        let n10 = self.node(c0 + 1, r0)?;
        let n01 = self.node(c0, r0 + 1)?;
        let n11 = self.node(c0 + 1, r0 + 1)?;

        let bilerp = |a: f32, b: f32, c: f32, d: f32| -> f32 {
            let top = a + (b - a) * tx;
            let bot = c + (d - c) * tx;
            top + (bot - top) * ty
        };

        let pos = Vec2::new(
            bilerp(n00.x, n10.x, n01.x, n11.x),
            bilerp(n00.y, n10.y, n01.y, n11.y),
        );
        let uv = Vec2::new(
            bilerp(n00.u, n10.u, n01.u, n11.u),
            bilerp(n00.v, n10.v, n01.v, n11.v),
        );
        let intensity = bilerp(n00.intensity, n10.intensity, n01.intensity, n11.intensity);
        Some((pos, uv, intensity))
    }

    /// Build indexed GPU triangle vertices for `shaders/post_warpmesh.wgsl`.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Bourke warp grids have far fewer than u32::MAX vertices"
    )]
    pub fn to_gpu_mesh(&self) -> (Vec<WarpMeshVertex>, Vec<u32>) {
        let vertices: Vec<WarpMeshVertex> = self
            .nodes
            .iter()
            .map(|n| WarpMeshVertex {
                position: Vec2::new(n.x, n.y),
                uv: Vec2::new(n.u, n.v),
                intensity: n.intensity,
            })
            .collect();

        let mut indices = Vec::with_capacity((self.cols - 1) * (self.rows - 1) * 6);
        for r in 0..(self.rows - 1) {
            for c in 0..(self.cols - 1) {
                let i0 = (r * self.cols + c) as u32;
                let i1 = i0 + 1;
                let i2 = ((r + 1) * self.cols + c) as u32;
                let i3 = i2 + 1;
                indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
            }
        }
        (vertices, indices)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    #[test]
    fn fisheye_projection_roundtrips_directions_and_rejects_outside_horizon() -> Result<(), String>
    {
        let fov = PI; // 180 deg planetarium dome
        for dir in [
            -Vec3::Z,
            Vec3::new(0.5, 0.25, -0.8).normalize(),
            Vec3::new(-0.7, -0.4, -0.5).normalize(),
            Vec3::X, // exact 90 deg horizon
        ] {
            let ndc = project_fisheye(dir, fov).ok_or("inside dome")?;
            assert!(ndc.length() <= 1.0 + 1.0e-5);
            let recovered = unproject_fisheye(ndc, fov).ok_or("unproject")?;
            assert!((recovered - dir).length() < 1.0e-5);
        }

        // Behind dome horizon (+Z) is rejected.
        assert!(project_fisheye(Vec3::Z, fov).is_none());
        // Corner of square NDC outside unit circle is rejected.
        assert!(unproject_fisheye(Vec2::new(1.0, 1.0), fov).is_none());
        Ok(())
    }

    #[test]
    fn bourke_warp_mesh_parses_and_maps_exact_control_points() -> Result<(), WarpMeshError> {
        let map = "\
# Paul Bourke 3x2 warp grid
2
3 2
-1.0 -1.0 0.0 0.0 0.5
 0.0 -1.0 0.5 0.1 1.0
 1.0 -1.0 1.0 0.0 0.5
-1.0  1.0 0.0 1.0 0.5
 0.0  1.0 0.5 0.9 1.0
 1.0  1.0 1.0 1.0 0.5
";
        let mesh = WarpMesh::parse_bourke_map(map)?;
        assert_eq!(mesh.mesh_type, 2);
        assert_eq!((mesh.cols, mesh.rows), (3, 2));

        // Exact control-point recovery at grid vertices.
        let center_bottom = mesh.sample_grid(0.5, 0.0);
        assert_eq!(
            center_bottom,
            Some((Vec2::new(0.0, -1.0), Vec2::new(0.5, 0.1), 1.0))
        );
        // Bilinear midpoint between (0.5, 0.1) and (0.5, 0.9) is (0.5, 0.5).
        let (c_pos, c_uv, c_i) = mesh
            .sample_grid(0.5, 0.5)
            .ok_or_else(|| WarpMeshError::InvalidHeader(String::from("center sample")))?;
        assert!((c_pos - Vec2::ZERO).length() < 1.0e-6);
        assert!((c_uv - Vec2::new(0.5, 0.5)).length() < 1.0e-6);
        assert!((c_i - 1.0).abs() < 1.0e-6);

        let (verts, indices) = mesh.to_gpu_mesh();
        assert_eq!(verts.len(), 6);
        assert_eq!(indices.len(), 12); // 2 quads = 4 triangles = 12 indices
        assert_eq!(verts[0].to_bytes().len(), WarpMeshVertex::BYTE_STRIDE);

        // Malformed mesh type is rejected cleanly.
        assert!(WarpMesh::parse_bourke_map("99\n2 2\n").is_err());
        Ok(())
    }
}
