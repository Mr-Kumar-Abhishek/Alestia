//! Deterministic startup and frame-budget profiling harness (`US-S12-03`, `NFR-001`, `NFR-004`).

use std::fmt::Write as _;
use std::time::Instant;

use alestia_astro::{J2000, mag_to_irradiance};
use alestia_core::loaders::star_loader::load_stars_dat;
use alestia_engine::{
    DepthExtent, STAR_OCTREE_SPLIT_THRESHOLD, Simulation, Star, StarDatabase, StarOctree,
    StarOctreeVisibleObjectsProcessor, StellarClass, partition_depth_intervals,
};
use alestia_ephem::Orbit;
use alestia_ephem::vsop87::{Vsop87Body, Vsop87Orbit};
use alestia_math::{Plane, Vec3};

use crate::error::ToolError;
use crate::stardb_tools::{StarBinaryRecord, StarDbVersion, write_stars_dat};

/// Maximum stars allowed in a single synthetic profiling run (OOM safety guard).
pub const MAX_PROFILE_STARS: usize = 250_000;
/// Maximum frames allowed in a single profiling run.
pub const MAX_PROFILE_FRAMES: usize = 10_000;

/// Performance budget thresholds defined by `NFR-001` and `NFR-004`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameBudgetSpec {
    /// Maximum startup latency (catalog load + octree + ephemeris init) in milliseconds (`< 2000 ms`).
    pub max_startup_ms: f64,
    /// Maximum `p95` per-frame simulation/culling/partitioning time in milliseconds (`<= 16.6 ms`).
    pub max_frame_p95_ms: f64,
    /// Maximum frame-time jitter `p99 - p50` in milliseconds (`< 4.0 ms`).
    pub max_jitter_p99_minus_p50_ms: f64,
}

impl Default for FrameBudgetSpec {
    fn default() -> Self {
        Self {
            max_startup_ms: 2_000.0,
            max_frame_p95_ms: 16.6,
            max_jitter_p99_minus_p50_ms: 4.0,
        }
    }
}

/// Configuration for [`run_frame_budget_profile`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileConfig {
    /// Number of synthetic catalog stars compiled, loaded, and indexed into `StarOctree`.
    pub star_count: usize,
    /// Number of warm-up frames executed before latency recording starts.
    pub warmup_frames: usize,
    /// Number of measured simulation/culling/depth-partitioning frames.
    pub frames: usize,
    /// Target performance budget (`NFR-001` / `NFR-004`).
    pub budget: FrameBudgetSpec,
}

impl Default for ProfileConfig {
    fn default() -> Self {
        Self {
            star_count: 2_048,
            warmup_frames: 8,
            frames: 60,
            budget: FrameBudgetSpec::default(),
        }
    }
}

/// Percentile and jitter summary computed from per-frame latency samples (milliseconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatencySummary {
    /// Minimum observed frame time (`ms`).
    pub min_ms: f64,
    /// Median (`p50`) frame time (`ms`).
    pub p50_ms: f64,
    /// 95th-percentile (`p95`) frame time (`ms`).
    pub p95_ms: f64,
    /// 99th-percentile (`p99`) frame time (`ms`).
    pub p99_ms: f64,
    /// Maximum observed frame time (`ms`).
    pub max_ms: f64,
    /// Arithmetic mean frame time (`ms`).
    pub mean_ms: f64,
    /// Frame-time jitter (`p99_ms - p50_ms`, `NFR-004`).
    pub jitter_p99_minus_p50_ms: f64,
}

/// Compute percentile and jitter statistics from a non-empty slice of frame latencies in milliseconds.
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] when `samples_ms` is empty or contains non-finite values.
pub fn compute_latency_summary(samples_ms: &[f64]) -> Result<LatencySummary, ToolError> {
    if samples_ms.is_empty() {
        return Err(ToolError::InvalidArgument(String::from(
            "cannot compute latency summary from empty sample slice",
        )));
    }
    if samples_ms.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(ToolError::InvalidArgument(String::from(
            "latency samples must be finite and non-negative",
        )));
    }

    let mut sorted = samples_ms.to_vec();
    sorted.sort_by(f64::total_cmp);

    let min_ms = sorted[0];
    let max_ms = sorted[sorted.len() - 1];
    let sum: f64 = sorted.iter().sum();
    #[expect(
        clippy::cast_precision_loss,
        reason = "frame sample count is bounded to <= 10_000 and fits exactly in f64"
    )]
    let mean_ms = sum / (sorted.len() as f64);

    let p50_ms = percentile_sorted(&sorted, 0.50);
    let p95_ms = percentile_sorted(&sorted, 0.95);
    let p99_ms = percentile_sorted(&sorted, 0.99);
    let jitter_p99_minus_p50_ms = (p99_ms - p50_ms).max(0.0);

    Ok(LatencySummary {
        min_ms,
        p50_ms,
        p95_ms,
        p99_ms,
        max_ms,
        mean_ms,
        jitter_p99_minus_p50_ms,
    })
}

