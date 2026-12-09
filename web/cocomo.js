const SCOPES = {
  primary: {
    label: "Primary Codebase (Rust + WGSL + Web)",
    sloc: 42984,
    files: 144,
    note: "41,681 Rust (33,165 prod + 8,516 tests) + 900 WGSL + 403 Web",
  },
  production: {
    label: "Delivered Production Only (excl. tests)",
    sloc: 34468,
    files: 138,
    note: "33,165 Rust prod + 900 WGSL + 403 Web (excluding 8,516 test SLOC)",
  },
  full: {
    label: "Full Engineering Scope (+ TOML/YAML Build & CI)",
    sloc: 43664,
    files: 165,
    note: "42,984 Primary + 341 TOML manifests/policies + 339 YAML CI/CD",
  },
};

const LANGUAGES = [
  { name: "Rust (.rs)", files: 124, total: 50492, blank: 4136, comment: 4675, sloc: 41681, scope: "primary" },
  { name: "WGSL Shaders (.wgsl)", files: 17, total: 1094, blank: 153, comment: 41, sloc: 900, scope: "primary" },
  { name: "CSS (.css)", files: 1, total: 224, blank: 30, comment: 0, sloc: 194, scope: "primary" },
  { name: "HTML (.html)", files: 1, total: 127, blank: 6, comment: 0, sloc: 121, scope: "primary" },
  { name: "JavaScript (.js)", files: 1, total: 100, blank: 12, comment: 0, sloc: 88, scope: "primary" },
  { name: "TOML (Cargo & policies)", files: 18, total: 392, blank: 51, comment: 0, sloc: 341, scope: "full" },
  { name: "YAML (GitHub Actions)", files: 3, total: 357, blank: 18, comment: 0, sloc: 339, scope: "full" },
  { name: "Markdown (Docs — excluded)", files: 8, total: 1277, blank: 279, comment: 0, sloc: 998, scope: "excluded" },
];

const CRATES = [
  { name: "alestia-render", files: 34, prod: 5958, wgsl: 900, test: 1336, sloc: 8194 },
  { name: "alestia-engine", files: 21, prod: 5020, wgsl: 0, test: 1247, sloc: 6267 },
  { name: "alestia-ephem", files: 9, prod: 4034, wgsl: 0, test: 675, sloc: 4709 },
  { name: "alestia-script", files: 7, prod: 3483, wgsl: 0, test: 696, sloc: 4179 },
  { name: "alestia-core", files: 8, prod: 2982, wgsl: 0, test: 877, sloc: 3859 },
  { name: "alestia-tools", files: 16, prod: 2806, wgsl: 0, test: 1027, sloc: 3833 },
  { name: "alestia-util", files: 11, prod: 1691, wgsl: 0, test: 726, sloc: 2417 },
  { name: "alestia-model", files: 4, prod: 1663, wgsl: 0, test: 229, sloc: 1892 },
  { name: "alestia-app", files: 8, prod: 1430, wgsl: 0, test: 423, sloc: 1853 },
  { name: "alestia-astro", files: 7, prod: 1159, wgsl: 0, test: 528, sloc: 1687 },
  { name: "alestia-math", files: 6, prod: 1237, wgsl: 0, test: 411, sloc: 1648 },
  { name: "alestia-image", files: 5, prod: 953, wgsl: 0, test: 187, sloc: 1140 },
  { name: "alestia-font", files: 4, prod: 649, wgsl: 0, test: 69, sloc: 718 },
  { name: "web (HTML/CSS/JS)", files: 3, prod: 403, wgsl: 0, test: 0, sloc: 403 },
  { name: "alestia-web", files: 1, prod: 100, wgsl: 0, test: 85, sloc: 185 },
];

