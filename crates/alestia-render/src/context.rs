//! Material binding and pipeline state tracking (`FR-032`, `FR-036`, `US-S7-03`).
//!
//! Direct Rust port of Celestia v1.7.0 `src/celengine/rendcontext.{h,cpp}` and
//! `test/unit/rendcontext_test.cpp`, ensuring authored sRGB CMOD materials decode
//! exactly once while already-linear SSC overrides are preserved untouched.

use alestia_model::{
    BlendMode, CmodColor, CmodMaterial, PrimitiveGroupType, VertexAttributeSemantic,
    VertexDescription,
};
use glam::{Quat, Vec3};

use crate::color_space::{MaterialColorSpace, srgb_to_linear};

/// Active rendering pass for a [`RenderContext`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RenderPass {
    /// Main illuminated geometry pass.
    #[default]
    Primary,
    /// Emissive-only additive pass.
    Emissive,
}

/// Resolved pipeline input flags derived from a CMOD [`VertexDescription`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent vertex-attribute enable flags for CMOD pipeline keys"
)]
pub struct PipelineState {
    /// Vertex buffer supplies surface normals.
    pub use_normals: bool,
    /// Vertex buffer supplies per-vertex color attributes (`color0`).
    pub use_colors: bool,
    /// Vertex buffer supplies primary texture coordinates (`texcoord0`).
    pub use_tex_coords: bool,
    /// Vertex buffer supplies per-vertex point sizes (`pointsize`).
    pub use_point_size: bool,
    /// Static point size is active for `points` / `sprites` without `pointsize`.
    pub use_static_point_size: bool,
    /// Active primitive topology.
    pub primitive_type: PrimitiveGroupType,
}

impl Default for PipelineState {
    fn default() -> Self {
        Self {
            use_normals: true,
            use_colors: false,
            use_tex_coords: true,
            use_point_size: false,
            use_static_point_size: false,
            primitive_type: PrimitiveGroupType::TriList,
        }
    }
}

/// Active material state resolved into the renderer's working color space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedMaterial {
    /// Working-space diffuse RGB color.
    pub diffuse: CmodColor,
    /// Working-space specular RGB color.
    pub specular: CmodColor,
    /// Working-space emissive RGB color.
    pub emissive: CmodColor,
    /// Specular exponent.
    pub specular_power: f32,
    /// Opacity in `[0.0, 1.0]`.
    pub opacity: f32,
    /// Alpha blend mode.
    pub blend: BlendMode,
}

impl Default for ResolvedMaterial {
    fn default() -> Self {
        Self {
            diffuse: CmodColor::BLACK,
            specular: CmodColor::BLACK,
            emissive: CmodColor::BLACK,
            specular_power: 1.0,
            opacity: 1.0,
            blend: BlendMode::Normal,
        }
    }
}

/// Stateful material & pipeline-binding context matching Celestia's `RenderContext`.
#[derive(Clone, Debug)]
pub struct RenderContext {
    srgb_rendering: bool,
    material: CmodMaterial,
    material_color_space: MaterialColorSpace,
    resolved: ResolvedMaterial,
    locked: bool,
    render_pass: RenderPass,
    point_scale: f32,
    camera_orientation: Quat,
    pipeline_state: PipelineState,
}

impl RenderContext {
    /// Create a new render context with the specified linear-HDR/sRGB mode.
    #[must_use]
    pub fn new(srgb_rendering: bool) -> Self {
        Self {
            srgb_rendering,
            material: CmodMaterial::default(),
            material_color_space: MaterialColorSpace::Srgb,
            resolved: ResolvedMaterial::default(),
            locked: false,
            render_pass: RenderPass::Primary,
            point_scale: 1.0,
            camera_orientation: Quat::IDENTITY,
            pipeline_state: PipelineState::default(),
        }
    }

    /// Return whether linear-light sRGB rendering is enabled on this context.
    #[must_use]
    pub const fn srgb_rendering(&self) -> bool {
        self.srgb_rendering
    }

    /// Enable or disable linear-light sRGB rendering and re-resolve the active material.
    pub fn set_srgb_rendering(&mut self, enabled: bool) {
        self.srgb_rendering = enabled;
        self.resolved = self.resolve_material(&self.material, self.material_color_space);
    }

    /// Borrow the currently bound raw [`CmodMaterial`].
    #[must_use]
    pub const fn material(&self) -> &CmodMaterial {
        &self.material
    }

    /// Return the color space declared for the currently bound material.
    #[must_use]
    pub const fn material_color_space(&self) -> MaterialColorSpace {
        self.material_color_space
    }

