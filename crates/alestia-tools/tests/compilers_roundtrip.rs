//! Round-trip and CLI tests for `xyzv2bin`, `bin2xyzv`, `spice2xyzv`, `stardb`, and `xindex`
//! (`US-S12-02`, `FR-046`).

use std::fs;
use std::path::PathBuf;

use alestia_astro::{J2000, KM_PER_AU, KeplerElements};
use alestia_core::loaders::star_loader::{load_cross_index, load_stars_dat};
use alestia_engine::{CrossIndexEntry, StarCatalog, StarDatabase, StarNameDatabase, StellarClass};
use alestia_ephem::sampled::{SampledOrbitXyzv, TrajectoryInterpolation};
use alestia_ephem::{EllipticalOrbit, Orbit};
use alestia_math::Vec3;
use alestia_tools::{
    Endianness, StarBinaryRecord, StarDbVersion, ToolError, bin_to_xyzv, compile_stc_to_stars_dat,
    dump_cross_index, dump_stars_dat, parse_cross_index_text, run_cli, sample_orbit_to_xyzv,
    write_cross_index, write_stars_dat, xyzv_to_bin,
};

fn temp_path(tag: &str, ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("alestia_tools_{tag}_{}.{ext}", std::process::id()))
}

#[test]
fn xyzv2bin_and_bin2xyzv_roundtrip_little_and_big_endian() -> Result<(), ToolError> {
    let sample_xyzv = "\
# Spacecraft trajectory
2451545.0 1000.0 2000.0 3000.0 1.25 -0.5 0.75
2451546.0 108640.0 156800.0 94800.0 1.15 -0.4 0.65
2451547.0 208000.0 120000.0 151000.0 1.05 -0.3 0.55
";
    let ref_orbit = SampledOrbitXyzv::from_xyzv_str(sample_xyzv, TrajectoryInterpolation::Cubic)?;

    for endian in [Endianness::Little, Endianness::Big] {
        let bin = xyzv_to_bin(sample_xyzv, endian)?;
        assert!(bin.starts_with(b"CELXYZV\0"));
        let decoded = SampledOrbitXyzv::from_xyzvbin(&bin, TrajectoryInterpolation::Cubic)?;

        let back_ascii = bin_to_xyzv(&bin)?;
        let re_parsed =
            SampledOrbitXyzv::from_xyzv_str(&back_ascii, TrajectoryInterpolation::Cubic)?;

        for t in [2_451_545.0, 2_451_545.5, 2_451_546.25, 2_451_547.0] {
            let p_ref = ref_orbit.position_at_time(t);
            let p_bin = decoded.position_at_time(t);
            let p_txt = re_parsed.position_at_time(t);
            assert!((p_ref - p_bin).length() < 1e-7);
            assert!((p_ref - p_txt).length() < 1e-7);
        }
    }
    Ok(())
}

#[test]
fn sample_orbit_to_xyzv_emits_valid_trajectory() -> Result<(), ToolError> {
    let elements = KeplerElements {
        semimajor_axis: KM_PER_AU,
        eccentricity: 0.0167,
        inclination: 0.0,
        long_ascending_node: 0.0,
        arg_pericenter: 0.0,
        mean_anomaly: 0.0,
        period: 365.25,
    };
    let orbit = EllipticalOrbit::new(&elements, J2000)
        .map_err(|err| ToolError::InvalidArgument(format!("kepler error: {err}")))?;
    let xyzv = sample_orbit_to_xyzv(&orbit, J2000, J2000 + 10.0, 2.5)?;
    let sampled = SampledOrbitXyzv::from_xyzv_str(&xyzv, TrajectoryInterpolation::Cubic)?;
    assert_eq!(sampled.len(), 5);
    assert!((sampled.position_at_time(J2000) - orbit.position_at_time(J2000)).length() < 1e-6);
    Ok(())
}

