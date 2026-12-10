const SCOPES = {
  primary: {
    label: "Primary Codebase (Rust + WGSL + Web)",
    sloc: 45446,
    files: 147,
    note: "43,310 Rust (34,009 prod + 9,301 tests) + 1,033 WGSL + 1,103 Web",
  },
  production: {
    label: "Delivered Production Only (excl. tests)",
    sloc: 36145,
    files: 137,
    note: "34,009 Rust prod + 1,033 WGSL + 1,103 Web (excluding 9,301 test SLOC)",
  },
  full: {
    label: "Full Engineering Scope (+ TOML/YAML/Python)",
    sloc: 46367,
    files: 172,
    note: "45,446 Primary + 346 TOML + 394 YAML CI/CD + 181 Python scripts",
  },
};

const LANGUAGES = [
  { name: "Rust (.rs)", files: 126, total: 52304, blank: 4268, comment: 4726, sloc: 43310, scope: "primary" },
  { name: "WGSL Shaders (.wgsl)", files: 18, total: 1245, blank: 169, comment: 43, sloc: 1033, scope: "primary" },
  { name: "CSS (.css)", files: 1, total: 607, blank: 85, comment: 2, sloc: 520, scope: "primary" },
  { name: "JavaScript (.js)", files: 1, total: 393, blank: 43, comment: 0, sloc: 350, scope: "primary" },
  { name: "HTML (.html)", files: 1, total: 240, blank: 7, comment: 0, sloc: 233, scope: "primary" },
  { name: "YAML (GitHub Actions)", files: 4, total: 417, blank: 23, comment: 0, sloc: 394, scope: "full" },
  { name: "TOML (Cargo & policies)", files: 18, total: 398, blank: 52, comment: 0, sloc: 346, scope: "full" },
  { name: "Python (generators & CI gates)", files: 3, total: 217, blank: 33, comment: 3, sloc: 181, scope: "full" },
  { name: "Markdown (Docs — excluded)", files: 9, total: 1327, blank: 292, comment: 0, sloc: 1035, scope: "excluded" },
];

const CRATES = [
  { name: "alestia-render", files: 34, prod: 5958, wgsl: 900, test: 1336, sloc: 8194 },
  { name: "alestia-engine", files: 21, prod: 5020, wgsl: 0, test: 1247, sloc: 6267 },
  { name: "alestia-ephem", files: 10, prod: 4494, wgsl: 0, test: 1257, sloc: 5751 },
  { name: "alestia-script", files: 7, prod: 3483, wgsl: 0, test: 696, sloc: 4179 },
  { name: "alestia-tools", files: 17, prod: 2920, wgsl: 0, test: 1027, sloc: 3947 },
  { name: "alestia-core", files: 8, prod: 2982, wgsl: 0, test: 877, sloc: 3859 },
  { name: "alestia-util", files: 11, prod: 1691, wgsl: 0, test: 726, sloc: 2417 },
  { name: "alestia-model", files: 4, prod: 1663, wgsl: 0, test: 229, sloc: 1892 },
  { name: "alestia-app", files: 8, prod: 1430, wgsl: 0, test: 423, sloc: 1853 },
  { name: "alestia-math", files: 6, prod: 1237, wgsl: 0, test: 518, sloc: 1755 },
  { name: "alestia-astro", files: 7, prod: 1159, wgsl: 0, test: 590, sloc: 1749 },
  { name: "alestia-image", files: 5, prod: 953, wgsl: 0, test: 187, sloc: 1140 },
  { name: "web (HTML/CSS/JS)", files: 3, prod: 1103, wgsl: 0, test: 0, sloc: 1103 },
  { name: "alestia-font", files: 4, prod: 649, wgsl: 0, test: 69, sloc: 718 },
  { name: "alestia-web", files: 2, prod: 370, wgsl: 133, test: 119, sloc: 622 },
];