    /// Return the working-space resolved material colors and blend parameters.
    #[must_use]
    pub const fn resolved_material(&self) -> ResolvedMaterial {
        self.resolved
    }

    /// Bind a new material with its declared [`MaterialColorSpace`].
    ///
    /// When the context is [`lock`](Self::lock)ed (e.g., during SSC texture override
    /// rendering), subsequent `set_material` calls are ignored so mesh materials do
    /// not overwrite the locked override.
    pub fn set_material(&mut self, material: &CmodMaterial, color_space: MaterialColorSpace) {
        if self.locked {
            return;
        }
        self.material = material.clone();
        self.material_color_space = color_space;
        self.resolved = self.resolve_material(material, color_space);
    }

    /// Lock the active material against subsequent [`set_material`](Self::set_material) updates.
    pub const fn lock(&mut self) {
        self.locked = true;
    }

    /// Unlock the active material.
    pub const fn unlock(&mut self) {
        self.locked = false;
    }

    /// Return whether material updates are currently locked.
    #[must_use]
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Return the current [`RenderPass`].
    #[must_use]
    pub const fn render_pass(&self) -> RenderPass {
        self.render_pass
    }

    /// Select the active [`RenderPass`].
    pub const fn set_render_pass(&mut self, pass: RenderPass) {
        self.render_pass = pass;
    }

    /// Return the DPI / point-sprite scale factor.
    #[must_use]
    pub const fn point_scale(&self) -> f32 {
        self.point_scale
    }

    /// Set the DPI / point-sprite scale factor.
    pub const fn set_point_scale(&mut self, scale: f32) {
        self.point_scale = scale;
    }

    /// Return the camera orientation used for billboard/sprite expansion.
    #[must_use]
    pub const fn camera_orientation(&self) -> Quat {
        self.camera_orientation
    }

    /// Set the camera orientation used for billboard/sprite expansion.
    pub const fn set_camera_orientation(&mut self, orientation: Quat) {
        self.camera_orientation = orientation;
    }

    /// Return the current shader [`PipelineState`].
    #[must_use]
    pub const fn pipeline_state(&self) -> PipelineState {
        self.pipeline_state
    }

    /// Convert a [`CmodColor`] using the context's active `srgb_rendering` and
    /// `material_color_space` settings (matching `RenderContext::convertMaterialColor`).
    #[must_use]
    pub fn convert_material_color(&self, color: CmodColor) -> CmodColor {
        if self.srgb_rendering && self.material_color_space == MaterialColorSpace::Srgb {
            let lin = srgb_to_linear(Vec3::new(color.r, color.g, color.b));
            CmodColor::new(lin.x, lin.y, lin.z)
        } else {
            color
        }
    }

    /// Update vertex-attribute pipeline flags from `desc` and `prim_type`, then
    /// re-resolve the active material without violating [`is_locked`](Self::is_locked).
    pub fn update_shader(&mut self, desc: &VertexDescription, prim_type: PrimitiveGroupType) {
        let has_normals = desc.find(VertexAttributeSemantic::Normal).is_some();
        let has_colors = desc.find(VertexAttributeSemantic::Color0).is_some();
        let has_tex_coords = desc.find(VertexAttributeSemantic::Texture0).is_some();
        let has_point_size = desc.find(VertexAttributeSemantic::PointSize).is_some();
        let is_point_prim = matches!(
            prim_type,
            PrimitiveGroupType::PointList | PrimitiveGroupType::SpriteList
        );

        self.pipeline_state = PipelineState {
            use_normals: has_normals,
            use_colors: has_colors,
            use_tex_coords: has_tex_coords,
            use_point_size: has_point_size,
            use_static_point_size: is_point_prim && !has_point_size,
            primitive_type: prim_type,
        };
        // Re-apply resolved material preserving the locked material & its original color space.
        self.resolved = self.resolve_material(&self.material, self.material_color_space);
    }

    fn resolve_material(
        &self,
        material: &CmodMaterial,
        color_space: MaterialColorSpace,
    ) -> ResolvedMaterial {
        let convert = |c: CmodColor| -> CmodColor {
            if self.srgb_rendering && color_space == MaterialColorSpace::Srgb {
                let lin = srgb_to_linear(Vec3::new(c.r, c.g, c.b));
                CmodColor::new(lin.x, lin.y, lin.z)
            } else {
                c
            }
        };
        ResolvedMaterial {
            diffuse: convert(material.diffuse),
            specular: convert(material.specular),
            emissive: convert(material.emissive),
            specular_power: material.specular_power,
            opacity: material.opacity,
            blend: material.blend,
        }
    }
}

