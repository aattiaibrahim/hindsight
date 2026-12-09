// Records the website's demo: library → open a clip → set start and end → Save trim.
// Start the dev mock first (`npx vite --port 1430`), then:
//   node scripts/demo-video.mjs <framesDir> [baseUrl]
// Frames are JPEGs at about 15 fps, 1400x822 CSS px at 1x. Make the video with ffmpeg, e.g.
//   ffmpeg -framerate 15 -i <framesDir>/f%04d.jpg -c:v h264_nvenc -pix_fmt yuv420p -movflags +faststart docs/img/demo.mp4
import { spawn } from "node:child_process";
import { writeFileSync, mkdirSync, rmSync, existsSync, readdirSync } from "node:fs";
import { join } from "node:path";

const out = process.argv[2];
const base = process.argv[3] ?? "http://localhost:1430/";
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
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m);
    waiting.delete(m.id);
  }
});
const send = (method, params = {}) => new Promise((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params })); });
const js = async (e) => (await send("Runtime.evaluate", { expression: e, awaitPromise: true, returnByValue: true })).result?.result?.value;
await send("Page.enable");
await send("Emulation.setDeviceMetricsOverride", { width: 1400, height: 822, deviceScaleFactor: 1, mobile: false });
await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
await send("Page.navigate", { url: base + "?mp4" });
await sleep(3500);
// Open a clip once off camera and go through Studio's first-run tips (they come one after
// another, some only after a trim point is set), so they don't cover the demo. The test app
// keeps "seen" only until the page reloads, so it goes back to Clips without reloading.
const gotIt = `(() => { const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==="Got it"); b && b.click(); return !!b })()`;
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
await js(`[...document.querySelectorAll("button")].find(b => b.textContent.trim() === "Clips" && !b.closest("nav, .nav"))?.click()`);
await sleep(1500);
// The first day's heading just under the sticky toolbar, so whole rows of clips show.
await js(`(() => { const p = document.querySelector(".lib-page"); const h = [...document.querySelectorAll(".lib-page *")].find(e => e.children.length <= 1 && /^Today/.test(e.textContent.trim())); if (!p || !h) return false; p.scrollTop = 0; p.scrollTop = h.getBoundingClientRect().top - 206; return true })()`);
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
await sleep(2600);
recording = false;
await capture;
console.log("frames", n);
ws.close();
chrome.kill();
process.exit(0);
