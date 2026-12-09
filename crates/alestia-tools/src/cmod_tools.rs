//! CMOD & 3DS offline asset tools (`3dstocmod`, `cmodfix`, `cmodsphere`) (`FR-045`, `US-S12-01`).

use core::f32::consts::{PI, TAU};
use std::collections::HashMap;

use alestia_math::{Vec2, Vec3};
use alestia_model::{
    BlendMode, CmodColor, CmodMaterial, CmodMesh, CmodModel, M3dScene, M3dTriangleMesh,
    PrimitiveGroup, PrimitiveGroupType, TextureSemantic, VertexAttributeFormat,
    VertexAttributeSemantic, VertexDescription, load_3ds, load_cmod, write_cmod_ascii,
    write_cmod_binary,
};

use crate::error::ToolError;

/// Maximum slices permitted by [`generate_cmod_sphere`] (OOM safety guard).
pub const MAX_SPHERE_SLICES: u32 = 2048;
/// Maximum stacks permitted by [`generate_cmod_sphere`] (OOM safety guard).
pub const MAX_SPHERE_STACKS: u32 = 1024;

/// Output serialization encoding for `.cmod` files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CmodFormat {
    /// Human-readable `#celmodel__ascii` format.
    #[default]
    Ascii,
    /// Compact `#celmodel_binary` format.
    Binary,
}

/// Options controlling `3dstocmod` conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreeDsToCmodOptions {
    /// Output CMOD format (ASCII or binary).
    pub format: CmodFormat,
    /// Generate smooth area-weighted vertex normals.
    pub generate_normals: bool,
    /// Apply each mesh's 4x4 local transform matrix to positions.
    pub apply_transforms: bool,
    /// Weld duplicate vertices after conversion.
    pub weld_vertices: bool,
}

impl Default for ThreeDsToCmodOptions {
    fn default() -> Self {
        Self {
            format: CmodFormat::Ascii,
            generate_normals: true,
            apply_transforms: true,
            weld_vertices: false,
        }
    }
}

/// Options controlling `cmodfix` normalization and geometry processing.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "CLI options struct maps directly to independent cmodfix boolean flags"
)]
pub struct CmodFixOptions {
    /// Output CMOD format (ASCII or binary).
    pub format: CmodFormat,
    /// Weld coincident vertices within `weld_epsilon`.
    pub weld_vertices: bool,
    /// Position/attribute quantization tolerance for vertex welding.
    pub weld_epsilon: f32,
    /// Recompute vertex normals respecting `crease_angle_deg`.
    pub generate_normals: bool,
    /// Smoothing crease threshold in degrees (`0.0..=180.0`).
    pub crease_angle_deg: f32,
    /// Compute orthogonalized surface tangent vectors (`tangent f3`).
    pub generate_tangents: bool,
    /// Center and uniformly scale the model to fit within a unit-radius sphere.
    pub normalize_bounds: bool,
    /// Remove degenerate triangles with repeated indices or zero area.
    pub remove_degenerate: bool,
}

impl Default for CmodFixOptions {
    fn default() -> Self {
        Self {
            format: CmodFormat::Binary,
            weld_vertices: false,
            weld_epsilon: 1e-6,
            generate_normals: false,
            crease_angle_deg: 60.0,
            generate_tangents: false,
            normalize_bounds: false,
            remove_degenerate: true,
        }
    }
}

/// Options controlling `cmodsphere` procedural sphere generation.
#[derive(Clone, Debug, PartialEq)]
pub struct CmodSphereOptions {
    /// Longitude subdivisions (`3..=2048`).
    pub slices: u32,
    /// Latitude subdivisions (`2..=1024`).
    pub stacks: u32,
    /// Equatorial sphere radius (`> 0.0`).
    pub radius: f32,
    /// Polar flattening `f = (a - b) / a` in `0.0..1.0`.
    pub oblateness: f32,
    /// Emit `tangent f3` vertex attributes alongside position, normal, and texcoord0.
    pub include_tangents: bool,
    /// Optional diffuse texture path attached to material 0.
    pub texture: Option<String>,
    /// Output CMOD format (ASCII or binary).
    pub format: CmodFormat,
}

impl Default for CmodSphereOptions {
    fn default() -> Self {
        Self {
            slices: 32,
            stacks: 16,
            radius: 1.0,
            oblateness: 0.0,
            include_tangents: false,
            texture: None,
            format: CmodFormat::Ascii,
        }
    }
}

/// Serialize a [`CmodModel`] to bytes in ASCII or binary encoding.
///
/// # Errors
/// Returns [`ToolError::Model`] if CMOD serialization fails.
pub fn serialize_cmod(model: &CmodModel, format: CmodFormat) -> Result<Vec<u8>, ToolError> {
    match format {
        CmodFormat::Ascii => Ok(write_cmod_ascii(model).into_bytes()),
        CmodFormat::Binary => Ok(write_cmod_binary(model)?),
    }
}

