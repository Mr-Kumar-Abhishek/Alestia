# Alestia — COCOMO Cost, Effort & Schedule Estimation Report

> **Project:** Alestia (`v1.0.0-rc.1` / Sprints 1–13 Baseline)  
> **Repository:** [`Mr-Kumar-Abhishek/Alestia`](https://github.com/Mr-Kumar-Abhishek/Alestia)  
> **Measured Snapshot:** `master` @ `2eab653` (2026-12-10, post-Sprint 13 Waves 1–4)  
> **Previous Revision:** `master` @ `f1c7468` (2026-12-09, Sprint 12 / post-PR #3 baseline)  
> **Models Applied:** Basic COCOMO-81, Intermediate COCOMO-81 (15 Cost Drivers), COCOMO II.2000 Post-Architecture (5 Scale Factors + 17 Effort Multipliers), and Hardware Depreciation + LLM Tooling TCO  
> **Interactive Web Report:** [`cocomo.html`](https://mr-kumar-abhishek.github.io/Alestia/cocomo.html) (GitHub Pages)  
> **Verified CI Line Coverage:** `87.72%` (`cargo llvm-cov nextest`, 28,719 executable lines / 3,527 missed; core crates `>= 90%` gated: `alestia-util` 92.88%, `alestia-math` 92.58%, `alestia-astro` 92.97%, `alestia-ephem` 90.75%)

---

## 1. Executive Summary

This report presents a revised, reproducible **Constructive Cost Model (COCOMO)** and **Total Cost of Ownership (TCO)** analysis of the **Alestia** codebase — a memory-safe, 14-crate Rust and WebAssembly re-engineering of Celestia v1.7.0 — measured at `master` commit `2eab653` following Sprint 13 (Node 24 CI upgrades, full TASS 1.7 Saturnian moon ephemeris, upstream VSOP87/JPL DE440/INPOP parity verification, `>= 90%` core-crate coverage floors, interactive 3D WebAssembly/WebGPU rendering, and core performance benchmarks).

At the measured baseline, the primary executable codebase comprises **45,446 Source Lines of Code (45.446 KSLOC)** across **147 source files** (126 Rust `.rs` files, 18 WGSL `.wgsl` shaders, and 3 Web frontend HTML/CSS/JS files), excluding blank lines, comment-only lines, auto-generated `Cargo.lock`, binary fixtures/tables, prose Markdown documentation, and self-referential COCOMO report files. Excluding automated test suites (`9,301` Rust test SLOC), the delivered production footprint is **36,145 SLOC (36.145 KSLOC)**.

| Model (Primary Scope: **45.446 KSLOC**) | Effort ($E$, PM) | Schedule ($T_{\text{dev}}$, Months) | Avg. Staff ($P$, FTE) | Productivity (SLOC/PM) | Est. Cost @ `$56,286/yr` (`scc` baseline) | Est. Cost @ `$120k/yr` (Loaded) | Est. Cost @ `$180k/yr` (Senior Rust) |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Basic COCOMO-81 — Organic** | 132.00 | 15.99 | 8.26 | 344.3 | $619,157 | $1,320,024 | $1,980,035 |
| **Basic COCOMO-81 — Semi-Detached** *(primary mode)* | 215.53 | 16.39 | 13.15 | 210.9 | $1,010,964 | $2,155,343 | $3,233,015 |
| **Basic COCOMO-81 — Embedded** | 350.99 | 16.31 | 21.52 | 129.5 | $1,646,328 | $3,509,921 | $5,264,881 |
| **Intermediate COCOMO-81 — Semi-Detached** (`EAF = 0.582550`) | **125.56** | **13.57** | **9.25** | **361.9** | **$588,936** | **$1,255,594** | **$1,883,391** |
| **COCOMO II.2000 — Nominal** ($E_{\text{exp}} = 1.0997$, `EAF = 1.000`) | 195.48 | 19.64 | 9.95 | 232.5 | $916,884 | $1,954,768 | $2,932,153 |
| **COCOMO II.2000 — Calibrated** ($E_{\text{exp}} = 1.0114$, `EAF = 0.699929`) | **97.68** | **14.53** | **6.72** | **465.3** | **$458,154** | **$976,770** | **$1,465,155** |

**Key Takeaways:**
- Under **Intermediate COCOMO-81 (Semi-Detached)**, Alestia represents an estimated **125.56 Person-Months** (**10.46 Person-Years**) of traditional software engineering effort, spanning **13.57 calendar months** with an average team of **9.25 engineers** (`$589k`–`$1.88M` labor cost depending on compensation tier).
- Under **COCOMO II.2000 Post-Architecture (Calibrated)**, accounting for strong architectural risk resolution (`RESL = Very High`), upstream v1.7.0 behavioral precedentedness (`PREC = High`), modern Rust/Cargo tooling (`TOOL = High`), and tight team cohesion (`TEAM = Very High`), estimated effort is **97.68 Person-Months** (**8.14 Person-Years**) over **14.53 calendar months** with **6.72 engineers** (`$458k`–`$1.47M` labor cost).
- Excluding automated tests (`36.145 KSLOC` production-only scope), calibrated estimates are **97.16 PM** (Intermediate COCOMO-81) and **77.48 PM** (COCOMO II.2000).
- Accounting for **device depreciation and LLM coding tooling (Section 8)**, the observed solo AI-assisted build environment incurs **`$60.00/mo`** in straight-line hardware depreciation across the workstation, ARM64 mobile Linux host, and peripherals, **`$15.00/mo`** in utilities, **`$100.00/mo`** in agentic LLM tooling, and **`$0/mo`** in public GitHub Actions/Pages CI — totaling **`$175.00`** (1 active month) to **`$350.00`** (2 active months) in direct non-labor + depreciation TCO, compared to **`$993,125`** (COCOMO II) or **`$1,276,362`** (Intermediate COCOMO-81) for an equivalent classical team fleet at `$120k/yr`.

---

## 2. Measurement Methodology & Codebase Inventory

### 2.1 SLOC Counting Rules

Following Boehm (1981) and the *COCOMO II Model Definition Manual* (Boehm et al., 2000), **Source Lines of Code (SLOC)** counts physical non-blank, non-comment source lines across tracked repository files (`git ls-files` at `master @ 2eab653`):

- **Included in Primary COCOMO Scope (`45.446 KSLOC`):**
  - All Rust `.rs` library, binary, benchmark, and automated test source files (`crates/*/src/**/*.rs`, `crates/*/tests/**/*.rs`, `crates/*/benches/**/*.rs`). Inline `#[cfg(test)]` modules are also measured separately from production code.
  - All GPU shader source files (`crates/alestia-render/shaders/*.wgsl` and `crates/alestia-web/shaders/webgpu_orbit.wgsl`).
  - All WebAssembly 3D playground frontend sources (`web/index.html`, `web/style.css`, `web/app.js`).
- **Measured Separately (Full Engineering Scope = `46.367 KSLOC`):**
  - Build manifests & workspace lint/dependency policies (`Cargo.toml`, `clippy.toml`, `deny.toml`, `taplo.toml`), GitHub Actions CI/CD workflows (`.github/workflows/*.yml`), and Python engineering scripts (`crates/alestia-ephem/data/gen_tass17.py`, `scripts/check_core_coverage.py`).
- **Excluded from KSLOC:**
  - Blank lines and comment-only lines (including Rust `//`, `///`, `//!`, nested `/* ... */` blocks, and WGSL/JS/CSS/HTML/Python comments).
  - Auto-generated lockfiles (`Cargo.lock`), license text (`LICENSE`), binary fixtures & precompiled ephemeris tables (`.3ds`, binary `.cmod`, `tass17.bin`), prose Markdown documentation (`docs/`, `README.md`), and the self-referential COCOMO report files (`07-COCOMO-REPORT.md`, `web/cocomo.html`, `web/cocomo.js`).

### 2.2 Language Breakdown (`master` @ `2eab653`)

| Language | Files | Total Lines | Blank Lines | Comment Lines | Executable SLOC | Share of Primary SLOC |
|---|---:|---:|---:|---:|---:|---:|
| **Rust** (`.rs`) | 126 | 52,304 | 4,268 | 4,726 | **43,310** | 95.30% |
| **WGSL Shaders** (`.wgsl`) | 18 | 1,245 | 169 | 43 | **1,033** | 2.27% |
| **CSS** (`.css`) | 1 | 607 | 85 | 2 | **520** | 1.14% |
| **JavaScript** (`.js`) | 1 | 393 | 43 | 0 | **350** | 0.77% |
| **HTML** (`.html`) | 1 | 240 | 7 | 0 | **233** | 0.51% |
| **Primary Codebase Subtotal** | **147** | **54,789** | **4,572** | **4,771** | **45,446** | **100.00%** |
| YAML (GitHub Actions CI/CD) | 4 | 417 | 23 | 0 | 394 | *(Full Eng. only)* |
| TOML (`Cargo.toml`, policies) | 18 | 398 | 52 | 0 | 346 | *(Full Eng. only)* |
| Python (data generators & CI gates) | 3 | 217 | 33 | 3 | 181 | *(Full Eng. only)* |
| **Full Engineering Subtotal** | **172** | **55,821** | **4,680** | **4,774** | **46,367** | — |
| Markdown (Docs — excluded) | 9 | 1,327 | 292 | 0 | 1,035 | *(Excluded)* |

### 2.3 Three Analysis Scopes

| Scope | Included Artifacts | Files | SLOC | KSLOC |
|---|---|---:|---:|---:|
| **Delivered Production Only** | Rust production (`34,009`) + WGSL (`1,033`) + Web (`1,103`) | 137 | 36,145 | **36.145** |
| **Primary Codebase** *(Headline)* | Rust prod + tests (`43,310`) + WGSL (`1,033`) + Web (`1,103`) | 147 | 45,446 | **45.446** |
| **Full Engineering Scope** | Primary Codebase (`45,446`) + TOML/YAML/Python (`921`) | 172 | 46,367 | **46.367** |

> **Test-to-Production Ratio:** Rust automated tests account for `9,301` SLOC versus `34,009` production Rust SLOC (**27.35%** test-to-production ratio, up from 25.68% in Sprint 12, achieving **87.72%** workspace line coverage and `>= 90%` across all four core astronomical/math crates).

### 2.4 Per-Crate SLOC & Proportional Effort Allocation

Proportional effort allocation distributes the Primary Codebase calibrated effort (**125.56 PM** Intermediate COCOMO-81 Semi-Detached; **97.68 PM** COCOMO II.2000 Calibrated) by each component's exact SLOC share:

| Workspace Component | `.rs` Files | `.wgsl` Files | Prod SLOC | WGSL SLOC | Test SLOC | Total SLOC | Share | COCOMO-81 Inter. (PM) | COCOMO II Cal. (PM) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `alestia-render` | 17 | 17 | 5,958 | 900 | 1,336 | **8,194** | 18.03% | 22.64 | 17.61 |
| `alestia-engine` | 21 | 0 | 5,020 | 0 | 1,247 | **6,267** | 13.79% | 17.31 | 13.47 |
| `alestia-ephem` | 10 | 0 | 4,494 | 0 | 1,257 | **5,751** | 12.65% | 15.89 | 12.36 |
| `alestia-script` | 7 | 0 | 3,483 | 0 | 696 | **4,179** | 9.20% | 11.55 | 8.98 |
| `alestia-tools` | 17 | 0 | 2,920 | 0 | 1,027 | **3,947** | 8.69% | 10.90 | 8.48 |
| `alestia-core` | 8 | 0 | 2,982 | 0 | 877 | **3,859** | 8.49% | 10.66 | 8.29 |
| `alestia-util` | 11 | 0 | 1,691 | 0 | 726 | **2,417** | 5.32% | 6.68 | 5.19 |
| `alestia-model` | 4 | 0 | 1,663 | 0 | 229 | **1,892** | 4.16% | 5.23 | 4.07 |
| `alestia-app` | 8 | 0 | 1,430 | 0 | 423 | **1,853** | 4.08% | 5.12 | 3.98 |
| `alestia-math` | 6 | 0 | 1,237 | 0 | 518 | **1,755** | 3.86% | 4.85 | 3.77 |
| `alestia-astro` | 7 | 0 | 1,159 | 0 | 590 | **1,749** | 3.85% | 4.83 | 3.76 |
| `alestia-image` | 5 | 0 | 953 | 0 | 187 | **1,140** | 2.51% | 3.15 | 2.45 |
| `web` (HTML/CSS/JS) | 0 | 0 | 1,103 | 0 | 0 | **1,103** | 2.43% | 3.05 | 2.37 |
| `alestia-font` | 4 | 0 | 649 | 0 | 69 | **718** | 1.58% | 1.98 | 1.54 |
| `alestia-web` | 1 | 1 | 370 | 133 | 119 | **622** | 1.37% | 1.72 | 1.34 |
| **Total (Primary Scope)** | **126** | **18** | **35,112** | **1,033** | **9,301** | **45,446** | **100.00%** | **125.56** | **97.68** |

---

## 3. Basic COCOMO-81 Calculation

### 3.1 Governing Equations (Boehm, 1981)

$$E = a_b \cdot (\text{KSLOC})^{b_b} \quad [\text{Person-Months}]$$

$$T_{\text{dev}} = c_b \cdot E^{d_b} \quad [\text{Calendar Months}]$$

$$P = \frac{E}{T_{\text{dev}}} \quad [\text{Average Full-Time Personnel (FTE)}]$$

$$\text{Productivity} = \frac{\text{SLOC}}{E} \quad [\text{SLOC / Person-Month}]$$

### 3.2 Mode Selection

Alestia fits the **Semi-Detached** development mode:
- **Not purely Organic:** Combines double-precision astrodynamics (VSOP87, TASS 1.7, JPL DE440/INPOP Chebyshev, 128-bit `R128` fixed-point), octree frustum culling, real-time 60 FPS `wgpu`/WebGPU/WGSL shaders, binary asset codecs (`.3ds`, `.cmod`, DDS), and a sandboxed Lua VM (`piccolo`).
- **Not strictly Embedded:** Runs on general-purpose desktop operating systems (Linux, Windows, macOS) and browser WebAssembly/WebGPU without bare-metal hard real-time avionics or fixed hardware ROM ceilings.

### 3.3 Step-by-Step Basic COCOMO-81 Results (`KSLOC = 45.446`)

| Mode | $a_b$ | $b_b$ | $c_b$ | $d_b$ | Effort $E$ (PM) | Schedule $T_{\text{dev}}$ (mo) | Avg. Staff $P$ (FTE) | Productivity (SLOC/PM) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| **Organic** | 2.4 | 1.05 | 2.5 | 0.38 | `2.4 × 45.446^1.05` = **132.00** | `2.5 × 132.00^0.38` = **15.99** | **8.26** | 344.3 |
| **Semi-Detached** *(primary)* | 3.0 | 1.12 | 2.5 | 0.35 | `3.0 × 45.446^1.12` = **215.53** | `2.5 × 215.53^0.35` = **16.39** | **13.15** | 210.9 |
| **Embedded** | 3.6 | 1.20 | 2.5 | 0.32 | `3.6 × 45.446^1.20` = **350.99** | `2.5 × 350.99^0.32` = **16.31** | **21.52** | 129.5 |

---

## 4. Intermediate COCOMO-81 Calculation

### 4.1 Governing Equations

$$E_{\text{nom}} = a_i \cdot (\text{KSLOC})^{b_i}, \qquad \text{EAF} = \prod_{k=1}^{15} \text{EM}_k, \qquad E = E_{\text{nom}} \cdot \text{EAF}$$

$$T_{\text{dev}} = c_b \cdot E^{d_b}, \qquad P = \frac{E}{T_{\text{dev}}}$$

For **Semi-Detached** mode: $a_i = 3.0,\; b_i = 1.12,\; c_b = 2.5,\; d_b = 0.35$.

### 4.2 Effort Adjustment Factor (15 Boehm Cost Drivers)

| Category | Driver | Description | Rating | Multiplier ($\text{EM}_k$) | Alestia Engineering Justification |
|---|---|---|---|---:|---|
| **Product** | `RELY` | Required Software Reliability | High | **1.15** | Tier-1 `#![forbid(unsafe_code)]`, bounds-checked binary parsers, `87.72%` workspace coverage, and `>= 90%` core-crate CI floors. |
| **Product** | `DATA` | Database Size | Nominal | **1.00** | Moderate catalog datasets (`.ssc`/`.stc`/`.dsc`, `stars.dat`, TASS 1.7 binary tables, ephemerides). |
| **Product** | `CPLX` | Product Complexity | High | **1.15** | Astrodynamics (VSOP87/TASS 1.7/JPL DE440/INPOP/`R128`), octrees, `wgpu`/WebGPU/WGSL PBR + atmospheric/PSF shaders, Lua sandbox. |
| **Hardware** | `TIME` | Execution Time Constraint | High | **1.11** | Real-time 60 FPS frame-budget profiling, spatial culling budgets, and `core_benchmarks` latency gates (`p95 = 0.618 ms`). |
| **Hardware** | `STOR` | Main Storage Constraint | Nominal | **1.00** | Standard desktop and WASM memory budgets; no constrained embedded RAM ceiling. |
| **Hardware** | `VIRT` | Virtual Machine Volatility | Low | **0.87** | Stable Rust Edition 2024 toolchain, `wgpu`, `naga`, and `wasm-bindgen` targets. |
| **Hardware** | `TURN` | Computer Turnaround Time | Low | **0.87** | Fast incremental `cargo` builds and automated Node 24-native GitHub Actions CI/CD. |
| **Personnel** | `ACAP` | Analyst Capability | High | **0.86** | Comprehensive IEEE 830 SRS, SDLC, RTM, Sprint 13 plan, and upstream Celestia v1.7.0 reference baseline. |
| **Personnel** | `AEXP` | Applications Experience | Nominal | **1.00** | Well-documented astronomical simulation domain with upstream `vsop87.cpp` / `tass17.cpp` reference vectors. |
| **Personnel** | `PCAP` | Programmer Capability | High | **0.86** | Strict Clippy pedantic (`-D warnings`), idiomatic memory-safe Rust, Red–Green–Refactor TDD. |
| **Personnel** | `VEXP` | Virtual Machine Experience | Nominal | **1.00** | Standard proficiency with Rust native + `wasm32-unknown-unknown` + WebGPU targets. |
| **Personnel** | `LEXP` | Language Experience | High | **0.95** | Strong Rust 2024 mastery across all 14 workspace crates. |
| **Project** | `MODP` | Modern Programming Practices | Very High | **0.82** | Strict TDD, 14-crate acyclic DAG, `proptest` + fuzz stress tests, `cargo-deny`, `quality-soak` mutation/audit, CycloneDX SBOM. |
| **Project** | `TOOL` | Use of Software Tools | High | **0.91** | Cargo workspace, `nextest`, `llvm-cov`, `clippy`, `rustfmt`, `taplo`, `naga`, 3-OS GitHub Actions CI/CD. |
| **Project** | `SCED` | Required Dev Schedule | Nominal | **1.00** | Uncompressed baseline schedule. |

$$\text{EAF}_{\text{C81}} = 1.15 \times 1.00 \times 1.15 \times 1.11 \times 1.00 \times 0.87 \times 0.87 \times 0.86 \times 1.00 \times 0.86 \times 1.00 \times 0.95 \times 0.82 \times 0.91 \times 1.00 = \mathbf{0.582550}$$

### 4.3 Intermediate COCOMO-81 Results (`KSLOC = 45.446`, `EAF = 0.582550`)

| Mode | $a_i$ | $b_i$ | Nominal $E_{\text{nom}}$ (PM) | Adjusted $E$ (PM) | Schedule $T_{\text{dev}}$ (mo) | Avg. Staff $P$ (FTE) | Productivity (SLOC/PM) |
|---|---:|---:|---:|---:|---:|---:|---:|
| Organic | 3.2 | 1.05 | 176.00 | **102.53** | 14.52 | 7.06 | 443.2 |
| **Semi-Detached** *(selected)* | **3.0** | **1.12** | **215.53** | **125.56** | **13.57** | **9.25** | **361.9** |
| Embedded | 2.8 | 1.20 | 272.99 | **159.03** | 12.66 | 12.56 | 285.8 |

### 4.4 Intermediate COCOMO-81 Lifecycle Phase Breakdown (Semi-Detached, `125.56 PM`, `13.57 mo`)

Using Boehm (1981) Table 6-8 Semi-Detached phase distributions for ~45 KDSI:

| Lifecycle Phase | Effort Share | Effort (PM) | Schedule Share | Duration (Months) |
|---|---:|---:|---:|---:|
| *Plans & Requirements (additive)* | *+7%* | *8.79* | *+21%* | *2.85* |
| **Product Design** | 17% | 21.35 | 25% | 3.39 |
| **Detailed Design** | 25% | 31.39 | 23% | 3.12 |
| **Code & Unit Testing** | 34% | 42.69 | 28% | 3.80 |
| **Integration & System Test** | 24% | 30.13 | 24% | 3.26 |
| **Development Baseline Total** | **100%** | **125.56** | **100%** | **13.57** |

---

## 5. COCOMO II.2000 Post-Architecture Calculation

### 5.1 Governing Equations (Boehm et al., 2000)

$$E_{\text{exp}} = B + 0.01 \cdot \sum_{i=1}^{5} \text{SF}_i \qquad (B = 0.91)$$

$$E = A \cdot (\text{KSLOC})^{E_{\text{exp}}} \cdot \prod_{j=1}^{17} \text{EM}_j \qquad (A = 2.94)$$

$$F = D + 0.2 \cdot (E_{\text{exp}} - B) \qquad (D = 0.28)$$

$$T_{\text{dev}} = C \cdot (E_{\text{NS}})^{F} \cdot \frac{\text{SCED}\%}{100} \qquad (C = 3.67)$$

*(With `SCED = Nominal (1.00)`, $\text{SCED}\% = 100$ and $E_{\text{NS}} = E$.)*

### 5.2 Scale Factors (5 Exponential Drivers)

| Scale Factor | Description | Rating | Value ($\text{SF}_i$) | Alestia Rationale |
|---|---|---|---:|---|
| `PREC` | Precedentedness | High | **2.48** | Clean-room Rust port with complete upstream Celestia v1.7.0 behavioral reference (`vsop87.cpp`, `tass17.cpp`, `jpleph.cpp`). |
| `FLEX` | Development Flexibility | High | **2.03** | Open-source architectural modernization (`wgpu`, WebGPU, `piccolo`, 14-crate DAG) with data parity. |
| `RESL` | Architecture / Risk Resolution | Very High | **1.41** | Complete SDLC, IEEE 830 SRS, RTM, Sprint 13 plan, acyclic crate DAG, and risk register defined upfront. |
| `TEAM` | Team Cohesion | Very High | **1.10** | Tightly aligned architecture, unified lint rules, and zero inter-organizational friction. |
| `PMAT` | Process Maturity | High | **3.12** | CMMI Level 3–4 equivalent automated gates (TDD, Clippy pedantic, `cargo-deny`, 85%+ workspace & 90%+ core coverage, soak benchmarks, SBOM). |
| **Sum** | $\sum_{i=1}^{5} \text{SF}_i$ | — | **10.14** | *(vs. Nominal baseline sum = `18.97`)* |

$$E_{\text{exp}} = 0.91 + 0.01 \times 10.14 = \mathbf{1.0114}$$

$$F = 0.28 + 0.2 \times (1.0114 - 0.91) = \mathbf{0.30028}$$

### 5.3 Effort Multipliers (17 COCOMO II.2000 Post-Architecture Cost Drivers)

| Group | Driver | Description | Rating | Multiplier ($\text{EM}_j$) |
|---|---|---|---|---:|
| **Product** | `RELY` | Required Software Reliability | High | 1.10 |
| **Product** | `DATA` | Database Size | Nominal | 1.00 |
| **Product** | `CPLX` | Product Complexity | High | 1.17 |
| **Product** | `RUSE` | Developed for Reusability (14 reusable crates + WASM/WebGPU) | High | 1.07 |
| **Product** | `DOCU` | Documentation Match (`docs/developer/*` + `#![warn(missing_docs)]`) | High | 1.11 |
| **Platform** | `TIME` | Execution Time Constraint (60 FPS frame budget & benchmarks) | High | 1.11 |
| **Platform** | `STOR` | Main Storage Constraint | Nominal | 1.00 |
| **Platform** | `PVOL` | Platform Volatility (stable Rust 2024 + `wgpu` + `naga`) | Low | 0.87 |
| **Personnel** | `ACAP` | Analyst Capability | High | 0.85 |
| **Personnel** | `PCAP` | Programmer Capability | High | 0.88 |
| **Personnel** | `PCON` | Personnel Continuity | High | 0.90 |
| **Personnel** | `APEX` | Applications Experience | Nominal | 1.00 |
| **Personnel** | `PLEX` | Platform Experience | Nominal | 1.00 |
| **Personnel** | `LTEX` | Language & Tool Experience | High | 0.91 |
| **Project** | `TOOL` | Use of Software Tools | High | 0.90 |
| **Project** | `SITE` | Multisite Development | Very High | 0.86 |
| **Project** | `SCED` | Required Development Schedule | Nominal | 1.00 |

$$\text{EAF}_{\text{CII}} = \prod_{j=1}^{17} \text{EM}_j = \mathbf{0.699929}$$

### 5.4 Step-by-Step COCOMO II.2000 Evaluation (`KSLOC = 45.446`)

- **Nominal Baseline** ($\sum \text{SF} = 18.97 \Rightarrow E_{\text{exp}} = 1.0997,\; F = 0.31794,\; \text{EAF} = 1.000$):
  - $E_{\text{nom}} = 2.94 \times 45.446^{1.0997} \times 1.000 = \mathbf{195.48\text{ PM}}$
  - $T_{\text{dev,nom}} = 3.67 \times 195.48^{0.31794} = \mathbf{19.64\text{ months}}$
  - $P_{\text{nom}} = 195.48 / 19.64 = \mathbf{9.95\text{ FTE}}$
- **Calibrated Alestia Model** ($\sum \text{SF} = 10.14 \Rightarrow E_{\text{exp}} = 1.0114,\; F = 0.30028,\; \text{EAF} = 0.699929$):
  - $E_{\text{cal}} = 2.94 \times 45.446^{1.0114} \times 0.699929 = \mathbf{97.68\text{ PM}}$
  - $T_{\text{dev,cal}} = 3.67 \times 97.68^{0.30028} = \mathbf{14.53\text{ months}}$
  - $P_{\text{cal}} = 97.68 / 14.53 = \mathbf{6.72\text{ FTE}}$
  - $\text{Productivity} = 45,446 / 97.68 = \mathbf{465.3\text{ SLOC/PM}}$

### 5.5 COCOMO II MBASE / RUP Phase Distribution (`97.68 PM` Core, `14.53 mo`)

Per Boehm et al. (2000) Table 2.50, COCOMO II core effort (`100%`) covers Elaboration (`24%`) + Construction (`76%`), while Inception (`+6%` effort / `+12.5%` schedule) and Transition (`+12%` effort / `+12.5%` schedule) are additive:

| MBASE / RUP Phase | Effort % | Effort (PM) | Schedule % | Duration (Months) |
|---|---:|---:|---:|---:|
| Inception *(additive)* | +6.0% | 5.86 | +12.5% | 1.82 |
| **Elaboration** *(core)* | 24.0% | 23.44 | 37.5% | 5.45 |
| **Construction** *(core)* | 76.0% | 74.23 | 62.5% | 9.08 |
| Transition *(additive)* | +12.0% | 11.72 | +12.5% | 1.82 |
| **Core (Elaboration + Construction)** | **100.0%** | **97.68** | **100.0%** | **14.53** |
| **Full Lifecycle (Incl. Inception & Transition)** | **118.0%** | **115.26** | **125.0%** | **18.16** |

---

## 6. Sensitivity Across Codebase Scopes

| Scope | KSLOC | Basic C81 Semi-Detached (PM / mo) | Inter. C81 Semi-Detached (PM / mo / FTE) | COCOMO II Nominal (PM / mo) | COCOMO II Calibrated (PM / mo / FTE) |
|---|---:|---:|---:|---:|---:|
| **Delivered Production Only** *(excl. tests)* | 36.145 | 166.78 PM / 14.99 mo | **97.16 PM** / 12.40 mo / 7.83 FTE | 151.96 PM / 18.13 mo | **77.48 PM** / 13.55 mo / 5.72 FTE |
| **Primary Codebase** *(Rust + WGSL + Web)* | 45.446 | 215.53 PM / 16.39 mo | **125.56 PM** / 13.57 mo / 9.25 FTE | 195.48 PM / 19.64 mo | **97.68 PM** / 14.53 mo / 6.72 FTE |
| **Full Engineering Scope** *(+ TOML/YAML/Python)* | 46.367 | 220.43 PM / 16.52 mo | **128.41 PM** / 13.68 mo / 9.39 FTE | 199.84 PM / 19.78 mo | **99.68 PM** / 14.62 mo / 6.82 FTE |

---

## 7. Economic Cost Benchmarks & Sprint 12 → Sprint 13 Revision Delta

### 7.1 Estimated Replacement Labor Cost (Primary Codebase: `45.446 KSLOC`)

| Benchmark Rate | Monthly Rate | Basic C81 (Semi-Detached) | Intermediate C81 (Semi-Detached) | COCOMO II Nominal | COCOMO II Calibrated |
|---|---:|---:|---:|---:|---:|
| **`$56,286 / yr`** *(classic `scc` baseline)* | $4,690.50 | $1,010,964 | **$588,936** | $916,884 | **$458,154** |
| **`$120,000 / yr`** *(mid-market loaded)* | $10,000.00 | $2,155,343 | **$1,255,594** | $1,954,768 | **$976,770** |
| **`$180,000 / yr`** *(senior systems/graphics Rust loaded)* | $15,000.00 | $3,233,015 | **$1,883,391** | $2,932,153 | **$1,465,155** |

### 7.2 Revision Delta: Sprint 12 (`f1c7468`) → Sprint 13 (`2eab653`)

| Metric | Sprint 12 (`f1c7468`) | Sprint 13 (`2eab653`) | Delta | Primary Engineering Drivers |
|---|---:|---:|---:|---|
| **Primary Codebase SLOC** | 42,984 | **45,446** | **+2,462 (+5.73%)** | TASS 1.7 ephemeris, 3D WASM/WebGPU viewport, parity vectors, benchmarks |
| **Delivered Production SLOC** | 34,468 | **36,145** | **+1,677 (+4.87%)** | `alestia-ephem` (+460), `web` (+700), `alestia-web` (+403 incl. WGSL), `alestia-tools` (+114) |
| **Automated Rust Test SLOC** | 8,516 | **9,301** | **+785 (+9.22%)** | `alestia-ephem` (+582), `alestia-math` (+107), `alestia-astro` (+62), `alestia-web` (+34) |
| **Verified CI Line Coverage** | 87.09% | **87.72%** | **+0.63 pp** | All 4 core crates gated `>= 90%` (`90.75%–92.97%`) |
| **Intermediate COCOMO-81 (Semi)** | 117.97 PM / 13.28 mo | **125.56 PM / 13.57 mo** | **+7.59 PM (+6.43%)** | +`$75,931` labor replacement value @ `$120k/yr` |
| **COCOMO II.2000 (Calibrated)** | 92.33 PM / 14.28 mo | **97.68 PM / 14.53 mo** | **+5.35 PM (+5.79%)** | +`$53,502` labor replacement value @ `$120k/yr` |

### 7.3 Comparison Against Alestia's Agile Sprint Roadmap

In [03-AGILE-SPRINT-PLAN.md](./03-AGILE-SPRINT-PLAN.md) and [08-SPRINT-13-PLAN.md](./08-SPRINT-13-PLAN.md), Alestia's roadmap spans **13 two-week Sprints (26 weeks ≈ 6.0 calendar months)** covering all 46 Functional Requirements, 10 Non-Functional Requirements, and Sprint 13 hardening/WebGPU deliverables:

| Dimension | Classical COCOMO II (Calibrated) | Intermediate COCOMO-81 (Semi-Detached) | Alestia Agile Plan (Sprints 1–13) |
|---|---|---|---|
| **Target Scope** | 45.446 KSLOC (full workspace + tests) | 45.446 KSLOC (full workspace + tests) | 14 crates, 46 FRs, 10 NFRs, WebGPU, TASS 1.7 |
| **Calendar Schedule** | 14.53 months | 13.57 months | 26 weeks (~6.0 months planned; compressed via AI-assisted TDD) |
| **Implied Team Size** | 6.72 FTE | 9.25 FTE | Solo maintainer + agentic LLM tooling |
| **Total Effort** | 97.68 PM (8.14 PY) | 125.56 PM (10.46 PY) | Accelerated via clean Rust port + reference spec + CI/CD automation |

---

## 8. Device Depreciation & LLM Tooling Total Cost of Ownership (TCO)

Classical COCOMO equations estimate **engineering labor cost only** (`Effort PM × Loaded Monthly Rate`). In modern solo and small-team AI-assisted engineering, real-world capital and operating costs consist of **hardware device depreciation**, **electricity/broadband utilities**, **LLM coding model & agentic CLI tooling**, and **CI/CD cloud runners**.

### 8.1 Straight-Line Hardware Device Depreciation Schedule

Hardware depreciation is calculated via standard accounting straight-line depreciation:

$$D_{\text{mo}} = \frac{P \cdot (1 - s)}{L}$$

where $P$ is initial purchase price (CapEx), $s = 10\%$ is residual salvage value at end-of-life, and $L$ is useful economic life in months:

| Device / Hardware Class | Role in Alestia Workflow | Purchase Price ($P$) | Salvage (10%) | Depreciable Basis | Useful Life ($L$) | Monthly Dep. ($D_{\text{mo}}$) | Annual Dep. |
|---|---|---:|---:|---:|---:|---:|---:|
| **Primary Dev Workstation** (Laptop / PC) | Local Rust/WASM compilation, WebGPU testing, IDE | $1,500.00 | $150.00 | $1,350.00 | 36 mo | **$37.50 / mo** | $450.00 |
| **ARM64 Mobile Linux Host** (Android / UserLAnd) | Portable `aarch64` Linux shell, Git/CI ops, agent CLI | $600.00 | $60.00 | $540.00 | 36 mo | **$15.00 / mo** | $180.00 |
| **Monitor, Peripherals & Networking** | Display, keyboard, router, storage accessories | $400.00 | $40.00 | $360.00 | 48 mo | **$7.50 / mo** | $90.00 |
| **Total Developer Hardware Fleet (per seat)** | — | **$2,500.00** | **$250.00** | **$2,250.00** | — | **$60.00 / mo** | **$720.00** |

### 8.2 LLM Agentic Tooling & Cloud CI/CD Operating Costs

| Tooling / Infrastructure Component | Billing Basis | Solo OSS Baseline | Commercial Team Equivalent | Notes |
|---|---|---:|---:|---|
| **LLM Coding Models & Agentic CLI/IDE** (Gemini / Antigravity / frontier coding agents) | Subscription seat (Pro / Max tier) | **$100.00 / mo** | **$100.00 / FTE-mo** | Covers multi-turn planning, TDD generation, WGSL/Rust refactoring, and CI triage. *(Token-metered API equivalent: ~15M cached input + ~3M output tokens/mo ≈ `$50–$90/mo`.)* |
| **Electricity & Broadband Share** | Allocated monthly utility share | **$15.00 / mo** | *(in loaded rate)* | Workstation + mobile device charging + fiber/mobile uplink share. |
| **GitHub Actions CI/CD & GitHub Pages** | 3-OS matrix (`ubuntu`/`macos`/`windows`), `llvm-cov`, `wasm-pack`, `quality-soak` | **$0.00 / mo** | **$50.00 / mo** | Free for public open-source repositories; commercial runner minutes & artifact storage modeled at `$50/mo`. |

### 8.3 Total Cost of Ownership Comparison: Observed Solo AI-Assisted vs. Classical COCOMO Team Fleet

Because average staff $P$ multiplied by schedule $T_{\text{dev}}$ equals total effort in Person-Months ($P \times T_{\text{dev}} = E$), per-seat hardware depreciation (`$60/FTE-mo`) and enterprise LLM seats (`$100/FTE-mo`) scale directly with $E$, while shared commercial CI/CD runners (`$50/mo`) scale with calendar duration $T_{\text{dev}}$:

| Cost Component | Observed Solo AI-Assisted *(1 Active Mo)* | Observed Solo AI-Assisted *(2 Active Mo)* | Classical COCOMO II Team Fleet *(`97.68 PM`, `14.53 mo` @ `$120k/yr`)* | Classical Intermediate C81 Team Fleet *(`125.56 PM`, `13.57 mo` @ `$120k/yr`)* |
|---|---:|---:|---:|---:|
| **Engineering Labor** | *(solo maintainer time)* | *(solo maintainer time)* | $976,770 | $1,255,594 |
| **Hardware Device Depreciation** (`$60/seat-mo`) | $60.00 | $120.00 | $5,861 *(0.59%)* | $7,534 *(0.59%)* |
| **Utilities (Power + Broadband)** (`$15/mo`) | $15.00 | $30.00 | *(included in loaded rate)* | *(included in loaded rate)* |
| **LLM Coding Tools & Agent Harness** (`$100/seat-mo`) | $100.00 | $200.00 | $9,768 *(0.98%)* | $12,556 *(0.98%)* |
| **CI/CD Runners & Pages Hosting** | $0.00 *(OSS)* | $0.00 *(OSS)* | $726 *(0.07%)* | $678 *(0.05%)* |
| **Total Non-Labor + Depreciation Spend** | **$175.00** | **$350.00** | **$16,355** | **$20,768** |
| **Full TCO (Incl. Classical Labor)** | **$175.00** *(out-of-pocket)* | **$350.00** *(out-of-pocket)* | **$993,125** | **$1,276,362** |
| **Classical Labor / Solo Tooling Leverage** | **5,582×** *(vs. C2)* | **2,791×** *(vs. C2)* | 1.00× *(baseline)* | 1.00× *(baseline)* |

> **Opportunity-Cost Sensitivity:** If solo maintainer time is also valued at the `$120,000/yr` (`$10,000/mo`) mid-market loaded benchmark, 1–2 active months of solo AI-assisted execution carries a full economic cost of **`$10,175` – `$20,350`**, representing a **`48×` – `96×`** cost compression relative to the classical COCOMO II team TCO (`$993,125`). Even within a full classical engineering team, hardware depreciation (`0.59%`) and frontier LLM coding seats (`0.98%`) add less than **`1.7%`** to total TCO while substantially lowering defect leakage and cycle time.

---

## 9. References

1. B. W. Boehm, *Software Engineering Economics*, Prentice-Hall, 1981 (Basic & Intermediate COCOMO-81 constants, EAF cost drivers, and Table 6-8 phase distributions).
2. B. W. Boehm, C. Abts, A. W. Brown, S. Chulani, B. K. Clark, E. Horowitz, R. Madachy, D. J. Reifer, and B. Steece, *Software Cost Estimation with COCOMO II*, Prentice-Hall, 2000 (COCOMO II.2000 calibrated constants $A=2.94, B=0.91, C=3.67, D=0.28$, Scale Factors, Effort Multipliers, and Table 2.50 MBASE/RUP phase distributions).
3. Alestia Engineering Baselines: [03-AGILE-SPRINT-PLAN.md](./03-AGILE-SPRINT-PLAN.md), [06-V1-RC-AUDIT.md](./06-V1-RC-AUDIT.md), and [08-SPRINT-13-PLAN.md](./08-SPRINT-13-PLAN.md).
