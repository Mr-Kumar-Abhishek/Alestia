# 08 — Sprint 13 Plan (`v1.0.0` GA Hardening)

> **Project:** Alestia (`Mr-Kumar-Abhishek/Alestia`)
> **Baseline:** `v1.0.0-rc.1` (`master @ 90af613`, live 3D WASM deployed on `gh-pages`, 87.09% workspace CI coverage)
> **Target Release:** `v1.0.0` (General Availability)
> **Companion Docs:** [README.md](./README.md) | [03-AGILE-SPRINT-PLAN.md](./03-AGILE-SPRINT-PLAN.md) | [05-COMPLIANCE-REPORT.md](./05-COMPLIANCE-REPORT.md) | [06-V1-RC-AUDIT.md](./06-V1-RC-AUDIT.md)

---

## 1. Sprint Goal

Close the remaining post-RC compliance, ephemeris, CI/CD, and runtime parity items carried over from [05-COMPLIANCE-REPORT.md](./05-COMPLIANCE-REPORT.md) and open GitHub issues, preparing the workspace for the `v1.0.0` GA release.

---

## 2. Sprint 13 Backlog (Target: 34 Story Points)

| Story ID | User Story | Crate / Area | Pts | Acceptance Criteria & Verification |
|---|---|---|---:|---|
| **US-S13-01** | As a maintainer, I want all GitHub Actions workflows updated off deprecated Node.js 20 actions (Issue `#2`) and consistent Tier-1 policy checks across CI and Pages. | `.github/workflows/` | 3 | Zero Node.js 20 deprecation warnings across `ci.yml`, `pages.yml`, and `release.yml`; `pages.yml` checks `alestia-tools/src/lib.rs` alongside `src/main.rs`. |
| **US-S13-02** | As a solar system explorer, I want `TASS17` analytical Saturnian moon orbits (`Mimas`, `Enceladus`, `Tethys`, `Dione`, `Rhea`, `Titan`, `Hyperion`, `Iapetus`) in `alestia-ephem` (`FR-011`). | `alestia-ephem` | 8 | Embedded `data/tass17.bin` + `data/gen_tass17.py` + `src/tass17.rs`; all 8 moons pass `< 1e-9` AU differential checks across 1900–2100 against upstream `tass17.cpp` reference vectors; zero `unsafe`, `.unwrap()`, or `.expect()`. |
| **US-S13-03** | As a QA engineer, I want differential test vectors (`VSOP87`, `TASS17`, JPL `testpo`) and per-crate `>= 95%` coverage tracking on `alestia-util`, `alestia-math`, `alestia-astro`, and `alestia-ephem`. | `alestia-ephem`, `ci.yml` | 6 | Differential tests verify `1e-9` AU (`VSOP87`/`TASS17`) and `1e-12` AU (JPL DE); realistic `MixedOrbit` extrapolation test restored; CI reports and enforces core-crate coverage thresholds. |
| **US-S13-04** | As a browser user, I want an optional WebGPU (`wgpu`) hardware canvas path in `alestia-web` with automatic fallback to the universal CPU RGBA8 renderer. | `alestia-web`, `web/` | 6 | WebGPU-capable browsers execute WGSL shaders on GPU; non-WebGPU browsers fall back transparently without console errors. |
| **US-S13-05** | As a desktop user, I want a real windowed `winit` + `egui` loop in `alestia-app` wired to `alestia-render` (preserving `--headless-screenshot` CLI mode). | `alestia-app` | 8 | Interactive desktop window renders live 3D frames, processes keyboard/mouse navigation, and passes headless CI tests without a display server. |
| **US-S13-06** | As a release manager, I want `criterion` benchmarks, mutation testing (`cargo-mutants`), and the `v1.0.0` GA tag & release artifacts. | Workspace, `release.yml` | 3 | Benchmarks recorded, parser mutation score `>= 80%`, `v1.0.0` tagged with Linux/Windows/macOS archives, CycloneDX 1.5 SBOM, and `SHA256SUMS.txt`. |

---

## 3. Execution Order

1. **Wave 1 (Foundations & Parity):** `US-S13-01` (CI Node 24 upgrade, closes `#2`) and `US-S13-02` (`TASS17` ephemeris + differential verification).
2. **Wave 2 (Coverage & Precision Gates):** `US-S13-03` (JPL `testpo` + VSOP87 differential suite + core-crate 95% coverage gates).
3. **Wave 3 (Interactive Runtimes):** `US-S13-04` (WebGPU canvas path in `alestia-web`) and `US-S13-05` (`winit` + `egui` window loop in `alestia-app`).
4. **Wave 4 (GA Cut):** `US-S13-06` (`criterion` + `cargo-mutants` + `v1.0.0` release tag).

---

## 4. Definition of Done

- All `Alestia CI` jobs (`lint-and-policy`, `wasm-build`, `test-matrix` on Ubuntu/macOS/Windows, `coverage`) and `Alestia Pages (WASM)` pass green with zero warnings.
- Tier-1 `#![forbid(unsafe_code)]` and Tier-2 `#![deny(unsafe_code)]` invariants remain intact (`0` manual `unsafe`, `.unwrap()`, `.expect()`, or `panic!()` in library code).
- Live `gh-pages` deployment passes HTTP 200, `Content-Type: application/wasm`, binary validation, and JS glue export parity checks.