/// Convert a parsed `.3ds` scene into a [`CmodModel`] (`3dstocmod`).
///
/// # Errors
/// Returns [`ToolError`] if post-conversion vertex welding or geometry processing fails.
pub fn convert_3ds_to_cmod(
    scene: &M3dScene,
    options: &ThreeDsToCmodOptions,
) -> Result<CmodModel, ToolError> {
    let mut materials = Vec::with_capacity(scene.materials.len());
    let mut material_lookup: HashMap<&str, u32> = HashMap::with_capacity(scene.materials.len());

    for (idx, mat) in scene.materials.iter().enumerate() {
        let mut cmod_mat = CmodMaterial {
            diffuse: CmodColor::new(mat.diffuse.r, mat.diffuse.g, mat.diffuse.b),
            emissive: CmodColor::BLACK,
            specular: CmodColor::new(mat.specular.r, mat.specular.g, mat.specular.b),
            specular_power: mat.shininess.max(1.0),
            opacity: mat.opacity.clamp(0.0, 1.0),
            blend: BlendMode::Normal,
            maps: [None, None, None, None],
        };
        if let Some(tex) = &mat.texmap {
            cmod_mat.set_map(TextureSemantic::DiffuseMap, tex.clone());
        }
        let mat_index = u32::try_from(idx)
            .map_err(|_| ToolError::InvalidArgument(String::from("material count overflow")))?;
        material_lookup.insert(mat.name.as_str(), mat_index);
        materials.push(cmod_mat);
    }

    let mut meshes = Vec::new();
    for obj in &scene.models {
        for tri_mesh in &obj.meshes {
            if tri_mesh.points.is_empty() || tri_mesh.faces.is_empty() {
                continue;
            }
            let cmod_mesh = convert_3ds_mesh(tri_mesh, &material_lookup, *options)?;
            meshes.push(cmod_mesh);
        }
    }

    let model = CmodModel { materials, meshes };
    if options.weld_vertices {
        let fix = CmodFixOptions {
            format: options.format,
            weld_vertices: true,
            weld_epsilon: 1e-6,
            generate_normals: false,
            crease_angle_deg: 60.0,
            generate_tangents: false,
            normalize_bounds: false,
            remove_degenerate: true,
        };
        fix_cmod_model(&model, &fix)
    } else {
        Ok(model)
    }
}

/// Parse raw `.3ds` bytes and emit serialized `.cmod` bytes (`3dstocmod`).
///
/// # Errors
/// Returns [`ToolError`] if `.3ds` parsing, conversion, or `.cmod` serialization fails.
pub fn convert_3ds_bytes_to_cmod_bytes(
    bytes: &[u8],
    options: &ThreeDsToCmodOptions,
) -> Result<Vec<u8>, ToolError> {
    let scene = load_3ds(bytes)?;
    let model = convert_3ds_to_cmod(&scene, options)?;
    serialize_cmod(&model, options.format)
}

fn convert_3ds_mesh(
    mesh: &M3dTriangleMesh,
    material_lookup: &HashMap<&str, u32>,
    options: ThreeDsToCmodOptions,
) -> Result<CmodMesh, ToolError> {
    let vertex_count_usize = mesh.points.len();
    let vertex_count = u32::try_from(vertex_count_usize)
        .map_err(|_| ToolError::InvalidArgument(String::from("3DS vertex count overflow")))?;

    let positions: Vec<Vec3> = if options.apply_transforms {
        mesh.points
            .iter()
            .map(|&p| mesh.matrix.transform_point3(p))
            .collect()
    } else {
        mesh.points.clone()
    };

    let has_uvs = mesh.texcoords.len() == vertex_count_usize;
    let normals = if options.generate_normals {
        Some(compute_smooth_normals(&positions, &mesh.faces))
    } else {
        None
    };

    let mut specs = vec![(
        VertexAttributeSemantic::Position,
        VertexAttributeFormat::Float3,
    )];
    if normals.is_some() {
        specs.push((
            VertexAttributeSemantic::Normal,
            VertexAttributeFormat::Float3,
        ));
    }
    if has_uvs {
        specs.push((
            VertexAttributeSemantic::Texture0,
            VertexAttributeFormat::Float2,
        ));
    }
    let vertex_desc = VertexDescription::new(&specs);

    let mut vertex_data = Vec::with_capacity(vertex_count_usize * vertex_desc.stride_words());
    for i in 0..vertex_count_usize {
        let p = positions[i];
        vertex_data.push(p.x.to_bits());
        vertex_data.push(p.y.to_bits());
        vertex_data.push(p.z.to_bits());
        if let Some(norm_list) = &normals {
            let n = norm_list[i];
            vertex_data.push(n.x.to_bits());
            vertex_data.push(n.y.to_bits());
            vertex_data.push(n.z.to_bits());
        }
        if has_uvs {
            let uv = mesh.texcoords[i];
            vertex_data.push(uv.x.to_bits());
            vertex_data.push(uv.y.to_bits());
        }
    }

    let groups = build_3ds_primitive_groups(mesh, material_lookup);
    Ok(CmodMesh {
        vertex_desc,
        vertex_count,
        vertex_data,
        groups,
    })
}