const C81_DRIVERS = [
  {
    cat: "Product", code: "RELY", name: "Required Software Reliability", defaultRating: "High",
    options: { "Very Low": 0.75, Low: 0.88, Nominal: 1.0, High: 1.15, "Very High": 1.4 },
    reason: "Tier-1 #![forbid(unsafe_code)], bounds-checked binary parsers, 87.09% CI line coverage.",
  },
  {
    cat: "Product", code: "DATA", name: "Database Size", defaultRating: "Nominal",
    options: { Low: 0.94, Nominal: 1.0, High: 1.08, "Very High": 1.16 },
    reason: "Moderate astronomical catalog datasets (.ssc/.stc/.dsc, stars.dat, ephemerides).",
  },
  {
    cat: "Product", code: "CPLX", name: "Product Complexity", defaultRating: "High",
    options: { "Very Low": 0.7, Low: 0.85, Nominal: 1.0, High: 1.15, "Very High": 1.3, "Extra High": 1.65 },
    reason: "Astrodynamics (VSOP87/TASS17/JPL/R128), octrees, wgpu/WGSL PBR & PSF shaders, Lua VM.",
  },
  {
    cat: "Hardware", code: "TIME", name: "Execution Time Constraint", defaultRating: "High",
    options: { Nominal: 1.0, High: 1.11, "Very High": 1.3, "Extra High": 1.66 },
    reason: "Real-time 60 FPS frame-budget profiling and spatial culling budgets (US-S12-03).",
  },
  {
    cat: "Hardware", code: "STOR", name: "Main Storage Constraint", defaultRating: "Nominal",
    options: { Nominal: 1.0, High: 1.06, "Very High": 1.21, "Extra High": 1.56 },
    reason: "Standard desktop and WebAssembly memory headroom.",
  },
  {
    cat: "Hardware", code: "VIRT", name: "Virtual Machine Volatility", defaultRating: "Low",
    options: { Low: 0.87, Nominal: 1.0, High: 1.15, "Very High": 1.3 },
    reason: "Stable Rust Edition 2024 toolchain, wgpu, and wasm-bindgen targets.",
  },
  {
    cat: "Hardware", code: "TURN", name: "Computer Turnaround Time", defaultRating: "Low",
    options: { Low: 0.87, Nominal: 1.0, High: 1.07, "Very High": 1.15 },
    reason: "Fast incremental cargo builds and automated GitHub Actions CI/CD.",
  },
  {
    cat: "Personnel", code: "ACAP", name: "Analyst Capability", defaultRating: "High",
    options: { "Very Low": 1.46, Low: 1.19, Nominal: 1.0, High: 0.86, "Very High": 0.71 },
    reason: "Complete IEEE 830 SRS, SDLC, RTM, and upstream Celestia v1.7.0 reference baseline.",
  },
  {
    cat: "Personnel", code: "AEXP", name: "Applications Experience", defaultRating: "Nominal",
    options: { "Very Low": 1.29, Low: 1.13, Nominal: 1.0, High: 0.91, "Very High": 0.82 },
    reason: "Well-specified astronomical simulation domain with upstream fixtures.",
  },
  {
    cat: "Personnel", code: "PCAP", name: "Programmer Capability", defaultRating: "High",
    options: { "Very Low": 1.42, Low: 1.17, Nominal: 1.0, High: 0.86, "Very High": 0.7 },
    reason: "Strict Clippy pedantic (-D warnings), idiomatic zero-unsafe Rust, TDD discipline.",
  },
  {
    cat: "Personnel", code: "VEXP", name: "Virtual Machine Experience", defaultRating: "Nominal",
    options: { "Very Low": 1.21, Low: 1.1, Nominal: 1.0, High: 0.9 },
    reason: "Standard Rust native + wasm32-unknown-unknown target proficiency.",
  },
  {
    cat: "Personnel", code: "LEXP", name: "Language Experience", defaultRating: "High",
    options: { "Very Low": 1.14, Low: 1.07, Nominal: 1.0, High: 0.95 },
    reason: "Strong Rust Edition 2024 mastery across all 14 workspace crates.",
  },
  {
    cat: "Project", code: "MODP", name: "Modern Programming Practices", defaultRating: "Very High",
    options: { "Very Low": 1.24, Low: 1.1, Nominal: 1.0, High: 0.91, "Very High": 0.82 },
    reason: "Strict TDD, 14-crate acyclic DAG, proptest + fuzz stress tests, cargo-deny, SBOM.",
  },
  {
    cat: "Project", code: "TOOL", name: "Use of Software Tools", defaultRating: "High",
    options: { "Very Low": 1.24, Low: 1.1, Nominal: 1.0, High: 0.91, "Very High": 0.83 },
    reason: "Cargo workspace, nextest, llvm-cov, clippy, rustfmt, taplo, 3-OS CI/CD.",
  },
  {
    cat: "Project", code: "SCED", name: "Required Dev Schedule", defaultRating: "Nominal",
    options: { "Very Low": 1.23, Low: 1.08, Nominal: 1.0, High: 1.04, "Very High": 1.1 },
    reason: "Uncompressed baseline schedule.",
  },
];

