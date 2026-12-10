#![forbid(unsafe_code)]
//! Deterministic core performance benchmark suite for Alestia (`US-S13-06`, `NFR-001`, `NFR-004`).

use core::hint::black_box;
use std::process::ExitCode;
use std::time::Instant;

use alestia_astro::J2000;
use alestia_ephem::Orbit;
use alestia_ephem::tass17::{Tass17Moon, Tass17Orbit};
use alestia_ephem::vsop87::{Vsop87Body, Vsop87Orbit};
use alestia_tools::{ProfileConfig, run_frame_budget_profile};
use alestia_util::{Parser, R128};

const SAMPLE_CATALOG: &str = r#"{
    Class "planet"
    Radius 6378.137
    Oblateness 0.00335
    Color [0.42 0.68 1.0]
    Atmosphere { Height 60 Mie 0.001 }
}"#;

fn bench_vsop87(iterations: u32) -> Result<f64, String> {
    let mut orbits = Vec::with_capacity(Vsop87Body::ALL.len());
    for body in Vsop87Body::ALL {
        let orbit = Vsop87Orbit::new(body).map_err(|err| err.to_string())?;
        orbits.push(orbit);
    }

    let start = Instant::now();
    let mut checksum = 0.0_f64;
    for step in 0..iterations {
        let jd = J2000 + f64::from(step) * 0.5;
        for orbit in &orbits {
            checksum += black_box(orbit.position_at_time(black_box(jd))).x;
        }
    }
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;
    black_box(checksum);
    Ok(elapsed_ms)
}

fn bench_tass17(iterations: u32) -> Result<f64, String> {
    let mut orbits = Vec::with_capacity(Tass17Moon::ALL.len());
    for moon in Tass17Moon::ALL {
        let orbit = Tass17Orbit::new(moon).map_err(|err| err.to_string())?;
        orbits.push(orbit);
    }

    let start = Instant::now();
    let mut checksum = 0.0_f64;
    for step in 0..iterations {
        let jd = J2000 + f64::from(step) * 0.25;
        for orbit in &orbits {
            checksum += black_box(orbit.position_at_time(black_box(jd))).x;
        }
    }
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;
    black_box(checksum);
    Ok(elapsed_ms)
}

fn bench_util_codec_and_parser(iterations: u32) -> Result<f64, String> {
    let start = Instant::now();
    let mut total_keys = 0_usize;
    for step in 0..iterations {
        let val = 149_597_870.7 + f64::from(step) * 0.001;
        let encoded = R128::from_f64(black_box(val)).encode_base64();
        let decoded = R128::decode_base64(&encoded)
            .ok_or_else(|| "R128 Base64 roundtrip failed".to_owned())?;
        black_box(decoded.to_f64());

        let mut parser = Parser::from_str(black_box(SAMPLE_CATALOG));
        let table = parser.read_hash().map_err(|err| err.to_string())?;
        total_keys += table.len();
    }
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;
    black_box(total_keys);
    Ok(elapsed_ms)
}

fn run_all() -> Result<(), String> {
    let vsop_iters = 2_000_u32;
    let vsop_total_ms = bench_vsop87(vsop_iters)?;
    let vsop_evals = f64::from(vsop_iters) * 9.0;
    let vsop_per_eval_us = (vsop_total_ms * 1_000.0) / vsop_evals;

    let tass_iters = 500_u32;
    let tass_total_ms = bench_tass17(tass_iters)?;
    let tass_evals = f64::from(tass_iters) * 8.0;
    let tass_per_eval_us = (tass_total_ms * 1_000.0) / tass_evals;

    let util_iters = 1_000_u32;
    let util_total_ms = bench_util_codec_and_parser(util_iters)?;
    let util_per_iter_us = (util_total_ms * 1_000.0) / f64::from(util_iters);

    let profile = run_frame_budget_profile(&ProfileConfig::default())
        .map_err(|err| format!("frame budget profile failed: {err}"))?;

    println!("Alestia Core Benchmarks (v1.0 GA verification)");
    println!(
        "  VSOP87 (9 bodies x {vsop_iters}): {vsop_total_ms:.2} ms total ({vsop_per_eval_us:.2} us/eval)"
    );
    println!(
        "  TASS17 (8 moons  x {tass_iters}): {tass_total_ms:.2} ms total ({tass_per_eval_us:.2} us/eval)"
    );
    println!(
        "  Util R128 + Parser (x {util_iters}): {util_total_ms:.2} ms total ({util_per_iter_us:.2} us/iter)"
    );
    println!(
        "  Frame Profile ({} stars, {} frames): startup={:.2} ms, p50={:.3} ms, p95={:.3} ms, jitter={:.3} ms",
        profile.star_count,
        profile.frames_measured,
        profile.startup_ms,
        profile.frame_latency.p50_ms,
        profile.frame_latency.p95_ms,
        profile.frame_latency.jitter_p99_minus_p50_ms,
    );
    Ok(())
}

fn main() -> ExitCode {
    match run_all() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("core_benchmarks error: {err}");
            ExitCode::FAILURE
        }
    }
}
