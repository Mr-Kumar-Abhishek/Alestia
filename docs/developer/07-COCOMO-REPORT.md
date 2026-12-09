# Alestia — COCOMO Cost, Effort & Schedule Estimation Report

> **Project:** Alestia (`v1.0-RC` / Sprints 1–12 Baseline)  
> **Repository:** [`Mr-Kumar-Abhishek/Alestia`](https://github.com/Mr-Kumar-Abhishek/Alestia)  
> **Measured Snapshot:** `master` @ `f1c7468` (2026-12-09, post-PR #3 merge)  
> **Models Applied:** Basic COCOMO-81, Intermediate COCOMO-81 (15 Cost Drivers), and COCOMO II.2000 Post-Architecture (5 Scale Factors + 17 Effort Multipliers)  
> **Interactive Web Report:** [`cocomo.html`](https://mr-kumar-abhishek.github.io/Alestia/cocomo.html) (GitHub Pages)  
> **Verified CI Line Coverage:** `87.09%` (`cargo llvm-cov nextest`, 27,883 executable lines / 3,599 missed)

---

## 1. Executive Summary

This report presents a complete, reproducible **Constructive Cost Model (COCOMO)** analysis of the **Alestia** codebase — a memory-safe, 14-crate Rust and WebAssembly re-engineering of Celestia v1.7.0 — measured at `master` commit `f1c7468`.

At the measured baseline, the primary executable codebase comprises **42,984 Source Lines of Code (42.984 KSLOC)** across **144 source files** (124 Rust `.rs` files, 17 WGSL `.wgsl` shaders, and 3 Web frontend HTML/CSS/JS files), excluding blank lines, comment-only lines, auto-generated `Cargo.lock`, binary fixtures, and prose Markdown documentation. Excluding automated test suites (`8,516` Rust test SLOC), the delivered production footprint is **34,468 SLOC (34.468 KSLOC)**.

| Model (Primary Scope: **42.984 KSLOC**) | Effort ($E$, PM) | Schedule ($T_{\text{dev}}$, Months) | Avg. Staff ($P$, FTE) | Productivity (SLOC/PM) | Est. Cost @ `$56,286/yr` (`scc` baseline) | Est. Cost @ `$120k/yr` (Loaded) | Est. Cost @ `$180k/yr` (Senior Rust) |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Basic COCOMO-81 — Organic** | 124.50 | 15.64 | 7.96 | 345.2 | $583,986 | $1,245,040 | $1,867,560 |
| **Basic COCOMO-81 — Semi-Detached** *(primary mode)* | 202.50 | 16.04 | 12.63 | 212.3 | $949,826 | $2,024,999 | $3,037,499 |
| **Basic COCOMO-81 — Embedded** | 328.30 | 15.96 | 20.56 | 130.9 | $1,539,890 | $3,282,999 | $4,924,498 |
| **Intermediate COCOMO-81 — Semi-Detached** (`EAF = 0.582550`) | **117.97** | **13.28** | **8.89** | **364.4** | **$553,321** | **$1,179,663** | **$1,769,494** |
| **COCOMO II.2000 — Nominal** ($E_{\text{exp}} = 1.0997$, `EAF = 1.000`) | 183.86 | 19.26 | 9.55 | 233.8 | $862,410 | $1,838,632 | $2,757,948 |
| **COCOMO II.2000 — Calibrated** ($E_{\text{exp}} = 1.0114$, `EAF = 0.699929`) | **92.33** | **14.28** | **6.46** | **465.6** | **$433,059** | **$923,268** | **$1,384,902** |

**Key Takeaways:**
- Under **Intermediate COCOMO-81 (Semi-Detached)**, Alestia represents an estimated **117.97 Person-Months** (**~9.83 Person-Years**) of traditional software engineering effort, spanning **13.28 calendar months** with an average team of **8.89 engineers** (`$553k`–`$1.77M` depending on compensation tier).
- Under **COCOMO II.2000 Post-Architecture (Calibrated)**, accounting for strong architectural risk resolution (`RESL = Very High`), upstream v1.7.0 behavioral precedentedness (`PREC = High`), modern Rust/Cargo tooling (`TOOL = High`), and tight team cohesion (`TEAM = Very High`), estimated effort is **92.33 Person-Months** (**~7.69 Person-Years**) over **14.28 calendar months** with **6.46 engineers** (`$433k`–`$1.38M`).
- Excluding automated tests (`34.468 KSLOC` production-only scope), calibrated estimates are **92.12 PM** (Intermediate COCOMO-81) and **73.85 PM** (COCOMO II.2000).

---

## 2. Measurement Methodology & Codebase Inventory

### 2.1 SLOC Counting Rules

Following Boehm (1981) and the *COCOMO II Model Definition Manual* (Boehm et al., 2000), **Source Lines of Code (SLOC)** counts physical non-blank, non-comment source lines across tracked repository files (`git ls-files` at `master @ f1c7468`):

- **Included in Primary COCOMO Scope (`42.984 KSLOC`):**
  - All Rust `.rs` library, binary, and automated test source files (`crates/*/src/**/*.rs` and `crates/*/tests/**/*.rs`). Inline `#[cfg(test)]` modules are also measured separately from production code.
  - All GPU shader source files (`crates/alestia-render/shaders/*.wgsl`).
  - All WebAssembly playground frontend sources (`web/index.html`, `web/style.css`, `web/app.js`).
- **Measured Separately (Full Engineering Scope = `43.664 KSLOC`):**
  - Build manifests & workspace lint/dependency policies (`Cargo.toml`, `clippy.toml`, `deny.toml`, `taplo.toml`) and GitHub Actions CI/CD workflows (`.github/workflows/*.yml`).
- **Excluded from KSLOC:**
  - Blank lines and comment-only lines (including Rust `//`, `///`, `//!`, nested `/* ... */` blocks, and WGSL/JS/CSS/HTML comments).
  - Auto-generated lockfiles (`Cargo.lock`), license text (`LICENSE`), binary test fixtures (`.3ds`, binary `.cmod`), prose Markdown documentation (`docs/`, `README.md`), and this COCOMO report itself (to avoid self-referential inflation).

### 2.2 Language Breakdown (`master` @ `f1c7468`)

| Language | Files | Total Lines | Blank Lines | Comment Lines | Executable SLOC | Share of Primary SLOC |
|---|---:|---:|---:|---:|---:|---:|
| **Rust** (`.rs`) | 124 | 50,492 | 4,136 | 4,675 | **41,681** | 96.97% |
| **WGSL Shaders** (`.wgsl`) | 17 | 1,094 | 153 | 41 | **900** | 2.09% |
| **CSS** (`.css`) | 1 | 224 | 30 | 0 | **194** | 0.45% |
| **HTML** (`.html`) | 1 | 127 | 6 | 0 | **121** | 0.28% |
| **JavaScript** (`.js`) | 1 | 100 | 12 | 0 | **88** | 0.20% |
| **Primary Codebase Subtotal** | **144** | **52,037** | **4,337** | **4,716** | **42,984** | **100.00%** |
| TOML (`Cargo.toml`, policies) | 18 | 392 | 51 | 0 | 341 | *(Full Eng. only)* |
| YAML (GitHub Actions CI/CD) | 3 | 357 | 18 | 0 | 339 | *(Full Eng. only)* |
| **Full Engineering Subtotal** | **165** | **52,786** | **4,406** | **4,716** | **43,664** | — |
| Markdown (Docs — excluded) | 8 | 1,277 | 279 | 0 | 998 | *(Excluded)* |

### 2.3 Three Analysis Scopes

| Scope | Included Artifacts | SLOC | KSLOC |
|---|---|---:|---:|
| **Delivered Production Only** | Rust production (`33,165`) + WGSL (`900`) + Web (`403`) | 34,468 | **34.468** |
| **Primary Codebase** *(Headline)* | Rust prod + tests (`41,681`) + WGSL (`900`) + Web (`403`) | 42,984 | **42.984** |
| **Full Engineering Scope** | Primary Codebase (`42,984`) + TOML/YAML build & CI (`680`) | 43,664 | **43.664** |

> **Test-to-Production Ratio:** Rust automated tests account for `8,516` SLOC versus `33,165` production Rust SLOC (**25.68%** test-to-production ratio, achieving **87.09%** line coverage across the workspace).

### 2.4 Per-Crate SLOC & Proportional Effort Allocation

Proportional effort allocation distributes the Primary Codebase calibrated effort (**117.97 PM** Intermediate COCOMO-81 Semi-Detached; **92.33 PM** COCOMO II.2000 Calibrated) by each component's exact SLOC share:

| Workspace Component | `.rs` Files | `.wgsl` Files | Prod SLOC | WGSL SLOC | Test SLOC | Total SLOC | Share | COCOMO-81 Inter. (PM) | COCOMO II Cal. (PM) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `alestia-render` | 17 | 17 | 5,958 | 900 | 1,336 | **8,194** | 19.06% | 22.49 | 17.60 |
| `alestia-engine` | 21 | 0 | 5,020 | 0 | 1,247 | **6,267** | 14.58% | 17.20 | 13.46 |
| `alestia-ephem` | 9 | 0 | 4,034 | 0 | 675 | **4,709** | 10.96% | 12.92 | 10.11 |
| `alestia-script` | 7 | 0 | 3,483 | 0 | 696 | **4,179** | 9.72% | 11.47 | 8.98 |
| `alestia-core` | 8 | 0 | 2,982 | 0 | 877 | **3,859** | 8.98% | 10.59 | 8.29 |
| `alestia-tools` | 16 | 0 | 2,806 | 0 | 1,027 | **3,833** | 8.92% | 10.52 | 8.23 |
| `alestia-util` | 11 | 0 | 1,691 | 0 | 726 | **2,417** | 5.62% | 6.63 | 5.19 |
| `alestia-model` | 4 | 0 | 1,663 | 0 | 229 | **1,892** | 4.40% | 5.19 | 4.06 |
| `alestia-app` | 8 | 0 | 1,430 | 0 | 423 | **1,853** | 4.31% | 5.09 | 3.98 |
| `alestia-astro` | 7 | 0 | 1,159 | 0 | 528 | **1,687** | 3.92% | 4.63 | 3.62 |
| `alestia-math` | 6 | 0 | 1,237 | 0 | 411 | **1,648** | 3.83% | 4.52 | 3.54 |
| `alestia-image` | 5 | 0 | 953 | 0 | 187 | **1,140** | 2.65% | 3.13 | 2.45 |
| `alestia-font` | 4 | 0 | 649 | 0 | 69 | **718** | 1.67% | 1.97 | 1.54 |
| `web` (HTML/CSS/JS) | 0 | 0 | 403 | 0 | 0 | **403** | 0.94% | 1.11 | 0.87 |
| `alestia-web` | 1 | 0 | 100 | 0 | 85 | **185** | 0.43% | 0.51 | 0.40 |
| **Total (Primary Scope)** | **124** | **17** | **33,568** | **900** | **8,516** | **42,984** | **100.00%** | **117.97** | **92.33** |

---

## 3. Basic COCOMO-81 Calculation

### 3.1 Governing Equations (Boehm, 1981)

$$E = a_b \cdot (\text{KSLOC})^{b_b} \quad [\text{Person-Months}]$$

$$T_{\text{dev}} = c_b \cdot E^{d_b} \quad [\text{Calendar Months}]$$

$$P = \frac{E}{T_{\text{dev}}} \quad [\text{Average Full-Time Personnel (FTE)}]$$

$$\text{Productivity} = \frac{\text{SLOC}}{E} \quad [\text{SLOC / Person-Month}]$$

### 3.2 Mode Selection

Alestia fits the **Semi-Detached** development mode:
- **Not purely Organic:** Combines double-precision astrodynamics (VSOP87, TASS17, JPL DE, 128-bit `R128` fixed-point), octree frustum culling, real-time 60 FPS `wgpu`/WGSL shaders, binary asset codecs (`.3ds`, `.cmod`, DDS), and a sandboxed Lua VM (`piccolo`).
- **Not strictly Embedded:** Runs on general-purpose desktop operating systems (Linux, Windows, macOS) and WebAssembly without bare-metal hard real-time avionics or fixed hardware ROM ceilings.

### 3.3 Step-by-Step Basic COCOMO-81 Results (`KSLOC = 42.984`)

| Mode | $a_b$ | $b_b$ | $c_b$ | $d_b$ | Effort $E$ (PM) | Schedule $T_{\text{dev}}$ (mo) | Avg. Staff $P$ (FTE) | Productivity (SLOC/PM) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| **Organic** | 2.4 | 1.05 | 2.5 | 0.38 | `2.4 × 42.984^1.05` = **124.50** | `2.5 × 124.50^0.38` = **15.64** | **7.96** | 345.2 |
| **Semi-Detached** *(primary)* | 3.0 | 1.12 | 2.5 | 0.35 | `3.0 × 42.984^1.12` = **202.50** | `2.5 × 202.50^0.35` = **16.04** | **12.63** | 212.3 |
| **Embedded** | 3.6 | 1.20 | 2.5 | 0.32 | `3.6 × 42.984^1.20` = **328.30** | `2.5 × 328.30^0.32` = **15.96** | **20.56** | 130.9 |

---

## 4. Intermediate COCOMO-81 Calculation

### 4.1 Governing Equations

$$E_{\text{nom}} = a_i \cdot (\text{KSLOC})^{b_i}, \qquad \text{EAF} = \prod_{k=1}^{15} \text{EM}_k, \qquad E = E_{\text{nom}} \cdot \text{EAF}$$

$$T_{\text{dev}} = c_b \cdot E^{d_b}, \qquad P = \frac{E}{T_{\text{dev}}}$$

For **Semi-Detached** mode: $a_i = 3.0,\; b_i = 1.12,\; c_b = 2.5,\; d_b = 0.35$.

### 4.2 Effort Adjustment Factor (15 Boehm Cost Drivers)

| Category | Driver | Description | Rating | Multiplier ($\text{EM}_k$) | Alestia Engineering Justification |
|---|---|---|---|---:|---|
| **Product** | `RELY` | Required Software Reliability | High | **1.15** | Tier-1 `#![forbid(unsafe_code)]`, bounds-checked binary parsers, `>= 85%` CI coverage gate (87.09% achieved). |
| **Product** | `DATA` | Database Size | Nominal | **1.00** | Moderate catalog datasets (`.ssc`/`.stc`/`.dsc`, `stars.dat`, ephemeris tables). |
| **Product** | `CPLX` | Product Complexity | High | **1.15** | Astrodynamics (VSOP87/TASS17/JPL DE/`R128`), octrees, `wgpu`/WGSL PBR + atmospheric/PSF shaders, Lua sandbox. |
| **Hardware** | `TIME` | Execution Time Constraint | High | **1.11** | Real-time 60 FPS frame-budget profiling & spatial culling constraints (`US-S12-03`). |
| **Hardware** | `STOR` | Main Storage Constraint | Nominal | **1.00** | Standard desktop and WASM memory budgets; no constrained embedded RAM ceiling. |
| **Hardware** | `VIRT` | Virtual Machine Volatility | Low | **0.87** | Stable Rust Edition 2024 toolchain, `wgpu`, and `wasm-bindgen` targets. |
| **Hardware** | `TURN` | Computer Turnaround Time | Low | **0.87** | Fast incremental `cargo` builds and automated GitHub Actions CI/CD. |
| **Personnel** | `ACAP` | Analyst Capability | High | **0.86** | Comprehensive IEEE 830 SRS, SDLC, RTM, and upstream Celestia v1.7.0 reference baseline. |
| **Personnel** | `AEXP` | Applications Experience | Nominal | **1.00** | Well-documented astronomical simulation domain with reference test fixtures. |
| **Personnel** | `PCAP` | Programmer Capability | High | **0.86** | Strict Clippy pedantic (`-D warnings`), idiomatic memory-safe Rust, Red–Green–Refactor TDD. |
| **Personnel** | `VEXP` | Virtual Machine Experience | Nominal | **1.00** | Standard proficiency with Rust native + `wasm32-unknown-unknown` targets. |
| **Personnel** | `LEXP` | Language Experience | High | **0.95** | Strong Rust 2024 mastery across all 14 workspace crates. |
| **Project** | `MODP` | Modern Programming Practices | Very High | **0.82** | Strict TDD, 14-crate acyclic DAG, `proptest` + fuzz stress tests, `cargo-deny`, CycloneDX SBOM. |
| **Project** | `TOOL` | Use of Software Tools | High | **0.91** | Cargo workspace, `nextest`, `llvm-cov`, `clippy`, `rustfmt`, `taplo`, 3-OS GitHub Actions CI/CD. |
| **Project** | `SCED` | Required Dev Schedule | Nominal | **1.00** | Uncompressed baseline schedule. |

$$\text{EAF}_{\text{C81}} = 1.15 \times 1.00 \times 1.15 \times 1.11 \times 1.00 \times 0.87 \times 0.87 \times 0.86 \times 1.00 \times 0.86 \times 1.00 \times 0.95 \times 0.82 \times 0.91 \times 1.00 = \mathbf{0.582550}$$

### 4.3 Intermediate COCOMO-81 Results (`KSLOC = 42.984`, `EAF = 0.582550`)

| Mode | $a_i$ | $b_i$ | Nominal $E_{\text{nom}}$ (PM) | Adjusted $E$ (PM) | Schedule $T_{\text{dev}}$ (mo) | Avg. Staff $P$ (FTE) | Productivity (SLOC/PM) |
|---|---:|---:|---:|---:|---:|---:|---:|
| Organic | 3.2 | 1.05 | 166.01 | **96.71** | 14.20 | 6.81 | 444.5 |
| **Semi-Detached** *(selected)* | **3.0** | **1.12** | **202.50** | **117.97** | **13.28** | **8.89** | **364.4** |
| Embedded | 2.8 | 1.20 | 255.34 | **148.75** | 12.39 | 12.00 | 289.0 |

### 4.4 Intermediate COCOMO-81 Lifecycle Phase Breakdown (Semi-Detached, `117.97 PM`, `13.28 mo`)

Using Boehm (1981) Table 6-8 Semi-Detached phase distributions for ~43 KDSI:

| Lifecycle Phase | Effort Share | Effort (PM) | Schedule Share | Duration (Months) |
|---|---:|---:|---:|---:|
| *Plans & Requirements (additive)* | *+7%* | *8.26* | *+21%* | *2.79* |
| **Product Design** | 17% | 20.05 | 25% | 3.32 |
| **Detailed Design** | 25% | 29.49 | 23% | 3.05 |
| **Code & Unit Testing** | 34% | 40.11 | 28% | 3.72 |
| **Integration & System Test** | 24% | 28.31 | 24% | 3.19 |
| **Development Baseline Total** | **100%** | **117.97** | **100%** | **13.28** |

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
| `PREC` | Precedentedness | High | **2.48** | Clean-room Rust port with complete upstream Celestia v1.7.0 behavioral reference. |
| `FLEX` | Development Flexibility | High | **2.03** | Open-source architectural modernization (`wgpu`, `piccolo`, 14-crate DAG) with data parity. |
| `RESL` | Architecture / Risk Resolution | Very High | **1.41** | Complete SDLC, IEEE 830 SRS, RTM, acyclic crate DAG, and risk register defined upfront. |
| `TEAM` | Team Cohesion | Very High | **1.10** | Tightly aligned architecture, unified lint rules, and zero inter-organizational friction. |
| `PMAT` | Process Maturity | High | **3.12** | CMMI Level 3–4 equivalent automated gates (TDD, Clippy pedantic, `cargo-deny`, 85%+ coverage, SBOM). |
| **Sum** | $\sum_{i=1}^{5} \text{SF}_i$ | — | **10.14** | *(vs. Nominal baseline sum = `18.97`)* |

$$E_{\text{exp}} = 0.91 + 0.01 \times 10.14 = \mathbf{1.0114}$$

$$F = 0.28 + 0.2 \times (1.0114 - 0.91) = \mathbf{0.30028}$$

### 5.3 Effort Multipliers (17 COCOMO II.2000 Post-Architecture Cost Drivers)

| Group | Driver | Description | Rating | Multiplier ($\text{EM}_j$) |
|---|---|---|---|---:|
| **Product** | `RELY` | Required Software Reliability | High | 1.10 |
| **Product** | `DATA` | Database Size | Nominal | 1.00 |
| **Product** | `CPLX` | Product Complexity | High | 1.17 |
| **Product** | `RUSE` | Developed for Reusability (14 reusable crates + WASM) | High | 1.07 |
| **Product** | `DOCU` | Documentation Match (`docs/developer/*` + `#![warn(missing_docs)]`) | High | 1.11 |
| **Platform** | `TIME` | Execution Time Constraint (60 FPS frame budget) | High | 1.11 |
| **Platform** | `STOR` | Main Storage Constraint | Nominal | 1.00 |
| **Platform** | `PVOL` | Platform Volatility (stable Rust 2024 + `wgpu`) | Low | 0.87 |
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

### 5.4 Step-by-Step COCOMO II.2000 Evaluation (`KSLOC = 42.984`)

- **Nominal Baseline** ($\sum \text{SF} = 18.97 \Rightarrow E_{\text{exp}} = 1.0997,\; F = 0.31794,\; \text{EAF} = 1.000$):
  - $E_{\text{nom}} = 2.94 \times 42.984^{1.0997} \times 1.000 = \mathbf{183.86\text{ PM}}$
  - $T_{\text{dev,nom}} = 3.67 \times 183.86^{0.31794} = \mathbf{19.26\text{ months}}$
  - $P_{\text{nom}} = 183.86 / 19.26 = \mathbf{9.55\text{ FTE}}$
- **Calibrated Alestia Model** ($\sum \text{SF} = 10.14 \Rightarrow E_{\text{exp}} = 1.0114,\; F = 0.30028,\; \text{EAF} = 0.699929$):
  - $E_{\text{cal}} = 2.94 \times 42.984^{1.0114} \times 0.699929 = \mathbf{92.33\text{ PM}}$
  - $T_{\text{dev,cal}} = 3.67 \times 92.33^{0.30028} = \mathbf{14.28\text{ months}}$
  - $P_{\text{cal}} = 92.33 / 14.28 = \mathbf{6.46\text{ FTE}}$
  - $\text{Productivity} = 42,984 / 92.33 = \mathbf{465.6\text{ SLOC/PM}}$

### 5.5 COCOMO II MBASE / RUP Phase Distribution (`92.33 PM` Core, `14.28 mo`)

Per Boehm et al. (2000) Table 2.50, COCOMO II core effort (`100%`) covers Elaboration (`24%`) + Construction (`76%`), while Inception (`+6%` effort / `+12.5%` schedule) and Transition (`+12%` effort / `+12.5%` schedule) are additive:

| MBASE / RUP Phase | Effort % | Effort (PM) | Schedule % | Duration (Months) |
|---|---:|---:|---:|---:|
| Inception *(additive)* | +6.0% | 5.54 | +12.5% | 1.79 |
| **Elaboration** *(core)* | 24.0% | 22.16 | 37.5% | 5.36 |
| **Construction** *(core)* | 76.0% | 70.17 | 62.5% | 8.93 |
| Transition *(additive)* | +12.0% | 11.08 | +12.5% | 1.79 |
| **Core (Elaboration + Construction)** | **100.0%** | **92.33** | **100.0%** | **14.28** |
| **Full Lifecycle (Incl. Inception & Transition)** | **118.0%** | **108.95** | **125.0%** | **17.85** |

---

## 6. Sensitivity Across Codebase Scopes

| Scope | KSLOC | Basic C81 Semi-Detached (PM / mo) | Inter. C81 Semi-Detached (PM / mo / FTE) | COCOMO II Nominal (PM / mo) | COCOMO II Calibrated (PM / mo / FTE) |
|---|---:|---:|---:|---:|---:|
| **Delivered Production Only** *(excl. tests)* | 34.468 | 158.13 PM / 14.71 mo | **92.12 PM** / 12.17 mo / 7.57 FTE | 144.23 PM / 17.83 mo | **73.85 PM** / 13.36 mo / 5.53 FTE |
| **Primary Codebase** *(Rust + WGSL + Web)* | 42.984 | 202.50 PM / 16.04 mo | **117.97 PM** / 13.28 mo / 8.89 FTE | 183.86 PM / 19.26 mo | **92.33 PM** / 14.28 mo / 6.46 FTE |
| **Full Engineering Scope** *(+ TOML/YAML)* | 43.664 | 206.09 PM / 16.14 mo | **120.06 PM** / 13.36 mo / 8.99 FTE | 187.06 PM / 19.37 mo | **93.80 PM** / 14.35 mo / 6.54 FTE |

---

## 7. Economic Cost Benchmarks & Agile Sprint Plan Comparison

### 7.1 Estimated Replacement Cost (Primary Codebase: `42.984 KSLOC`)

| Benchmark Rate | Monthly Rate | Basic C81 (Semi-Detached) | Intermediate C81 (Semi-Detached) | COCOMO II Nominal | COCOMO II Calibrated |
|---|---:|---:|---:|---:|---:|
| **`$56,286 / yr`** *(classic `scc` baseline)* | $4,690.50 | $949,826 | **$553,321** | $862,410 | **$433,059** |
| **`$120,000 / yr`** *(mid-market loaded)* | $10,000.00 | $2,024,999 | **$1,179,663** | $1,838,632 | **$923,268** |
| **`$180,000 / yr`** *(senior systems/graphics Rust loaded)* | $15,000.00 | $3,037,499 | **$1,769,494** | $2,757,948 | **$1,384,902** |

### 7.2 Comparison Against Alestia's 12-Sprint Agile Plan

In [03-AGILE-SPRINT-PLAN.md](./03-AGILE-SPRINT-PLAN.md), Alestia's roadmap was organized into **10 Epics across 4 Releases and 12 two-week Sprints (24 weeks ≈ 5.5 calendar months)** covering all 46 Functional Requirements and 10 Non-Functional Requirements:

| Dimension | Classical COCOMO II (Calibrated) | Intermediate COCOMO-81 (Semi-Detached) | Alestia Agile Plan (`03-AGILE-SPRINT-PLAN.md`) |
|---|---|---|---|
| **Target Scope** | 42.984 KSLOC (full workspace + tests) | 42.984 KSLOC (full workspace + tests) | 14 crates, 46 FRs, 10 NFRs, v1.0-RC |
| **Calendar Schedule** | 14.28 months | 13.28 months | 24 weeks (~5.5 months across 12 sprints) |
| **Implied Team Size** | 6.46 FTE | 8.89 FTE | Small core / AI-accelerated TDD execution |
| **Total Effort** | 92.33 PM (~7.69 PY) | 117.97 PM (~9.83 PY) | Accelerated via clean Rust port + reference spec + CI/CD automation |

Classical COCOMO models were calibrated on historical human-only software projects (1970s–1990s). The delta between the calibrated COCOMO II estimate (`92.33 PM` / `14.28 mo`) and Alestia's rapid delivery demonstrates the compounding leverage of:
1. A complete, unambiguous behavioral reference (`cybernetics-decentral/Celestia` v1.7.0),
2. Rust's strong type system and zero-unsafe discipline eliminating entire defect classes during compilation rather than late integration testing, and
3. Automated CI/CD verification (`rustfmt`, Clippy pedantic, `cargo-deny`, 3-OS `nextest`, `wasm-bindgen`, and `87.09%` `llvm-cov` coverage).

---

## 8. References

1. B. W. Boehm, *Software Engineering Economics*, Prentice-Hall, 1981 (Basic & Intermediate COCOMO-81 constants, EAF cost drivers, and Table 6-8 phase distributions).
2. B. W. Boehm, C. Abts, A. W. Brown, S. Chulani, B. K. Clark, E. Horowitz, R. Madachy, D. J. Reifer, and B. Steece, *Software Cost Estimation with COCOMO II*, Prentice-Hall, 2000 (COCOMO II.2000 calibrated constants $A=2.94, B=0.91, C=3.67, D=0.28$, Scale Factors, Effort Multipliers, and Table 2.50 MBASE/RUP phase distributions).
3. Alestia v1.0-RC Parity & Audit Baseline: [06-V1-RC-AUDIT.md](./06-V1-RC-AUDIT.md) and [03-AGILE-SPRINT-PLAN.md](./03-AGILE-SPRINT-PLAN.md).
