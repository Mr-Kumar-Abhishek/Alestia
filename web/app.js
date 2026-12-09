import init, {
  alestia_version,
  expand_greek_bayer,
  list_3d_scenes,
  natural_sort_lines,
  parse_catalog_object,
  parse_color_hex,
  r128_decode_base64,
  r128_encode_base64,
  render_3d_scene_rgba,
  render_interactive_orbit_rgba,
  validate_wgsl_shaders,
} from "./pkg/alestia_web.js";

function setOutput(el, text, isError = false) {
  el.textContent = text;
  el.classList.toggle("is-error", isError);
}

function wrapAngleDeg(deg) {
  let wrapped = ((deg + 180) % 360 + 360) % 360 - 180;
  if (wrapped === -180 && deg > 0) {
    wrapped = 180;
  }
  return wrapped;
}

function setupViewport3d() {
  const canvas = document.getElementById("viewport-3d");
  const ctx = canvas.getContext("2d");
  const sceneSelect = document.getElementById("scene-select");
  const orbitControls = document.getElementById("orbit-controls");
  const yawInput = document.getElementById("orbit-yaw");
  const pitchInput = document.getElementById("orbit-pitch");
  const exposureInput = document.getElementById("orbit-exposure");
  const yawVal = document.getElementById("orbit-yaw-val");
  const pitchVal = document.getElementById("orbit-pitch-val");
  const exposureVal = document.getElementById("orbit-exposure-val");
  const autorotateInput = document.getElementById("orbit-autorotate");
  const resetBtn = document.getElementById("orbit-reset");
  const statsEl = document.getElementById("viewport-stats");
  const wgslEl = document.getElementById("wgsl-status");

  const sceneLabels = new Map([["interactive_orbit", "Interactive 3D Earth Orbit & Atmosphere"]]);
  for (const line of list_3d_scenes().split("\n")) {
    const sep = line.indexOf("|");
    if (sep <= 0) continue;
    const id = line.slice(0, sep);
    const label = line.slice(sep + 1);
    sceneLabels.set(id, label);
    const opt = document.createElement("option");
    opt.value = id;
    opt.textContent = label;
    sceneSelect.appendChild(opt);
  }

  try {
    const report = validate_wgsl_shaders();
    wgslEl.textContent = report;
    wgslEl.classList.add("ready");
  } catch (err) {
    setOutput(wgslEl, `WGSL validation failed: ${err}`, true);
  }

  const state = {
    yaw: Number(yawInput.value),
    pitch: Number(pitchInput.value),
    exposure: Number(exposureInput.value),
    dragging: false,
    lastX: 0,
    lastY: 0,
    lastTick: 0,
  };

  const syncLabels = () => {
    yawInput.value = String(Math.round(state.yaw));
    pitchInput.value = String(Math.round(state.pitch));
    exposureInput.value = state.exposure.toFixed(2);
    yawVal.textContent = `${Math.round(state.yaw)}°`;
    pitchVal.textContent = `${Math.round(state.pitch)}°`;
    exposureVal.textContent = state.exposure.toFixed(2);
  };

  const renderFrame = () => {
    const mode = sceneSelect.value;
    const isInteractive = mode === "interactive_orbit";
    orbitControls.classList.toggle("is-disabled", !isInteractive);
    canvas.classList.toggle("is-interactive", isInteractive);

    const w = canvas.width;
    const h = canvas.height;
    const t0 = performance.now();
    try {
      const rgba = isInteractive
        ? render_interactive_orbit_rgba(state.yaw, state.pitch, state.exposure, w, h)
        : render_3d_scene_rgba(mode, w, h);
      const dt = performance.now() - t0;
      const clamped = new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.byteLength);
      ctx.putImageData(new ImageData(clamped, w, h), 0, 0);
      if (isInteractive) {
        statsEl.textContent =
          `${w}×${h} · ${dt.toFixed(1)} ms · yaw ${Math.round(state.yaw)}° · pitch ${Math.round(state.pitch)}° · exp ${state.exposure.toFixed(2)}`;
      } else {
        const label = sceneLabels.get(mode) || mode;
        statsEl.textContent = `${w}×${h} · ${dt.toFixed(1)} ms · ${label}`;
      }
      statsEl.classList.remove("is-error");
    } catch (err) {
      setOutput(statsEl, `3D render failed: ${err}`, true);
    }
  };

  sceneSelect.addEventListener("change", renderFrame);

  yawInput.addEventListener("input", () => {
    state.yaw = Number(yawInput.value);
    syncLabels();
    renderFrame();
  });

  pitchInput.addEventListener("input", () => {
    state.pitch = Number(pitchInput.value);
    syncLabels();
    renderFrame();
  });

  exposureInput.addEventListener("input", () => {
    state.exposure = Number(exposureInput.value);
    syncLabels();
    renderFrame();
  });

  resetBtn.addEventListener("click", () => {
    state.yaw = 28;
    state.pitch = -14;
    state.exposure = 1.25;
    syncLabels();
    renderFrame();
  });

  canvas.addEventListener("pointerdown", (ev) => {
    if (sceneSelect.value !== "interactive_orbit") return;
    state.dragging = true;
    state.lastX = ev.clientX;
    state.lastY = ev.clientY;
    canvas.setPointerCapture(ev.pointerId);
    canvas.classList.add("is-dragging");
  });

  canvas.addEventListener("pointermove", (ev) => {
    if (!state.dragging || sceneSelect.value !== "interactive_orbit") return;
    const dx = ev.clientX - state.lastX;
    const dy = ev.clientY - state.lastY;
    state.lastX = ev.clientX;
    state.lastY = ev.clientY;
    state.yaw = wrapAngleDeg(state.yaw + dx * 0.6);
    state.pitch = Math.max(-75, Math.min(75, state.pitch + dy * 0.5));
    syncLabels();
    renderFrame();
  });

  const endDrag = (ev) => {
    if (!state.dragging) return;
    state.dragging = false;
    canvas.classList.remove("is-dragging");
    if (canvas.hasPointerCapture(ev.pointerId)) {
      canvas.releasePointerCapture(ev.pointerId);
    }
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);

  const animate = (now) => {
    if (
      autorotateInput.checked &&
      sceneSelect.value === "interactive_orbit" &&
      !state.dragging &&
      !document.hidden &&
      now - state.lastTick >= 60
    ) {
      state.lastTick = now;
      state.yaw = wrapAngleDeg(state.yaw + 1.5);
      syncLabels();
      renderFrame();
    }
    requestAnimationFrame(animate);
  };

  syncLabels();
  renderFrame();
  requestAnimationFrame(animate);
}

