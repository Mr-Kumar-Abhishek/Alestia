//! CMOD/3DS GPU mesh preparation (`#2784`), procedural comet ion/dust tails, and
//! tidal distortion meshes (`FR-036`, `US-S8-05`).
//!
//! Converts [`alestia_model::CmodModel`] meshes (including `.3ds`-converted models)
//! into normalized GPU triangle submeshes with materials routed through [`RenderContext`]
//! so authored sRGB colors decode once in linear-HDR mode without washed-out artifacts,
//! and generates procedural parabolic comet tail & tidal distortion geometry matching
//! upstream `shaders/comet_*.glsl` and `shaders/tidal_*.glsl`.

use std::f32::consts::TAU;

use alestia_model::{
    CmodMaterial, CmodMesh, CmodModel, PrimitiveGroupType, VertexAttribute, VertexAttributeFormat,
    VertexAttributeSemantic,
};
use glam::{Vec2, Vec3, Vec4};

use crate::color_space::MaterialColorSpace;
use crate::context::{RenderContext, ResolvedMaterial};

/// Unified GPU vertex for CMOD/3DS spacecraft and asteroid meshes (`48` bytes = `12 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CmodGpuVertex {
    /// Local model-space position.
    pub position: Vec3,
    /// Unit surface normal.
    pub normal: Vec3,
    /// Primary texture coordinates (`texcoord0`).
    pub uv: Vec2,
    /// Per-vertex linear RGBA color (`color0`, defaults to white).
    pub color: Vec4,
}

impl CmodGpuVertex {
    /// Byte stride of one packed [`CmodGpuVertex`].
    pub const BYTE_STRIDE: usize = 48;

    /// Serialize into 48 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.normal.x,
            self.normal.y,
            self.normal.z,
            self.uv.x,
            self.uv.y,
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

/// Prepared indexed GPU submesh extracted from a [`CmodModel`] with `#2784`-safe material.
#[derive(Clone, Debug, PartialEq)]
pub struct CmodGpuSubmesh {
    /// Packed GPU vertices for the source mesh.
    pub vertices: Vec<CmodGpuVertex>,
    /// Expanded triangle-list indices (`indices.len() % 3 == 0`).
    pub indices: Vec<u32>,
    /// Working-space resolved material produced by [`RenderContext`].
    pub material: ResolvedMaterial,
    /// Optional diffuse texture asset path from the source [`CmodMaterial`].
    pub diffuse_texture: Option<String>,
}

impl CmodGpuSubmesh {
    /// Pack all vertices into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * CmodGpuVertex::BYTE_STRIDE);
        for v in &self.vertices {
            bytes.extend_from_slice(&v.to_bytes());
        }
        bytes
    }

    /// Pack all triangle indices into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_index_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.indices.len() * 4);
        for &idx in &self.indices {
            bytes.extend_from_slice(&idx.to_le_bytes());
        }
        bytes
    }
}

/// Extract indexed GPU triangle submeshes from a [`CmodModel`], resolving each group's
/// material through `ctx` so authored sRGB colors decode once and locked/linear overrides
/// are preserved (`#2784`, `FR-036`).
#[must_use]
pub fn prepare_cmod_model(
    model: &CmodModel,
    ctx: &mut RenderContext,
    color_space: MaterialColorSpace,
) -> Vec<CmodGpuSubmesh> {
    let default_mat = CmodMaterial::default();
    let mut submeshes = Vec::new();

    for mesh in &model.meshes {
        let vertices = unpack_cmod_vertices(mesh);
        if vertices.is_empty() {
            continue;
        }
        let max_v = vertices.len();

        for group in &mesh.groups {
            let tri_indices = expand_to_triangle_list(group.prim, &group.indices, max_v);
            if tri_indices.is_empty() {
                continue;
            }
            let mat = model
                .materials
                .get(group.material_index as usize)
                .unwrap_or(&default_mat);
            ctx.set_material(mat, color_space);
            ctx.update_shader(&mesh.vertex_desc, group.prim);

            submeshes.push(CmodGpuSubmesh {
                vertices: vertices.clone(),
                indices: tri_indices,
                material: ctx.resolved_material(),
                diffuse_texture: mat
                    .map(alestia_model::TextureSemantic::DiffuseMap)
                    .map(str::to_owned),
            });
        }
    }

    submeshes
}

