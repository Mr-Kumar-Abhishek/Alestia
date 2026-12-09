//! Golden-file and CLI integration tests for `3dstocmod`, `cmodfix`, and `cmodsphere`
//! (`US-S12-01`, `FR-045`).

use std::fs;
use std::path::PathBuf;

use alestia_model::{
    CmodModel, PrimitiveGroupType, TextureSemantic, VertexAttributeSemantic, load_3ds, load_cmod,
};
use alestia_tools::{
    CmodFixOptions, CmodFormat, CmodSphereOptions, ThreeDsToCmodOptions, ToolError,
    convert_3ds_bytes_to_cmod_bytes, fix_cmod_bytes, generate_cmod_sphere,
    generate_cmod_sphere_bytes, run_cli,
};

fn upstream_data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("alestia-model")
        .join("tests")
        .join("data")
}

fn read_fixture(name: &str) -> Result<Vec<u8>, ToolError> {
    let path = upstream_data_dir().join(name);
    Ok(fs::read(path)?)
}

fn temp_file_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("alestia_tools_{tag}_{}.cmod", std::process::id()))
}

#[test]
fn convert_upstream_icosphere_3ds_to_ascii_and_binary_cmod() -> Result<(), ToolError> {
    let raw_3ds = read_fixture("icosphere.3ds")?;
    let scene = load_3ds(&raw_3ds)?;
    let expected_faces: usize = scene
        .models
        .iter()
        .flat_map(|m| &m.meshes)
        .map(|mesh| mesh.faces.len())
        .sum();
    assert!(expected_faces > 0);

    let ascii_bytes = convert_3ds_bytes_to_cmod_bytes(
        &raw_3ds,
        &ThreeDsToCmodOptions {
            format: CmodFormat::Ascii,
            generate_normals: true,
            apply_transforms: true,
            weld_vertices: true,
        },
    )?;
    assert!(ascii_bytes.starts_with(b"#celmodel__ascii"));
    let ascii_model = load_cmod(&ascii_bytes)?;

    let bin_bytes = convert_3ds_bytes_to_cmod_bytes(
        &raw_3ds,
        &ThreeDsToCmodOptions {
            format: CmodFormat::Binary,
            generate_normals: true,
            apply_transforms: true,
            weld_vertices: true,
        },
    )?;
    assert!(bin_bytes.starts_with(b"#celmodel_binary"));
    let bin_model = load_cmod(&bin_bytes)?;

    assert_eq!(ascii_model.meshes.len(), bin_model.meshes.len());
    let converted_tris: usize = bin_model
        .meshes
        .iter()
        .flat_map(|m| &m.groups)
        .map(|g| g.indices.len() / 3)
        .sum();
    assert_eq!(converted_tris, expected_faces);
    assert!(
        bin_model.meshes[0]
            .vertex_desc
            .find(VertexAttributeSemantic::Normal)
            .is_some()
    );
    Ok(())
}

#[test]
fn cmodfix_roundtrips_upstream_testmodel_and_normalizes_bounds() -> Result<(), ToolError> {
    let raw_bin = read_fixture("testmodel.cmod")?;
    let raw_txt = read_fixture("testmodel.cmod.txt")?;

    // Binary -> ASCII -> Binary round-trip preserves structure and material/mesh counts.
    let to_ascii = fix_cmod_bytes(
        &raw_bin,
        &CmodFixOptions {
            format: CmodFormat::Ascii,
            remove_degenerate: false,
            ..CmodFixOptions::default()
        },
    )?;
    assert!(to_ascii.starts_with(b"#celmodel__ascii"));
    let parsed_from_fixed = load_cmod(&to_ascii)?;
    let parsed_reference = load_cmod(&raw_txt)?;
    assert_eq!(
        parsed_from_fixed.materials.len(),
        parsed_reference.materials.len()
    );
    assert_eq!(
        parsed_from_fixed.meshes.len(),
        parsed_reference.meshes.len()
    );

    // Normalize + crease normals + tangents + weld.
    let processed_bytes = fix_cmod_bytes(
        &raw_txt,
        &CmodFixOptions {
            format: CmodFormat::Binary,
            weld_vertices: true,
            weld_epsilon: 1e-5,
            generate_normals: true,
            crease_angle_deg: 45.0,
            generate_tangents: true,
            normalize_bounds: true,
            remove_degenerate: true,
        },
    )?;
    let processed: CmodModel = load_cmod(&processed_bytes)?;
    assert_eq!(processed.meshes.len(), parsed_reference.meshes.len());
    for mesh in &processed.meshes {
        assert!(
            mesh.vertex_desc
                .find(VertexAttributeSemantic::Normal)
                .is_some()
        );
        assert!(
            mesh.vertex_desc
                .find(VertexAttributeSemantic::Tangent)
                .is_some()
        );
        let pos_attr = mesh
            .vertex_desc
            .find(VertexAttributeSemantic::Position)
            .ok_or_else(|| ToolError::InvalidArgument(String::from("missing position")))?;
        let stride = mesh.vertex_desc.stride_words();
        for v in 0..mesh.vertex_count as usize {
            let base = v * stride + pos_attr.offset_words;
            let x = f32::from_bits(mesh.vertex_data[base]);
            let y = f32::from_bits(mesh.vertex_data[base + 1]);
            let z = f32::from_bits(mesh.vertex_data[base + 2]);
            let r = (x * x + y * y + z * z).sqrt();
            assert!(r <= 1.001, "normalized radius {r} exceeded unit sphere");
        }
    }
    Ok(())
}