fn percentile_sorted(sorted: &[f64], quantile: f64) -> f64 {
    let last = sorted.len() - 1;
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "quantile is in 0.0..=1.0 and sorted.len() is bounded"
    )]
    let idx = ((last as f64) * quantile).round() as usize;
    sorted[idx.min(last)]
}

/// Complete performance report returned by [`run_frame_budget_profile`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileReport {
    /// End-to-end startup duration (binary `stars.dat` decode + `StarOctree` + VSOP87 init) in `ms`.
    pub startup_ms: f64,
    /// Number of indexed stars.
    pub star_count: usize,
    /// Number of measured frames.
    pub frames_measured: usize,
    /// Per-frame latency percentile summary.
    pub frame_latency: LatencySummary,
    /// Number of VSOP87 planetary ephemeris evaluations performed per frame.
    pub ephemeris_evals_per_frame: usize,
    /// Average number of visible stars returned by `StarOctree::query_frustum` per frame.
    pub visible_stars_avg: f64,
    /// Average number of depth partitions generated per frame.
    pub partitions_avg: f64,
    /// Target budget used for pass/fail evaluation.
    pub budget: FrameBudgetSpec,
    /// Whether `startup_ms <= budget.max_startup_ms`.
    pub passed_startup: bool,
    /// Whether `frame_latency.p95_ms <= budget.max_frame_p95_ms`.
    pub passed_frame_p95: bool,
    /// Whether `frame_latency.jitter_p99_minus_p50_ms <= budget.max_jitter_p99_minus_p50_ms`.
    pub passed_jitter: bool,
}

impl ProfileReport {
    /// Return `true` when all `NFR-001` and `NFR-004` performance budgets passed.
    #[must_use]
    pub const fn all_passed(&self) -> bool {
        self.passed_startup && self.passed_frame_p95 && self.passed_jitter
    }

    /// Format a concise human-readable report suitable for CLI output.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "Alestia Frame-Budget Profile (NFR-001 / NFR-004)");
        let _ = writeln!(out, "  Stars indexed:       {}", self.star_count);
        let _ = writeln!(
            out,
            "  Frames measured:     {} ({} VSOP87 bodies/frame)",
            self.frames_measured, self.ephemeris_evals_per_frame
        );
        let _ = writeln!(
            out,
            "  Startup time:        {:.3} ms (budget <= {:.1} ms) [{}]",
            self.startup_ms,
            self.budget.max_startup_ms,
            if self.passed_startup { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            out,
            "  Frame p50 / p95 / p99: {:.3} / {:.3} / {:.3} ms (p95 budget <= {:.1} ms) [{}]",
            self.frame_latency.p50_ms,
            self.frame_latency.p95_ms,
            self.frame_latency.p99_ms,
            self.budget.max_frame_p95_ms,
            if self.passed_frame_p95 {
                "PASS"
            } else {
                "FAIL"
            }
        );
        let _ = writeln!(
            out,
            "  Jitter (p99 - p50):  {:.3} ms (budget <= {:.1} ms) [{}]",
            self.frame_latency.jitter_p99_minus_p50_ms,
            self.budget.max_jitter_p99_minus_p50_ms,
            if self.passed_jitter { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            out,
            "  Visible stars/frame: {:.1} | Depth partitions/frame: {:.1}",
            self.visible_stars_avg, self.partitions_avg
        );
        let _ = write!(
            out,
            "  Overall status:      {}",
            if self.all_passed() { "PASS" } else { "FAIL" }
        );
        out
    }

    /// Serialize the profile report as a deterministic JSON document.
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            "{{\n\
             \x20 \"startup_ms\": {:.4},\n\
             \x20 \"star_count\": {},\n\
             \x20 \"frames_measured\": {},\n\
             \x20 \"ephemeris_evals_per_frame\": {},\n\
             \x20 \"visible_stars_avg\": {:.2},\n\
             \x20 \"partitions_avg\": {:.2},\n\
             \x20 \"frame_latency_ms\": {{\n\
             \x20   \"min\": {:.4},\n\
             \x20   \"mean\": {:.4},\n\
             \x20   \"p50\": {:.4},\n\
             \x20   \"p95\": {:.4},\n\
             \x20   \"p99\": {:.4},\n\
             \x20   \"max\": {:.4},\n\
             \x20   \"jitter_p99_minus_p50\": {:.4}\n\
             \x20 }},\n\
             \x20 \"budget_ms\": {{\n\
             \x20   \"max_startup\": {:.2},\n\
             \x20   \"max_frame_p95\": {:.2},\n\
             \x20   \"max_jitter_p99_minus_p50\": {:.2}\n\
             \x20 }},\n\
             \x20 \"passed\": {{\n\
             \x20   \"startup\": {},\n\
             \x20   \"frame_p95\": {},\n\
             \x20   \"jitter\": {},\n\
             \x20   \"all\": {}\n\
             \x20 }}\n\
             }}",
            self.startup_ms,
            self.star_count,
            self.frames_measured,
            self.ephemeris_evals_per_frame,
            self.visible_stars_avg,
            self.partitions_avg,
            self.frame_latency.min_ms,
            self.frame_latency.mean_ms,
            self.frame_latency.p50_ms,
            self.frame_latency.p95_ms,
            self.frame_latency.p99_ms,
            self.frame_latency.max_ms,
            self.frame_latency.jitter_p99_minus_p50_ms,
            self.budget.max_startup_ms,
            self.budget.max_frame_p95_ms,
            self.budget.max_jitter_p99_minus_p50_ms,
            self.passed_startup,
            self.passed_frame_p95,
            self.passed_jitter,
            self.all_passed(),
        )
    }
}

