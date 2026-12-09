//! Bounds-checked 3D Studio (`.3ds`) mesh and material loader (`FR-023`).
//!
//! Matches Celestia's `src/cel3ds/3dsread.cpp` including strict `#2788` validation:
//! - Rejects out-of-range face vertex indices and material-group face indices regardless of
//!   whether `PointArray` (`0x4110`) precedes or follows `FaceArray` (`0x4120`).
//! - Supports repeated `PointArray`/`FaceArray` append semantics while rejecting accumulated
//!   counts exceeding `u16::MAX` (`65535`).

use alestia_math::{Mat4, Vec2, Vec3};
use alestia_util::BinaryReader;

use crate::cmod::ModelError;

const CHUNK_HEADER_SIZE: usize = 6;
const MAX_3DS_COUNT: usize = u16::MAX as usize;
const MAX_CHUNK_DEPTH: usize = 64;

const CHUNK_COLOR_FLOAT: u16 = 0x0010;
const CHUNK_COLOR_24: u16 = 0x0011;
const CHUNK_INT_PERCENTAGE: u16 = 0x0030;
const CHUNK_FLOAT_PERCENTAGE: u16 = 0x0031;
const CHUNK_BACKGROUND_COLOR: u16 = 0x1200;
const CHUNK_MESHDATA: u16 = 0x3D3D;
const CHUNK_NAMED_OBJECT: u16 = 0x4000;
const CHUNK_TRIANGLE_MESH: u16 = 0x4100;
const CHUNK_POINT_ARRAY: u16 = 0x4110;
const CHUNK_FACE_ARRAY: u16 = 0x4120;
const CHUNK_MESH_MATERIAL_GROUP: u16 = 0x4130;
const CHUNK_MESH_TEXTURE_COORDS: u16 = 0x4140;
const CHUNK_MESH_SMOOTH_GROUP: u16 = 0x4150;
const CHUNK_MESH_MATRIX: u16 = 0x4160;
const CHUNK_MAGIC: u16 = 0x4D4D;
const CHUNK_MATERIAL_NAME: u16 = 0xA000;
const CHUNK_MATERIAL_AMBIENT: u16 = 0xA010;
const CHUNK_MATERIAL_DIFFUSE: u16 = 0xA020;
const CHUNK_MATERIAL_SPECULAR: u16 = 0xA030;
const CHUNK_MATERIAL_SHININESS: u16 = 0xA040;
const CHUNK_MATERIAL_TRANSPARENCY: u16 = 0xA050;
const CHUNK_MATERIAL_TEXMAP: u16 = 0xA200;
const CHUNK_MATERIAL_MAPNAME: u16 = 0xA300;
const CHUNK_MATERIAL_ENTRY: u16 = 0xAFFF;

/// RGB color stored in a `.3ds` material or scene background.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct M3dColor {
    /// Red channel (`0.0..=1.0`).
    pub r: f32,
    /// Green channel (`0.0..=1.0`).
    pub g: f32,
    /// Blue channel (`0.0..=1.0`).
    pub b: f32,
}

impl M3dColor {
    /// Construct an [`M3dColor`].
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }
}

/// Material entry loaded from a `.3ds` `0xAFFF` chunk.
#[derive(Clone, Debug, PartialEq)]
pub struct M3dMaterial {
    /// Material name (`0xA000`).
    pub name: String,
    /// Ambient color (`0xA010`).
    pub ambient: M3dColor,
    /// Diffuse color (`0xA020`).
    pub diffuse: M3dColor,
    /// Specular color (`0xA030`).
    pub specular: M3dColor,
    /// Shininess percentage (`0xA040`).
    pub shininess: f32,
    /// Opacity (`1.0 - transparency / 100.0`, default `1.0`).
    pub opacity: f32,
    /// Optional diffuse texture map filename (`0xA200 -> 0xA300`).
    pub texmap: Option<String>,
}

impl Default for M3dMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            ambient: M3dColor::default(),
            diffuse: M3dColor::default(),
            specular: M3dColor::default(),
            shininess: 0.0,
            opacity: 1.0,
            texmap: None,
        }
    }
}

/// Mapping from a material name to the triangle face indices using it (`0x4130`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct M3dMaterialGroup {
    /// Material name referencing [`M3dScene::materials`].
    pub material_name: String,
    /// Indices into [`M3dTriangleMesh::faces`].
    pub faces: Vec<u16>,
}