fn build_3ds_primitive_groups(
    mesh: &M3dTriangleMesh,
    material_lookup: &HashMap<&str, u32>,
) -> Vec<PrimitiveGroup> {
    if mesh.material_groups.is_empty() {
        let mut indices = Vec::with_capacity(mesh.faces.len() * 3);
        for &[a, b, c] in &mesh.faces {
            indices.push(u32::from(a));
            indices.push(u32::from(b));
            indices.push(u32::from(c));
        }
        return vec![PrimitiveGroup {
            prim: PrimitiveGroupType::TriList,
            material_index: u32::MAX,
            indices,
        }];
    }

    let mut assigned = vec![false; mesh.faces.len()];
    let mut groups = Vec::with_capacity(mesh.material_groups.len() + 1);

    for mat_group in &mesh.material_groups {
        let material_index = material_lookup
            .get(mat_group.material_name.as_str())
            .copied()
            .unwrap_or(u32::MAX);
        let mut indices = Vec::with_capacity(mat_group.faces.len() * 3);
        for &face_idx_u16 in &mat_group.faces {
            let face_idx = usize::from(face_idx_u16);
            if let Some(&[a, b, c]) = mesh.faces.get(face_idx) {
                assigned[face_idx] = true;
                indices.push(u32::from(a));
                indices.push(u32::from(b));
                indices.push(u32::from(c));
            }
        }
        if !indices.is_empty() {
            groups.push(PrimitiveGroup {
                prim: PrimitiveGroupType::TriList,
                material_index,
                indices,
            });
        }
    }

    let mut unassigned = Vec::new();
    for (face_idx, &[a, b, c]) in mesh.faces.iter().enumerate() {
        if !assigned[face_idx] {
            unassigned.push(u32::from(a));
            unassigned.push(u32::from(b));
            unassigned.push(u32::from(c));
        }
    }
    if !unassigned.is_empty() {
        groups.push(PrimitiveGroup {
            prim: PrimitiveGroupType::TriList,
            material_index: u32::MAX,
            indices: unassigned,
        });
    }

    groups
}

fn compute_smooth_normals(positions: &[Vec3], faces: &[[u16; 3]]) -> Vec<Vec3> {
    let mut accum = vec![Vec3::ZERO; positions.len()];
    for &[a, b, c] in faces {
        let ia = usize::from(a);
        let ib = usize::from(b);
        let ic = usize::from(c);
        if let (Some(&pa), Some(&pb), Some(&pc)) =
            (positions.get(ia), positions.get(ib), positions.get(ic))
        {
            let face_normal = (pb - pa).cross(pc - pa);
            accum[ia] += face_normal;
            accum[ib] += face_normal;
            accum[ic] += face_normal;
        }
    }
    accum
        .into_iter()
        .map(|n| {
            let len = n.length();
            if len > 1e-12 { n / len } else { Vec3::Y }
        })
        .collect()
}

/// Normalize, clean, weld, and generate normals/tangents on a [`CmodModel`] (`cmodfix`).
///
/// # Errors
/// Returns [`ToolError`] if options are invalid or mesh vertex attributes are malformed.
pub fn fix_cmod_model(model: &CmodModel, options: &CmodFixOptions) -> Result<CmodModel, ToolError> {
    if !options.weld_epsilon.is_finite() || options.weld_epsilon <= 0.0 {
        return Err(ToolError::InvalidArgument(String::from(
            "weld_epsilon must be positive and finite",
        )));
    }
    if !options.crease_angle_deg.is_finite()
        || options.crease_angle_deg < 0.0
        || options.crease_angle_deg > 180.0
    {
        return Err(ToolError::InvalidArgument(String::from(
            "crease_angle_deg must lie within 0.0..=180.0",
        )));
    }

    let (center, inv_scale) = if options.normalize_bounds {
        compute_normalization_transform(model)
    } else {
        (Vec3::ZERO, 1.0)
    };

    let mut fixed_meshes = Vec::with_capacity(model.meshes.len());
    for mesh in &model.meshes {
        let fixed = fix_single_mesh(mesh, options, center, inv_scale)?;
        fixed_meshes.push(fixed);
    }

    Ok(CmodModel {
        materials: model.materials.clone(),
        meshes: fixed_meshes,
    })
}