/// Execute a deterministic startup and per-frame workload measuring `NFR-001` and `NFR-004` budgets.
///
/// The benchmark covers:
/// 1. Startup: binary `stars.dat` decode + `StarOctree` construction + 9-body `VSOP87` orbit init.
/// 2. Per-frame loop: `Simulation::tick`, `VSOP87` position/velocity evaluation for all 9 bodies,
///    `StarOctree` frustum/irradiance culling, and planetary-ring-safe `partition_depth_intervals`.
///
/// # Errors
/// Returns [`ToolError`] if configuration parameters exceed safety limits or table init fails.
pub fn run_frame_budget_profile(config: &ProfileConfig) -> Result<ProfileReport, ToolError> {
    if config.star_count == 0 || config.star_count > MAX_PROFILE_STARS {
        return Err(ToolError::InvalidArgument(format!(
            "star_count must be in 1..={MAX_PROFILE_STARS}, got {}",
            config.star_count
        )));
    }
    if config.frames == 0 || config.frames > MAX_PROFILE_FRAMES {
        return Err(ToolError::InvalidArgument(format!(
            "frames must be in 1..={MAX_PROFILE_FRAMES}, got {}",
            config.frames
        )));
    }

    // Prepare a synthetic binary stars.dat fixture ahead of startup timing so we measure real
    // binary catalog ingestion + octree build + ephemeris table initialization.
    let synthetic_records = build_synthetic_star_records(config.star_count);
    let stars_dat_bytes = write_stars_dat(&synthetic_records, StarDbVersion::V2)?;

    let startup_start = Instant::now();
    let mut star_db = StarDatabase::new();
    let mut diagnostics = Vec::new();
    let loaded = load_stars_dat(&stars_dat_bytes, &mut star_db, &mut diagnostics)?;
    let stars_vec: Vec<Star> = star_db.iter().cloned().collect();
    let octree = StarOctree::build(stars_vec, STAR_OCTREE_SPLIT_THRESHOLD);

    let mut orbits: Vec<Vsop87Orbit> = Vec::with_capacity(Vsop87Body::ALL.len());
    for body in Vsop87Body::ALL {
        let orbit = Vsop87Orbit::new(body)
            .map_err(|err| ToolError::InvalidArgument(format!("VSOP87 init failed: {err}")))?;
        orbits.push(orbit);
    }
    let mut sim = Simulation::new(J2000);
    let startup_ms = startup_start.elapsed().as_secs_f64() * 1_000.0;

    // 5-plane wide forward frustum in front of observer.
    let frustum_planes = [
        Plane::new(Vec3::NEG_Z, 1_000_000.0),
        Plane::new(Vec3::new(0.707_106_77, 0.0, -0.707_106_77), 1_000_000.0),
        Plane::new(Vec3::new(-0.707_106_77, 0.0, -0.707_106_77), 1_000_000.0),
        Plane::new(Vec3::new(0.0, 0.707_106_77, -0.707_106_77), 1_000_000.0),
        Plane::new(Vec3::new(0.0, -0.707_106_77, -0.707_106_77), 1_000_000.0),
    ];
    let min_irradiance = mag_to_irradiance(6.5);

    let mut frame_samples_ms = Vec::with_capacity(config.frames);
    let mut total_visible_stars = 0_usize;
    let mut total_partitions = 0_usize;

    let total_iters = config.warmup_frames + config.frames;
    for iter in 0..total_iters {
        let frame_start = Instant::now();
        sim.tick(1.0 / 60.0);
        let tdb = sim.time_jd();

        let mut extents = Vec::with_capacity(orbits.len() + 1);
        for (idx, orbit) in orbits.iter().enumerate() {
            let pos = orbit.position_at_time(tdb);
            let dist = pos.length().max(10_000.0);
            extents.push(DepthExtent {
                near: (dist - 6_500.0).max(1.0),
                far: dist + 6_500.0,
                is_ring: false,
            });
            // Include Saturn's ring span alongside Saturn (index 5) to exercise #2785/#2786 path.
            if idx == 5 {
                extents.push(DepthExtent {
                    near: (dist - 140_000.0).max(1.0),
                    far: dist + 140_000.0,
                    is_ring: true,
                });
            }
        }

        let proc =
            StarOctreeVisibleObjectsProcessor::new(Vec3::ZERO, frustum_planes, min_irradiance);
        let visible = octree.query_frustum(&proc);
        let partitions = partition_depth_intervals(&extents);

        let elapsed_ms = frame_start.elapsed().as_secs_f64() * 1_000.0;
        if iter >= config.warmup_frames {
            frame_samples_ms.push(elapsed_ms);
            total_visible_stars += visible.len();
            total_partitions += partitions.len();
        }
    }

    let frame_latency = compute_latency_summary(&frame_samples_ms)?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "frame counts and visible star counts fit comfortably in f64"
    )]
    let (visible_stars_avg, partitions_avg) = (
        total_visible_stars as f64 / config.frames as f64,
        total_partitions as f64 / config.frames as f64,
    );

    let passed_startup = startup_ms <= config.budget.max_startup_ms;
    let passed_frame_p95 = frame_latency.p95_ms <= config.budget.max_frame_p95_ms;
    let passed_jitter =
        frame_latency.jitter_p99_minus_p50_ms <= config.budget.max_jitter_p99_minus_p50_ms;

    Ok(ProfileReport {
        startup_ms,
        star_count: loaded,
        frames_measured: config.frames,
        frame_latency,
        ephemeris_evals_per_frame: orbits.len(),
        visible_stars_avg,
        partitions_avg,
        budget: config.budget,
        passed_startup,
        passed_frame_p95,
        passed_jitter,
    })
}