/// Triangle mesh parsed from a `.3ds` `0x4100` chunk.
#[derive(Clone, Debug, PartialEq)]
pub struct M3dTriangleMesh {
    /// Vertex positions (`0x4110`).
    pub points: Vec<Vec3>,
    /// Texture coordinates (`0x4140`).
    pub texcoords: Vec<Vec2>,
    /// Triangle vertex index triples (`0x4120`).
    pub faces: Vec<[u16; 3]>,
    /// Optional per-face smoothing group bitmasks (`0x4150`).
    pub smoothing_groups: Vec<u32>,
    /// Material groups (`0x4130`).
    pub material_groups: Vec<M3dMaterialGroup>,
    /// Local 4x4 transform matrix (`0x4160`, defaults to identity).
    pub matrix: Mat4,
}

impl Default for M3dTriangleMesh {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            texcoords: Vec::new(),
            faces: Vec::new(),
            smoothing_groups: Vec::new(),
            material_groups: Vec::new(),
            matrix: Mat4::IDENTITY,
        }
    }
}

/// Named object (`0x4000`) holding one or more triangle meshes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct M3dModel {
    /// Object name.
    pub name: String,
    /// Child triangle meshes.
    pub meshes: Vec<M3dTriangleMesh>,
}

/// Top-level `.3ds` scene container.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct M3dScene {
    /// Scene background color (`0x1200`).
    pub background_color: M3dColor,
    /// Named models (`0x4000`).
    pub models: Vec<M3dModel>,
    /// Materials (`0xAFFF`).
    pub materials: Vec<M3dMaterial>,
}

/// Validate that every triangle face vertex index is strictly less than `vertex_count`.
///
/// Matches upstream `#2788` hardening and Walkthrough 4 of the Alestia TDD Guide.
///
/// # Errors
/// Returns [`ModelError::IndexOutOfBounds`] for the first out-of-range vertex index.
pub fn validate_face_indices(vertex_count: usize, faces: &[[u16; 3]]) -> Result<(), ModelError> {
    for (face_idx, face) in faces.iter().enumerate() {
        for &v_idx in face {
            let idx = usize::from(v_idx);
            if idx >= vertex_count {
                return Err(ModelError::IndexOutOfBounds {
                    face: face_idx,
                    index: idx,
                    vertex_count,
                });
            }
        }
    }
    Ok(())
}

/// Parse a binary `.3ds` buffer into an [`M3dScene`].
///
/// Strictly validates chunk bounds, accumulated vertex/face counts (`<= u16::MAX`), face
/// vertex indices, and material-group face indices.
///
/// # Errors
/// Returns [`ModelError`] on invalid magic, truncated/oversized chunks, or out-of-range indices.
pub fn load_3ds(bytes: &[u8]) -> Result<M3dScene, ModelError> {
    let mut reader = BinaryReader::new(bytes);
    let magic = reader.read_le_u16()?;
    if magic != CHUNK_MAGIC {
        return Err(ModelError::InvalidFormat(format!(
            "bad 3DS magic 0x{magic:04x} (expected 0x4d4d)"
        )));
    }
    let chunk_size = read_chunk_size(&mut reader)?;
    let content_len = chunk_size - CHUNK_HEADER_SIZE;
    let payload = reader.read_bytes(content_len)?;

    let mut scene = M3dScene::default();
    walk_chunks(payload, 0, |chunk_id, chunk_body, depth| {
        if chunk_id == CHUNK_MESHDATA {
            parse_meshdata(chunk_body, depth, &mut scene)?;
        }
        Ok(())
    })?;
    Ok(scene)
}

fn read_chunk_size(r: &mut BinaryReader<'_>) -> Result<usize, ModelError> {
    let raw = r.read_le_i32()?;
    let size = usize::try_from(raw)
        .map_err(|_| ModelError::InvalidFormat(format!("negative 3DS chunk size {raw}")))?;
    if size < CHUNK_HEADER_SIZE {
        return Err(ModelError::InvalidFormat(format!(
            "3DS chunk size {size} smaller than 6-byte header"
        )));
    }
    Ok(size)
}

