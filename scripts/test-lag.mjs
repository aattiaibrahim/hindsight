// Fails if the app got laggy or its clips page misbehaves: `pnpm test:lag`.
//
// Builds the interface as it ships, but with the browser preview's sample data (3,000
// clips), opens it in a hidden Edge or Chrome, and scrolls and clicks through it. CI runs
// it on every push and scripts/release.ps1 before every build.
//   node scripts/test-lag.mjs [folder of another copy of the source]
/* global window, document, requestAnimationFrame, MutationObserver */
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { build, preview } from "vite";

const root = resolve(process.argv[2] ?? join(import.meta.dirname, ".."));
// The longest the page may stand still, in ms. Normal is under 100 on a gaming PC; the
// redraw loop this was written for took over 500 there. GitHub's machines are slower.
const FREEZE = process.env.CI ? 450 : 200;
const CLICK = process.env.CI ? 900 : 350;
const CLICKS = ["Collections", "Clips", "Settings", "open a clip", "back to the clips"];
// Not even answering for this long is a hang.
const STUCK = process.env.CI ? 20_000 : 10_000;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

function browser() {
  const bases = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles].filter(Boolean);
  const found = bases.flatMap((b) => [join(b, "Microsoft/Edge/Application/msedge.exe"), join(b, "Google/Chrome/Application/chrome.exe")]);
  for (const core of bases.map((b) => join(b, "Microsoft/EdgeCore")).filter(existsSync))
    found.push(...readdirSync(core).map((v) => join(core, v, "msedge.exe")).reverse());
  const exe = found.find(existsSync);
  if (!exe) throw new Error("No Edge or Chrome found to test in.");
  return exe;
}

