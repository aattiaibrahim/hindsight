// Records the website's demo: library → open a clip → set start and end → Save trim.
// Start the dev mock first (`npx vite --port 1430`), then:
//   node scripts/demo-video.mjs <framesDir> [baseUrl] [assetsDir]
// assetsDir: sample.mp4 (what the clip plays; cover any player names), thumb.jpg (a frame of it)
// and icon.jpg (its game's logo), so the card, the clip and the video are the same game.
// Frames are JPEGs at about 15 fps, 1400x822 CSS px at 1x. Make the video with ffmpeg, e.g.
//   ffmpeg -framerate 15 -i <framesDir>/f%04d.jpg -c:v h264_nvenc -pix_fmt yuv420p -movflags +faststart docs/img/demo.mp4
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync, rmSync, existsSync, readdirSync } from "node:fs";
import { join } from "node:path";

const out = process.argv[2];
const base = process.argv[3] ?? "http://localhost:1430/";
const assets = process.argv[4];
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
// Chrome or Edge, else Playwright's headless Chromium, or the CHROME environment variable.
function findBrowser() {
  const local = [process.env.CHROME, "C:/Program Files/Google/Chrome/Application/chrome.exe", "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find((p) => p && existsSync(p));
  if (local) return local;
  const pw = join(process.env.LOCALAPPDATA ?? "", "ms-playwright");
  const shell = existsSync(pw) ? readdirSync(pw).filter((d) => d.startsWith("chromium_headless_shell-")).sort().pop() : null;
  if (shell) return join(pw, shell, "chrome-headless-shell-win64", "chrome-headless-shell.exe");
  throw new Error("No Chrome or Edge: install one, or run npx playwright install chromium-headless-shell");
}
const browser = findBrowser();
const chrome = spawn(browser, [
  "--headless=new", "--remote-debugging-port=9341", "--window-size=1400,822", "--hide-scrollbars", "--mute-audio",
  "--autoplay-policy=no-user-gesture-required", `--user-data-dir=${out}/../demo-profile`, "about:blank",
]);
// Never hang: give up after three minutes.
setTimeout(() => { console.error("timed out"); chrome.kill(); process.exit(1); }, 180000).unref();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let list;
for (let i = 0; i < 50; i++) {
  try {
    list = await (await fetch("http://127.0.0.1:9341/json/list")).json();
    if (list.length) break;
  } catch {}
  await sleep(200);
}
const ws = new WebSocket(list.find((t) => t.type === "page").webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener("open", r));
let id = 0;
const waiting = new Map();
ws.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  // Accept any dialog, or the page stops answering.
  if (m.method === "Page.javascriptDialogOpening") ws.send(JSON.stringify({ id: ++id, method: "Page.handleJavaScriptDialog", params: { accept: true } }));
  if (m.method === "Fetch.requestPaused") serve(m.params);
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m);
    waiting.delete(m.id);
  }
});
const send = (method, params = {}) => new Promise((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params })); });
const js = async (e) => (await send("Runtime.evaluate", { expression: e, awaitPromise: true, returnByValue: true })).result?.result?.value;
// The clip's own video, picture and logo, from assetsDir (in parts, so the player can seek).
function serve({ requestId, request }) {
  const name = /sample/.test(request.url) ? "sample.mp4" : /demo-thumb/.test(request.url) ? "thumb.jpg" : "icon.jpg";
  const file = readFileSync(join(assets, name));
  const [, a, b] = /bytes=(\d+)-(\d*)/.exec(request.headers.Range ?? request.headers.range ?? "") ?? [];
  const from = Number(a ?? 0), to = b ? Math.min(Number(b), file.length - 1) : file.length - 1;
  void send("Fetch.fulfillRequest", {
    requestId, responseCode: a === undefined ? 200 : 206, body: file.subarray(from, to + 1).toString("base64"),
    responseHeaders: [["Content-Type", name.endsWith("mp4") ? "video/mp4" : "image/jpeg"], ["Accept-Ranges", "bytes"], ...(a === undefined ? [] : [["Content-Range", `bytes ${from}-${to}/${file.length}`]])].map(([name, value]) => ({ name, value })),
  });
}
await send("Page.enable");
if (assets) {
  await send("Fetch.enable", { patterns: ["*preview-sample.mp4*", "*demo-thumb.jpg*", "*demo-icon.jpg*"].map((urlPattern) => ({ urlPattern })) });
  await send("Page.addScriptToEvaluateOnNewDocument", { source: `(() => {
    const iv = setInterval(() => {
      const t = window.__TAURI_INTERNALS__;
      if (!t?.invoke) return;
      clearInterval(iv);
      const real = t.invoke.bind(t);
      t.invoke = async (cmd, a, o) => {
        if (/^thumbnail/.test(cmd) && /Squad wipe/.test(a.path)) return "/demo-thumb.jpg";
        if (cmd === "game_icon" && a.name === "Apex Legends") return "/demo-icon.jpg";
        const r = await real(cmd, a, o);
        if (cmd === "list_clips") for (const c of r) if (c.name === "Mirage AWP flick") Object.assign(c, { name: "Squad wipe", folder: "Apex Legends", path: c.path.replace("Counter-Strike 2", "Apex Legends").replace("Mirage AWP flick", "Squad wipe") });
        return r;
      };
    }, 1);
  })()` });
}
await send("Emulation.setDeviceMetricsOverride", { width: 1400, height: 822, deviceScaleFactor: 1, mobile: false });
await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
// Evening, whatever the time is here, so the sample clips are all from today.
const ahead = 20 - new Date().getUTCHours();
await send("Emulation.setTimezoneOverride", { timezoneId: `Etc/GMT${ahead > 0 ? "-" : "+"}${Math.abs(ahead > 14 ? ahead - 24 : ahead)}` });
await send("Page.navigate", { url: base + "?mp4" });
await sleep(3500);
// Open a clip once off camera and go through Studio's first-run tips (they come one after
// another, some only after a trim point is set), so they don't cover the demo. The test app
// keeps "seen" only until the page reloads, so it goes back to Clips without reloading.
const gotIt = `(() => { const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==="Got it"); b && b.click(); return !!b })()`;
for (let i = 0; i < 4; i++) { await js(gotIt); await sleep(500); } // the side menu's tips
await js(`document.querySelector(".lib .card")?.click()`);
for (let i = 0; i < 4; i++) {
  await sleep(1000);
  await js(gotIt);
}
await js(`document.querySelectorAll(".trim-points .btn.pill")[0]?.click()`);
for (let i = 0; i < 6; i++) {
  await sleep(1000);
  await js(gotIt);
}
await js(`document.querySelector('.trim-points [aria-label="Reset trim"]')?.click()`);
await sleep(300);
await js(`[...document.querySelectorAll(".nav-item")].find((b) => /Clips/.test(b.textContent + b.getAttribute("aria-label")))?.click()`);
await sleep(1500);
// Only what a new visitor needs to see: no counts and no NAS warning.
await js(`setInterval(() => { document.querySelectorAll(".nav-item .badge, .nav-badge, .nav-count, .nav-counts, .nav-dot").forEach((b) => (b.style.display = "none")); [...document.querySelectorAll(".studio *")].filter((e) => !e.children.length && e.textContent.trim() === "Not on the NAS yet").forEach((e) => ((e.closest("button") ?? e.parentElement).style.visibility = "hidden")); [...document.querySelectorAll(".nav-status .sb-item")].filter((e) => /waiting for/.test(e.textContent)).forEach((e) => (e.style.display = "none")); }, 30)`);
await sleep(800);