const C81_DRIVERS = [
  {
    cat: "Product", code: "RELY", name: "Required Software Reliability", defaultRating: "High",
    options: { "Very Low": 0.75, Low: 0.88, Nominal: 1.0, High: 1.15, "Very High": 1.4 },
    reason: "Tier-1 #![forbid(unsafe_code)], bounds-checked parsers, 87.72% workspace & >=90% core CI coverage.",
  },
  {
    cat: "Product", code: "DATA", name: "Database Size", defaultRating: "Nominal",
    options: { Low: 0.94, Nominal: 1.0, High: 1.08, "Very High": 1.16 },
    reason: "Moderate astronomical catalog datasets (.ssc/.stc/.dsc, stars.dat, TASS 1.7 binary tables).",
  },
  {
    cat: "Product", code: "CPLX", name: "Product Complexity", defaultRating: "High",
    options: { "Very Low": 0.7, Low: 0.85, Nominal: 1.0, High: 1.15, "Very High": 1.3, "Extra High": 1.65 },
    reason: "Astrodynamics (VSOP87/TASS 1.7/JPL DE440/INPOP/R128), octrees, wgpu/WebGPU WGSL shaders, Lua VM.",
  },
  {
    cat: "Hardware", code: "TIME", name: "Execution Time Constraint", defaultRating: "High",
    options: { Nominal: 1.0, High: 1.11, "Very High": 1.3, "Extra High": 1.66 },
    reason: "Real-time 60 FPS frame-budget profiling, spatial culling, and core_benchmarks latency gates.",
  },
  {
    cat: "Hardware", code: "STOR", name: "Main Storage Constraint", defaultRating: "Nominal",
    options: { Nominal: 1.0, High: 1.06, "Very High": 1.21, "Extra High": 1.56 },
    reason: "Standard desktop and WebAssembly memory headroom.",
  },
  {
    cat: "Hardware", code: "VIRT", name: "Virtual Machine Volatility", defaultRating: "Low",
    options: { Low: 0.87, Nominal: 1.0, High: 1.15, "Very High": 1.3 },
    reason: "Stable Rust Edition 2024 toolchain, wgpu, naga, and wasm-bindgen targets.",
  },
  {
    cat: "Hardware", code: "TURN", name: "Computer Turnaround Time", defaultRating: "Low",
    options: { Low: 0.87, Nominal: 1.0, High: 1.07, "Very High": 1.15 },
    reason: "Fast incremental cargo builds and Node 24-native GitHub Actions CI/CD.",
  },
  {
    cat: "Personnel", code: "ACAP", name: "Analyst Capability", defaultRating: "High",
    options: { "Very Low": 1.46, Low: 1.19, Nominal: 1.0, High: 0.86, "Very High": 0.71 },
    reason: "Complete IEEE 830 SRS, SDLC, RTM, Sprint 13 plan, and Celestia v1.7.0 reference baseline.",
  },
  {
    cat: "Personnel", code: "AEXP", name: "Applications Experience", defaultRating: "Nominal",
    options: { "Very Low": 1.29, Low: 1.13, Nominal: 1.0, High: 0.91, "Very High": 0.82 },
    reason: "Well-specified astronomical simulation domain with upstream vsop87.cpp / tass17.cpp vectors.",
  },
  {
    cat: "Personnel", code: "PCAP", name: "Programmer Capability", defaultRating: "High",
    options: { "Very Low": 1.42, Low: 1.17, Nominal: 1.0, High: 0.86, "Very High": 0.7 },
    reason: "Strict Clippy pedantic (-D warnings), idiomatic zero-unsafe Rust, TDD discipline.",
  },
  {
    cat: "Personnel", code: "VEXP", name: "Virtual Machine Experience", defaultRating: "Nominal",
    options: { "Very Low": 1.21, Low: 1.1, Nominal: 1.0, High: 0.9 },
    reason: "Standard Rust native + wasm32-unknown-unknown + WebGPU target proficiency.",
  },
  {
    cat: "Personnel", code: "LEXP", name: "Language Experience", defaultRating: "High",
    options: { "Very Low": 1.14, Low: 1.07, Nominal: 1.0, High: 0.95 },
    reason: "Strong Rust Edition 2024 mastery across all 14 workspace crates.",
  },
  {
    cat: "Project", code: "MODP", name: "Modern Programming Practices", defaultRating: "Very High",
    options: { "Very Low": 1.24, Low: 1.1, Nominal: 1.0, High: 0.91, "Very High": 0.82 },
    reason: "Strict TDD, 14-crate acyclic DAG, proptest + fuzz tests, cargo-deny, quality-soak, SBOM.",
  },
  {
    cat: "Project", code: "TOOL", name: "Use of Software Tools", defaultRating: "High",
    options: { "Very Low": 1.24, Low: 1.1, Nominal: 1.0, High: 0.91, "Very High": 0.83 },
    reason: "Cargo workspace, nextest, llvm-cov, clippy, rustfmt, taplo, naga, 3-OS CI/CD.",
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

const TCO_DEFAULTS = {
  workstation: 1500,
  mobile: 600,
  peripherals: 400,
  computeLife: 36,
  periphLife: 48,
  salvagePct: 10,
  activeMonths: 2,
  utilitiesMo: 15,
  llmSeatMo: 100,
  commercialCiMo: 50,
};

const state = {
  scope: "primary",
  annualRate: 120000,
  c81Ratings: Object.fromEntries(C81_DRIVERS.map((d) => [d.code, d.defaultRating])),
  c2SfRatings: Object.fromEntries(C2_SCALE_FACTORS.map((f) => [f.code, f.defaultRating])),
  c2EmRatings: Object.fromEntries(C2_EFFORT_MULTIPLIERS.map((m) => [m.code, m.defaultRating])),
  tco: { ...TCO_DEFAULTS },
};

const fmtInt = (n) => Math.round(n).toLocaleString("en-US");
const fmtDec = (n, d = 2) => n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
const fmtUsd = (n) => `$${Math.round(n).toLocaleString("en-US")}`;
const fmtUsdExact = (n) => `$${n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;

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
  const primaryTotal = 45446;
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
    <td class="num">147</td>
    <td class="num">54,789</td>
    <td class="num">4,572</td>
    <td class="num">4,771</td>
    <td class="num">45,446</td>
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

function renderTcoSection(iSemi, c2Cal, monthlyRate) {
  const t = state.tco;
  const salvageFrac = Math.min(Math.max(t.salvagePct / 100, 0), 0.9);
  const devices = [
    { name: "Primary Dev Workstation (Laptop/PC)", capex: t.workstation, life: t.computeLife },
    { name: "ARM64 Mobile Linux Host (Android/UserLAnd)", capex: t.mobile, life: t.computeLife },
    { name: "Monitor, Peripherals & Networking", capex: t.peripherals, life: t.periphLife },
  ];

  let totalCapex = 0;
  let totalSalvage = 0;
  let hwDepMo = 0;
  const devBody = document.getElementById("tco-devices-body");
  devBody.innerHTML = "";
  for (const dev of devices) {
    const salvage = dev.capex * salvageFrac;
    const depMo = (dev.capex - salvage) / dev.life;
    totalCapex += dev.capex;
    totalSalvage += salvage;
    hwDepMo += depMo;
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td>${dev.name}</td>
      <td class="num">${fmtUsdExact(dev.capex)}</td>
      <td class="num">${fmtUsdExact(salvage)}</td>
      <td class="num">${fmtInt(dev.life)}</td>
      <td class="num"><strong>${fmtUsdExact(depMo)}</strong></td>
    `;
    devBody.appendChild(tr);
  }
  const devTot = document.createElement("tr");
  devTot.className = "total-row";
  devTot.innerHTML = `
    <td>Total Per-Seat Hardware Fleet</td>
    <td class="num">${fmtUsdExact(totalCapex)}</td>
    <td class="num">${fmtUsdExact(totalSalvage)}</td>
    <td class="num">—</td>
    <td class="num">${fmtUsdExact(hwDepMo)} / mo</td>
  `;
  devBody.appendChild(devTot);

  const soloHw = hwDepMo * t.activeMonths;
  const soloUtil = t.utilitiesMo * t.activeMonths;
  const soloLlm = t.llmSeatMo * t.activeMonths;
  const soloCi = 0;
  const soloTotal = soloHw + soloUtil + soloLlm + soloCi;

  const c2Labor = c2Cal.effort * monthlyRate;
  const c2Hw = hwDepMo * c2Cal.effort;
  const c2Llm = t.llmSeatMo * c2Cal.effort;
  const c2Ci = t.commercialCiMo * c2Cal.tdev;
  const c2Total = c2Labor + c2Hw + c2Llm + c2Ci;

  const c81Labor = iSemi.effort * monthlyRate;
  const c81Hw = hwDepMo * iSemi.effort;
  const c81Llm = t.llmSeatMo * iSemi.effort;
  const c81Ci = t.commercialCiMo * iSemi.tdev;
  const c81Total = c81Labor + c81Hw + c81Llm + c81Ci;

  const leverage = soloTotal > 0 ? c2Labor / soloTotal : 0;

  document.getElementById("tco-kpi-hw-mo").textContent = `${fmtUsdExact(hwDepMo)} / mo`;
  document.getElementById("tco-kpi-solo").textContent = fmtUsdExact(soloTotal);
  document.getElementById("tco-kpi-c2-tco").textContent = fmtUsd(c2Total);
  document.getElementById("tco-kpi-leverage").textContent = soloTotal > 0 ? `${fmtInt(leverage)}×` : "—";
  document.getElementById("tco-solo-col-head").textContent = `Solo (${t.activeMonths.toFixed(1)} mo)`;

  const rows = [
    {
      label: "Engineering Labor (Selected Rate)",
      solo: "Maintainer time",
      c2: fmtUsd(c2Labor),
      c81: fmtUsd(c81Labor),
      cls: "",
    },
    {
      label: `Hardware Depreciation (${fmtUsdExact(hwDepMo)}/seat-mo)`,
      solo: fmtUsdExact(soloHw),
      c2: fmtUsd(c2Hw),
      c81: fmtUsd(c81Hw),
      cls: "",
    },
    {
      label: `Utilities (Power + Broadband, ${fmtUsdExact(t.utilitiesMo)}/mo)`,
      solo: fmtUsdExact(soloUtil),
      c2: "In loaded rate",
      c81: "In loaded rate",
      cls: "",
    },
    {
      label: `LLM Coding Tools (${fmtUsdExact(t.llmSeatMo)}/seat-mo)`,
      solo: fmtUsdExact(soloLlm),
      c2: fmtUsd(c2Llm),
      c81: fmtUsd(c81Llm),
      cls: "",
    },
    {
      label: `CI/CD Runners & Hosting ($0 OSS / ${fmtUsd(t.commercialCiMo)}/mo comm.)`,
      solo: "$0.00 (OSS)",
      c2: fmtUsd(c2Ci),
      c81: fmtUsd(c81Ci),
      cls: "",
    },
    {
      label: "Total Non-Labor + Depreciation Spend",
      solo: fmtUsdExact(soloTotal),
      c2: fmtUsd(c2Hw + c2Llm + c2Ci),
      c81: fmtUsd(c81Hw + c81Llm + c81Ci),
      cls: "highlight-row",
    },
    {
      label: "Full Total Cost of Ownership (TCO)",
      solo: fmtUsdExact(soloTotal),
      c2: fmtUsd(c2Total),
      c81: fmtUsd(c81Total),
      cls: "total-row",
    },
  ];

  const compBody = document.getElementById("tco-comparison-body");
  compBody.innerHTML = "";
  for (const r of rows) {
    const tr = document.createElement("tr");
    if (r.cls) tr.className = r.cls;
    tr.innerHTML = `
      <td>${r.label}</td>
      <td class="num">${r.solo}</td>
      <td class="num">${r.c2}</td>
      <td class="num">${r.c81}</td>
    `;
    compBody.appendChild(tr);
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
  const primaryTotal = 45446;
  const primaryC81 = cocomo81Inter(primaryTotal / 1000, 3.0, 1.12, 2.5, 0.35, c81Eaf).effort;
  const primaryC2 = cocomo2(primaryTotal / 1000, c2SfSum, c2Eaf, scedEm, scedPct).effort;
  const crateBody = document.getElementById("crate-table-body");
  crateBody.innerHTML = "";
  for (const c of CRATES) {
    const share = c.sloc / primaryTotal;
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
    <td class="num">147</td>
    <td class="num">35,112</td>
    <td class="num">1,033</td>
    <td class="num">9,301</td>
    <td class="num">45,446</td>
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

  // Device Depreciation & LLM Tooling TCO
  renderTcoSection(iSemi, c2Cal, monthlyRate);
}

function syncTcoInputs() {
  const map = [
    ["tco-workstation", "workstation"],
    ["tco-mobile", "mobile"],
    ["tco-peripherals", "peripherals"],
    ["tco-compute-life", "computeLife"],
    ["tco-periph-life", "periphLife"],
    ["tco-salvage", "salvagePct"],
    ["tco-active-months", "activeMonths"],
    ["tco-utilities", "utilitiesMo"],
    ["tco-llm", "llmSeatMo"],
    ["tco-ci", "commercialCiMo"],
  ];
  for (const [id, key] of map) {
    const el = document.getElementById(id);
    if (el) el.value = String(state.tco[key]);
  }
  document.querySelectorAll("#tco-window-presets .pill").forEach((b) => {
    b.classList.toggle("active", Number(b.dataset.months) === state.tco.activeMonths);
  });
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

  const tcoBindings = [
    ["tco-workstation", "workstation", 0],
    ["tco-mobile", "mobile", 0],
    ["tco-peripherals", "peripherals", 0],
    ["tco-compute-life", "computeLife", 1],
    ["tco-periph-life", "periphLife", 1],
    ["tco-salvage", "salvagePct", 0],
    ["tco-active-months", "activeMonths", 0.1],
    ["tco-utilities", "utilitiesMo", 0],
    ["tco-llm", "llmSeatMo", 0],
    ["tco-ci", "commercialCiMo", 0],
  ];
  for (const [id, key, minVal] of tcoBindings) {
    const el = document.getElementById(id);
    el.addEventListener("input", () => {
      const parsed = Number(el.value);
      if (Number.isFinite(parsed) && parsed >= minVal) {
        state.tco[key] = parsed;
        if (key === "activeMonths") {
          document.querySelectorAll("#tco-window-presets .pill").forEach((b) => {
            b.classList.toggle("active", Number(b.dataset.months) === parsed);
          });
        }
        recalculate();
      }
    });
  }

  document.querySelectorAll("#tco-window-presets .pill").forEach((btn) => {
    btn.addEventListener("click", () => {
      const months = Number(btn.dataset.months);
      state.tco.activeMonths = months;
      document.getElementById("tco-active-months").value = String(months);
      document.querySelectorAll("#tco-window-presets .pill").forEach((b) => b.classList.remove("active"));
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
    state.tco = { ...TCO_DEFAULTS };
    rateInput.value = "120000";
    document.querySelectorAll("#scope-buttons .pill").forEach((b) => {
      b.classList.toggle("active", b.dataset.scope === "primary");
    });
    document.querySelectorAll(".rate-preset").forEach((b) => {
      b.classList.toggle("active", Number(b.dataset.rate) === 120000);
    });
    syncTcoInputs();
    renderDriverTables();
    recalculate();
  });
}

renderStaticLanguages();
renderDriverTables();
syncTcoInputs();
wireControls();
recalculate();