/// Load ASCII or binary `.cmod` bytes, apply `cmodfix` options, and emit `.cmod` bytes.
///
/// # Errors
/// Returns [`ToolError`] on invalid CMOD input, invalid options, or serialization failure.
pub fn fix_cmod_bytes(bytes: &[u8], options: &CmodFixOptions) -> Result<Vec<u8>, ToolError> {
    let model = load_cmod(bytes)?;
    let fixed = fix_cmod_model(&model, options)?;
    serialize_cmod(&fixed, options.format)
}

fn compute_normalization_transform(model: &CmodModel) -> (Vec3, f32) {
    let mut min_pt = Vec3::splat(f32::INFINITY);
    let mut max_pt = Vec3::splat(f32::NEG_INFINITY);
    let mut found = false;

    for mesh in &model.meshes {
        let Some(pos_attr) = mesh.vertex_desc.find(VertexAttributeSemantic::Position) else {
            continue;
        };
        if pos_attr.format != VertexAttributeFormat::Float3 {
            continue;
        }
        let stride = mesh.vertex_desc.stride_words();
        for v in 0..mesh.vertex_count as usize {
            if let Some(p) = read_vec3(&mesh.vertex_data, v * stride + pos_attr.offset_words) {
                min_pt = min_pt.min(p);
                max_pt = max_pt.max(p);
                found = true;
            }
        }
    }

    if !found {
        return (Vec3::ZERO, 1.0);
    }

    let center = (min_pt + max_pt) * 0.5;
    let mut max_r2 = 0.0_f32;
    for mesh in &model.meshes {
        let Some(pos_attr) = mesh.vertex_desc.find(VertexAttributeSemantic::Position) else {
            continue;
        };
        if pos_attr.format != VertexAttributeFormat::Float3 {
            continue;
        }
        let stride = mesh.vertex_desc.stride_words();
        for v in 0..mesh.vertex_count as usize {
            if let Some(p) = read_vec3(&mesh.vertex_data, v * stride + pos_attr.offset_words) {
                max_r2 = max_r2.max((p - center).length_squared());
            }
        }
    }

    let max_r = max_r2.sqrt();
    let inv_scale = if max_r > 1e-12 { 1.0 / max_r } else { 1.0 };
    (center, inv_scale)
}

#[derive(Clone)]
struct UnpackedVertex {
    position: Vec3,
    normal: Option<Vec3>,
    texcoord0: Option<Vec2>,
    tangent: Option<Vec3>,
    color0: Option<[u32; 4]>,
    color0_format: Option<VertexAttributeFormat>,
}

fn fix_single_mesh(
    mesh: &CmodMesh,
    options: &CmodFixOptions,
    center: Vec3,
    inv_scale: f32,
) -> Result<CmodMesh, ToolError> {
    let pos_attr = mesh
        .vertex_desc
        .find(VertexAttributeSemantic::Position)
        .ok_or_else(|| {
            ToolError::InvalidArgument(String::from(
                "CMOD mesh missing required position attribute",
            ))
        })?;
    if pos_attr.format != VertexAttributeFormat::Float3 {
        return Err(ToolError::InvalidArgument(String::from(
            "CMOD position attribute must have format f3",
        )));
    }

    let stride = mesh.vertex_desc.stride_words();
    let vcount = mesh.vertex_count as usize;
    let norm_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Normal);
    let uv_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Texture0);
    let tang_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Tangent);
    let color_attr = mesh.vertex_desc.find(VertexAttributeSemantic::Color0);

    let mut vertices = Vec::with_capacity(vcount);
    for v in 0..vcount {
        let base = v * stride;
        let raw_pos =
            read_vec3(&mesh.vertex_data, base + pos_attr.offset_words).ok_or_else(|| {
                ToolError::InvalidArgument(String::from("truncated CMOD vertex buffer"))
            })?;
        let position = (raw_pos - center) * inv_scale;
        let normal = norm_attr
            .filter(|a| a.format == VertexAttributeFormat::Float3)
            .and_then(|a| read_vec3(&mesh.vertex_data, base + a.offset_words));
        let texcoord0 = uv_attr
            .filter(|a| a.format == VertexAttributeFormat::Float2)
            .and_then(|a| read_vec2(&mesh.vertex_data, base + a.offset_words));
        let tangent = tang_attr
            .filter(|a| a.format == VertexAttributeFormat::Float3)
            .and_then(|a| read_vec3(&mesh.vertex_data, base + a.offset_words));
        let (color0, color0_format) = match color_attr {
            Some(a) => (
                read_raw_words(
                    &mesh.vertex_data,
                    base + a.offset_words,
                    a.format.size_words(),
                ),
                Some(a.format),
            ),
            None => (None, None),
        };
        vertices.push(UnpackedVertex {
            position,
            normal,
            texcoord0,
            tangent,
            color0,
            color0_format,
        });
    }

    let mut groups = Vec::with_capacity(mesh.groups.len());
    for group in &mesh.groups {
        let expanded = expand_group_triangles(group, &vertices, options.remove_degenerate);
        if !expanded.indices.is_empty() {
            groups.push(expanded);
        }
    }

    if options.generate_normals {
        recompute_crease_normals(&mut vertices, &mut groups, options.crease_angle_deg);
    }

    if options.generate_tangents {
        recompute_tangents(&mut vertices, &groups);
    }

    if options.weld_vertices {
        weld_unpacked_vertices(&mut vertices, &mut groups, options.weld_epsilon);
    }

    pack_mesh(&vertices, groups)
}

