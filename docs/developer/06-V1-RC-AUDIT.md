# 06 — v1.0-RC Parity & Release Readiness Audit

> **Date:** 2026-12-09 · **Branch audited:** `feat/sprint4-catalog-loaders` · **Target Release:** `v1.0.0-rc.1`
> **Sources:** [01-SDLC.md](./01-SDLC.md), [02-SRS.md](./02-SRS.md), [03-AGILE-SPRINT-PLAN.md](./03-AGILE-SPRINT-PLAN.md), local full-workspace test, audit, profiler, and `rustdoc` runs.

---

## 1. Sprints 1–12 Delivery Scorecard

| Sprint | Release | Scope & Crates | SRS Refs | Status |
|---|---|---|---|---|
| **Sprints 1–3** | `v0.1.0-alpha.3` | Workspace scaffolding, `alestia-util`, `alestia-math`, `alestia-astro`, `alestia-ephem` (`VSOP87`, Kepler, `.xyz`/`.xyzv`/`.xyzvbin`, JPL DE, rotation/precession/nutation, `spice` feature) | `FR-001`..`FR-015` | Complete (`0e5b4ee`) |
| **Sprint 4** | `0.2` | `celestia.cfg`, unit annotations, binary `stars.dat`/`CELINDEX`, `.stc`, `.ssc`, `.dsc`, `asterisms.dat`, `boundaries.dat`, `StellarClass`, `UserCategoryManager` (`alestia-util`, `alestia-engine`, `alestia-core`) | `US-S4-01`..`05`, `FR-016`..`FR-021` | Complete (`9031893`) |
| **Sprint 5** | `0.2` | ASCII/binary `.cmod` & `#2788`-hardened `.3ds`, PNG/JPEG/DDS/AVIF-hook image decoders & `.ctx` virtual texture LRU, `.txf` & `ab_glyph` fonts (`alestia-model`, `alestia-image`, `alestia-font`) | `US-S5-01`..`05`, `FR-022`..`FR-025`, `FR-030` | Complete (`94657b9`) |
| **Sprint 6** | `0.2` | `UniversalCoord`, 6 observer reference frames, `StarOctree` & `DSOOctree`, `Simulation`/`Observer`, ring-safe `DepthPartition` (`#2785`/`#2786`), `ResourceSystem`, `cel://` URLs, `EclipseFinder` (`alestia-engine`, `alestia-core`) | `US-S6-01`..`05`, `FR-026`..`FR-031` | Complete (`1091a83`) |
| **Sprint 7** | `0.3` | `wgpu` linear HDR/sRGB pipeline, tone mapping (`Off`/`Manual`/`ACES`/`Reinhard`), `#2794` overlay colorspace guard, irradiance PSF star math (`#2781`), `naga`-validated WGSL shaders (`alestia-render`) | `US-S7-01`..`04`, `FR-032`, `FR-033`, `NFR-005` | Complete (`afdb4ae`) |
| **Sprint 8** | `0.3` | Planetary LOD surfaces, `.ctx` virtual texture streaming, planetary rings with mutual shadows, Rayleigh/Mie atmospheres, CMOD/3DS meshes (`#2784`), comets & tidal plumes (`alestia-render`) | `US-S8-01`..`05`, `FR-024`, `FR-034`..`FR-036`, `NFR-004` | Complete (`9db34ae`) |
| **Sprint 9** | `0.3` | DSO renderers (galaxies, globulars, open clusters, nebulae), astronomical guides & `RenderFlags`, fisheye dome & Paul Bourke `WarpMesh`, 2D HUD overlays, 16-scene snapshot regression suite (`alestia-render`) | `US-S9-01`..`05`, `FR-032`, `FR-037`, `FR-038` | Complete (`e8a3e1a`) |
| **Sprint 10** | `0.4 / v1.0-RC` | Legacy `.cel` parser/executor and sandboxed pure-Rust `piccolo` `.celx` Lua runtime + safe `celx_gl` 2D overlay bindings; all 20 upstream `.cel`/`.celx` scripts passing (`alestia-script`) | `US-S10-01`..`04`, `FR-039`..`FR-041` | Complete (`61cea7e`) |
| **Sprint 11** | `0.4 / v1.0-RC` | Desktop `ViewManager`, Celestia shortcuts, HUD (`metric`/`imperial`, `K`/`C`/`F`, `ltr`/`rtl`), Star/Solar/DSO browsers, Tour Guide, `favorites.cel`, Eclipse/Go To/Set Time dialogs, `--features audio,video` (`alestia-app`) | `US-S11-01`..`05`, `FR-042`..`FR-044`, `NFR-006` | Complete (`66bc4a8`) |
| **Sprint 12** | `v1.0-RC` | `alestia-tools` (`3dstocmod`, `cmodfix`, `cmodsphere`, `xyzv2bin`, `bin2xyzv`, `spice2xyzv`, `stardb`, `xindex`, `profile`, `audit`, `sbom`), parser fuzz-stress suite, hardened CI/release workflows, CycloneDX 1.5 SBOM | `US-S12-01`..`05`, `FR-045`..`FR-046`, `NFR-001`, `NFR-003`, `NFR-004`, `NFR-008`, `NFR-010` | Complete (Sprint 12 commits) |