#[cfg(test)]
mod tests {
    use alestia_model::VertexAttributeFormat;

    use super::*;

    fn linearize_cmod(r: f32, g: f32, b: f32) -> CmodColor {
        let lin = srgb_to_linear(Vec3::new(r, g, b));
        CmodColor::new(lin.x, lin.y, lin.z)
    }

    /// Direct port of `rendcontext_test.cpp`:
    /// "SSC texture overrides retain already-linear material colors"
    #[test]
    fn ssc_texture_overrides_retain_already_linear_material_colors() {
        let mut context = RenderContext::new(true);
        let material = CmodMaterial {
            diffuse: linearize_cmod(0.8, 0.6, 0.4),
            specular: linearize_cmod(0.3, 0.2, 0.1),
            opacity: 0.37,
            ..CmodMaterial::default()
        };

        context.set_material(&material, MaterialColorSpace::Linear);
        assert_eq!(context.resolved_material().diffuse, material.diffuse);
        assert_eq!(context.resolved_material().specular, material.specular);
        assert_eq!(context.resolved_material().opacity, material.opacity);

        context.lock();
        let mesh_material = CmodMaterial {
            diffuse: CmodColor::new(0.1, 0.2, 0.3),
            ..CmodMaterial::default()
        };
        context.set_material(&mesh_material, MaterialColorSpace::Srgb);
        context.update_shader(&VertexDescription::default(), PrimitiveGroupType::TriList);

        assert_eq!(context.material(), &material);
        assert_eq!(context.resolved_material().diffuse, material.diffuse);
        assert_eq!(context.resolved_material().specular, material.specular);
    }

    /// Direct port of `rendcontext_test.cpp`:
    /// "Authored CMOD colors decode once after a linear override"
    #[test]
    fn authored_cmod_colors_decode_once_after_a_linear_override() {
        let mut context = RenderContext::new(true);
        let material = CmodMaterial {
            diffuse: CmodColor::new(0.8, 0.6, 0.02),
            specular: CmodColor::new(0.3, 0.2, 0.1),
            emissive: CmodColor::new(0.1, 0.02, 0.01),
            opacity: 0.37,
            ..CmodMaterial::default()
        };

        context.set_material(&material, MaterialColorSpace::Linear);
        context.set_material(&material, MaterialColorSpace::Srgb);

        let resolved = context.resolved_material();
        assert!((resolved.diffuse.r - 0.603_827).abs() < 1.0e-5);
        assert!((resolved.diffuse.g - 0.318_547).abs() < 1.0e-5);
        assert!((resolved.diffuse.b - 0.001_547_99).abs() < 1.0e-6);
        assert!((resolved.specular.r - 0.073_239).abs() < 1.0e-5);
        assert!((resolved.emissive.g - 0.001_547_99).abs() < 1.0e-6);
        assert_eq!(resolved.opacity, material.opacity);
    }

    /// Direct port of `rendcontext_test.cpp`:
    /// "Legacy material colors are unchanged for either source color space"
    #[test]
    fn legacy_material_colors_are_unchanged_for_either_source_color_space() {
        let mut context = RenderContext::new(false);
        let material = CmodMaterial {
            diffuse: CmodColor::new(0.8, 0.6, 0.02),
            specular: CmodColor::new(0.3, 0.2, 0.1),
            emissive: CmodColor::new(0.1, 0.02, 0.01),
            ..CmodMaterial::default()
        };

        for color_space in [MaterialColorSpace::Srgb, MaterialColorSpace::Linear] {
            context.set_material(&material, color_space);
            let resolved = context.resolved_material();
            assert_eq!(resolved.diffuse, material.diffuse);
            assert_eq!(resolved.specular, material.specular);
            assert_eq!(resolved.emissive, material.emissive);
        }
    }

    #[test]
    fn update_shader_tracks_vertex_semantics_and_static_point_size() {
        let mut context = RenderContext::new(true);
        let desc = VertexDescription::new(&[
            (
                VertexAttributeSemantic::Position,
                VertexAttributeFormat::Float3,
            ),
            (
                VertexAttributeSemantic::Color0,
                VertexAttributeFormat::UByte4,
            ),
        ]);
        context.update_shader(&desc, PrimitiveGroupType::SpriteList);
        let state = context.pipeline_state();
        assert!(!state.use_normals);
        assert!(state.use_colors);
        assert!(!state.use_tex_coords);
        assert!(!state.use_point_size);
        assert!(state.use_static_point_size);
        assert_eq!(state.primitive_type, PrimitiveGroupType::SpriteList);
    }
}