fn build_synthetic_star_records(count: usize) -> Vec<StarBinaryRecord> {
    let spectral = [
        StellarClass::parse("O5V"),
        StellarClass::parse("B2V"),
        StellarClass::parse("A1V"),
        StellarClass::parse("F5V"),
        StellarClass::parse("G2V"),
        StellarClass::parse("K2III"),
        StellarClass::parse("M1V"),
    ];
    let mut records = Vec::with_capacity(count);
    let mut state: u64 = 0x5EED_A1E5_71A0_0001;
    for i in 0..count {
        let rx = next_unit_f32(&mut state) * 2.0 - 1.0;
        let ry = next_unit_f32(&mut state) * 2.0 - 1.0;
        let rz = next_unit_f32(&mut state) * 2.0 - 1.0;
        let radius = 5.0 + next_unit_f32(&mut state) * 400.0;
        let abs_mag = -2.0 + next_unit_f32(&mut state) * 12.0;
        let cat_no = u32::try_from(i + 1).unwrap_or(u32::MAX);
        records.push(StarBinaryRecord {
            catalog_number: cat_no,
            position: Vec3::new(rx * radius, ry * radius, rz * radius),
            abs_mag,
            spectral_class: spectral[i % spectral.len()],
        });
    }
    records
}

#[expect(
    clippy::cast_precision_loss,
    reason = "24-bit PRNG mantissa converts cleanly to unit-interval f32"
)]
fn next_unit_f32(state: &mut u64) -> f32 {
    // SplitMix64 deterministic PRNG for reproducible synthetic star fields.
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let mantissa = (z >> 40) as u32;
    (mantissa as f32) / ((1_u32 << 24) as f32)
}