const C2_SCALE_FACTORS = [
  { code: "PREC", name: "Precedentedness", defaultRating: "High", options: { "Very Low": 6.2, Low: 4.96, Nominal: 3.72, High: 2.48, "Very High": 1.24, "Extra High": 0.0 } },
  { code: "FLEX", name: "Development Flexibility", defaultRating: "High", options: { "Very Low": 5.07, Low: 4.05, Nominal: 3.04, High: 2.03, "Very High": 1.01, "Extra High": 0.0 } },
  { code: "RESL", name: "Architecture / Risk Resolution", defaultRating: "Very High", options: { "Very Low": 7.07, Low: 5.65, Nominal: 4.24, High: 2.83, "Very High": 1.41, "Extra High": 0.0 } },
  { code: "TEAM", name: "Team Cohesion", defaultRating: "Very High", options: { "Very Low": 5.48, Low: 4.38, Nominal: 3.29, High: 2.19, "Very High": 1.1, "Extra High": 0.0 } },
  { code: "PMAT", name: "Process Maturity", defaultRating: "High", options: { "Very Low": 7.8, Low: 6.24, Nominal: 4.68, High: 3.12, "Very High": 1.56, "Extra High": 0.0 } },
];

const C2_EFFORT_MULTIPLIERS = [
  { group: "Product", code: "RELY", name: "Required Software Reliability", defaultRating: "High", options: { "Very Low": 0.82, Low: 0.92, Nominal: 1.0, High: 1.1, "Very High": 1.26 } },
  { group: "Product", code: "DATA", name: "Database Size", defaultRating: "Nominal", options: { Low: 0.9, Nominal: 1.0, High: 1.14, "Very High": 1.28 } },
  { group: "Product", code: "CPLX", name: "Product Complexity", defaultRating: "High", options: { "Very Low": 0.73, Low: 0.87, Nominal: 1.0, High: 1.17, "Very High": 1.34, "Extra High": 1.74 } },
  { group: "Product", code: "RUSE", name: "Developed for Reusability", defaultRating: "High", options: { Low: 0.95, Nominal: 1.0, High: 1.07, "Very High": 1.15, "Extra High": 1.24 } },
  { group: "Product", code: "DOCU", name: "Documentation Match to Life-Cycle", defaultRating: "High", options: { "Very Low": 0.81, Low: 0.91, Nominal: 1.0, High: 1.11, "Very High": 1.23 } },
  { group: "Platform", code: "TIME", name: "Execution Time Constraint", defaultRating: "High", options: { Nominal: 1.0, High: 1.11, "Very High": 1.29, "Extra High": 1.63 } },
  { group: "Platform", code: "STOR", name: "Main Storage Constraint", defaultRating: "Nominal", options: { Nominal: 1.0, High: 1.05, "Very High": 1.17, "Extra High": 1.46 } },
  { group: "Platform", code: "PVOL", name: "Platform Volatility", defaultRating: "Low", options: { Low: 0.87, Nominal: 1.0, High: 1.15, "Very High": 1.3 } },
  { group: "Personnel", code: "ACAP", name: "Analyst Capability", defaultRating: "High", options: { "Very Low": 1.42, Low: 1.19, Nominal: 1.0, High: 0.85, "Very High": 0.71 } },
  { group: "Personnel", code: "PCAP", name: "Programmer Capability", defaultRating: "High", options: { "Very Low": 1.34, Low: 1.15, Nominal: 1.0, High: 0.88, "Very High": 0.76 } },
  { group: "Personnel", code: "PCON", name: "Personnel Continuity", defaultRating: "High", options: { "Very Low": 1.29, Low: 1.12, Nominal: 1.0, High: 0.9, "Very High": 0.81 } },
  { group: "Personnel", code: "APEX", name: "Applications Experience", defaultRating: "Nominal", options: { "Very Low": 1.22, Low: 1.1, Nominal: 1.0, High: 0.88, "Very High": 0.81 } },
  { group: "Personnel", code: "PLEX", name: "Platform Experience", defaultRating: "Nominal", options: { "Very Low": 1.19, Low: 1.09, Nominal: 1.0, High: 0.91, "Very High": 0.85 } },
  { group: "Personnel", code: "LTEX", name: "Language & Tool Experience", defaultRating: "High", options: { "Very Low": 1.2, Low: 1.09, Nominal: 1.0, High: 0.91, "Very High": 0.84 } },
  { group: "Project", code: "TOOL", name: "Use of Software Tools", defaultRating: "High", options: { "Very Low": 1.17, Low: 1.09, Nominal: 1.0, High: 0.9, "Very High": 0.78 } },
  { group: "Project", code: "SITE", name: "Multisite Development", defaultRating: "Very High", options: { "Very Low": 1.22, Low: 1.09, Nominal: 1.0, High: 0.93, "Very High": 0.86, "Extra High": 0.8 } },
  { group: "Project", code: "SCED", name: "Required Development Schedule", defaultRating: "Nominal", options: { "Very Low": 1.43, Low: 1.14, Nominal: 1.0, High: 1.0, "Very High": 1.0 } },
];

