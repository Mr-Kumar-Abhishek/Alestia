import init, {
  alestia_version,
  expand_greek_bayer,
  export_webgpu_orbit_wgsl,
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

async function initWebGpu(canvas, wgslCode) {
  if (typeof navigator === "undefined" || !navigator.gpu) {
    return null;
  }
  try {
    const adapter = await navigator.gpu.requestAdapter();
    if (!adapter) return null;
    const device = await adapter.requestDevice();
    const ctx = canvas.getContext("webgpu");
    if (!ctx) return null;

    const format = navigator.gpu.getPreferredCanvasFormat();
    ctx.configure({ device, format, alphaMode: "opaque" });

    const module = device.createShaderModule({ code: wgslCode });
    if (typeof module.getCompilationInfo === "function") {
      const info = await module.getCompilationInfo();
      if (info.messages.some((m) => m.type === "error")) {
        return null;
      }
    }

    const pipeline = device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs_main" },
      fragment: { module, entryPoint: "fs_main", targets: [{ format }] },
      primitive: { topology: "triangle-list" },
    });

    const uniformBuffer = device.createBuffer({
      size: 16,
      usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
    });
    const bindGroup = device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0),
      entries: [{ binding: 0, resource: { buffer: uniformBuffer } }],
    });
    const uniforms = new Float32Array(4);

    return {
      render(yawDeg, pitchDeg, exposure) {
        uniforms[0] = (yawDeg * Math.PI) / 180;
        uniforms[1] = (pitchDeg * Math.PI) / 180;
        uniforms[2] = exposure;
        uniforms[3] = canvas.width / canvas.height;
        device.queue.writeBuffer(uniformBuffer, 0, uniforms);

        const encoder = device.createCommandEncoder();
        const pass = encoder.beginRenderPass({
          colorAttachments: [
            {
              view: ctx.getCurrentTexture().createView(),
              clearValue: { r: 0.004, g: 0.007, b: 0.014, a: 1.0 },
              loadOp: "clear",
              storeOp: "store",
            },
          ],
        });
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, bindGroup);
        pass.draw(3);
        pass.end();
        device.queue.submit([encoder.finish()]);
      },
    };
  } catch {
    return null;
  }
}

async function setupViewport3d() {
  const cpuCanvas = document.getElementById("viewport-3d");
  const gpuCanvas = document.getElementById("viewport-3d-gpu");
  const ctx = cpuCanvas.getContext("2d");
  const backendSelect = document.getElementById("backend-select");
  const backendBadge = document.getElementById("backend-badge");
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

  const gpuRenderer = await initWebGpu(gpuCanvas, export_webgpu_orbit_wgsl());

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

  const useWebGpu = () =>
    gpuRenderer !== null &&
    backendSelect.value === "auto" &&
    sceneSelect.value === "interactive_orbit";

  const renderFrame = () => {
    const mode = sceneSelect.value;
    const isInteractive = mode === "interactive_orbit";
    const activeGpu = useWebGpu();

    orbitControls.classList.toggle("is-disabled", !isInteractive);
    cpuCanvas.classList.toggle("is-interactive", isInteractive);
    gpuCanvas.classList.toggle("is-interactive", isInteractive);
    gpuCanvas.hidden = !activeGpu;
    cpuCanvas.hidden = activeGpu;

    if (activeGpu) {
      backendBadge.textContent = "WebGPU (GPU)";
      backendBadge.classList.add("ready");
    } else if (gpuRenderer === null) {
      backendBadge.textContent = "WASM CPU (fallback)";
      backendBadge.classList.remove("ready");
    } else {
      backendBadge.textContent = "WASM CPU (RGBA8)";
      backendBadge.classList.remove("ready");
    }

    const t0 = performance.now();
    try {
      if (activeGpu) {
        gpuRenderer.render(state.yaw, state.pitch, state.exposure);
        const dt = performance.now() - t0;
        statsEl.textContent =
          `WebGPU ${gpuCanvas.width}×${gpuCanvas.height} · ${dt.toFixed(2)} ms · yaw ${Math.round(state.yaw)}° · pitch ${Math.round(state.pitch)}° · exp ${state.exposure.toFixed(2)}`;
      } else {
        const w = cpuCanvas.width;
        const h = cpuCanvas.height;
        const rgba = isInteractive
          ? render_interactive_orbit_rgba(state.yaw, state.pitch, state.exposure, w, h)
          : render_3d_scene_rgba(mode, w, h);
        const dt = performance.now() - t0;
        const clamped = new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.byteLength);
        ctx.putImageData(new ImageData(clamped, w, h), 0, 0);
        if (isInteractive) {
          statsEl.textContent =
            `WASM CPU ${w}×${h} · ${dt.toFixed(1)} ms · yaw ${Math.round(state.yaw)}° · pitch ${Math.round(state.pitch)}° · exp ${state.exposure.toFixed(2)}`;
        } else {
          const label = sceneLabels.get(mode) || mode;
          statsEl.textContent = `WASM CPU ${w}×${h} · ${dt.toFixed(1)} ms · ${label}`;
        }
      }
      statsEl.classList.remove("is-error");
    } catch (err) {
      setOutput(statsEl, `3D render failed: ${err}`, true);
    }
  };

  sceneSelect.addEventListener("change", renderFrame);
  backendSelect.addEventListener("change", renderFrame);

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

  const bindOrbitPointer = (target) => {
    target.addEventListener("pointerdown", (ev) => {
      if (sceneSelect.value !== "interactive_orbit") return;
      state.dragging = true;
      state.lastX = ev.clientX;
      state.lastY = ev.clientY;
      target.setPointerCapture(ev.pointerId);
      target.classList.add("is-dragging");
    });

    target.addEventListener("pointermove", (ev) => {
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
      target.classList.remove("is-dragging");
      if (target.hasPointerCapture(ev.pointerId)) {
        target.releasePointerCapture(ev.pointerId);
      }
    };
    target.addEventListener("pointerup", endDrag);
    target.addEventListener("pointercancel", endDrag);
  };

  bindOrbitPointer(cpuCanvas);
  bindOrbitPointer(gpuCanvas);

  const animate = (now) => {
    const activeGpu = useWebGpu();
    const intervalMs = activeGpu ? 16 : 60;
    const stepDeg = activeGpu ? 0.45 : 1.5;
    if (
      autorotateInput.checked &&
      sceneSelect.value === "interactive_orbit" &&
      !state.dragging &&
      !document.hidden &&
      now - state.lastTick >= intervalMs
    ) {
      state.lastTick = now;
      state.yaw = wrapAngleDeg(state.yaw + stepDeg);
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

  await setupViewport3d();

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
