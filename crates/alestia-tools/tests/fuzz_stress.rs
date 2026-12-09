//! Deterministic parser fuzz-stress suite and workspace security/policy audit (`US-S12-04`, `NFR-003`).

use std::fs;
use std::path::PathBuf;

use alestia_core::loaders::dsc_loader::load_dsc;
use alestia_core::loaders::ssc_loader::load_ssc;
use alestia_core::loaders::star_loader::{
    StcLoaderState, load_cross_index, load_stars_dat, load_stc,
};
use alestia_core::{CelestiaConfig, read_celestia_config_str};
use alestia_engine::{
    DsoDatabase, SolarSystemCatalog, StarCatalog, StarDatabase, StarNameDatabase,
    UserCategoryManager,
};
use alestia_ephem::sampled::{
    SampledOrbit, SampledOrbitXyzv, SampledOrientation, TrajectoryInterpolation,
};
use alestia_model::{load_3ds, load_cmod};
use alestia_script::{CelxRunner, SandboxLimits, ScriptHost, parse_cel_script};
use alestia_tools::{ToolError, audit_workspace, run_cli};

struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "modulo by usize bound guarantees value fits in usize"
        )]
        {
            (self.next_u64() as usize) % bound
        }
    }

    fn random_bytes(&mut self, max_len: usize) -> Vec<u8> {
        let len = self.next_usize(max_len + 1);
        let mut buf = Vec::with_capacity(len);
        for _ in 0..len {
            buf.push((self.next_u64() & 0xff) as u8);
        }
        buf
    }

    fn mutate(&mut self, base: &[u8]) -> Vec<u8> {
        let mut out = base.to_vec();
        if out.is_empty() {
            return self.random_bytes(32);
        }
        let ops = 1 + self.next_usize(4);
        for _ in 0..ops {
            match self.next_usize(4) {
                0 if !out.is_empty() => {
                    let pos = self.next_usize(out.len());
                    out[pos] ^= 1_u8 << (self.next_usize(8) as u8);
                }
                1 if !out.is_empty() => {
                    let pos = self.next_usize(out.len());
                    out[pos] = (self.next_u64() & 0xff) as u8;
                }
                2 if out.len() > 2 => {
                    let new_len = 1 + self.next_usize(out.len());
                    out.truncate(new_len);
                }
                _ => {
                    let pos = self.next_usize(out.len() + 1);
                    out.insert(pos, (self.next_u64() & 0xff) as u8);
                }
            }
        }
        out
    }
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

#[test]
fn fuzz_stress_3ds_and_cmod_parsers_never_panic_or_oom() -> Result<(), ToolError> {
    let data_dir = workspace_root()
        .join("crates")
        .join("alestia-model")
        .join("tests")
        .join("data");
    let seed_3ds = fs::read(data_dir.join("icosphere.3ds"))?;
    let seed_cmod_bin = fs::read(data_dir.join("testmodel.cmod"))?;
    let seed_cmod_txt = fs::read(data_dir.join("testmodel.cmod.txt"))?;

    // Explicit adversarial OOM headers must return typed errors, never panic/OOM.
    assert!(load_cmod(b"#celmodel__ascii\nmesh\nvertexdesc\nposition f3\nend_vertexdesc\nvertices 999999999\nend_mesh\n").is_err());
    assert!(
        load_3ds(&[
            0x4d, 0x4d, 0xff, 0xff, 0xff, 0x7f, 0x3d, 0x3d, 0xff, 0xff, 0xff, 0x7f
        ])
        .is_err()
    );

    let mut rng = SplitMix64::new(0x3D5C_0D01_2026_0001);
    for i in 0..400 {
        let candidate_3ds = if i % 2 == 0 {
            rng.mutate(&seed_3ds)
        } else {
            rng.random_bytes(256)
        };
        let _ = load_3ds(&candidate_3ds);

        let candidate_cmod = match i % 3 {
            0 => rng.mutate(&seed_cmod_bin),
            1 => rng.mutate(&seed_cmod_txt),
            _ => rng.random_bytes(256),
        };
        let _ = load_cmod(&candidate_cmod);
    }
    Ok(())
}