fn unpack_cmod_vertices(mesh: &CmodMesh) -> Vec<CmodGpuVertex> {
    let stride = mesh.vertex_desc.stride_words();
    if stride == 0 {
        return Vec::new();
    }
    let available = mesh.vertex_data.len() / stride;
    let count = (mesh.vertex_count as usize).min(available);

    let pos_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Position);
    let norm_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Normal);
    let uv_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Texture0);
    let color_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Color0);

    let mut out = Vec::with_capacity(count);
    for v_idx in 0..count {
        let base = v_idx * stride;
        let position = pos_attr.map_or(Vec3::ZERO, |a| read_vec3(&mesh.vertex_data, base, a));
        let normal = norm_attr
            .map_or(Vec3::Y, |a| read_vec3(&mesh.vertex_data, base, a))
            .try_normalize()
            .unwrap_or(Vec3::Y);
        let uv = uv_attr.map_or(Vec2::ZERO, |a| read_vec2(&mesh.vertex_data, base, a));
        let color = color_attr.map_or(Vec4::ONE, |a| read_color4(&mesh.vertex_data, base, a));
        out.push(CmodGpuVertex {
            position,
            normal,
            uv,
            color,
        });
    }
    out
}

fn read_vec3(words: &[u32], base: usize, attr: VertexAttribute) -> Vec3 {
    let o = base + attr.offset_words;
    match attr.format {
        VertexAttributeFormat::Float3 | VertexAttributeFormat::Float4 if o + 2 < words.len() => {
            Vec3::new(
                f32::from_bits(words[o]),
                f32::from_bits(words[o + 1]),
                f32::from_bits(words[o + 2]),
            )
        }
        VertexAttributeFormat::Float2 if o + 1 < words.len() => {
            Vec3::new(f32::from_bits(words[o]), f32::from_bits(words[o + 1]), 0.0)
        }
        _ => Vec3::ZERO,
    }
}

fn read_vec2(words: &[u32], base: usize, attr: VertexAttribute) -> Vec2 {
    let o = base + attr.offset_words;
    match attr.format {
        VertexAttributeFormat::Float2
        | VertexAttributeFormat::Float3
        | VertexAttributeFormat::Float4
            if o + 1 < words.len() =>
        {
            Vec2::new(f32::from_bits(words[o]), f32::from_bits(words[o + 1]))
        }
        _ => Vec2::ZERO,
    }
}

fn read_color4(words: &[u32], base: usize, attr: VertexAttribute) -> Vec4 {
    let o = base + attr.offset_words;
    match attr.format {
        VertexAttributeFormat::UByte4 if o < words.len() => {
            let b = words[o].to_le_bytes();
            Vec4::new(
                f32::from(b[0]) / 255.0,
                f32::from(b[1]) / 255.0,
                f32::from(b[2]) / 255.0,
                f32::from(b[3]) / 255.0,
            )
        }
        VertexAttributeFormat::Float3 if o + 2 < words.len() => Vec4::new(
            f32::from_bits(words[o]),
            f32::from_bits(words[o + 1]),
            f32::from_bits(words[o + 2]),
            1.0,
        ),
        VertexAttributeFormat::Float4 if o + 3 < words.len() => Vec4::new(
            f32::from_bits(words[o]),
            f32::from_bits(words[o + 1]),
            f32::from_bits(words[o + 2]),
            f32::from_bits(words[o + 3]),
        ),
        _ => Vec4::ONE,
    }
}