// A visible pointer, since headless Chrome draws none.
await js(`(() => { const d = document.createElement('div'); d.id='fake-cursor';
  d.style.cssText='position:fixed;z-index:99999;left:0;top:0;width:20px;height:20px;pointer-events:none;transition:transform .45s cubic-bezier(.2,.7,.2,1)';
  d.innerHTML='<svg viewBox="0 0 24 24" width="20" height="20"><path d="M4 2l16 10-7 1.5L9.5 21z" fill="#fff" stroke="#000" stroke-width="1.5"/></svg>';
  document.body.appendChild(d); window.moveCursor=(x,y)=>{d.style.transform='translate('+x+'px,'+y+'px)'}; moveCursor(700,420); })()`);

let n = 0;
let recording = true;
const capture = (async () => {
  while (recording) {
    const t = Date.now();
    const r = await send("Page.captureScreenshot", { format: "jpeg", quality: 90 });
    writeFileSync(`${out}/f${String(n++).padStart(4, "0")}.jpg`, Buffer.from(r.result.data, "base64"));
    const wait = 66 - (Date.now() - t);
    if (wait > 0) await sleep(wait);
  }
})();
const point = (expr) => js(`(() => { const el = ${expr}; const r = el?.getBoundingClientRect(); if (!r) return null; moveCursor(r.x + r.width/2 - 4, r.y + r.height/2 - 2); return [r.x + r.width/2, r.y + r.height/2]; })()`);
const hover = (x, y) => send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
const card = `document.querySelector(".lib .grid .card")`;
const start = `document.querySelectorAll(".trim-points .btn.pill")[0]`;
const end = `document.querySelectorAll(".trim-points .btn.pill")[1]`;
const save = `[...document.querySelectorAll("button")].find(b => b.textContent.trim().startsWith("Save trim"))`;
const video = `document.querySelector(".studio video, video")`;

await sleep(900);
// Point at a clip (its preview plays) and open it.
const c = await point(card);
await sleep(500);
if (c) await hover(c[0], c[1]);
await sleep(1200);
await js(`${card}?.click()`);
await sleep(2000);
console.log("video", await js(`(() => { const v = ${video}; return v ? [v.readyState, v.error && v.error.code, v.videoWidth, v.currentSrc.slice(-30)] : null })()`));
// Set the start a little in, the end before the finish.
await js(`(() => { const v = ${video}; if (v) { v.currentTime = 4; } })()`);
await sleep(500);
await point(start);
await sleep(700);
await js(`${start}?.click()`);
await sleep(900);
await js(`(() => { const v = ${video}; if (v) { v.currentTime = 19; } })()`);
await sleep(500);
await point(end);
await sleep(700);
await js(`${end}?.click()`);
await sleep(1100);
// Save the trim.
await point(save);
await sleep(800);
await js(`${save}?.click()`);
// Until it says Saved, and a moment more.
for (let i = 0; i < 80 && !(await js(`/^Saved/.test([...document.querySelectorAll("button")].map((b) => b.textContent.trim()).find((t) => /^Sav/.test(t)) ?? "")`)); i++) await sleep(100);
await sleep(1600);
recording = false;
await capture;
console.log("frames", n);
ws.close();
chrome.kill();
process.exit(0);
