// Project Redemption — Phase E (#13a) Browser WebGPU + Wasm32 Launcher
// Zero hosted copyrighted assets: reads the user's own local KOTOR II install via File System Access API.

const logEl = document.getElementById("log");
const canvas = document.getElementById("pr-canvas");
const log = (msg) => {
  logEl.textContent += `\n${msg}`;
  logEl.scrollTop = logEl.scrollHeight;
};

let wasm = null;

async function initWasm() {
  try {
    const resp = await fetch("./tsl_web.wasm");
    if (!resp.ok) {
      log("Note: run platform/web/build_web.ps1 to place tsl_web.wasm beside index.html.");
      return;
    }
    const { instance } = await WebAssembly.instantiateStreaming(resp, {});
    wasm = instance.exports;
    const ptr = wasm.pr_web_version_ptr();
    const len = wasm.pr_web_version_len();
    const banner = new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, ptr, len));
    log(`WASM loaded: ${banner}`);
  } catch (err) {
    log(`WASM init note: ${err.message}`);
  }
}

async function initWebGpuPreview() {
  if (!navigator.gpu) {
    log("WebGPU unavailable in this browser (use Chromium/Edge 113+ with WebGPU enabled).");
    return;
  }
  const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) {
    log("WebGPU adapter request returned null.");
    return;
  }
  const device = await adapter.requestDevice();
  const ctx = canvas.getContext("webgpu");
  const format = navigator.gpu.getPreferredCanvasFormat();
  ctx.configure({ device, format, alphaMode: "opaque" });
  log(`WebGPU online (${format}) — launching live 60 FPS shader preview!`);

  const shader = device.createShaderModule({
    code: `
      struct U { time: f32, pad0: f32, pad1: f32, pad2: f32 };
      @group(0) @binding(0) var<uniform> u: U;
      struct Out { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
      @vertex fn vs(@builtin(vertex_index) vid: u32) -> Out {
        var pts = array<vec2<f32>, 3>(vec2(-1.0, -3.0), vec2(-1.0, 1.0), vec2(3.0, 1.0));
        var o: Out; o.p = vec4(pts[vid], 0.0, 1.0); o.uv = pts[vid] * 0.5 + 0.5; return o;
      }
      fn hash(p: vec2<f32>) -> f32 {
        let q = fract(p * vec2(123.34, 456.21));
        return fract((q.x + dot(q, q + 45.32)) * (q.y + dot(q, q + 45.32)));
      }
      @fragment fn fs(in: Out) -> @location(0) vec4<f32> {
        let neb = sin(in.uv.x * 5.0 + u.time * 0.3) * 0.5 + 0.5;
        let band = exp(-pow((in.uv.y - (0.5 + 0.1 * sin(in.uv.x * 3.2))) * 3.8, 2.0));
        var c = vec3(0.02, 0.03, 0.07) + vec3(0.14, 0.52, 0.85) * band * (0.35 + 0.35 * neb);
        let g = floor(in.uv * vec2(260.0, 150.0));
        let h = hash(g);
        if (h > 0.992) { c += vec3(0.95, 0.98, 1.0) * (0.6 + 0.4 * sin(u.time * 3.0 + h * 60.0)); }
        return vec4(c, 1.0);
      }
    `,
  });
  const ubuf = device.createBuffer({ size: 16, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const pipe = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: shader, entryPoint: "vs" },
    fragment: { module: shader, entryPoint: "fs", targets: [{ format }] },
  });
  const bg = device.createBindGroup({
    layout: pipe.getBindGroupLayout(0),
    entries: [{ binding: 0, resource: { buffer: ubuf } }],
  });

  const t0 = performance.now();
  function frame(now) {
    device.queue.writeBuffer(ubuf, 0, new Float32Array([(now - t0) * 0.001, 0, 0, 0]));
    const enc = device.createCommandEncoder();
    const pass = enc.beginRenderPass({
      colorAttachments: [{
        view: ctx.getCurrentTexture().createView(),
        loadOp: "clear",
        storeOp: "store",
        clearValue: { r: 0.02, g: 0.03, b: 0.06, a: 1 },
      }],
    });
    pass.setPipeline(pipe);
    pass.setBindGroup(0, bg);
    pass.draw(3);
    pass.end();
    device.queue.submit([enc.finish()]);
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

document.getElementById("btnMount").addEventListener("click", async () => {
  if (!window.showDirectoryPicker) {
    log("File System Access API requires Chrome/Edge over HTTPS or localhost.");
    return;
  }
  try {
    const dir = await window.showDirectoryPicker({ mode: "read" });
    const keyHandle = await dir.getFileHandle("chitin.key");
    const file = await keyHandle.getFile();
    const buf = new Uint8Array(await file.arrayBuffer());
    log(`Read local chitin.key (${buf.byteLength} bytes) read-only.`);
    if (wasm) {
      if (buf.byteLength === 0) {
        log("Selected chitin.key is empty (0 bytes).");
        return;
      }
      const ptr = wasm.pr_web_alloc(buf.byteLength);
      if (ptr === 0) {
        log(`WASM allocation failed for chitin.key (${buf.byteLength} bytes).`);
        return;
      }
      try {
        new Uint8Array(wasm.memory.buffer, ptr, buf.byteLength).set(buf);
        const count = wasm.pr_web_inspect_key(ptr, buf.byteLength);
        if (count < 0) {
          log("tsl_web.wasm rejected chitin.key (invalid KEY V1 header).");
        } else {
          log(`tsl_web.wasm parsed chitin.key -> ${count} indexed KOTOR II resources ready!`);
        }
      } finally {
        wasm.pr_web_free(ptr, buf.byteLength);
      }
    }
  } catch (err) {
    log(`Local mount cancelled/error: ${err.message}`);
  }
});

document.getElementById("btnTestD20").addEventListener("click", () => {
  if (!wasm) {
    log("WASM not loaded yet.");
    return;
  }
  const hitWithInt = wasm.pr_web_d20_attack_check(10, 3, 4, 1, 22, 6);
  const missNoInt = wasm.pr_web_d20_attack_check(10, 3, 4, 0, 22, 6);
  log(`Wasm d20 check (roll 6 + BAB 10 + DEX 3 vs AC 22): without INT=${missNoInt}, with Tactical Savant (+4 INT)=${hitWithInt}`);
});

initWasm();
initWebGpuPreview();
