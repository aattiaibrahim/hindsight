// Screenshots of the app (dev mock, sample clips only) for the website and README, at 2000x1175.
// Start the dev mock first (Vite: `npx vite --port 1430`), then:
//   node scripts/screenshots.mjs <outDir> [baseUrl]
// The browser is Chrome if it's installed, else Playwright's headless Chromium
// (`npx playwright install chromium-headless-shell`), or the CHROME environment variable.
import { spawn } from "node:child_process";
import { existsSync, readdirSync, writeFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";

const out = process.argv[2];
const base = process.argv[3] ?? "http://localhost:1430/";
mkdirSync(out, { recursive: true });

function findBrowser() {
  if (process.env.CHROME) return process.env.CHROME;
  const chrome = "C:/Program Files/Google/Chrome/Application/chrome.exe";
  if (existsSync(chrome)) return chrome;
  const pw = join(process.env.LOCALAPPDATA ?? "", "ms-playwright");
  const shell = existsSync(pw) ? readdirSync(pw).filter((d) => d.startsWith("chromium_headless_shell-")).sort().pop() : null;
  if (shell) return join(pw, shell, "chrome-headless-shell-win64", "chrome-headless-shell.exe");
  throw new Error("No Chrome: install it, or run npx playwright install chromium-headless-shell");
}

const chrome = spawn(findBrowser(), [
  "--headless=new",
  "--remote-debugging-port=9339",
  "--window-size=1400,822",
  "--force-device-scale-factor=1.4286",
  "--hide-scrollbars",
  "--mute-audio",
  `--user-data-dir=${out}/../snap-profile`,
  "about:blank",
]);
// Never hang: give up after three minutes.
setTimeout(() => { console.error("timed out"); chrome.kill(); process.exit(1); }, 180000).unref();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let ver;
for (let i = 0; i < 50; i++) {
  try {
    ver = await (await fetch("http://127.0.0.1:9339/json/list")).json();
    if (ver.length) break;
  } catch {}
  await sleep(200);
}
const page = ver.find((t) => t.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener("open", r));
let id = 0;
const waiting = new Map();
ws.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  // Accept any dialog (e.g. leaving Studio), or the page stops answering.
  if (m.method === "Page.javascriptDialogOpening") ws.send(JSON.stringify({ id: ++id, method: "Page.handleJavaScriptDialog", params: { accept: true } }));
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m);
    waiting.delete(m.id);
  }
});
const send = (method, params = {}) =>
  new Promise((r) => {
    const n = ++id;
    waiting.set(n, r);
    ws.send(JSON.stringify({ id: n, method, params }));
  });
const js = async (expr) => (await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;
const open = async (query) => {
  await send("Page.navigate", { url: base + query });
  await sleep(3500);
};
await send("Page.enable");
await send("Emulation.setDeviceMetricsOverride", { width: 1400, height: 822, deviceScaleFactor: 1.4286, mobile: false });
await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
await open("?mp4&tags");
// Only the newest version unread, so Notifications shows one short update card.
await js(`(async () => { const v = (await (await fetch("/package.json")).json()).version; localStorage.setItem("rewind.whatsNewHidden", JSON.stringify(v.replace(/[0-9]+$/, (n) => n - 1))); return v })()`);
await open("?mp4&tags");
const nav = (label) => js(`(() => { const b=[...document.querySelectorAll('.nav-item')].find(b=>b.textContent.trim().startsWith(${JSON.stringify(label)})); b && b.click(); return !!b })()`);
const shot = async (name) => {
  await sleep(1800);
  const r = await send("Page.captureScreenshot", { format: "jpeg", quality: 88 });
  writeFileSync(`${out}/${name}.jpg`, Buffer.from(r.result.data, "base64"));
  console.log("saved", name);
};

// Library (tags on a few clips)
await nav("Clips"); await sleep(800); await js(`document.querySelector(".lib-page") && (document.querySelector(".lib-page").scrollTop = 0)`);
await shot("library");
// Tags: the tag menu on a clip
await js(`(() => { const b=[...document.querySelectorAll('.card [aria-label^="Tags"]')][1]; b && b.click(); return !!b })()`);
await shot("tags");
await js(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }))`);
await js(`window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }))`);
await sleep(300);
// To trim
await nav("To trim");
await shot("totrim");
// What's new (Notifications)
await nav("Notifications");
await shot("whatsnew");
// Appearance
await nav("Settings");
await sleep(500);
await js(`(() => { const b=[...document.querySelectorAll('button')].find(b=>b.textContent.trim()==='Look'||b.textContent.trim()==='Appearance'); b && b.click(); })()`);
await sleep(400);
await js(`document.querySelector('[aria-label="Sidebar icons"]')?.scrollIntoView({ block: "center" })`);
await shot("appearance");
// Live, on air
await open("?mp4&tags&live");
await nav("Live");
await shot("live");
// Studio: open the first clip (last: the headless browser can stop answering after it)
await open("?mp4&tags");
await js(`document.querySelector('.lib .card')?.click()`);
// Dismiss the first-run tips (they come one after another).
for (let i = 0; i < 6; i++) {
  await sleep(1200);
  await js(`(() => { const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==="Got it"); b && b.click(); })()`);
}
await shot("studio");
ws.close();
chrome.kill();
process.exit(0);
