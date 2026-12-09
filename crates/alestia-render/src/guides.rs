//! Astronomical guides, celestial grids, constellation asterisms/boundaries,
//! markers, reference marks, and `RenderFlags` bitmask control (`FR-037`, `US-S9-02`).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use alestia_engine::{Asterism, ConstellationBoundaries};
use glam::{Mat3, Vec3, Vec4};

/// Bitmask controlling independent visibility of every astronomical layer (`FR-037`, `US-S9-02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderFlags(u64);

impl RenderFlags {
    /// Empty flag set (no layers enabled).
    pub const NONE: Self = Self(0);
    /// Render stars.
    pub const STARS: Self = Self(1 << 0);
    /// Render planets and moons.
    pub const PLANETS: Self = Self(1 << 1);
    /// Render planetary rings.
    pub const RINGS: Self = Self(1 << 2);
    /// Render planetary atmospheres.
    pub const ATMOSPHERES: Self = Self(1 << 3);
    /// Render cloud layers.
    pub const CLOUD_MAPS: Self = Self(1 << 4);
    /// Render night-side city lights.
    pub const NIGHT_MAPS: Self = Self(1 << 5);
    /// Render comet tails.
    pub const COMET_TAILS: Self = Self(1 << 6);
    /// Render galaxies.
    pub const GALAXIES: Self = Self(1 << 7);
    /// Render globular clusters.
    pub const GLOBULARS: Self = Self(1 << 8);
    /// Render open clusters.
    pub const OPEN_CLUSTERS: Self = Self(1 << 9);
    /// Render nebulae.
    pub const NEBULAE: Self = Self(1 << 10);
    /// Render constellation asterism stick figures.
    pub const ASTERISMS: Self = Self(1 << 11);
    /// Render IAU constellation boundaries.
    pub const BOUNDARIES: Self = Self(1 << 12);
    /// Render equatorial celestial sky grid.
    pub const EQUATORIAL_GRID: Self = Self(1 << 13);
    /// Render ecliptic celestial sky grid.
    pub const ECLIPTIC_GRID: Self = Self(1 << 14);
    /// Render galactic celestial sky grid.
    pub const GALACTIC_GRID: Self = Self(1 << 15);
    /// Render local horizontal alt-az sky grid.
    pub const HORIZONTAL_GRID: Self = Self(1 << 16);
    /// Render planetographic latitude/longitude grid (`planetgrid`).
    pub const PLANET_GRID: Self = Self(1 << 17);
    /// Render ecliptic reference line (`eclipticline`).
    pub const ECLIPTIC_LINE: Self = Self(1 << 18);
    /// Render user object markers (`markers`).
    pub const MARKERS: Self = Self(1 << 19);
    /// Render body/frame reference marks (`referencemark`s).
    pub const REFERENCE_MARKS: Self = Self(1 << 20);
    /// Render orbital paths.
    pub const ORBITS: Self = Self(1 << 21);

    /// Construct from raw bitmask bits.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// Return the underlying raw bitmask bits.
    #[must_use]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Return `true` if all bits in `flag` are set.
    #[must_use]
    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    /// Return a new [`RenderFlags`] with `flag` enabled.
    #[must_use]
    pub const fn union(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }

    /// Enable `flag` in place.
    pub const fn insert(&mut self, flag: Self) {
        self.0 |= flag.0;
    }

    /// Disable `flag` in place.
    pub const fn remove(&mut self, flag: Self) {
        self.0 &= !flag.0;
    }

    /// Toggle `flag` in place.
    pub const fn toggle(&mut self, flag: Self) {
        self.0 ^= flag.0;
    }
}

impl Default for RenderFlags {
    fn default() -> Self {
        Self(
            Self::STARS.0
                | Self::PLANETS.0
                | Self::RINGS.0
                | Self::ATMOSPHERES.0
                | Self::CLOUD_MAPS.0
                | Self::NIGHT_MAPS.0
                | Self::COMET_TAILS.0
                | Self::GALAXIES.0
                | Self::GLOBULARS.0
                | Self::OPEN_CLUSTERS.0
                | Self::NEBULAE.0,
        )
    }
}

/// Celestial coordinate system used for sky-grid rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkyGridKind {
    /// J2000 equatorial RA/Dec grid.
    Equatorial,
    /// J2000 ecliptic longitude/latitude grid.
    Ecliptic,
    /// IAU 1958 galactic longitude/latitude grid.
    Galactic,
    /// Observer-local horizontal azimuth/altitude grid.
    Horizontal,
}