/** Runs in the page. Returns what went wrong, and the numbers. */
async function check(FREEZE, CLICK) {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const frame = () => new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
  const bad = [];
  const numbers = {};
  const long = [];
  new PerformanceObserver((l) => l.getEntries().forEach((e) => long.push(Math.round(e.duration)))).observe({ entryTypes: ["longtask"] });
  const page = () => [...document.querySelectorAll(".lib-page")].find((e) => e.offsetHeight);
  for (let i = 0; i < 100 && !document.querySelector(".lib-page .card"); i++) await wait(100);
  if (!page()) return { bad: ["the clips page never opened"], numbers };
  await wait(1500);

  // Scrolling: slowly, fast, then all over the place.
  const scroll = async (name, steps, to) => {
    long.length = 0;
    for (let i = 0; i < steps; i++) {
      const s = page();
      if (!s) return bad.push(`the page crashed while scrolling (${name}, step ${i})`);
      window.lagAt = `${name}, step ${i}`;
      s.scrollTop = to(s, i);
      await frame();
    }
    await wait(150);
    numbers[name] = Math.max(0, ...long);
    if (numbers[name] > FREEZE) bad.push(`froze for ${numbers[name]} ms while scrolling (${name})`);
  };
  page().scrollTop = 0;
  await scroll("slow", 300, (s) => s.scrollTop + 40);
  if (page()) await scroll("fast", 200, (s) => s.scrollTop + 300);
  if (page()) await scroll("jumps", 40, (s, i) => (i * 293003) % (s.scrollHeight - 900));
  if (!page()) return { bad, numbers };

  // Standing still, nothing may be built or dropped: a block's edge must not flip-flop.
  let built = 0;
  const seen = new MutationObserver((m) => {
    // A day built again: its cards come back as a whole (not a length or thumbnail loading).
    for (const x of m) for (const n of x.addedNodes) if (n.classList?.contains("grid")) built++;
  });
  seen.observe(page(), { subtree: true, childList: true });
  let restless = 0;
  for (let y = 1500; y < 9000; y += 131) {
    window.lagAt = `standing still at ${y}`;
    page().scrollTop = y;
    for (let i = 0; i < 8; i++) await frame();
    built = 0;
    for (let i = 0; i < 4; i++) await frame();
    if (built) restless++;
  }
  seen.disconnect();
  numbers.restless = restless;
  if (restless > 2) bad.push(`kept rebuilding days while standing still at ${restless} of 58 spots`);

  // A card's tags never cover its length, at any card size.
  page().scrollTop = 0;
  await wait(500);
  let tagged = 0;
  for (const width of [200, 240, 340])
    for (const t of page().querySelectorAll(".thumb")) {
      const len = t.querySelector(".badge.br");
      const tags = t.querySelector(".card-tags");
      if (!len || !tags) continue;
      const was = [t.style.width, len.textContent];
      const tag = document.createElement("span");
      tag.className = "src-tag continues-tag";
      tag.textContent = "Continues Valorant 12-20-2026 11-06-06 PM";
      tags.prepend(tag);
      t.style.width = `${width}px`;
      len.textContent = "1:02:33";
      const gap = len.getBoundingClientRect().left - tags.getBoundingClientRect().right;
      tag.remove();
      [t.style.width, len.textContent] = was;
      tagged++;
      if (gap < 0) {
        bad.push(`a tag covers the clip's length by ${Math.round(-gap)} px (card ${width} px wide)`);
        break;
      }
    }
  numbers.tagged = tagged;
  if (!tagged) bad.push("no card had both a length and tags to check");

  // Changing page, opening a clip and coming back.
  const click = async (name, el) => {
    if (!el) return bad.push(`nothing to click for ${name}`);
    window.lagAt = name;
    const t = performance.now();
    el.click();
    await frame();
    const ms = Math.round(performance.now() - t);
    numbers[name] = Math.max(numbers[name] ?? 0, ms);
    if (ms > CLICK) bad.push(`${name} took ${ms} ms`);
    await wait(400);
  };
  const side = (t) => [...document.querySelectorAll("nav button")].find((b) => b.textContent.trim().startsWith(t));
  for (let i = 0; i < 2; i++) for (const p of ["Collections", "Clips", "To trim", "Clips", "Settings", "Clips"]) await click(p, side(p === "To trim" ? "Review" : p));
  await click("open a clip", [...(page()?.querySelectorAll(".card") ?? [])].find((c) => c.getBoundingClientRect().top > 100));

  // The editor's bar: Save stays inside it at every window size, with the longest NAS status.
  for (let i = 0; i < 80 && !document.querySelector(".studio-nas-text"); i++) await wait(100);
  const top = document.querySelector(".studio-top");
  const save = top?.querySelector(".save-main");
  const nas = top?.querySelector(".studio-nas-text");
  if (!save || !nas) bad.push("the editor didn't open with its Save button and NAS status");
  else {
    nas.textContent = "Not on the NAS yet: copies after your game";
    for (let w = 876; w <= 1600; w += 4) {
      top.style.width = `${w}px`;
      const over = Math.round(save.getBoundingClientRect().right - top.getBoundingClientRect().right);
      if (over > 0) {
        bad.push(`Save runs ${over} px out of a ${w} px bar`);
        break;
      }
    }
    top.style.width = "";
  }
  await click("back to the clips", top?.querySelector(".back"));
  if (document.querySelector(".crash")) bad.push("the page crashed");
  return { bad, numbers };
}