fn expand_group_triangles(
    group: &PrimitiveGroup,
    vertices: &[UnpackedVertex],
    remove_degenerate: bool,
) -> PrimitiveGroup {
    let tri_indices = match group.prim {
        PrimitiveGroupType::TriList => group.indices.clone(),
        PrimitiveGroupType::TriStrip => {
            let mut out = Vec::new();
            for win in group.indices.windows(3).enumerate() {
                let (i, tri) = win;
                if i % 2 == 0 {
                    out.extend_from_slice(&[tri[0], tri[1], tri[2]]);
                } else {
                    out.extend_from_slice(&[tri[1], tri[0], tri[2]]);
                }
            }
            out
        }
        PrimitiveGroupType::TriFan => {
            let mut out = Vec::new();
            if let Some(&pivot) = group.indices.first() {
                for pair in group.indices.windows(2).skip(1) {
                    out.extend_from_slice(&[pivot, pair[0], pair[1]]);
                }
            }
            out
        }
        other => {
            return PrimitiveGroup {
                prim: other,
                material_index: group.material_index,
                indices: group.indices.clone(),
            };
        }
    };

    if !remove_degenerate {
        return PrimitiveGroup {
            prim: PrimitiveGroupType::TriList,
            material_index: group.material_index,
            indices: tri_indices,
        };
    }

    let mut filtered = Vec::with_capacity(tri_indices.len());
    let (tris, _) = tri_indices.as_chunks::<3>();
    for &[a, b, c] in tris {
        if a == b || b == c || c == a {
            continue;
        }
        if let (Some(va), Some(vb), Some(vc)) = (
            vertices.get(a as usize),
            vertices.get(b as usize),
            vertices.get(c as usize),
        ) {
            let area2 = (vb.position - va.position)
                .cross(vc.position - va.position)
                .length_squared();
            if area2 > 1e-24 {
                filtered.extend_from_slice(&[a, b, c]);
            }
        }
    }

    PrimitiveGroup {
        prim: PrimitiveGroupType::TriList,
        material_index: group.material_index,
        indices: filtered,
    }
}

fn recompute_crease_normals(
    vertices: &mut Vec<UnpackedVertex>,
    groups: &mut [PrimitiveGroup],
    crease_angle_deg: f32,
) {
    let cos_threshold = crease_angle_deg.to_radians().cos();

    // Collect every triangle face normal and incident vertex indices.
    let mut face_normals: Vec<Vec3> = Vec::new();
    let mut vertex_faces: Vec<Vec<usize>> = vec![Vec::new(); vertices.len()];

    for group in &*groups {
        if group.prim != PrimitiveGroupType::TriList {
            continue;
        }
        let (tris, _) = group.indices.as_chunks::<3>();
        for tri in tris {
            let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let face_idx = face_normals.len();
            let normal = match (vertices.get(ia), vertices.get(ib), vertices.get(ic)) {
                (Some(va), Some(vb), Some(vc)) => {
                    let cross = (vb.position - va.position).cross(vc.position - va.position);
                    let len = cross.length();
                    if len > 1e-12 { cross / len } else { Vec3::Y }
                }
                _ => Vec3::Y,
            };
            face_normals.push(normal);
            if let Some(list) = vertex_faces.get_mut(ia) {
                list.push(face_idx);
            }
            if let Some(list) = vertex_faces.get_mut(ib) {
                list.push(face_idx);
            }
            if let Some(list) = vertex_faces.get_mut(ic) {
                list.push(face_idx);
            }
        }
    }

    let mut new_vertices = Vec::new();
    let mut face_cursor = 0_usize;

    for group in groups.iter_mut() {
        if group.prim != PrimitiveGroupType::TriList {
            continue;
        }
        let mut new_indices = Vec::with_capacity(group.indices.len());
        let (tris, _) = group.indices.as_chunks::<3>();
        for tri in tris {
            let f_norm = face_normals.get(face_cursor).copied().unwrap_or(Vec3::Y);
            for &old_idx in tri {
                let idx = old_idx as usize;
                let mut sum = f_norm;
                if let Some(neighbors) = vertex_faces.get(idx) {
                    for &neighbor_face in neighbors {
                        if neighbor_face == face_cursor {
                            continue;
                        }
                        let n_norm = face_normals.get(neighbor_face).copied().unwrap_or(Vec3::Y);
                        if f_norm.dot(n_norm) >= cos_threshold {
                            sum += n_norm;
                        }
                    }
                }
                let final_norm = {
                    let len = sum.length();
                    if len > 1e-12 { sum / len } else { Vec3::Y }
                };
                if let Some(base_vert) = vertices.get(idx) {
                    let mut v = base_vert.clone();
                    v.normal = Some(final_norm);
                    let new_idx = u32::try_from(new_vertices.len()).unwrap_or(u32::MAX);
                    new_vertices.push(v);
                    new_indices.push(new_idx);
                }
            }
            face_cursor += 1;
        }
        group.indices = new_indices;
    }

    if !new_vertices.is_empty() {
        *vertices = new_vertices;
    }
}