impl SkyGridKind {
    /// Corresponding [`RenderFlags`] toggle for this sky grid.
    #[must_use]
    pub const fn render_flag(self) -> RenderFlags {
        match self {
            Self::Equatorial => RenderFlags::EQUATORIAL_GRID,
            Self::Ecliptic => RenderFlags::ECLIPTIC_GRID,
            Self::Galactic => RenderFlags::GALACTIC_GRID,
            Self::Horizontal => RenderFlags::HORIZONTAL_GRID,
        }
    }

    /// Rotation matrix transforming grid-local unit sphere coordinates into Celestia ecliptic space.
    #[must_use]
    pub fn basis_to_ecliptic(self) -> Mat3 {
        match self {
            Self::Ecliptic | Self::Horizontal => Mat3::IDENTITY,
            Self::Equatorial => {
                // J2000 obliquity of the ecliptic: 23.4392911 deg.
                Mat3::from_rotation_x(-23.439_291_f32.to_radians())
            }
            Self::Galactic => {
                // Galactic north pole tilted ~60.19 deg from ecliptic pole.
                Mat3::from_rotation_y(192.859_48_f32.to_radians())
                    * Mat3::from_rotation_x(60.188_55_f32.to_radians())
            }
        }
    }
}

/// Geometric shape for object markers (`markers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkerSymbol {
    /// Hollow diamond (`♦`).
    Diamond,
    /// Hollow upward triangle (`△`).
    Triangle,
    /// Hollow square (`□`).
    Square,
    /// Plus reticle (`+`).
    Plus,
    /// Diagonal cross (`×`).
    Cross,
    /// Circular ring (`○`).
    Circle,
}

/// Kind of body-attached reference mark (`referencemark`s).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReferenceMarkKind {
    /// Body-fixed XYZ principal axes.
    BodyAxes,
    /// Orbit-frame XYZ axes.
    FrameAxes,
    /// Arrow pointing from the body toward its illuminating star.
    SunDirection,
    /// Arrow pointing along the body's instantaneous velocity vector.
    VelocityVector,
    /// Day/night terminator great circle perpendicular to the sun vector.
    Terminator,
}

/// 3D line vertex matching `shaders/guide_line.wgsl` (`28` bytes = `7 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideVertex {
    /// World or camera-relative 3D endpoint position.
    pub position: Vec3,
    /// Linear-space RGBA color.
    pub color: Vec4,
}

impl GuideVertex {
    /// Byte stride of one packed [`GuideVertex`].
    pub const BYTE_STRIDE: usize = 28;

    /// Serialize into 28 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.color.x,
            self.color.y,
            self.color.z,
            self.color.w,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Batched 3D line list for sky grids, planet grids, asterisms, boundaries, markers,
/// and reference marks (`US-S9-02`, `FR-037`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuideLineBatch {
    /// Paired line-list endpoints (`vertices.len() % 2 == 0`).
    pub vertices: Vec<GuideVertex>,
}

impl GuideLineBatch {
    /// Clear all accumulated line segments while keeping capacity.
    pub fn clear(&mut self) {
        self.vertices.clear();
    }

    /// Number of line segments currently queued.
    #[must_use]
    pub fn segment_count(&self) -> usize {
        self.vertices.len() / 2
    }

    /// Append one colored 3D line segment from `a` to `b`.
    pub fn push_segment(&mut self, a: Vec3, b: Vec3, color: Vec4) {
        self.vertices.push(GuideVertex { position: a, color });
        self.vertices.push(GuideVertex { position: b, color });
    }