#[test]
fn stardb_compiles_stc_and_roundtrips_v1_and_v2() -> Result<(), ToolError> {
    let stc = r#"
32349 "Sirius"
{
    RA 101.287
    Dec -16.716
    Distance 8.601
    SpectralType "A1V"
    AppMag -1.46
}

71683 "Alpha Centauri A"
{
    RA 219.902
    Dec -60.834
    Distance 4.365
    SpectralType "G2V"
    AppMag -0.01
}
"#;
    for version in [StarDbVersion::V1, StarDbVersion::V2] {
        let bin = compile_stc_to_stars_dat(stc, version)?;
        assert!(bin.starts_with(b"CELSTARS"));
        let mut db = StarDatabase::new();
        let mut diags = Vec::new();
        let loaded = load_stars_dat(&bin, &mut db, &mut diags)?;
        assert_eq!(loaded, 2);
        assert!(diags.is_empty());
        assert!(db.get(32349).is_some());
        assert!(db.get(71683).is_some());

        let dump = dump_stars_dat(&bin)?;
        assert!(dump.contains("32349 "));
        assert!(dump.contains("71683 "));
    }

    // Explicit binary record round-trip including Y dwarf in V2.
    let recs = vec![
        StarBinaryRecord {
            catalog_number: 500,
            position: Vec3::new(1.5, -2.25, 3.75),
            abs_mag: 14.5,
            spectral_class: StellarClass::parse("Y0"),
        },
        StarBinaryRecord {
            catalog_number: 10,
            position: Vec3::new(0.0, 0.0, 0.0),
            abs_mag: 4.83,
            spectral_class: StellarClass::parse("G2V"),
        },
    ];
    let bin = write_stars_dat(&recs, StarDbVersion::V2)?;
    let mut db = StarDatabase::new();
    let mut diags = Vec::new();
    assert_eq!(load_stars_dat(&bin, &mut db, &mut diags)?, 2);
    let sun = db
        .get(10)
        .ok_or_else(|| ToolError::InvalidArgument(String::from("missing star 10")))?;
    assert!((sun.abs_mag() - 4.83).abs() < 0.01);
    Ok(())
}

#[test]
fn xindex_builds_and_dumps_celindex_cross_index() -> Result<(), ToolError> {
    let text = "\
# HD -> HIP mappings
48915 32349
128620:71683
";
    let entries = parse_cross_index_text(text)?;
    assert_eq!(
        entries,
        vec![
            CrossIndexEntry {
                catalog_number: 48915,
                celestia_number: 32349
            },
            CrossIndexEntry {
                catalog_number: 128620,
                celestia_number: 71683
            },
        ]
    );
    let bin = write_cross_index(&entries)?;
    assert!(bin.starts_with(b"CELINDEX"));

    let mut names = StarNameDatabase::new();
    let count = load_cross_index(&bin, StarCatalog::HenryDraper, &mut names)?;
    assert_eq!(count, 2);
    assert_eq!(names.find_catalog_number_by_name("HD 48915"), Some(32349));
    assert_eq!(names.find_catalog_number_by_name("HD 128620"), Some(71683));

    let dumped = dump_cross_index(&bin)?;
    assert!(dumped.contains("48915 32349"));
    assert!(dumped.contains("128620 71683"));
    Ok(())
}