---

## 2. Verification Results (Local Full-Workspace Run)

### 2.1 Test & Documentation Gates
- **Full workspace test suite (`cargo test --workspace`):** **264 passed, 0 failed** across **38** unit, integration, differential, property, snapshot, fuzz-stress, and doc-test suites covering all 14 workspace crates.
- **Optional feature gates:**
  - `cargo test -p alestia-tools --features spice` — all tests passing (including SPICE manifest validation and `spice_orbit_to_xyzv` sampling).
  - `cargo test -p alestia-app --features audio,video` — verified in Sprint 11 (`66bc4a8`).
  - `cargo test -p alestia-script --no-default-features` — verified in Sprint 10 (`61cea7e`).
- **Rustdoc (`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`):** **0 warnings** across all 14 crates.

### 2.2 Security, Safety & License Policy Audit (`alestia-tools audit`)
- **Tier-1 `#![forbid(unsafe_code)]` entrypoints verified:** `10 / 10` (`alestia-util`, `alestia-math`, `alestia-astro`, `alestia-model`, `alestia-image`, `alestia-font`, `alestia-engine`, `alestia-core`, `alestia-tools` lib + bin).
- **Tier-2 `#![deny(unsafe_code)]` entrypoints verified:** `6 / 6` (`alestia-ephem`, `alestia-render`, `alestia-script`, `alestia-app` lib + bin, `alestia-web`).
- **Production `.rs` files scanned:** `114`
- **Manual `unsafe` / `.unwrap()`-`.expect()`-`panic!()` / bare `#[allow(...)]` hits:** `0 / 0 / 0`
- **Cargo.lock packages indexed & CycloneDX 1.5 SBOM coverage:** `211` components
- **`deny.toml` `GPL-2.0-or-later` & source-ban gate:** `PASS`
- **Parser fuzz-stress (`crates/alestia-tools/tests/fuzz_stress.rs`):** Zero panics or OOMs across mutated `.3ds`, `.cmod`, `celestia.cfg`, `.stc`, `.ssc`, `.dsc`, `stars.dat`, `CELINDEX`, `.xyz`/`.xyzv`/`.xyzvbin`/`.q`, `.cel`, and fuel-bounded `.celx` infinite loops.

### 2.3 Startup & Frame-Budget Profile (`alestia-tools profile --stars 2048 --frames 60`, Debug Build)
| Metric | Measured (Debug) | Target (`NFR-001` / `NFR-004`) | Status |
|---|---|---|---|
| **Startup (`stars.dat` decode + `StarOctree` + 9 `VSOP87` orbits)** | `18.745 ms` | `<= 2000.0 ms` | **PASS** |
| **Frame `p50` / `p95` / `p99` (tick + 9 `VSOP87` + octree + ring-safe depth partition)** | `1.391 / 1.567 / 2.082 ms` | `p95 <= 16.6 ms` | **PASS** |
| **Frame Jitter (`p99 - p50`)** | `0.691 ms` | `<= 4.0 ms` | **PASS** |

---

## 3. Release Readiness Checklist (`v1.0.0-rc.1`)

- [x] `alestia-tools` implements all `FR-045` & `FR-046` offline asset converters and compilers (`3dstocmod`, `cmodfix`, `cmodsphere`, `xyzv2bin`, `bin2xyzv`, `spice2xyzv`, `stardb`, `xindex`).
- [x] CycloneDX 1.5 JSON SBOM generator (`alestia-tools sbom`) integrated into `.github/workflows/release.yml` for Linux, Windows, and macOS release bundles.
- [x] Temporary `debug` branch push trigger removed from `.github/workflows/release.yml` so releases cut exclusively from `v*` tags or manual `workflow_dispatch`.
- [x] Duplicate DoD item numbering in [01-SDLC.md](./01-SDLC.md) resolved.
- [x] Push `feat/sprint4-catalog-loaders` / merge PR #3 into `master` (`f1c7468`), verify GitHub Actions (`ci.yml` including `taplo`, `rustfmt`, `clippy`, `cargo-deny`, `wasm-bindgen`, 3-OS `test-matrix`, and `cargo-llvm-cov` at **87.09%** line coverage), publish [07-COCOMO-REPORT.md](./07-COCOMO-REPORT.md) + GitHub Pages (`e00c894`), bump workspace to `1.0.0-rc.1`, and tag `v1.0.0-rc.1`.