fn walk_chunks<F>(data: &[u8], depth: usize, mut visitor: F) -> Result<(), ModelError>
where
    F: FnMut(u16, &[u8], usize) -> Result<(), ModelError>,
{
    if depth >= MAX_CHUNK_DEPTH {
        return Err(ModelError::ResourceLimitExceeded {
            resource: "3DS chunk nesting depth",
            count: depth,
            limit: MAX_CHUNK_DEPTH,
        });
    }
    let mut r = BinaryReader::new(data);
    while r.remaining() >= CHUNK_HEADER_SIZE {
        let chunk_id = r.read_le_u16()?;
        let chunk_size = read_chunk_size(&mut r)?;
        let content_len = chunk_size - CHUNK_HEADER_SIZE;
        let body = r.read_bytes(content_len)?;
        visitor(chunk_id, body, depth + 1)?;
    }
    Ok(())
}

fn read_cstr(r: &mut BinaryReader<'_>) -> Result<String, ModelError> {
    let mut buf = Vec::new();
    while r.remaining() > 0 {
        let b = r.read_u8()?;
        if b == 0 {
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        if buf.len() >= 64 {
            return Err(ModelError::InvalidFormat(String::from(
                "unterminated 3DS string exceeding 64 bytes",
            )));
        }
        buf.push(b);
    }
    Err(ModelError::InvalidFormat(String::from(
        "unterminated 3DS string at EOF",
    )))
}

fn parse_meshdata(data: &[u8], depth: usize, scene: &mut M3dScene) -> Result<(), ModelError> {
    walk_chunks(data, depth, |chunk_id, body, next_depth| match chunk_id {
        CHUNK_NAMED_OBJECT => {
            let model = parse_named_object(body, next_depth)?;
            scene.models.push(model);
            Ok(())
        }
        CHUNK_MATERIAL_ENTRY => {
            let mat = parse_material_entry(body, next_depth)?;
            scene.materials.push(mat);
            Ok(())
        }
        CHUNK_BACKGROUND_COLOR => {
            scene.background_color = parse_color_chunk(body, next_depth)?;
            Ok(())
        }
        _ => Ok(()),
    })
}

fn parse_named_object(data: &[u8], depth: usize) -> Result<M3dModel, ModelError> {
    let mut r = BinaryReader::new(data);
    let name = read_cstr(&mut r)?;
    let rest = &data[r.position()..];
    let mut model = M3dModel {
        name,
        meshes: Vec::new(),
    };
    walk_chunks(rest, depth, |chunk_id, body, next_depth| {
        if chunk_id == CHUNK_TRIANGLE_MESH {
            let mesh = parse_triangle_mesh(body, next_depth)?;
            model.meshes.push(mesh);
        }
        Ok(())
    })?;
    Ok(model)
}

fn parse_triangle_mesh(data: &[u8], depth: usize) -> Result<M3dTriangleMesh, ModelError> {
    let mut mesh = M3dTriangleMesh::default();
    walk_chunks(data, depth, |chunk_id, body, next_depth| match chunk_id {
        CHUNK_POINT_ARRAY => parse_point_array(body, &mut mesh),
        CHUNK_FACE_ARRAY => parse_face_array(body, next_depth, &mut mesh),
        CHUNK_MESH_TEXTURE_COORDS => parse_texcoords(body, &mut mesh),
        CHUNK_MESH_MATRIX => parse_mesh_matrix(body, &mut mesh),
        _ => Ok(()),
    })?;

    validate_mesh_indices(&mesh)?;
    Ok(mesh)
}

fn parse_point_array(data: &[u8], mesh: &mut M3dTriangleMesh) -> Result<(), ModelError> {
    let mut r = BinaryReader::new(data);
    let count = usize::from(r.read_le_u16()?);
    let new_total = mesh.points.len().saturating_add(count);
    if new_total > MAX_3DS_COUNT {
        return Err(ModelError::ResourceLimitExceeded {
            resource: "3DS mesh vertex count",
            count: new_total,
            limit: MAX_3DS_COUNT,
        });
    }
    mesh.points.reserve(count);
    for _ in 0..count {
        let x = r.read_le_f32()?;
        let y = r.read_le_f32()?;
        let z = r.read_le_f32()?;
        mesh.points.push(Vec3::new(x, y, z));
    }
    Ok(())
}

fn parse_face_array(
    data: &[u8],
    depth: usize,
    mesh: &mut M3dTriangleMesh,
) -> Result<(), ModelError> {
    let mut r = BinaryReader::new(data);
    let count = usize::from(r.read_le_u16()?);
    let new_total = mesh.faces.len().saturating_add(count);
    if new_total > MAX_3DS_COUNT {
        return Err(ModelError::ResourceLimitExceeded {
            resource: "3DS mesh face count",
            count: new_total,
            limit: MAX_3DS_COUNT,
        });
    }
    mesh.faces.reserve(count);
    for _ in 0..count {
        let a = r.read_le_u16()?;
        let b = r.read_le_u16()?;
        let c = r.read_le_u16()?;
        let _flags = r.read_le_u16()?;
        mesh.faces.push([a, b, c]);
    }

    let subchunks = &data[r.position()..];
    walk_chunks(subchunks, depth, |chunk_id, body, _d| match chunk_id {
        CHUNK_MESH_MATERIAL_GROUP => {
            let group = parse_material_group(body)?;
            mesh.material_groups.push(group);
            Ok(())
        }
        CHUNK_MESH_SMOOTH_GROUP => {
            let mut sr = BinaryReader::new(body);
            while sr.remaining() >= 4 {
                mesh.smoothing_groups.push(sr.read_le_u32()?);
            }
            Ok(())
        }
        _ => Ok(()),
    })
}

fn parse_material_group(data: &[u8]) -> Result<M3dMaterialGroup, ModelError> {
    let mut r = BinaryReader::new(data);
    let material_name = read_cstr(&mut r)?;
    let count = usize::from(r.read_le_u16()?);
    let mut faces = Vec::with_capacity(count);
    for _ in 0..count {
        faces.push(r.read_le_u16()?);
    }
    Ok(M3dMaterialGroup {
        material_name,
        faces,
    })
}

fn parse_texcoords(data: &[u8], mesh: &mut M3dTriangleMesh) -> Result<(), ModelError> {
    let mut r = BinaryReader::new(data);
    let count = usize::from(r.read_le_u16()?);
    let new_total = mesh.texcoords.len().saturating_add(count);
    if new_total > MAX_3DS_COUNT {
        return Err(ModelError::ResourceLimitExceeded {
            resource: "3DS texture coordinate count",
            count: new_total,
            limit: MAX_3DS_COUNT,
        });
    }
    mesh.texcoords.reserve(count);
    for _ in 0..count {
        let u = r.read_le_f32()?;
        let v = r.read_le_f32()?;
        mesh.texcoords.push(Vec2::new(u, v));
    }
    Ok(())
}

fn parse_mesh_matrix(data: &[u8], mesh: &mut M3dTriangleMesh) -> Result<(), ModelError> {
    let mut r = BinaryReader::new(data);
    let mut cols = [[0.0_f32; 4]; 4];
    for col in &mut cols {
        col[0] = r.read_le_f32()?;
        col[1] = r.read_le_f32()?;
        col[2] = r.read_le_f32()?;
        col[3] = 0.0;
    }
    cols[3][3] = 1.0;
    mesh.matrix = Mat4::from_cols_array_2d(&cols);
    Ok(())
}

fn validate_mesh_indices(mesh: &M3dTriangleMesh) -> Result<(), ModelError> {
    validate_face_indices(mesh.points.len(), &mesh.faces)?;
    let face_count = mesh.faces.len();
    for (group_idx, group) in mesh.material_groups.iter().enumerate() {
        for &face_ref in &group.faces {
            let idx = usize::from(face_ref);
            if idx >= face_count {
                return Err(ModelError::IndexOutOfBounds {
                    face: group_idx,
                    index: idx,
                    vertex_count: face_count,
                });
            }
        }
    }
    Ok(())
}

fn parse_material_entry(data: &[u8], depth: usize) -> Result<M3dMaterial, ModelError> {
    let mut mat = M3dMaterial::default();
    walk_chunks(data, depth, |chunk_id, body, next_depth| match chunk_id {
        CHUNK_MATERIAL_NAME => {
            let mut r = BinaryReader::new(body);
            mat.name = read_cstr(&mut r)?;
            Ok(())
        }
        CHUNK_MATERIAL_AMBIENT => {
            mat.ambient = parse_color_chunk(body, next_depth)?;
            Ok(())
        }
        CHUNK_MATERIAL_DIFFUSE => {
            mat.diffuse = parse_color_chunk(body, next_depth)?;
            Ok(())
        }
        CHUNK_MATERIAL_SPECULAR => {
            mat.specular = parse_color_chunk(body, next_depth)?;
            Ok(())
        }
        CHUNK_MATERIAL_SHININESS => {
            mat.shininess = parse_percentage_chunk(body, next_depth)?;
            Ok(())
        }
        CHUNK_MATERIAL_TRANSPARENCY => {
            let pct = parse_percentage_chunk(body, next_depth)?;
            mat.opacity = 1.0 - pct / 100.0;
            Ok(())
        }
        CHUNK_MATERIAL_TEXMAP => walk_chunks(body, next_depth, |sub_id, sub_body, _d| {
            if sub_id == CHUNK_MATERIAL_MAPNAME {
                let mut r = BinaryReader::new(sub_body);
                mat.texmap = Some(read_cstr(&mut r)?);
            }
            Ok(())
        }),
        _ => Ok(()),
    })?;
    Ok(mat)
}

fn parse_color_chunk(data: &[u8], depth: usize) -> Result<M3dColor, ModelError> {
    let mut color = M3dColor::default();
    walk_chunks(data, depth, |chunk_id, body, _d| match chunk_id {
        CHUNK_COLOR_FLOAT => {
            let mut r = BinaryReader::new(body);
            color = M3dColor::new(r.read_le_f32()?, r.read_le_f32()?, r.read_le_f32()?);
            Ok(())
        }
        CHUNK_COLOR_24 => {
            let mut r = BinaryReader::new(body);
            color = M3dColor::new(
                f32::from(r.read_u8()?) / 255.0,
                f32::from(r.read_u8()?) / 255.0,
                f32::from(r.read_u8()?) / 255.0,
            );
            Ok(())
        }
        _ => Ok(()),
    })?;
    Ok(color)
}

fn parse_percentage_chunk(data: &[u8], depth: usize) -> Result<f32, ModelError> {
    let mut pct = 0.0_f32;
    walk_chunks(data, depth, |chunk_id, body, _d| match chunk_id {
        CHUNK_INT_PERCENTAGE => {
            let mut r = BinaryReader::new(body);
            pct = f32::from(r.read_le_i16()?);
            Ok(())
        }
        CHUNK_FLOAT_PERCENTAGE => {
            let mut r = BinaryReader::new(body);
            pct = r.read_le_f32()?;
            Ok(())
        }
        _ => Ok(()),
    })?;
    Ok(pct)
}

#[cfg(test)]
mod tests {
    use alestia_util::BinaryWriter;

    use super::*;

    fn make_chunk(chunk_type: u16, payload: &[u8]) -> Vec<u8> {
        let mut w = BinaryWriter::new();
        w.write_le_u16(chunk_type);
        #[expect(clippy::cast_possible_truncation, reason = "test chunks fit in i32")]
        let total = (payload.len() + CHUNK_HEADER_SIZE) as i32;
        w.write_bytes(&total.to_le_bytes());
        w.write_bytes(payload);
        w.into_inner()
    }

    fn make_points(count: u16) -> Vec<u8> {
        let mut w = BinaryWriter::new();
        w.write_le_u16(count);
        for i in 0..count {
            w.write_le_f32(f32::from(i));
            w.write_le_f32(0.0);
            w.write_le_f32(0.0);
        }
        make_chunk(CHUNK_POINT_ARRAY, w.as_slice())
    }

    fn make_material_group(face_index: u16) -> Vec<u8> {
        let mut w = BinaryWriter::new();
        w.write_bytes(b"material\0");
        w.write_le_u16(1);
        w.write_le_u16(face_index);
        make_chunk(CHUNK_MESH_MATERIAL_GROUP, w.as_slice())
    }

    fn make_faces(faces: &[[u16; 3]], subchunks: &[u8]) -> Vec<u8> {
        let mut w = BinaryWriter::new();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "test face count fits in u16"
        )]
        w.write_le_u16(faces.len() as u16);
        for face in faces {
            w.write_le_u16(face[0]);
            w.write_le_u16(face[1]);
            w.write_le_u16(face[2]);
            w.write_le_u16(0);
        }
        w.write_bytes(subchunks);
        make_chunk(CHUNK_FACE_ARRAY, w.as_slice())
    }

    fn wrap_mesh(mesh_chunks: &[u8]) -> Vec<u8> {
        let tri_mesh = make_chunk(CHUNK_TRIANGLE_MESH, mesh_chunks);
        let mut obj_payload = b"mesh\0".to_vec();
        obj_payload.extend_from_slice(&tri_mesh);
        let obj = make_chunk(CHUNK_NAMED_OBJECT, &obj_payload);
        let meshdata = make_chunk(CHUNK_MESHDATA, &obj);
        make_chunk(CHUNK_MAGIC, &meshdata)
    }

    #[test]
    fn rejects_face_with_out_of_range_vertex_index_direct() {
        let faces = [[0_u16, 1, 2], [0, 1, 99]];
        assert_eq!(
            validate_face_indices(3, &faces),
            Err(ModelError::IndexOutOfBounds {
                face: 1,
                index: 99,
                vertex_count: 3
            })
        );
    }

    #[test]
    fn rejects_out_of_range_face_and_material_indices_upstream_2788() {
        let mg0 = make_material_group(0);
        for invalid in [3_u16, u16::MAX] {
            for corner in 0..3 {
                let mut face = [0_u16, 1, 2];
                face[corner] = invalid;
                let mut pf = make_points(3);
                pf.extend_from_slice(&make_faces(&[face], &mg0));
                assert!(load_3ds(&wrap_mesh(&pf)).is_err());

                let mut fp = make_faces(&[face], &mg0);
                fp.extend_from_slice(&make_points(3));
                assert!(load_3ds(&wrap_mesh(&fp)).is_err());
            }
        }
        // Faces with zero points
        assert!(load_3ds(&wrap_mesh(&make_faces(&[[0, 0, 0]], &mg0))).is_err());

        // Out-of-range material group face indices
        for invalid in [1_u16, u16::MAX] {
            let mut pf = make_points(3);
            pf.extend_from_slice(&make_faces(&[[0, 1, 2]], &make_material_group(invalid)));
            assert!(load_3ds(&wrap_mesh(&pf)).is_err());
        }
        let mut empty_faces = make_points(3);
        empty_faces.extend_from_slice(&make_faces(&[], &mg0));
        assert!(load_3ds(&wrap_mesh(&empty_faces)).is_err());
    }

    #[test]
    fn validates_after_all_mesh_arrays_and_rejects_u16_overflow() -> Result<(), String> {
        let points = make_points(3);
        let faces = make_faces(&[[0, 1, 2]], &make_material_group(0));

        // Both orders succeed
        for combined in [
            [points.as_slice(), faces.as_slice()].concat(),
            [faces.as_slice(), points.as_slice()].concat(),
        ] {
            let scene = load_3ds(&wrap_mesh(&combined)).map_err(|e| e.to_string())?;
            assert_eq!(scene.models.len(), 1);
            assert_eq!(scene.models[0].meshes[0].points.len(), 3);
            assert_eq!(scene.models[0].meshes[0].faces.len(), 1);
            assert_eq!(scene.models[0].meshes[0].material_groups[0].faces, vec![0]);
        }

        // Repeated point/face chunks append cleanly
        let split_points = [make_points(1), faces, make_points(2)].concat();
        assert!(load_3ds(&wrap_mesh(&split_points)).is_ok());
        let split_faces = [
            points,
            make_faces(&[[0, 1, 2]], &make_material_group(1)),
            make_faces(&[[2, 1, 0]], &[]),
        ]
        .concat();
        assert!(load_3ds(&wrap_mesh(&split_faces)).is_ok());

        // Rejects accumulated counts exceeding u16::MAX
        let max_pts = make_points(u16::MAX);
        let face_last = make_faces(&[[0, 1, u16::MAX - 1]], &make_material_group(0));
        assert!(
            load_3ds(&wrap_mesh(
                &[max_pts.as_slice(), face_last.as_slice()].concat()
            ))
            .is_ok()
        );
        let over_pts = [max_pts, make_points(1), face_last].concat();
        assert!(load_3ds(&wrap_mesh(&over_pts)).is_err());

        let max_tris = vec![[0_u16, 1, 2]; usize::from(u16::MAX)];
        let max_faces = make_faces(&max_tris, &make_material_group(u16::MAX - 1));
        assert!(load_3ds(&wrap_mesh(&[make_points(3), max_faces.clone()].concat())).is_ok());
        let over_faces = [make_points(3), max_faces, make_faces(&[[0, 1, 2]], &[])].concat();
        assert!(load_3ds(&wrap_mesh(&over_faces)).is_err());
        Ok(())
    }
}
