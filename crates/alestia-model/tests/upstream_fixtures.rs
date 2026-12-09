//! Integration tests porting upstream Celestia `cmod_bin_ascii_roundtrip_test.cpp`
//! and `3ds_load_test.cpp` against real upstream binary fixtures.

use alestia_model::{load_3ds, load_cmod, write_cmod_ascii, write_cmod_binary};

#[test]
fn cmod_binary_to_ascii_to_binary_roundtrip_matches_upstream_bytes() -> Result<(), String> {
    let source_binary = include_bytes!("data/testmodel.cmod");
    let source_ascii = include_str!("data/testmodel.cmod.txt");

    let model_from_binary = load_cmod(source_binary).map_err(|e| e.to_string())?;
    let ascii_out = write_cmod_ascii(&model_from_binary);
    let model_from_ascii = load_cmod(ascii_out.as_bytes()).map_err(|e| e.to_string())?;
    let roundtripped_binary = write_cmod_binary(&model_from_ascii).map_err(|e| e.to_string())?;

    assert_eq!(source_binary.as_slice(), roundtripped_binary.as_slice());

    // Verify upstream ASCII fixture parses to the exact same model structure
    let fixture_ascii_model = load_cmod(source_ascii.as_bytes()).map_err(|e| e.to_string())?;
    assert_eq!(fixture_ascii_model.materials.len(), 2);
    assert_eq!(fixture_ascii_model.meshes.len(), 1);
    assert_eq!(fixture_ascii_model.meshes[0].vertex_count, 3);
    assert_eq!(fixture_ascii_model.meshes[0].groups.len(), 6);
    Ok(())
}

#[test]
fn loads_upstream_icosphere_3ds_fixture() -> Result<(), String> {
    let bytes = include_bytes!("data/icosphere.3ds");
    let scene = load_3ds(bytes).map_err(|e| e.to_string())?;

    assert_eq!(scene.materials.len(), 1);
    assert_eq!(scene.models.len(), 1);

    let mut mesh_count = 0_usize;
    let mut face_count = 0_usize;
    let mut vertex_count = 0_usize;
    for model in &scene.models {
        mesh_count += model.meshes.len();
        for mesh in &model.meshes {
            face_count += mesh.faces.len();
            vertex_count += mesh.points.len();
        }
    }

    assert_eq!(mesh_count, 1);
    assert_eq!(face_count, 80);
    assert_eq!(vertex_count, 63);
    Ok(())
}
