// Screenshots of the app (dev mock, sample clips only) for the website and README, at
// 2800x1644: twice the page's size, so they stay sharp on high-resolution screens.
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

// The sample clips are dated from now, so the time of day decides how many fall on
// "Today": the page runs in a time zone where it's about 9 pm, so the shots look the
// same whenever they're taken. (Etc/GMT signs are reversed: Etc/GMT-5 is UTC+5.)
const evening = (() => {
  let off = 21 - new Date().getUTCHours();
  if (off > 14) off -= 24;
  if (off < -12) off += 24;
  return off === 0 ? "Etc/GMT" : `Etc/GMT${off > 0 ? "-" : "+"}${Math.abs(off)}`;
})();
let chrome;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const launch = async () => {
  chrome = spawn(findBrowser(), [
    "--headless=new",
    "--remote-debugging-port=9339",
    "--window-size=1400,822",
    "--force-device-scale-factor=2",
    "--hide-scrollbars",
    "--mute-audio",
    `--user-data-dir=${out}/../snap-profile`,
    "about:blank",
  ]);
  for (let i = 0; i < 50; i++) {
    try {
      const list = await (await fetch("http://127.0.0.1:9339/json/list")).json();
      if (list.length) return list;
    } catch {}
    await sleep(200);
  }
  throw new Error("The browser didn't start");
};
// Never hang: give up after five minutes.
setTimeout(() => { console.error("timed out"); chrome?.kill(); process.exit(1); }, 300000).unref();
const ver = await launch();
let id = 0;
const waiting = new Map();
let ws;
// Drives one tab. Headless Chromium takes only one capture of Studio per page, so each
// Studio shot gets a fresh tab (newTab, below).
const connect = async (url) => {
  ws?.close();
  ws = new WebSocket(url);
  await new Promise((r) => ws.addEventListener("open", r));
  ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    // Accept any dialog (e.g. leaving Studio), or the page stops answering.
    if (m.method === "Page.javascriptDialogOpening") ws.send(JSON.stringify({ id: ++id, method: "Page.handleJavaScriptDialog", params: { accept: true } }));
    if (m.id && waiting.has(m.id)) {
      waiting.get(m.id)(m);
      waiting.delete(m.id);
    }
  });
};
await connect(ver.find((t) => t.type === "page").webSocketDebuggerUrl);
// A command the browser doesn't answer in 20 s is given up (and named), so one stuck step
// doesn't stop the rest.
const send = (method, params = {}) =>
  new Promise((r) => {
    const n = ++id;
    const t = setTimeout(() => { waiting.delete(n); console.error("no answer:", method, String(params.expression ?? "").slice(0, 80)); r({}); }, 20000);
    waiting.set(n, (m) => (clearTimeout(t), r(m)));
    ws.send(JSON.stringify({ id: n, method, params }));
  });