const SCED_PCT_BY_RATING = {
  "Very Low": 75,
  Low: 85,
  Nominal: 100,
  High: 130,
  "Very High": 160,
};

const state = {
  scope: "primary",
  annualRate: 120000,
  c81Ratings: Object.fromEntries(C81_DRIVERS.map((d) => [d.code, d.defaultRating])),
  c2SfRatings: Object.fromEntries(C2_SCALE_FACTORS.map((f) => [f.code, f.defaultRating])),
  c2EmRatings: Object.fromEntries(C2_EFFORT_MULTIPLIERS.map((m) => [m.code, m.defaultRating])),
};

const fmtInt = (n) => Math.round(n).toLocaleString("en-US");
const fmtDec = (n, d = 2) => n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
const fmtUsd = (n) => `$${Math.round(n).toLocaleString("en-US")}`;

function cocomo81Basic(ksloc, a, b, c, d) {
  const effort = a * Math.pow(ksloc, b);
  const tdev = c * Math.pow(effort, d);
  return { effort, tdev, staff: effort / tdev, prod: (ksloc * 1000) / effort };
}

function cocomo81Inter(ksloc, a, b, c, d, eaf) {
  const nom = a * Math.pow(ksloc, b);
  const effort = nom * eaf;
  const tdev = c * Math.pow(effort, d);
  return { nom, effort, tdev, staff: effort / tdev, prod: (ksloc * 1000) / effort };
}

function cocomo2(ksloc, sfSum, eaf, scedEm = 1.0, scedPct = 100) {
  const A = 2.94;
  const B = 0.91;
  const C = 3.67;
  const D = 0.28;
  const E = B + 0.01 * sfSum;
  const effortNs = A * Math.pow(ksloc, E) * (eaf / scedEm);
  const effort = effortNs * scedEm;
  const F = D + 0.2 * (E - B);
  const tdev = C * Math.pow(effortNs, F) * (scedPct / 100);
  return { E, F, effort, tdev, staff: effort / tdev, prod: (ksloc * 1000) / effort };
}

function buildSelect(options, selected, onChange) {
  const sel = document.createElement("select");
  sel.className = "driver-select";
  for (const [label, val] of Object.entries(options)) {
    const opt = document.createElement("option");
    opt.value = label;
    opt.textContent = `${label} (${val.toFixed(2)})`;
    if (label === selected) opt.selected = true;
    sel.appendChild(opt);
  }
  sel.addEventListener("change", (ev) => onChange(ev.target.value));
  return sel;
}

