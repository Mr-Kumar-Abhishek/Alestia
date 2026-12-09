//! Performance profiler and `NFR-001` / `NFR-004` frame-budget validation tests (`US-S12-03`).

use alestia_tools::{
    FrameBudgetSpec, ProfileConfig, ToolError, compute_latency_summary, run_cli,
    run_frame_budget_profile,
};

#[test]
fn latency_summary_computes_percentiles_and_jitter() -> Result<(), ToolError> {
    let samples: Vec<f64> = (1..=100).map(f64::from).collect();
    let summary = compute_latency_summary(&samples)?;
    assert!((summary.min_ms - 1.0).abs() < 1e-9);
    assert!((summary.max_ms - 100.0).abs() < 1e-9);
    assert!((summary.mean_ms - 50.5).abs() < 1e-9);
    assert!(summary.p50_ms >= 50.0 && summary.p50_ms <= 51.0);
    assert!(summary.p95_ms >= 95.0 && summary.p95_ms <= 96.0);
    assert!(summary.p99_ms >= 99.0 && summary.p99_ms <= 100.0);
    assert!((summary.jitter_p99_minus_p50_ms - (summary.p99_ms - summary.p50_ms)).abs() < 1e-9);

    assert!(matches!(
        compute_latency_summary(&[]),
        Err(ToolError::InvalidArgument(_))
    ));
    assert!(matches!(
        compute_latency_summary(&[-1.0]),
        Err(ToolError::InvalidArgument(_))
    ));
    assert!(matches!(
        compute_latency_summary(&[f64::NAN]),
        Err(ToolError::InvalidArgument(_))
    ));
    Ok(())
}

#[test]
fn frame_budget_profile_meets_nfr_001_and_nfr_004() -> Result<(), ToolError> {
    let cfg = ProfileConfig {
        star_count: 1_024,
        warmup_frames: 5,
        frames: 40,
        budget: FrameBudgetSpec::default(),
    };
    let report = run_frame_budget_profile(&cfg)?;
    assert_eq!(report.star_count, 1_024);
    assert_eq!(report.frames_measured, 40);
    assert_eq!(report.ephemeris_evals_per_frame, 9);
    assert!(report.partitions_avg >= 1.0);
    assert!(
        report.passed_startup,
        "startup {:.3} ms exceeded budget {:.1} ms",
        report.startup_ms,
        report.budget.max_startup_ms
    );
    assert!(
        report.passed_frame_p95,
        "frame p95 {:.3} ms exceeded budget {:.1} ms",
        report.frame_latency.p95_ms,
        report.budget.max_frame_p95_ms
    );
    assert!(
        report.passed_jitter,
        "jitter {:.3} ms exceeded budget {:.1} ms",
        report.frame_latency.jitter_p99_minus_p50_ms,
        report.budget.max_jitter_p99_minus_p50_ms
    );
    assert!(report.all_passed());

    let text = report.to_text();
    assert!(text.contains("Overall status:      PASS"));
    let json = report.to_json();
    assert!(json.contains("\"all\": true"));
    Ok(())
}

#[test]
fn cli_profile_supports_text_and_json_output() -> Result<(), ToolError> {
    let text = run_cli(&[
        String::from("profile"),
        String::from("--stars"),
        String::from("256"),
        String::from("--frames"),
        String::from("15"),
        String::from("--warmup"),
        String::from("2"),
    ])?;
    assert!(text.contains("Alestia Frame-Budget Profile"));

    let json = run_cli(&[
        String::from("profile"),
        String::from("--stars"),
        String::from("256"),
        String::from("--frames"),
        String::from("15"),
        String::from("--json"),
    ])?;
    assert!(json.contains("\"frame_latency_ms\""));
    assert!(json.contains("\"budget_ms\""));
    Ok(())
}