fn expand_to_triangle_list(
    prim: PrimitiveGroupType,
    indices: &[u32],
    vertex_count: usize,
) -> Vec<u32> {
    let valid = |idx: u32| (idx as usize) < vertex_count;
    let mut out = Vec::new();
    match prim {
        PrimitiveGroupType::TriList => {
            let (tris, _) = indices.as_chunks::<3>();
            for tri in tris {
                if valid(tri[0]) && valid(tri[1]) && valid(tri[2]) {
                    out.extend_from_slice(tri);
                }
            }
        }
        PrimitiveGroupType::TriStrip => {
            for i in 0..indices.len().saturating_sub(2) {
                let (a, b, c) = if i % 2 == 0 {
                    (indices[i], indices[i + 1], indices[i + 2])
                } else {
                    (indices[i + 1], indices[i], indices[i + 2])
                };
                if a != b && b != c && a != c && valid(a) && valid(b) && valid(c) {
                    out.extend_from_slice(&[a, b, c]);
                }
            }
        }
        PrimitiveGroupType::TriFan => {
            if let Some(&pivot) = indices.first()
                && valid(pivot)
            {
                for pair in indices.get(1..).unwrap_or(&[]).windows(2) {
                    let (b, c) = (pair[0], pair[1]);
                    if valid(b) && valid(c) {
                        out.extend_from_slice(&[pivot, b, c]);
                    }
                }
            }
        }
        PrimitiveGroupType::LineList
        | PrimitiveGroupType::LineStrip
        | PrimitiveGroupType::PointList
        | PrimitiveGroupType::SpriteList => {}
    }
    out
}

/// Vertex for procedural comet ion/dust tails matching `shaders/comet.wgsl` (`28` bytes = `7 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CometTailVertex {
    /// Tail surface position relative to comet nucleus.
    pub position: Vec3,
    /// Outward surface normal used for limb fade `abs(dot(view_dir, normal))`.
    pub normal: Vec3,
    /// Axial tail brightness falloff in `[0.0, 1.0]`.
    pub brightness: f32,
}

impl CometTailVertex {
    /// Byte stride of one packed [`CometTailVertex`].
    pub const BYTE_STRIDE: usize = 28;

    /// Serialize into 28 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.normal.x,
            self.normal.y,
            self.normal.z,
            self.brightness,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Procedural parabolic comet tail shell (ion or curved dust tail) (`FR-036`, `US-S8-05`).
#[derive(Clone, Debug, PartialEq)]
pub struct CometTailGeometry {
    /// Tail surface vertices.
    pub vertices: Vec<CometTailVertex>,
    /// Triangle index buffer.
    pub indices: Vec<u32>,
    /// Linear RGB tint color (blue-cyan for ion tail, warm cream for dust tail).
    pub color: Vec3,
}

impl CometTailGeometry {
    /// Generate a parabolic comet tail oriented opposite `sun_direction`.
    ///
    /// `dust_bend` curves the tail toward `orbit_backward` (use `0.0` for a straight ion tail).
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        clippy::cast_precision_loss,
        reason = "procedural comet tail takes explicit physical geometry and tessellation counts"
    )]
    pub fn generate(
        sun_direction: Vec3,
        orbit_backward: Vec3,
        coma_radius: f32,
        tail_length: f32,
        dust_bend: f32,
        color: Vec3,
        radial_segments: u32,
        length_segments: u32,
    ) -> Self {
        let r_segs = radial_segments.max(8);
        let l_segs = length_segments.max(4);
        let axis = (-sun_direction).try_normalize().unwrap_or(Vec3::Z);
        let up_seed = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let tangent = axis.cross(up_seed).normalize_or_zero();
        let bitangent = axis.cross(tangent).normalize_or_zero();
        let bend_dir = orbit_backward.try_normalize().unwrap_or(tangent);

        let r0 = coma_radius.abs().max(1.0e-4);
        let len = tail_length.abs().max(r0 * 2.0);

        let mut vertices = Vec::with_capacity(((r_segs + 1) * (l_segs + 1)) as usize);
        for li in 0..=l_segs {
            let t = (li as f32) / (l_segs as f32);
            // Parabolic widening from coma head toward tail end.
            let radius = r0 * (1.0 + 4.0 * t.sqrt());
            let center = axis * (t * len) + bend_dir * (dust_bend * t * t * len);
            // Brightness falls off smoothly toward the tail tip.
            let brightness = (1.0 - t).powi(2);

            for ri in 0..=r_segs {
                let angle = ((ri as f32) / (r_segs as f32)) * TAU;
                let radial = tangent * angle.cos() + bitangent * angle.sin();
                let pos = center + radial * radius;
                let normal = radial.normalize_or_zero();
                vertices.push(CometTailVertex {
                    position: pos,
                    normal,
                    brightness,
                });
            }
        }

        let mut indices = Vec::with_capacity((r_segs * l_segs * 6) as usize);
        let stride = r_segs + 1;
        for li in 0..l_segs {
            for ri in 0..r_segs {
                let i0 = li * stride + ri;
                let i1 = i0 + 1;
                let i2 = i0 + stride;
                let i3 = i2 + 1;
                indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
            }
        }

        Self {
            vertices,
            indices,
            color,
        }
    }

    /// Evaluate the upstream `comet_vert.glsl` / `comet_frag.glsl` shade factor for a vertex.
    #[must_use]
    pub fn evaluate_shade(vertex: &CometTailVertex, view_dir: Vec3, fade_factor: f32) -> f32 {
        (view_dir.normalize_or_zero().dot(vertex.normal) * vertex.brightness * fade_factor).abs()
    }

    /// Pack all vertices into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * CometTailVertex::BYTE_STRIDE);
        for v in &self.vertices {
            bytes.extend_from_slice(&v.to_bytes());
        }
        bytes
    }
}