#[test]
fn cli_runs_xyzv2bin_stardb_xindex_and_spice2xyzv() -> Result<(), ToolError> {
    let in_xyzv = temp_path("traj_in", "xyzv");
    let out_bin = temp_path("traj_out", "xyzvbin");
    let out_xyzv = temp_path("traj_back", "xyzv");
    fs::write(
        &in_xyzv,
        "2451545.0 10.0 20.0 30.0 0.1 0.2 0.3\n2451546.0 100.0 200.0 300.0 0.1 0.2 0.3\n",
    )?;

    let m1 = run_cli(&[
        String::from("xyzv2bin"),
        in_xyzv.to_string_lossy().into_owned(),
        out_bin.to_string_lossy().into_owned(),
        String::from("--be"),
    ])?;
    assert!(m1.contains("xyzv2bin: wrote"));

    let m2 = run_cli(&[
        String::from("bin2xyzv"),
        out_bin.to_string_lossy().into_owned(),
        out_xyzv.to_string_lossy().into_owned(),
    ])?;
    assert!(m2.contains("bin2xyzv: wrote"));

    let in_stc = temp_path("stars_in", "stc");
    let out_stars = temp_path("stars_out", "dat");
    fs::write(
        &in_stc,
        "32349 \"Sirius\" { RA 101.287 Dec -16.716 Distance 8.601 SpectralType \"A1V\" AppMag -1.46 }\n",
    )?;
    let m3 = run_cli(&[
        String::from("stardb"),
        String::from("build"),
        in_stc.to_string_lossy().into_owned(),
        out_stars.to_string_lossy().into_owned(),
        String::from("--v2"),
    ])?;
    assert!(m3.contains("stardb build: wrote"));
    let dump_stars = run_cli(&[
        String::from("stardb"),
        String::from("dump"),
        out_stars.to_string_lossy().into_owned(),
    ])?;
    assert!(dump_stars.contains("32349 "));

    let in_xidx = temp_path("xidx_in", "txt");
    let out_xidx = temp_path("xidx_out", "dat");
    fs::write(&in_xidx, "48915 32349\n")?;
    let m4 = run_cli(&[
        String::from("xindex"),
        String::from("build"),
        in_xidx.to_string_lossy().into_owned(),
        out_xidx.to_string_lossy().into_owned(),
    ])?;
    assert!(m4.contains("xindex build: wrote 1 entries"));
    let dump_xidx = run_cli(&[
        String::from("xindex"),
        String::from("dump"),
        out_xidx.to_string_lossy().into_owned(),
    ])?;
    assert!(dump_xidx.contains("48915 32349"));

    #[cfg(not(feature = "spice"))]
    {
        let spice_err = run_cli(&[String::from("spice2xyzv")]);
        assert!(matches!(
            spice_err,
            Err(ToolError::FeatureDisabled("spice"))
        ));
    }

    #[cfg(feature = "spice")]
    {
        let spice_ok = run_cli(&[
            String::from("spice2xyzv"),
            String::from("--kernel"),
            String::from("de440.bsp"),
            String::from("--kernel"),
            String::from("naif0012.tls"),
        ])?;
        assert!(spice_ok.contains("2 kernel(s)"));
    }

    for p in [
        in_xyzv, out_bin, out_xyzv, in_stc, out_stars, in_xidx, out_xidx,
    ] {
        let _ = fs::remove_file(p);
    }
    Ok(())
}

#[cfg(feature = "spice")]
#[test]
fn spice_orbit_to_xyzv_samples_mock_provider() -> Result<(), ToolError> {
    use std::sync::Arc;

    use alestia_ephem::spice::{SpiceError, SpiceOrbit, SpiceState, SpiceStateProvider};
    use alestia_math::{DMat3, DVec3};
    use alestia_tools::{build_spice_manifest, spice_orbit_to_xyzv};

    struct CircularSpiceProvider;
    impl SpiceStateProvider for CircularSpiceProvider {
        fn compute_state(
            &self,
            _target: &str,
            _origin: &str,
            _frame: &str,
            tdb: f64,
        ) -> Result<SpiceState, SpiceError> {
            let theta = (tdb - J2000) * 0.0172;
            Ok(SpiceState {
                position_km: DVec3::new(KM_PER_AU * theta.cos(), KM_PER_AU * theta.sin(), 0.0),
                velocity_km_per_day: DVec3::new(
                    -2_573_000.0 * theta.sin(),
                    2_573_000.0 * theta.cos(),
                    0.0,
                ),
            })
        }

        fn frame_transform(
            &self,
            _from_frame: &str,
            _to_frame: &str,
            _tdb: f64,
        ) -> Result<DMat3, SpiceError> {
            Ok(DMat3::IDENTITY)
        }
    }

    let manifest = build_spice_manifest(&["de440.bsp", "naif0012.tls"])?;
    let orbit = SpiceOrbit::new(
        Arc::new(CircularSpiceProvider),
        manifest,
        "EARTH",
        "SSB",
        "J2000",
        365.25,
        2.0 * KM_PER_AU,
    );
    let xyzv = spice_orbit_to_xyzv(&orbit, J2000, J2000 + 4.0, 1.0)?;
    let parsed = SampledOrbitXyzv::from_xyzv_str(&xyzv, TrajectoryInterpolation::Cubic)?;
    assert_eq!(parsed.len(), 5);
    Ok(())
}