#[test]
fn cmodfix_rejects_invalid_parameters() -> Result<(), ToolError> {
    let raw_bin = read_fixture("testmodel.cmod")?;
    let bad_eps = fix_cmod_bytes(
        &raw_bin,
        &CmodFixOptions {
            weld_epsilon: 0.0,
            ..CmodFixOptions::default()
        },
    );
    assert!(matches!(bad_eps, Err(ToolError::InvalidArgument(_))));

    let bad_angle = fix_cmod_bytes(
        &raw_bin,
        &CmodFixOptions {
            crease_angle_deg: 181.0,
            ..CmodFixOptions::default()
        },
    );
    assert!(matches!(bad_angle, Err(ToolError::InvalidArgument(_))));
    Ok(())
}

#[test]
fn cmodsphere_generates_oblate_ellipsoid_with_tangents_and_texture() -> Result<(), ToolError> {
    let opts = CmodSphereOptions {
        slices: 16,
        stacks: 8,
        radius: 2.0,
        oblateness: 0.25,
        include_tangents: true,
        texture: Some(String::from("earth.*")),
        format: CmodFormat::Binary,
    };
    let model = generate_cmod_sphere(&opts)?;
    assert_eq!(model.materials.len(), 1);
    assert_eq!(
        model.materials[0].map(TextureSemantic::DiffuseMap),
        Some("earth.*")
    );
    assert_eq!(model.meshes.len(), 1);
    let mesh = &model.meshes[0];
    assert_eq!(mesh.vertex_count, (opts.stacks + 1) * (opts.slices + 1));
    assert_eq!(mesh.groups[0].prim, PrimitiveGroupType::TriList);
    assert_eq!(
        mesh.groups[0].indices.len(),
        (opts.stacks * opts.slices * 6) as usize
    );
    assert!(
        mesh.vertex_desc
            .find(VertexAttributeSemantic::Tangent)
            .is_some()
    );

    let bin = generate_cmod_sphere_bytes(&opts)?;
    let decoded = load_cmod(&bin)?;
    assert_eq!(decoded, model);

    let bad_slices = generate_cmod_sphere(&CmodSphereOptions {
        slices: 2,
        ..CmodSphereOptions::default()
    });
    assert!(matches!(bad_slices, Err(ToolError::InvalidArgument(_))));
    let bad_oblate = generate_cmod_sphere(&CmodSphereOptions {
        oblateness: 1.0,
        ..CmodSphereOptions::default()
    });
    assert!(matches!(bad_oblate, Err(ToolError::InvalidArgument(_))));
    Ok(())
}

#[test]
fn cli_executes_3dstocmod_cmodfix_and_cmodsphere_end_to_end() -> Result<(), ToolError> {
    let ico_path = upstream_data_dir().join("icosphere.3ds");
    let out_3ds = temp_file_path("ico_converted");
    let out_fix = temp_file_path("ico_fixed");
    let out_sphere = temp_file_path("sphere_gen");

    let msg1 = run_cli(&[
        String::from("3dstocmod"),
        ico_path.to_string_lossy().into_owned(),
        out_3ds.to_string_lossy().into_owned(),
        String::from("--binary"),
        String::from("--weld"),
    ])?;
    assert!(msg1.contains("3dstocmod: wrote"));

    let msg2 = run_cli(&[
        String::from("cmodfix"),
        out_3ds.to_string_lossy().into_owned(),
        out_fix.to_string_lossy().into_owned(),
        String::from("--ascii"),
        String::from("--normals"),
        String::from("--crease-angle"),
        String::from("60"),
        String::from("--tangents"),
        String::from("--normalize"),
    ])?;
    assert!(msg2.contains("cmodfix: wrote"));
    let fixed_bytes = fs::read(&out_fix)?;
    assert!(fixed_bytes.starts_with(b"#celmodel__ascii"));
    let fixed_model = load_cmod(&fixed_bytes)?;
    assert_eq!(fixed_model.meshes.len(), 1);

    let msg3 = run_cli(&[
        String::from("cmodsphere"),
        out_sphere.to_string_lossy().into_owned(),
        String::from("--slices"),
        String::from("12"),
        String::from("--stacks"),
        String::from("6"),
        String::from("--tangents"),
        String::from("--binary"),
    ])?;
    assert!(msg3.contains("cmodsphere: wrote"));
    let sphere_model = load_cmod(&fs::read(&out_sphere)?)?;
    assert_eq!(sphere_model.meshes[0].vertex_count, 7 * 13);

    let help = run_cli(&[String::from("--help")])?;
    assert!(help.contains("3dstocmod"));
    let ver = run_cli(&[String::from("--version")])?;
    assert!(ver.starts_with("alestia-tools "));

    let _ = fs::remove_file(&out_3ds);
    let _ = fs::remove_file(&out_fix);
    let _ = fs::remove_file(&out_sphere);
    Ok(())
}