/// Vertex for tidal distortion / Roche-lobe sprite meshes matching `shaders/tidal.wgsl`
/// (`24` bytes = `6 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TidalVertex {
    /// Local unit-scale vertex position.
    pub position: Vec3,
    /// Texture coordinates `(u, v)` packed with palette lookup `color_index` in `z`.
    pub uv_and_color_index: Vec3,
}

impl TidalVertex {
    /// Byte stride of one packed [`TidalVertex`].
    pub const BYTE_STRIDE: usize = 24;

    /// Serialize into 24 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.uv_and_color_index.x,
            self.uv_and_color_index.y,
            self.uv_and_color_index.z,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Tidal distortion / Roche-lobe plume mesh matching `shaders/tidal_{vert,frag}.glsl`.
#[derive(Clone, Debug, PartialEq)]
pub struct TidalDistortionMesh {
    /// Interleaved tidal vertices.
    pub vertices: Vec<TidalVertex>,
    /// Triangle indices.
    pub indices: Vec<u32>,
}

impl TidalDistortionMesh {
    /// Generate a Roche-lobe / tidal-bulge stretched shell oriented along `companion_dir`
    /// with axial stretch factor `elongation >= 1.0`.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "tessellation indices convert accurately to f32 angles"
    )]
    pub fn generate(companion_dir: Vec3, elongation: f32, slices: u32, stacks: u32) -> Self {
        let seg_u = slices.max(8);
        let seg_v = stacks.max(6);
        let stretch = elongation.max(1.0);
        let axis = companion_dir.try_normalize().unwrap_or(Vec3::X);
        let up_seed = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
        let t1 = axis.cross(up_seed).normalize_or_zero();
        let t2 = axis.cross(t1).normalize_or_zero();

        let mut vertices = Vec::with_capacity(((seg_u + 1) * (seg_v + 1)) as usize);
        for iv in 0..=seg_v {
            let v = (iv as f32) / (seg_v as f32);
            let phi = v * std::f32::consts::PI;
            let cos_p = phi.cos();
            let sin_p = phi.sin();
            // Asymmetric tidal bulge tapering slightly toward the L1 Lagrangian point (+axis).
            let lobe = if cos_p > 0.0 {
                1.0 + (stretch - 1.0) * cos_p * cos_p
            } else {
                1.0 + 0.35 * (stretch - 1.0) * cos_p * cos_p
            };
            let color_index = (0.5 * (cos_p + 1.0)).clamp(0.0, 1.0);

            for iu in 0..=seg_u {
                let u = (iu as f32) / (seg_u as f32);
                let theta = u * TAU;
                let pos = axis * (cos_p * lobe) + (t1 * theta.cos() + t2 * theta.sin()) * sin_p;
                vertices.push(TidalVertex {
                    position: pos,
                    uv_and_color_index: Vec3::new(u, v, color_index),
                });
            }
        }

        let mut indices = Vec::with_capacity((seg_u * seg_v * 6) as usize);
        let stride = seg_u + 1;
        for iv in 0..seg_v {
            for iu in 0..seg_u {
                let i0 = iv * stride + iu;
                let i1 = i0 + 1;
                let i2 = i0 + stride;
                let i3 = i2 + 1;
                indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
            }
        }

        Self { vertices, indices }
    }

    /// Pack all vertices into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * TidalVertex::BYTE_STRIDE);
        for v in &self.vertices {
            bytes.extend_from_slice(&v.to_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use alestia_model::{CmodColor, load_cmod_ascii};

    use super::*;

    #[test]
    fn cmod_model_preparation_decodes_authored_srgb_materials_once_regression_2784()
    -> Result<(), String> {
        let ascii = "\
#celmodel__ascii

material
diffuse 0.8 0.6 0.02
specular 0.3 0.2 0.1
specpower 32
opacity 0.9
end_material

mesh
vertexdesc
position f3
normal f3
texcoord0 f2
end_vertexdesc
vertices 4
0 0 0 0 0 1 0 0
1 0 0 0 0 1 1 0
0 1 0 0 0 1 0 1
1 1 0 0 0 1 1 1
tristrip 0 4
0 1 2 3
end_mesh
";
        let model = load_cmod_ascii(ascii).map_err(|e| e.to_string())?;
        let mut ctx = RenderContext::new(true);
        let submeshes = prepare_cmod_model(&model, &mut ctx, MaterialColorSpace::Srgb);
        assert_eq!(submeshes.len(), 1);
        let sub = &submeshes[0];
        assert_eq!(sub.vertices.len(), 4);
        assert_eq!(sub.indices.len(), 6); // 4-vertex tristrip => 2 triangles
        assert_eq!(
            sub.pack_vertex_bytes().len(),
            4 * CmodGpuVertex::BYTE_STRIDE
        );

        // Authored sRGB (0.8, 0.6, 0.02) decoded once into linear HDR (not washed out).
        assert!((sub.material.diffuse.r - 0.603_827).abs() < 1.0e-4);
        assert!((sub.material.diffuse.g - 0.318_547).abs() < 1.0e-4);
        assert!((sub.material.diffuse.b - 0.001_547_99).abs() < 1.0e-5);

        // Locked linear override stays untouched.
        let mut locked_ctx = RenderContext::new(true);
        let override_mat = CmodMaterial {
            diffuse: CmodColor::new(0.5, 0.5, 0.5),
            ..CmodMaterial::default()
        };
        locked_ctx.set_material(&override_mat, MaterialColorSpace::Linear);
        locked_ctx.lock();
        let locked_sub = prepare_cmod_model(&model, &mut locked_ctx, MaterialColorSpace::Srgb);
        assert_eq!(locked_sub[0].material.diffuse, override_mat.diffuse);
        Ok(())
    }

    #[test]
    fn comet_tail_and_tidal_mesh_produce_valid_geometry_and_limb_shading() {
        let ion_tail = CometTailGeometry::generate(
            Vec3::X,
            Vec3::Y,
            100.0,
            100_000.0,
            0.0,
            Vec3::new(0.4, 0.7, 1.0),
            16,
            8,
        );
        assert!(!ion_tail.vertices.is_empty());
        assert_eq!(ion_tail.indices.len() % 3, 0);
        // Head vertices have brightness 1.0; tip vertices fade to 0.0.
        assert!((ion_tail.vertices[0].brightness - 1.0).abs() < 1.0e-5);
        assert!(ion_tail.vertices[ion_tail.vertices.len() - 1].brightness < 1.0e-5);
        let shade = CometTailGeometry::evaluate_shade(&ion_tail.vertices[0], Vec3::Y, 1.0);
        assert!(shade >= 0.0 && shade.is_finite());

        let tidal = TidalDistortionMesh::generate(Vec3::X, 1.8, 16, 12);
        assert!(!tidal.vertices.is_empty());
        assert_eq!(tidal.indices.len() % 3, 0);
        // Elongated along +X companion axis.
        let max_x = tidal
            .vertices
            .iter()
            .map(|v| v.position.x)
            .fold(0.0_f32, f32::max);
        assert!(max_x > 1.7);
    }
}