/** Opens a hidden browser of its own. `send` asks it something (DevTools protocol). */
async function openBrowser(profile) {
  const edge = spawn(browser(), ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--disable-gpu-vsync", "--disable-frame-rate-limit", "--window-size=1280,840", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  let late;
  const ws = await new Promise((ok, no) => {
    let text = "";
    edge.stderr.on("data", (d) => {
      text += d;
      const m = text.match(/DevTools listening on (ws:\S+)/);
      if (m) ok(m[1]);
    });
    edge.on("exit", () => no(new Error(`The browser closed: ${text.slice(-300)}`)));
    late = setTimeout(() => {
      edge.kill();
      no(new Error("The browser didn't start."));
    }, 30_000);
  }).finally(() => clearTimeout(late));
  const socket = new WebSocket(ws);
  await new Promise((ok, no) => {
    socket.onopen = ok;
    socket.onerror = () => no(new Error("Couldn't talk to the browser."));
  });
  let id = 0;
  const waiting = new Map();
  socket.onmessage = (e) => {
    const m = JSON.parse(e.data);
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((ok, no) => {
      const n = ++id;
      const late = setTimeout(() => no(new Error("no answer")), STUCK);
      waiting.set(n, (m) => {
        clearTimeout(late);
        if (m.error) no(new Error(m.error.message));
        else ok(m.result);
      });
      socket.send(JSON.stringify({ id: n, method, params, sessionId }));
    });
  const close = async () => {
    const gone = new Promise((r) => edge.once("exit", r));
    await Promise.race([send("Browser.close").catch(() => {}), wait(3000)]);
    await Promise.race([gone, wait(3000)]);
    edge.kill();
    socket.close();
  };
  return { send, close };
}

const tmp = mkdtempSync(join(tmpdir(), "hindsight-lag-"));
let server;
let failed = false;

/** One way of using the app. Another program can slow one run: only a problem seen twice counts. */
async function run(name, flags) {
  const { send, close } = await openBrowser(join(tmp, name));
  try {
    let result;
    for (let go = 0; go < 2; go++) {
      const { targetId } = await send("Target.createTarget", { url: "about:blank" });
      const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
      await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 840, deviceScaleFactor: 1, mobile: false }, sessionId);
      await send("Page.navigate", { url: `http://127.0.0.1:${server.httpServer.address().port}/?many=3000${flags}` }, sessionId);
      // Opened: the address is ours and the clips are there (a slow PC takes a while).
      const opened = `location.href.startsWith("http") && document.readyState === "complete" && !!document.querySelector(".lib-page .card")`;
      for (let i = 0; i < 300; i++) {
        const r = await send("Runtime.evaluate", { expression: opened, returnByValue: true }, sessionId).catch(() => null);
        if (r?.result?.value) break;
        await wait(100);
      }
      const ask = (expression) => send("Runtime.evaluate", { expression, returnByValue: true }, sessionId).then((r) => r.result.value);
      await ask(`(${check})(${FREEZE}, ${CLICK}).catch((e) => ({ bad: [String(e?.stack ?? e)], numbers: {} })).then((r) => (window.lagDone = r)), 0`);
      result = null;
      let at = "the start";
      const began = Date.now();
      while (!result && Date.now() - began < 150_000) {
        await wait(300);
        const now = await ask("({ at: window.lagAt, done: window.lagDone })").catch(() => null);
        if (!now) break;
        at = now.at ?? at;
        result = now.done;
      }
      result ??= { bad: [`the page got stuck at: ${at} (after ${Math.round((Date.now() - began) / 1000)} s)`], numbers: {} };
      await send("Target.closeTarget", { targetId }).catch(() => {});
      if (!result.bad.length) break;
    }
    console.log(`${result.bad.length ? "FAILED" : "ok"}  3,000 clips, ${name}  (longest, ms) ${JSON.stringify(result.numbers)}`);
    for (const b of result.bad) console.log(`   - ${b}`);
    failed ||= result.bad.length > 0;
    return CLICKS.reduce((sum, c) => sum + (result.numbers[c] ?? 0), 0);
  } finally {
    await close();
  }
}

try {
  const outDir = join(tmp, "dist");
  await build({ root, configFile: join(root, "vite.config.ts"), logLevel: "error", publicDir: "public", define: { "import.meta.env.DEV": "true" }, build: { outDir, emptyOutDir: true, chunkSizeWarningLimit: 5000 } });
  server = await preview({ root, configFile: false, logLevel: "error", build: { outDir }, preview: { port: 0, host: "127.0.0.1" } });
  // Streamers off is how most people have it; on takes a different path through the list.
  // Its clicks once took three times as long, sorting the whole library again on every redraw.
  const [off, on] = await Promise.all([run("streamers off", ""), run("streamers on", "&streamers")]);
  if (!failed && off > on * 1.8 + 20) {
    console.log(`FAILED  clicks take ${off} ms in all with streamers off, ${on} ms with them on: something is worked out again on every redraw`);
    failed = true;
  }
} catch (e) {
  console.error(`FAILED  ${e.message}`);
  failed = true;
} finally {
  await server?.close();
  try {
    rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  } catch {} // the browser can hold its profile a moment longer; it's in the temp folder
}
process.exit(failed ? 1 : 0);