fn recompute_tangents(vertices: &mut [UnpackedVertex], groups: &[PrimitiveGroup]) {
    let mut tan_accum = vec![Vec3::ZERO; vertices.len()];

    for group in groups {
        if group.prim != PrimitiveGroupType::TriList {
            continue;
        }
        let (tris, _) = group.indices.as_chunks::<3>();
        for tri in tris {
            let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let (Some(va), Some(vb), Some(vc)) =
                (vertices.get(ia), vertices.get(ib), vertices.get(ic))
            else {
                continue;
            };
            let (Some(uva), Some(uvb), Some(uvc)) = (va.texcoord0, vb.texcoord0, vc.texcoord0)
            else {
                continue;
            };
            let e1 = vb.position - va.position;
            let e2 = vc.position - va.position;
            let du1 = uvb.x - uva.x;
            let dv1 = uvb.y - uva.y;
            let du2 = uvc.x - uva.x;
            let dv2 = uvc.y - uva.y;
            let det = du1 * dv2 - du2 * dv1;
            if det.abs() > 1e-12 {
                let inv_det = 1.0 / det;
                let t = (e1 * dv2 - e2 * dv1) * inv_det;
                tan_accum[ia] += t;
                tan_accum[ib] += t;
                tan_accum[ic] += t;
            }
        }
    }

    for (i, vert) in vertices.iter_mut().enumerate() {
        let n = vert.normal.unwrap_or(Vec3::Y);
        let t_raw = tan_accum[i];
        let ortho = t_raw - n * n.dot(t_raw);
        let tangent = if ortho.length_squared() > 1e-12 {
            ortho.normalize()
        } else {
            let fallback = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
            fallback.cross(n).normalize()
        };
        vert.tangent = Some(tangent);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct QuantizedVertexKey {
    pos: [i64; 3],
    norm: Option<[i64; 3]>,
    uv: Option<[i64; 2]>,
    tang: Option<[i64; 3]>,
    color: Option<[u32; 4]>,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "quantized coordinate bucket intentionally rounds scaled f64 to i64"
)]
fn quantize_f32(val: f32, inv_eps: f64) -> i64 {
    (f64::from(val) * inv_eps).round() as i64
}

fn weld_unpacked_vertices(
    vertices: &mut Vec<UnpackedVertex>,
    groups: &mut [PrimitiveGroup],
    epsilon: f32,
) {
    let inv_eps = 1.0 / f64::from(epsilon);
    let mut map: HashMap<QuantizedVertexKey, u32> = HashMap::with_capacity(vertices.len());
    let mut welded: Vec<UnpackedVertex> = Vec::with_capacity(vertices.len());
    let mut remap: Vec<u32> = Vec::with_capacity(vertices.len());

    for v in &*vertices {
        let key = QuantizedVertexKey {
            pos: [
                quantize_f32(v.position.x, inv_eps),
                quantize_f32(v.position.y, inv_eps),
                quantize_f32(v.position.z, inv_eps),
            ],
            norm: v.normal.map(|n| {
                [
                    quantize_f32(n.x, inv_eps),
                    quantize_f32(n.y, inv_eps),
                    quantize_f32(n.z, inv_eps),
                ]
            }),
            uv: v
                .texcoord0
                .map(|uv| [quantize_f32(uv.x, inv_eps), quantize_f32(uv.y, inv_eps)]),
            tang: v.tangent.map(|t| {
                [
                    quantize_f32(t.x, inv_eps),
                    quantize_f32(t.y, inv_eps),
                    quantize_f32(t.z, inv_eps),
                ]
            }),
            color: v.color0,
        };
        let new_idx = if let Some(&existing) = map.get(&key) {
            existing
        } else {
            let idx = u32::try_from(welded.len()).unwrap_or(u32::MAX);
            welded.push(v.clone());
            map.insert(key, idx);
            idx
        };
        remap.push(new_idx);
    }

    for group in groups {
        for index in &mut group.indices {
            if let Some(&mapped) = remap.get(*index as usize) {
                *index = mapped;
            }
        }
    }

    *vertices = welded;
}

fn pack_mesh(
    vertices: &[UnpackedVertex],
    groups: Vec<PrimitiveGroup>,
) -> Result<CmodMesh, ToolError> {
    let has_normal = vertices.iter().any(|v| v.normal.is_some());
    let has_uv = vertices.iter().any(|v| v.texcoord0.is_some());
    let has_tangent = vertices.iter().any(|v| v.tangent.is_some());
    let color_format = vertices.iter().find_map(|v| v.color0_format);

    let mut specs = vec![(
        VertexAttributeSemantic::Position,
        VertexAttributeFormat::Float3,
    )];
    if has_normal {
        specs.push((
            VertexAttributeSemantic::Normal,
            VertexAttributeFormat::Float3,
        ));
    }
    if has_uv {
        specs.push((
            VertexAttributeSemantic::Texture0,
            VertexAttributeFormat::Float2,
        ));
    }
    if has_tangent {
        specs.push((
            VertexAttributeSemantic::Tangent,
            VertexAttributeFormat::Float3,
        ));
    }
    if let Some(fmt) = color_format {
        specs.push((VertexAttributeSemantic::Color0, fmt));
    }

    let vertex_desc = VertexDescription::new(&specs);
    let vertex_count = u32::try_from(vertices.len())
        .map_err(|_| ToolError::InvalidArgument(String::from("vertex count exceeds u32")))?;
    let mut vertex_data = Vec::with_capacity(vertices.len() * vertex_desc.stride_words());

    for v in vertices {
        vertex_data.push(v.position.x.to_bits());
        vertex_data.push(v.position.y.to_bits());
        vertex_data.push(v.position.z.to_bits());
        if has_normal {
            let n = v.normal.unwrap_or(Vec3::Y);
            vertex_data.push(n.x.to_bits());
            vertex_data.push(n.y.to_bits());
            vertex_data.push(n.z.to_bits());
        }
        if has_uv {
            let uv = v.texcoord0.unwrap_or(Vec2::ZERO);
            vertex_data.push(uv.x.to_bits());
            vertex_data.push(uv.y.to_bits());
        }
        if has_tangent {
            let t = v.tangent.unwrap_or(Vec3::X);
            vertex_data.push(t.x.to_bits());
            vertex_data.push(t.y.to_bits());
            vertex_data.push(t.z.to_bits());
        }
        if let Some(fmt) = color_format {
            let words = v.color0.unwrap_or([0; 4]);
            for w in words.iter().take(fmt.size_words()) {
                vertex_data.push(*w);
            }
        }
    }

    Ok(CmodMesh {
        vertex_desc,
        vertex_count,
        vertex_data,
        groups,
    })
}

fn read_vec3(words: &[u32], offset: usize) -> Option<Vec3> {
    let x = f32::from_bits(*words.get(offset)?);
    let y = f32::from_bits(*words.get(offset + 1)?);
    let z = f32::from_bits(*words.get(offset + 2)?);
    Some(Vec3::new(x, y, z))
}

fn read_vec2(words: &[u32], offset: usize) -> Option<Vec2> {
    let x = f32::from_bits(*words.get(offset)?);
    let y = f32::from_bits(*words.get(offset + 1)?);
    Some(Vec2::new(x, y))
}

fn read_raw_words(words: &[u32], offset: usize, count: usize) -> Option<[u32; 4]> {
    let mut out = [0_u32; 4];
    for (i, slot) in out.iter_mut().take(count).enumerate() {
        *slot = *words.get(offset + i)?;
    }
    Some(out)
}

/// Procedurally generate a UV-mapped tessellated sphere/ellipsoid [`CmodModel`] (`cmodsphere`).
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] when slice/stack counts, radius, or oblateness are out of range.
#[expect(
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "slice/stack indices (<= 2048) fit exactly in f32 and procedural sphere assembly is cohesive"
)]
pub fn generate_cmod_sphere(options: &CmodSphereOptions) -> Result<CmodModel, ToolError> {
    if options.slices < 3 || options.slices > MAX_SPHERE_SLICES {
        return Err(ToolError::InvalidArgument(format!(
            "slices must be in 3..={MAX_SPHERE_SLICES}, got {}",
            options.slices
        )));
    }
    if options.stacks < 2 || options.stacks > MAX_SPHERE_STACKS {
        return Err(ToolError::InvalidArgument(format!(
            "stacks must be in 2..={MAX_SPHERE_STACKS}, got {}",
            options.stacks
        )));
    }
    if !options.radius.is_finite() || options.radius <= 0.0 {
        return Err(ToolError::InvalidArgument(String::from(
            "radius must be positive and finite",
        )));
    }
    if !options.oblateness.is_finite() || options.oblateness < 0.0 || options.oblateness >= 1.0 {
        return Err(ToolError::InvalidArgument(String::from(
            "oblateness must lie in 0.0..1.0",
        )));
    }

    let mut material = CmodMaterial {
        diffuse: CmodColor::new(1.0, 1.0, 1.0),
        ..CmodMaterial::default()
    };
    if let Some(tex) = &options.texture {
        material.set_map(TextureSemantic::DiffuseMap, tex.clone());
    }

    let mut specs = vec![
        (
            VertexAttributeSemantic::Position,
            VertexAttributeFormat::Float3,
        ),
        (
            VertexAttributeSemantic::Normal,
            VertexAttributeFormat::Float3,
        ),
        (
            VertexAttributeSemantic::Texture0,
            VertexAttributeFormat::Float2,
        ),
    ];
    if options.include_tangents {
        specs.push((
            VertexAttributeSemantic::Tangent,
            VertexAttributeFormat::Float3,
        ));
    }
    let vertex_desc = VertexDescription::new(&specs);

    let ring_stride = options.slices + 1;
    let vertex_count = (options.stacks + 1) * ring_stride;
    let mut vertex_data = Vec::with_capacity(vertex_count as usize * vertex_desc.stride_words());

    let eq_radius = options.radius;
    let polar_radius = options.radius * (1.0 - options.oblateness);
    let inv_eq_r2 = 1.0 / (eq_radius * eq_radius);
    let inv_polar_r2 = 1.0 / (polar_radius * polar_radius);

    for stack in 0..=options.stacks {
        let tex_v = stack as f32 / options.stacks as f32;
        let theta = tex_v * PI;
        let sin_theta = theta.sin();
        let cos_theta = theta.cos();

        for slice in 0..=options.slices {
            let tex_u = slice as f32 / options.slices as f32;
            let phi = tex_u * TAU;
            let sin_phi = phi.sin();
            let cos_phi = phi.cos();

            let pos_x = eq_radius * sin_theta * cos_phi;
            let pos_y = polar_radius * cos_theta;
            let pos_z = eq_radius * sin_theta * sin_phi;
            let normal =
                Vec3::new(pos_x * inv_eq_r2, pos_y * inv_polar_r2, pos_z * inv_eq_r2).normalize();
            let tangent = Vec3::new(-sin_phi, 0.0, cos_phi).normalize();

            vertex_data.push(pos_x.to_bits());
            vertex_data.push(pos_y.to_bits());
            vertex_data.push(pos_z.to_bits());
            vertex_data.push(normal.x.to_bits());
            vertex_data.push(normal.y.to_bits());
            vertex_data.push(normal.z.to_bits());
            vertex_data.push(tex_u.to_bits());
            vertex_data.push(tex_v.to_bits());
            if options.include_tangents {
                vertex_data.push(tangent.x.to_bits());
                vertex_data.push(tangent.y.to_bits());
                vertex_data.push(tangent.z.to_bits());
            }
        }
    }

    let mut indices = Vec::with_capacity((options.stacks * options.slices * 6) as usize);
    for stack in 0..options.stacks {
        for slice in 0..options.slices {
            let row0 = stack * ring_stride + slice;
            let row1 = (stack + 1) * ring_stride + slice;
            indices.extend_from_slice(&[row0, row1, row0 + 1, row0 + 1, row1, row1 + 1]);
        }
    }

    let mesh = CmodMesh {
        vertex_desc,
        vertex_count,
        vertex_data,
        groups: vec![PrimitiveGroup {
            prim: PrimitiveGroupType::TriList,
            material_index: 0,
            indices,
        }],
    };

    Ok(CmodModel {
        materials: vec![material],
        meshes: vec![mesh],
    })
}

/// Generate a tessellated sphere/ellipsoid and serialize it directly to `.cmod` bytes.
///
/// # Errors
/// Returns [`ToolError`] if generation options are invalid or CMOD serialization fails.
pub fn generate_cmod_sphere_bytes(options: &CmodSphereOptions) -> Result<Vec<u8>, ToolError> {
    let model = generate_cmod_sphere(options)?;
    serialize_cmod(&model, options.format)
}