async function main() {
  const badge = document.getElementById("wasm-badge");

  try {
    await init();
    badge.textContent = alestia_version();
    badge.classList.add("ready");
  } catch (err) {
    badge.textContent = `WASM init failed: ${err}`;
    badge.classList.add("error");
    return;
  }

  setupViewport3d();

  const catalogInput = document.getElementById("catalog-input");
  const catalogOutput = document.getElementById("catalog-output");
  const updateCatalog = () => {
    try {
      setOutput(catalogOutput, parse_catalog_object(catalogInput.value), false);
    } catch (err) {
      setOutput(catalogOutput, String(err), true);
    }
  };
  catalogInput.addEventListener("input", updateCatalog);
  updateCatalog();

  const r128Number = document.getElementById("r128-number");
  const r128Encoded = document.getElementById("r128-encoded");
  const r128Base64 = document.getElementById("r128-base64");
  const r128Decoded = document.getElementById("r128-decoded");

  const updateEncode = () => {
    const num = Number(r128Number.value);
    const encoded = r128_encode_base64(Number.isFinite(num) ? num : 0);
    r128Encoded.textContent = encoded;
    r128Base64.value = encoded;
    updateDecode();
  };

  const updateDecode = () => {
    try {
      const value = r128_decode_base64(r128Base64.value.trim());
      setOutput(r128Decoded, String(value), false);
    } catch (err) {
      setOutput(r128Decoded, String(err), true);
    }
  };

  r128Number.addEventListener("input", updateEncode);
  r128Base64.addEventListener("input", updateDecode);
  updateEncode();

  const greekInput = document.getElementById("greek-input");
  const greekOutput = document.getElementById("greek-output");
  const updateGreek = () => {
    setOutput(greekOutput, expand_greek_bayer(greekInput.value), false);
  };
  greekInput.addEventListener("input", updateGreek);
  updateGreek();

  const colorInput = document.getElementById("color-input");
  const colorSwatch = document.getElementById("color-swatch");
  const colorOutput = document.getElementById("color-output");
  const updateColor = () => {
    try {
      const summary = parse_color_hex(colorInput.value);
      setOutput(colorOutput, summary, false);
      colorSwatch.style.backgroundColor = colorInput.value.trim();
    } catch (err) {
      setOutput(colorOutput, String(err), true);
      colorSwatch.style.backgroundColor = "transparent";
    }
  };
  colorInput.addEventListener("input", updateColor);
  updateColor();

  const sortInput = document.getElementById("sort-input");
  const sortOutput = document.getElementById("sort-output");
  const updateSort = () => {
    setOutput(sortOutput, natural_sort_lines(sortInput.value), false);
  };
  sortInput.addEventListener("input", updateSort);
  updateSort();
}

main();