#[test]
fn fuzz_stress_catalog_and_binary_star_loaders_never_panic_or_oom() {
    // Adversarial huge count headers in stars.dat and CELINDEX.
    let mut bad_stars = Vec::new();
    bad_stars.extend_from_slice(b"CELSTARS");
    bad_stars.extend_from_slice(&0x0200_u16.to_le_bytes());
    bad_stars.extend_from_slice(&u32::MAX.to_le_bytes());
    let mut star_db = StarDatabase::new();
    let mut diags = Vec::new();
    assert!(load_stars_dat(&bad_stars, &mut star_db, &mut diags).is_err());

    let mut bad_xidx = Vec::new();
    bad_xidx.extend_from_slice(b"CELINDEX");
    bad_xidx.extend_from_slice(&0x0100_u16.to_le_bytes());
    bad_xidx.extend_from_slice(&[1, 2, 3]); // misaligned trailing bytes
    let mut name_db = StarNameDatabase::new();
    assert!(load_cross_index(&bad_xidx, StarCatalog::HenryDraper, &mut name_db).is_err());

    let seed_cfg = br#"Configuration { SRGBRendering true ToneMappingMode "ACES" StarDatabase "data/stars.dat" }"#;
    let seed_stc = br#"32349 "Sirius" { RA 101.287 Dec -16.716 Distance 8.601 SpectralType "A1V" AppMag -1.46 }"#;
    let seed_ssc =
        br#""Earth" "Sol" { Radius 6378.137 EllipticalOrbit { Period 1.0 SemiMajorAxis 1.0 } }"#;
    let seed_dsc =
        br#"Galaxy "M31" { RA 0.712 Dec 41.269 Distance 2.5e6 Type "Sb" Radius 110000 }"#;

    let mut rng = SplitMix64::new(0xCA7A_1065_2026_0002);
    for i in 0..300 {
        let raw = rng.random_bytes(192);
        let mut db = StarDatabase::new();
        let mut d = Vec::new();
        let _ = load_stars_dat(&raw, &mut db, &mut d);
        let mut ndb = StarNameDatabase::new();
        let _ = load_cross_index(&raw, StarCatalog::Sao, &mut ndb);

        let cfg_mut = String::from_utf8_lossy(&rng.mutate(seed_cfg)).into_owned();
        let mut cfg = CelestiaConfig::default();
        let _ = read_celestia_config_str(&cfg_mut, &mut cfg);

        let stc_mut = String::from_utf8_lossy(&rng.mutate(seed_stc)).into_owned();
        let mut stc_db = StarDatabase::new();
        let mut cats = UserCategoryManager::new();
        let mut state = StcLoaderState::new();
        let mut stc_diags = Vec::new();
        let _ = load_stc(
            &stc_mut,
            &mut stc_db,
            &mut cats,
            &mut state,
            &mut stc_diags,
            "",
        );

        let ssc_mut = String::from_utf8_lossy(&rng.mutate(seed_ssc)).into_owned();
        let mut ssys = SolarSystemCatalog::new();
        let mut ssc_diags = Vec::new();
        let _ = load_ssc(&ssc_mut, &mut ssys, &mut cats, &mut ssc_diags, "");

        let dsc_mut = String::from_utf8_lossy(&rng.mutate(seed_dsc)).into_owned();
        let mut dso_db = DsoDatabase::new();
        let mut dsc_diags = Vec::new();
        let _ = load_dsc(&dsc_mut, &mut dso_db, &mut cats, &mut dsc_diags, "");

        if i % 5 == 0 {
            let mut bin = Vec::from(&b"CELXYZV\0"[..]);
            bin.extend_from_slice(&rng.random_bytes(128));
            let _ = SampledOrbitXyzv::from_xyzvbin(&bin, TrajectoryInterpolation::Cubic);
            let txt = String::from_utf8_lossy(&raw).into_owned();
            let _ = SampledOrbit::from_xyz_str(&txt, TrajectoryInterpolation::Linear);
            let _ = SampledOrbitXyzv::from_xyzv_str(&txt, TrajectoryInterpolation::Cubic);
            let _ = SampledOrientation::from_q_str(&txt);
        }
    }
}

#[test]
fn fuzz_stress_cel_and_celx_sandbox_enforce_safety_bounds() {
    let seed_cel = br#"{ select { object "Sol/Earth" } wait { duration 0.5 } setorientation { angle 45 axis [0 1 0] } }"#;
    let mut rng = SplitMix64::new(0x5C81_B700_2026_0003);
    for _ in 0..250 {
        let text = String::from_utf8_lossy(&rng.mutate(seed_cel)).into_owned();
        let _ = parse_cel_script(&text);
    }

    // Verify sandbox fuel limit terminates hostile infinite loop deterministically.
    let host = std::sync::Arc::new(std::sync::Mutex::new(ScriptHost::with_standard_universe()));
    let limits = SandboxLimits {
        max_memory_bytes: 2 * 1024 * 1024,
        max_fuel_per_tick: 5_000,
        max_total_fuel: 10_000,
    };
    let runner_res = CelxRunner::new("while true do end", host, limits);
    assert!(runner_res.is_ok());
    if let Ok(mut runner) = runner_res {
        let mut terminated = false;
        for _ in 0..5 {
            if runner.tick(0.016).is_err() {
                terminated = true;
                break;
            }
        }
        assert!(
            terminated,
            "infinite Lua loop must be terminated by sandbox fuel"
        );
    }
}

#[test]
fn workspace_security_and_policy_audit_passes_cleanly() -> Result<(), ToolError> {
    let root = workspace_root();
    let report = audit_workspace(&root)?;
    assert_eq!(report.tier1_entrypoints_checked, 10);
    assert_eq!(report.tier2_entrypoints_checked, 6);
    assert!(report.files_scanned >= 50);
    assert!(report.lockfile_packages >= 50);
    assert_eq!(
        report.unsafe_violations, 0,
        "findings: {:?}",
        report.findings
    );
    assert_eq!(
        report.panic_or_unwrap_hits, 0,
        "findings: {:?}",
        report.findings
    );
    assert_eq!(
        report.allow_attribute_hits, 0,
        "findings: {:?}",
        report.findings
    );
    assert!(report.license_policy_ok);
    assert!(report.is_clean(), "audit findings: {:?}", report.findings);

    let cli_out = run_cli(&[String::from("audit"), root.to_string_lossy().into_owned()])?;
    assert!(cli_out.contains("Overall status:                     PASS"));

    let cli_json = run_cli(&[
        String::from("audit"),
        root.to_string_lossy().into_owned(),
        String::from("--json"),
    ])?;
    assert!(cli_json.contains("\"clean\": true"));
    Ok(())
}