// A fresh browser (see launch).
const newTab = async () => {
  ws?.close();
  chrome.kill();
  await new Promise((r) => chrome.once("exit", r));
  await sleep(500);
  const list = await launch();
  await connect(list.find((t) => t.type === "page").webSocketDebuggerUrl);
  await send("Page.enable");
  await send("Emulation.setDeviceMetricsOverride", { width: 1400, height: 822, deviceScaleFactor: 2, mobile: false });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
  await send("Emulation.setTimezoneOverride", { timezoneId: evening });
};
const js = async (expr) => (await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;
const open = async (query) => {
  await send("Page.navigate", { url: base + query });
  await sleep(3500);
};
await send("Page.enable");
await send("Emulation.setDeviceMetricsOverride", { width: 1400, height: 822, deviceScaleFactor: 2, mobile: false });
await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
await send("Emulation.setTimezoneOverride", { timezoneId: evening });
await open("?mp4&tags");
// Only the newest version unread, so Notifications shows one short update card.
await js(`(async () => { const v = (await (await fetch("/package.json")).json()).version; localStorage.setItem("rewind.whatsNewHidden", JSON.stringify(v.replace(/[0-9]+$/, (n) => n - 1))); return v })()`);
await open("?mp4&tags");
const nav = (label) => js(`(() => { const b=[...document.querySelectorAll('.nav-item')].find(b=>b.textContent.trim().startsWith(${JSON.stringify(label)})); b && b.click(); return !!b })()`);
const shot = async (name) => {
  await sleep(1800);
  const r = await send("Page.captureScreenshot", { format: "jpeg", quality: 92 });
  writeFileSync(`${out}/${name}.jpg`, Buffer.from(r.result.data, "base64"));
  console.log("saved", name);
};

// Library (tags on a few clips)
await nav("Clips"); await sleep(800); await js(`document.querySelector(".lib-page") && (document.querySelector(".lib-page").scrollTop = 0)`);
await shot("library");
// Tags: the tag menu on a clip (the second video clip; a card shows its ⋮ menu once pointed at; React hears that as pointerover)
await js(`(async () => {
  const c = [...document.querySelectorAll(".lib .card")].filter((c) => !c.classList.contains("audio-card"))[1];
  if (!c) return false;
  c.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, pointerType: "pen" }));
  await new Promise((r) => setTimeout(r, 400));
  c.querySelector(".card-more")?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  await new Promise((r) => setTimeout(r, 500));
  const t = [...document.querySelectorAll("[role=menuitem]")].find((b) => b.textContent.includes("Tags"));
  t?.click();
  return { more: !!c.querySelector(".card-more"), tags: !!t };
})()`).then((r) => console.log("tag menu:", JSON.stringify(r)));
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
await newTab();
// Streamers: a Valorant clip's lobby in Studio's side panel. The test app's players get
// made-up names (no real streamers on the website). Agents show their icons when the
// dev mock has them (public/agent-*.png).
await open("?mp4&tags");
await js(`(() => {
  const t = window.__TAURI_INTERNALS__, real = t.invoke.bind(t);
  const names = ["Me", "mosswick", "Ferro", "lumen", "quietfox", "vyrel", "Halcyon", "drift", "okto", "sable"];
  t.invoke = async (cmd, args, opts) => {
    const r = await real(cmd, args, opts);
    if (cmd !== "streamers_for_clip" || !r || !r.lobby) return r;
    const rename = new Map(r.lobby.map((l, i) => [l.player, names[i] ?? l.name]));
    r.lobby = r.lobby.map((l) => ({ ...l, name: rename.get(l.player) }));
    r.streamers = r.streamers.map((s) => { const n = rename.get(s.player) ?? s.name; return { ...s, name: n, login: n.toLowerCase(), display: n }; });
    return r;
  };
  return true;
})()`);
await js(`window.__TAURI_INTERNALS__.invoke("set_secret", { name: "twitch_tokens", value: "x" })`);
await nav("Settings");
await sleep(600);
await js(`(() => { const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==="Streamers"); b && b.click(); })()`);
await sleep(600);
await js(`(() => { const s=document.querySelector('input.switch[aria-label="Find streamers in your matches"]'); if (s && !s.checked) s.click(); })()`);
await sleep(500);
await nav("Clips");
await sleep(1200);
await js(`(() => { const c=[...document.querySelectorAll(".lib .card")].find(c=>/1v3 clutch/i.test(c.textContent + (c.getAttribute("title") ?? "") + (c.getAttribute("aria-label") ?? ""))) ?? document.querySelectorAll(".lib .card")[1]; c && c.click(); })()`);
for (let i = 0; i < 5; i++) {
  await sleep(900);
  await js(`(() => { const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==="Got it"); b && b.click(); })()`);
}
await js(`(() => { const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim().startsWith("More tools")); b && b.click(); })()`);
await sleep(2500);
{
  // The right half: some of the video, and the whole lobby.
  await js(`(async () => { const v = document.querySelector("video"); if (!v) return; v.currentTime = 2; await new Promise((r) => { v.addEventListener("seeked", r, { once: true }); setTimeout(r, 3000); }); })()`);
  await sleep(800);
  const r = await send("Page.captureScreenshot", { format: "jpeg", quality: 92, clip: { x: 560, y: 0, width: 840, height: 640, scale: 1 } });
  writeFileSync(`${out}/lobby.jpg`, Buffer.from(r.result.data, "base64"));
  console.log("saved lobby");
}
// Studio itself, in a tab of its own: the first clip, with its first-run tips dismissed.
await newTab();
await open("?mp4&tags");
await js(`document.querySelector(".lib .card")?.click()`);
for (let i = 0; i < 6; i++) {
  await sleep(1200);
  await js(`(() => { const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==="Got it"); b && b.click(); })()`);
}
// Headless Chrome may not draw a paused video's first frame: show one from 2 s in.
await js(`(async () => { const v = document.querySelector("video"); if (!v) return; v.currentTime = 2; await new Promise((r) => { v.addEventListener("seeked", r, { once: true }); setTimeout(r, 3000); }); })()`);
await shot("studio");
ws.close();
chrome.kill();
process.exit(0);
