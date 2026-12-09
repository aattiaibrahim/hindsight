// Renders the website's link preview (what Discord and others show for a link to the site):
// scripts/og-card.html → docs/img/og.png, 1200x630.
//   node scripts/og-image.mjs
// The browser is Chrome or Edge if installed, else Playwright's headless Chromium, or CHROME.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

function findBrowser() {
  const local = [process.env.CHROME, "C:/Program Files/Google/Chrome/Application/chrome.exe", "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find((p) => p && existsSync(p));
  if (local) return local;
  const pw = join(process.env.LOCALAPPDATA ?? "", "ms-playwright");
  const shell = existsSync(pw) ? readdirSync(pw).filter((d) => d.startsWith("chromium_headless_shell-")).sort().pop() : null;
  if (shell) return join(pw, shell, "chrome-headless-shell-win64", "chrome-headless-shell.exe");
  throw new Error("No Chrome or Edge: install one, or run npx playwright install chromium-headless-shell");
}

const card = pathToFileURL(resolve("scripts/og-card.html")).href;
const out = resolve("docs/img/og.png");
const r = spawnSync(findBrowser(), [
  "--headless=new",
  "--hide-scrollbars",
  "--allow-file-access-from-files",
  "--window-size=1200,630",
  "--force-device-scale-factor=1",
  "--virtual-time-budget=4000",
  `--screenshot=${out}`,
  card,
], { stdio: "inherit", timeout: 60000 });
if (r.status !== 0 || !existsSync(out)) throw new Error("The card wasn't rendered");
console.log("saved", out);