function renderStaticLanguages() {
  const tbody = document.getElementById("lang-table-body");
  tbody.innerHTML = "";
  const primaryTotal = 42984;
  for (const row of LANGUAGES) {
    const share = row.scope === "primary"
      ? `${((row.sloc / primaryTotal) * 100).toFixed(2)}%`
      : row.scope === "full"
        ? "Full Eng."
        : "Excluded";
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td>${row.name}</td>
      <td class="num">${fmtInt(row.files)}</td>
      <td class="num">${fmtInt(row.total)}</td>
      <td class="num">${fmtInt(row.blank)}</td>
      <td class="num">${fmtInt(row.comment)}</td>
      <td class="num"><strong>${fmtInt(row.sloc)}</strong></td>
      <td class="num">${share}</td>
    `;
    tbody.appendChild(tr);
  }
  const sumTr = document.createElement("tr");
  sumTr.className = "total-row";
  sumTr.innerHTML = `
    <td>Primary Codebase Subtotal (Rust + WGSL + Web)</td>
    <td class="num">144</td>
    <td class="num">52,037</td>
    <td class="num">4,337</td>
    <td class="num">4,716</td>
    <td class="num">42,984</td>
    <td class="num">100.00%</td>
  `;
  tbody.appendChild(sumTr);
}

function renderDriverTables() {
  const c81Body = document.getElementById("c81-drivers-body");
  c81Body.innerHTML = "";
  for (const d of C81_DRIVERS) {
    const tr = document.createElement("tr");
    const val = d.options[state.c81Ratings[d.code]];
    tr.innerHTML = `
      <td>${d.cat}</td>
      <td><code>${d.code}</code></td>
      <td>${d.name}</td>
      <td class="select-cell"></td>
      <td class="num" id="c81-val-${d.code}"><strong>${val.toFixed(2)}</strong></td>
      <td class="muted-cell">${d.reason}</td>
    `;
    tr.querySelector(".select-cell").appendChild(
      buildSelect(d.options, state.c81Ratings[d.code], (rating) => {
        state.c81Ratings[d.code] = rating;
        document.getElementById(`c81-val-${d.code}`).innerHTML = `<strong>${d.options[rating].toFixed(2)}</strong>`;
        recalculate();
      }),
    );
    c81Body.appendChild(tr);
  }

  const sfBody = document.getElementById("c2-sf-body");
  sfBody.innerHTML = "";
  for (const f of C2_SCALE_FACTORS) {
    const tr = document.createElement("tr");
    const val = f.options[state.c2SfRatings[f.code]];
    tr.innerHTML = `
      <td><code>${f.code}</code></td>
      <td>${f.name}</td>
      <td class="select-cell"></td>
      <td class="num" id="c2sf-val-${f.code}"><strong>${val.toFixed(2)}</strong></td>
    `;
    tr.querySelector(".select-cell").appendChild(
      buildSelect(f.options, state.c2SfRatings[f.code], (rating) => {
        state.c2SfRatings[f.code] = rating;
        document.getElementById(`c2sf-val-${f.code}`).innerHTML = `<strong>${f.options[rating].toFixed(2)}</strong>`;
        recalculate();
      }),
    );
    sfBody.appendChild(tr);
  }

  const emBody = document.getElementById("c2-em-body");
  emBody.innerHTML = "";
  for (const m of C2_EFFORT_MULTIPLIERS) {
    const tr = document.createElement("tr");
    const val = m.options[state.c2EmRatings[m.code]];
    tr.innerHTML = `
      <td>${m.group}</td>
      <td><code>${m.code}</code></td>
      <td>${m.name}</td>
      <td class="select-cell"></td>
      <td class="num" id="c2em-val-${m.code}"><strong>${val.toFixed(2)}</strong></td>
    `;
    tr.querySelector(".select-cell").appendChild(
      buildSelect(m.options, state.c2EmRatings[m.code], (rating) => {
        state.c2EmRatings[m.code] = rating;
        document.getElementById(`c2em-val-${m.code}`).innerHTML = `<strong>${m.options[rating].toFixed(2)}</strong>`;
        recalculate();
      }),
    );
    emBody.appendChild(tr);
  }
}

function recalculate() {
  const scopeInfo = SCOPES[state.scope];
  const ksloc = scopeInfo.sloc / 1000;
  const monthlyRate = state.annualRate / 12;

  const c81Eaf = C81_DRIVERS.reduce((acc, d) => acc * d.options[state.c81Ratings[d.code]], 1.0);
  const c2SfSum = C2_SCALE_FACTORS.reduce((acc, f) => acc + f.options[state.c2SfRatings[f.code]], 0.0);
  const c2Eaf = C2_EFFORT_MULTIPLIERS.reduce((acc, m) => acc * m.options[state.c2EmRatings[m.code]], 1.0);
  const scedRating = state.c2EmRatings.SCED;
  const scedEm = C2_EFFORT_MULTIPLIERS.find((m) => m.code === "SCED").options[scedRating];
  const scedPct = SCED_PCT_BY_RATING[scedRating] ?? 100;

  const bOrg = cocomo81Basic(ksloc, 2.4, 1.05, 2.5, 0.38);
  const bSemi = cocomo81Basic(ksloc, 3.0, 1.12, 2.5, 0.35);
  const bEmb = cocomo81Basic(ksloc, 3.6, 1.2, 2.5, 0.32);
  const iSemi = cocomo81Inter(ksloc, 3.0, 1.12, 2.5, 0.35, c81Eaf);
  const c2Nom = cocomo2(ksloc, 18.97, 1.0, 1.0, 100);
  const c2Cal = cocomo2(ksloc, c2SfSum, c2Eaf, scedEm, scedPct);

  // KPIs
  document.getElementById("kpi-ksloc").textContent = `${ksloc.toFixed(3)} KSLOC`;
  document.getElementById("kpi-ksloc-sub").textContent = `${fmtInt(scopeInfo.sloc)} SLOC · ${scopeInfo.files} files`;
  document.getElementById("kpi-c81-effort").textContent = `${fmtDec(iSemi.effort)} PM`;
  document.getElementById("kpi-c81-sub").textContent = `${fmtDec(iSemi.tdev)} mo · ${fmtDec(iSemi.staff)} FTE · EAF ${c81Eaf.toFixed(6)}`;
  document.getElementById("kpi-c2-effort").textContent = `${fmtDec(c2Cal.effort)} PM`;
  document.getElementById("kpi-c2-sub").textContent = `${fmtDec(c2Cal.tdev)} mo · ${fmtDec(c2Cal.staff)} FTE · E=${c2Cal.E.toFixed(4)} · EAF ${c2Eaf.toFixed(6)}`;

  const lowCost = Math.min(c2Cal.effort, iSemi.effort) * monthlyRate;
  const highCost = Math.max(c2Cal.effort, iSemi.effort) * monthlyRate;
  document.getElementById("kpi-cost").textContent = `${fmtUsd(lowCost)} – ${fmtUsd(highCost)}`;
  document.getElementById("kpi-cost-sub").textContent = `Calibrated range @ ${fmtUsd(state.annualRate)}/yr (${fmtUsd(monthlyRate)}/mo)`;

  // Model Summary Table
  const models = [
    { name: "Basic COCOMO-81 — Organic (a=2.4, b=1.05)", res: bOrg, highlight: false },
    { name: "Basic COCOMO-81 — Semi-Detached (a=3.0, b=1.12)", res: bSemi, highlight: false },
    { name: "Basic COCOMO-81 — Embedded (a=3.6, b=1.20)", res: bEmb, highlight: false },
    { name: `Intermediate COCOMO-81 — Semi-Detached (EAF=${c81Eaf.toFixed(6)})`, res: iSemi, highlight: true },
    { name: "COCOMO II.2000 — Nominal (E=1.0997, EAF=1.000000)", res: c2Nom, highlight: false },
    { name: `COCOMO II.2000 — Calibrated (E=${c2Cal.E.toFixed(4)}, EAF=${c2Eaf.toFixed(6)})`, res: c2Cal, highlight: true },
  ];

  const summaryBody = document.getElementById("model-summary-body");
  summaryBody.innerHTML = "";
  for (const m of models) {
    const tr = document.createElement("tr");
    if (m.highlight) tr.className = "highlight-row";
    tr.innerHTML = `
      <td>${m.highlight ? `<strong>${m.name}</strong>` : m.name}</td>
      <td class="num">${fmtDec(m.res.effort)}</td>
      <td class="num">${fmtDec(m.res.effort / 12)}</td>
      <td class="num">${fmtDec(m.res.tdev)}</td>
      <td class="num">${fmtDec(m.res.staff)}</td>
      <td class="num">${fmtDec(m.res.prod, 1)}</td>
      <td class="num"><strong>${fmtUsd(m.res.effort * monthlyRate)}</strong></td>
    `;
    summaryBody.appendChild(tr);
  }

  // Formula boxes
  document.getElementById("c81-formula").innerHTML =
    `<code>E = 3.0 × (${ksloc.toFixed(3)})<sup>1.12</sup> × ${c81Eaf.toFixed(6)} = ${fmtDec(iSemi.nom)} × ${c81Eaf.toFixed(6)} = <strong>${fmtDec(iSemi.effort)} PM</strong></code> · ` +
    `<code>T<sub>dev</sub> = 2.5 × (${fmtDec(iSemi.effort)})<sup>0.35</sup> = <strong>${fmtDec(iSemi.tdev)} mo</strong></code> · ` +
    `<code>P = <strong>${fmtDec(iSemi.staff)} FTE</strong></code>`;

  document.getElementById("c2-formula").innerHTML =
    `<code>ΣSF = ${c2SfSum.toFixed(2)} → E<sub>exp</sub> = 0.91 + 0.01×${c2SfSum.toFixed(2)} = <strong>${c2Cal.E.toFixed(4)}</strong></code> · ` +
    `<code>EAF = <strong>${c2Eaf.toFixed(6)}</strong></code> · ` +
    `<code>E = 2.94 × (${ksloc.toFixed(3)})<sup>${c2Cal.E.toFixed(4)}</sup> × ${c2Eaf.toFixed(6)} = <strong>${fmtDec(c2Cal.effort)} PM</strong></code> · ` +
    `<code>T<sub>dev</sub> = <strong>${fmtDec(c2Cal.tdev)} mo</strong></code>`;

  // Per-crate table (allocated from Primary-equivalent calibrated effort)
  const primaryC81 = cocomo81Inter(42.984, 3.0, 1.12, 2.5, 0.35, c81Eaf).effort;
  const primaryC2 = cocomo2(42.984, c2SfSum, c2Eaf, scedEm, scedPct).effort;
  const crateBody = document.getElementById("crate-table-body");
  crateBody.innerHTML = "";
  for (const c of CRATES) {
    const share = c.sloc / 42984;
    const pct = share * 100;
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td><code>${c.name}</code></td>
      <td class="num">${c.files}</td>
      <td class="num">${fmtInt(c.prod)}</td>
      <td class="num">${fmtInt(c.wgsl)}</td>
      <td class="num">${fmtInt(c.test)}</td>
      <td class="num"><strong>${fmtInt(c.sloc)}</strong></td>
      <td>
        <div class="bar-cell">
          <div class="bar-track"><div class="bar-fill" style="width:${(pct / 20) * 100}%"></div></div>
          <span>${pct.toFixed(2)}%</span>
        </div>
      </td>
      <td class="num">${fmtDec(primaryC81 * share)}</td>
      <td class="num">${fmtDec(primaryC2 * share)}</td>
    `;
    crateBody.appendChild(tr);
  }
  const crateTotal = document.createElement("tr");
  crateTotal.className = "total-row";
  crateTotal.innerHTML = `
    <td>Total (Primary Codebase)</td>
    <td class="num">144</td>
    <td class="num">33,568</td>
    <td class="num">900</td>
    <td class="num">8,516</td>
    <td class="num">42,984</td>
    <td>100.00%</td>
    <td class="num">${fmtDec(primaryC81)}</td>
    <td class="num">${fmtDec(primaryC2)}</td>
  `;
  crateBody.appendChild(crateTotal);

  // Lifecycle phase table
  const phases = [
    { name: "C81-I · Product Design", ep: 0.17, sp: 0.25, baseE: iSemi.effort, baseT: iSemi.tdev },
    { name: "C81-I · Detailed Design", ep: 0.25, sp: 0.23, baseE: iSemi.effort, baseT: iSemi.tdev },
    { name: "C81-I · Code & Unit Testing", ep: 0.34, sp: 0.28, baseE: iSemi.effort, baseT: iSemi.tdev },
    { name: "C81-I · Integration & System Test", ep: 0.24, sp: 0.24, baseE: iSemi.effort, baseT: iSemi.tdev },
    { name: "C2 · Inception (additive +6%)", ep: 0.06, sp: 0.125, baseE: c2Cal.effort, baseT: c2Cal.tdev },
    { name: "C2 · Elaboration (core 24%)", ep: 0.24, sp: 0.375, baseE: c2Cal.effort, baseT: c2Cal.tdev },
    { name: "C2 · Construction (core 76%)", ep: 0.76, sp: 0.625, baseE: c2Cal.effort, baseT: c2Cal.tdev },
    { name: "C2 · Transition (additive +12%)", ep: 0.12, sp: 0.125, baseE: c2Cal.effort, baseT: c2Cal.tdev },
  ];
  const phaseBody = document.getElementById("phase-table-body");
  phaseBody.innerHTML = "";
  for (const p of phases) {
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td>${p.name}</td>
      <td class="num">${(p.ep * 100).toFixed(1)}%</td>
      <td class="num">${fmtDec(p.baseE * p.ep)}</td>
      <td class="num">${(p.sp * 100).toFixed(1)}%</td>
      <td class="num">${fmtDec(p.baseT * p.sp)}</td>
    `;
    phaseBody.appendChild(tr);
  }

  // Cost Benchmarks Table
  const benchmarks = [
    { label: "$56,286 / yr (classic scc baseline)", annual: 56286 },
    { label: "$120,000 / yr (mid-market loaded)", annual: 120000 },
    { label: "$180,000 / yr (senior Rust / graphics loaded)", annual: 180000 },
  ];
  if (!benchmarks.some((b) => b.annual === state.annualRate)) {
    benchmarks.push({ label: `${fmtUsd(state.annualRate)} / yr (custom rate)`, annual: state.annualRate });
  }
  const costBody = document.getElementById("cost-benchmarks-body");
  costBody.innerHTML = "";
  for (const b of benchmarks) {
    const mo = b.annual / 12;
    const tr = document.createElement("tr");
    if (b.annual === state.annualRate) tr.className = "highlight-row";
    tr.innerHTML = `
      <td>${b.label}</td>
      <td class="num">${fmtUsd(mo)}</td>
      <td class="num">${fmtUsd(bSemi.effort * mo)}</td>
      <td class="num"><strong>${fmtUsd(iSemi.effort * mo)}</strong></td>
      <td class="num">${fmtUsd(c2Nom.effort * mo)}</td>
      <td class="num"><strong>${fmtUsd(c2Cal.effort * mo)}</strong></td>
    `;
    costBody.appendChild(tr);
  }
}

function wireControls() {
  document.querySelectorAll("#scope-buttons .pill").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("#scope-buttons .pill").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      state.scope = btn.dataset.scope;
      recalculate();
    });
  });

  const rateInput = document.getElementById("annual-rate");
  rateInput.addEventListener("input", () => {
    const parsed = Number(rateInput.value);
    if (Number.isFinite(parsed) && parsed > 0) {
      state.annualRate = parsed;
      document.querySelectorAll(".rate-preset").forEach((b) => {
        b.classList.toggle("active", Number(b.dataset.rate) === parsed);
      });
      recalculate();
    }
  });

  document.querySelectorAll(".rate-preset").forEach((btn) => {
    btn.addEventListener("click", () => {
      const val = Number(btn.dataset.rate);
      state.annualRate = val;
      rateInput.value = String(val);
      document.querySelectorAll(".rate-preset").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      recalculate();
    });
  });

  document.getElementById("reset-baseline").addEventListener("click", () => {
    state.scope = "primary";
    state.annualRate = 120000;
    state.c81Ratings = Object.fromEntries(C81_DRIVERS.map((d) => [d.code, d.defaultRating]));
    state.c2SfRatings = Object.fromEntries(C2_SCALE_FACTORS.map((f) => [f.code, f.defaultRating]));
    state.c2EmRatings = Object.fromEntries(C2_EFFORT_MULTIPLIERS.map((m) => [m.code, m.defaultRating]));
    rateInput.value = "120000";
    document.querySelectorAll("#scope-buttons .pill").forEach((b) => {
      b.classList.toggle("active", b.dataset.scope === "primary");
    });
    document.querySelectorAll(".rate-preset").forEach((b) => {
      b.classList.toggle("active", Number(b.dataset.rate) === 120000);
    });
    renderDriverTables();
    recalculate();
  });
}

renderStaticLanguages();
renderDriverTables();
wireControls();
recalculate();