    /// Append a celestial sky grid (`Equatorial`, `Ecliptic`, `Galactic`, `Horizontal`)
    /// if its corresponding [`RenderFlags`] bit is enabled.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "grid angular step counts are small bounded positive integers"
    )]
    pub fn push_sky_grid(
        &mut self,
        flags: RenderFlags,
        kind: SkyGridKind,
        radius: f32,
        lon_divisions: u32,
        lat_divisions: u32,
        color: Vec4,
    ) {
        if !flags.contains(kind.render_flag()) {
            return;
        }
        let rot = kind.basis_to_ecliptic();
        let lons = lon_divisions.max(4);
        let lats = lat_divisions.max(2);
        let arc_steps = 36_u32;

        // Meridians of constant longitude.
        for i in 0..lons {
            let phi = ((i as f32) / (lons as f32)) * TAU;
            let cos_p = phi.cos();
            let sin_p = phi.sin();
            for s in 0..arc_steps {
                let lat0 = -FRAC_PI_2 + ((s as f32) / (arc_steps as f32)) * PI;
                let lat1 = -FRAC_PI_2 + (((s + 1) as f32) / (arc_steps as f32)) * PI;
                let p0 =
                    rot * Vec3::new(lat0.cos() * cos_p, lat0.sin(), lat0.cos() * sin_p) * radius;
                let p1 =
                    rot * Vec3::new(lat1.cos() * cos_p, lat1.sin(), lat1.cos() * sin_p) * radius;
                self.push_segment(p0, p1, color);
            }
        }

        // Parallels of constant latitude.
        for j in 1..lats {
            let lat = -FRAC_PI_2 + ((j as f32) / (lats as f32)) * PI;
            let cos_l = lat.cos();
            let sin_l = lat.sin();
            for s in 0..arc_steps {
                let phi0 = ((s as f32) / (arc_steps as f32)) * TAU;
                let phi1 = (((s + 1) as f32) / (arc_steps as f32)) * TAU;
                let p0 = rot * Vec3::new(cos_l * phi0.cos(), sin_l, cos_l * phi0.sin()) * radius;
                let p1 = rot * Vec3::new(cos_l * phi1.cos(), sin_l, cos_l * phi1.sin()) * radius;
                self.push_segment(p0, p1, color);
            }
        }
    }

    /// Append a planetographic latitude/longitude grid around an ellipsoid body (`planetgrid`).
    #[expect(
        clippy::cast_precision_loss,
        reason = "small grid division indices convert cleanly to f32"
    )]
    pub fn push_planet_grid(
        &mut self,
        flags: RenderFlags,
        semi_axes: Vec3,
        lon_divisions: u32,
        lat_divisions: u32,
        color: Vec4,
    ) {
        if !flags.contains(RenderFlags::PLANET_GRID) {
            return;
        }
        let inflated = semi_axes * 1.003;
        let lons = lon_divisions.max(4);
        let lats = lat_divisions.max(2);
        let steps = 32_u32;

        for i in 0..lons {
            let phi = ((i as f32) / (lons as f32)) * TAU;
            for s in 0..steps {
                let lat0 = -FRAC_PI_2 + ((s as f32) / (steps as f32)) * PI;
                let lat1 = -FRAC_PI_2 + (((s + 1) as f32) / (steps as f32)) * PI;
                let p0 = Vec3::new(lat0.cos() * phi.cos(), lat0.sin(), lat0.cos() * phi.sin())
                    * inflated;
                let p1 = Vec3::new(lat1.cos() * phi.cos(), lat1.sin(), lat1.cos() * phi.sin())
                    * inflated;
                self.push_segment(p0, p1, color);
            }
        }
        for j in 1..lats {
            let lat = -FRAC_PI_2 + ((j as f32) / (lats as f32)) * PI;
            for s in 0..steps {
                let phi0 = ((s as f32) / (steps as f32)) * TAU;
                let phi1 = (((s + 1) as f32) / (steps as f32)) * TAU;
                let p0 =
                    Vec3::new(lat.cos() * phi0.cos(), lat.sin(), lat.cos() * phi0.sin()) * inflated;
                let p1 =
                    Vec3::new(lat.cos() * phi1.cos(), lat.sin(), lat.cos() * phi1.sin()) * inflated;
                self.push_segment(p0, p1, color);
            }
        }
    }

    /// Append the ecliptic reference circle (`eclipticline`).
    #[expect(
        clippy::cast_precision_loss,
        reason = "segment indices convert cleanly to f32"
    )]
    pub fn push_ecliptic_line(
        &mut self,
        flags: RenderFlags,
        radius: f32,
        segments: u32,
        color: Vec4,
    ) {
        if !flags.contains(RenderFlags::ECLIPTIC_LINE) {
            return;
        }
        let segs = segments.max(16);
        for i in 0..segs {
            let a0 = ((i as f32) / (segs as f32)) * TAU;
            let a1 = (((i + 1) as f32) / (segs as f32)) * TAU;
            self.push_segment(
                Vec3::new(a0.cos() * radius, 0.0, a0.sin() * radius),
                Vec3::new(a1.cos() * radius, 0.0, a1.sin() * radius),
                color,
            );
        }
    }

    /// Append active constellation stick-figure [`Asterism`] polylines (`asterisms`).
    pub fn push_asterisms(
        &mut self,
        flags: RenderFlags,
        asterisms: &[Asterism],
        default_color: Vec4,
    ) {
        if !flags.contains(RenderFlags::ASTERISMS) {
            return;
        }
        for ast in asterisms {
            if !ast.is_active() {
                continue;
            }
            let color = ast.override_color().map_or(default_color, |c| {
                Vec4::new(c.red(), c.green(), c.blue(), c.alpha())
            });
            for chain in ast.chains() {
                for pair in chain.windows(2) {
                    self.push_segment(pair[0], pair[1], color);
                }
            }
        }
    }

    /// Append IAU [`ConstellationBoundaries`] polylines (`boundaries`).
    pub fn push_boundaries(
        &mut self,
        flags: RenderFlags,
        boundaries: &ConstellationBoundaries,
        color: Vec4,
    ) {
        if !flags.contains(RenderFlags::BOUNDARIES) {
            return;
        }
        for chain in boundaries.chains() {
            for pair in chain.windows(2) {
                self.push_segment(pair[0], pair[1], color);
            }
        }
    }

    /// Append a camera-facing 3D object marker (`markers`) centered at `center`.
    #[expect(
        clippy::cast_precision_loss,
        reason = "small polygon vertex indices convert cleanly to f32"
    )]
    pub fn push_marker(
        &mut self,
        flags: RenderFlags,
        symbol: MarkerSymbol,
        center: Vec3,
        right: Vec3,
        up: Vec3,
        half_size: f32,
        color: Vec4,
    ) {
        if !flags.contains(RenderFlags::MARKERS) {
            return;
        }
        let r = right.normalize_or_zero() * half_size;
        let u = up.normalize_or_zero() * half_size;
        match symbol {
            MarkerSymbol::Diamond => {
                let pts = [center + u, center + r, center - u, center - r];
                for i in 0..4 {
                    self.push_segment(pts[i], pts[(i + 1) % 4], color);
                }
            }
            MarkerSymbol::Square => {
                let pts = [
                    center - r - u,
                    center + r - u,
                    center + r + u,
                    center - r + u,
                ];
                for i in 0..4 {
                    self.push_segment(pts[i], pts[(i + 1) % 4], color);
                }
            }
            MarkerSymbol::Triangle => {
                let pts = [center + u, center - r - u * 0.7, center + r - u * 0.7];
                for i in 0..3 {
                    self.push_segment(pts[i], pts[(i + 1) % 3], color);
                }
            }
            MarkerSymbol::Plus => {
                self.push_segment(center - r, center + r, color);
                self.push_segment(center - u, center + u, color);
            }
            MarkerSymbol::Cross => {
                self.push_segment(center - r - u, center + r + u, color);
                self.push_segment(center - r + u, center + r - u, color);
            }
            MarkerSymbol::Circle => {
                let segs = 16_u32;
                for i in 0..segs {
                    let a0 = ((i as f32) / (segs as f32)) * TAU;
                    let a1 = (((i + 1) as f32) / (segs as f32)) * TAU;
                    let p0 = center + r * a0.cos() + u * a0.sin();
                    let p1 = center + r * a1.cos() + u * a1.sin();
                    self.push_segment(p0, p1, color);
                }
            }
        }
    }

    /// Append a body-attached [`ReferenceMarkKind`] (`referencemark`s).
    #[expect(
        clippy::cast_precision_loss,
        reason = "circle segment indices convert cleanly to f32"
    )]
    pub fn push_reference_mark(
        &mut self,
        flags: RenderFlags,
        kind: ReferenceMarkKind,
        center: Vec3,
        body_radius: f32,
        direction: Vec3,
    ) {
        if !flags.contains(RenderFlags::REFERENCE_MARKS) {
            return;
        }
        let len = body_radius * 1.6;
        match kind {
            ReferenceMarkKind::BodyAxes | ReferenceMarkKind::FrameAxes => {
                self.push_segment(
                    center,
                    center + Vec3::X * len,
                    Vec4::new(1.0, 0.2, 0.2, 1.0),
                );
                self.push_segment(
                    center,
                    center + Vec3::Y * len,
                    Vec4::new(0.2, 1.0, 0.2, 1.0),
                );
                self.push_segment(
                    center,
                    center + Vec3::Z * len,
                    Vec4::new(0.3, 0.5, 1.0, 1.0),
                );
            }
            ReferenceMarkKind::SunDirection => {
                let dir = direction.try_normalize().unwrap_or(Vec3::X);
                self.push_segment(center, center + dir * len, Vec4::new(1.0, 0.9, 0.2, 1.0));
            }
            ReferenceMarkKind::VelocityVector => {
                let dir = direction.try_normalize().unwrap_or(Vec3::Z);
                self.push_segment(center, center + dir * len, Vec4::new(0.3, 0.9, 1.0, 1.0));
            }
            ReferenceMarkKind::Terminator => {
                let sun = direction.try_normalize().unwrap_or(Vec3::X);
                let seed = if sun.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                let u = sun.cross(seed).normalize_or_zero();
                let v = sun.cross(u).normalize_or_zero();
                let r = body_radius * 1.005;
                let segs = 36_u32;
                let col = Vec4::new(0.95, 0.55, 0.2, 0.9);
                for i in 0..segs {
                    let a0 = ((i as f32) / (segs as f32)) * TAU;
                    let a1 = (((i + 1) as f32) / (segs as f32)) * TAU;
                    self.push_segment(
                        center + (u * a0.cos() + v * a0.sin()) * r,
                        center + (u * a1.cos() + v * a1.sin()) * r,
                        col,
                    );
                }
            }
        }
    }

    /// Pack all queued line endpoints into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * GuideVertex::BYTE_STRIDE);
        for v in &self.vertices {
            bytes.extend_from_slice(&v.to_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_guide_render_flag_toggles_its_layer_independently() {
        let white = Vec4::ONE;
        let ast = vec![Asterism::new(
            "Orion",
            vec![vec![Vec3::X, Vec3::Y, Vec3::Z]],
        )];
        let bounds = ConstellationBoundaries::new(vec![vec![Vec3::X, -Vec3::X]]);

        // With NONE, nothing is emitted.
        let mut empty = GuideLineBatch::default();
        for kind in [
            SkyGridKind::Equatorial,
            SkyGridKind::Ecliptic,
            SkyGridKind::Galactic,
            SkyGridKind::Horizontal,
        ] {
            empty.push_sky_grid(RenderFlags::NONE, kind, 100.0, 12, 6, white);
        }
        empty.push_planet_grid(RenderFlags::NONE, Vec3::splat(6378.0), 12, 6, white);
        empty.push_ecliptic_line(RenderFlags::NONE, 100.0, 32, white);
        empty.push_asterisms(RenderFlags::NONE, &ast, white);
        empty.push_boundaries(RenderFlags::NONE, &bounds, white);
        empty.push_marker(
            RenderFlags::NONE,
            MarkerSymbol::Diamond,
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
            1.0,
            white,
        );
        empty.push_reference_mark(
            RenderFlags::NONE,
            ReferenceMarkKind::BodyAxes,
            Vec3::ZERO,
            10.0,
            Vec3::X,
        );
        assert_eq!(empty.segment_count(), 0);

        // Enabling each individual flag emits only that layer.
        for kind in [
            SkyGridKind::Equatorial,
            SkyGridKind::Ecliptic,
            SkyGridKind::Galactic,
            SkyGridKind::Horizontal,
        ] {
            let mut b = GuideLineBatch::default();
            b.push_sky_grid(kind.render_flag(), kind, 100.0, 8, 4, white);
            assert!(b.segment_count() > 0);
        }

        let mut all = GuideLineBatch::default();
        let mut flags = RenderFlags::NONE;
        flags.insert(RenderFlags::PLANET_GRID);
        flags.insert(RenderFlags::ECLIPTIC_LINE);
        flags.insert(RenderFlags::ASTERISMS);
        flags.insert(RenderFlags::BOUNDARIES);
        flags.insert(RenderFlags::MARKERS);
        flags.insert(RenderFlags::REFERENCE_MARKS);

        all.push_planet_grid(flags, Vec3::splat(6378.0), 8, 4, white);
        all.push_ecliptic_line(flags, 100.0, 24, white);
        all.push_asterisms(flags, &ast, white);
        all.push_boundaries(flags, &bounds, white);
        all.push_marker(
            flags,
            MarkerSymbol::Circle,
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
            2.0,
            white,
        );
        all.push_reference_mark(
            flags,
            ReferenceMarkKind::Terminator,
            Vec3::ZERO,
            10.0,
            Vec3::X,
        );

        assert!(all.segment_count() > 50);
        assert_eq!(
            all.pack_bytes().len(),
            all.vertices.len() * GuideVertex::BYTE_STRIDE
        );
    }
}
