import pkg from "../package.json";
// Browser preview mode (dev only): when the UI runs in a normal browser
// instead of inside Hindsight, fake the backend with sample clips so the
// interface can be clicked through without touching real files.

type Clip = {
  path: string; name: string; folder: string; size: number; modified: number; external: boolean;
  location: string; onNas: boolean; source: string;
};

let mockOwnSounds: [string, string][] = [];
export function installDevMock() {
  const w = window as unknown as Record<string, unknown>;
  if (w.__TAURI_INTERNALS__) return; // real app

  const now = Date.now();
  const day = 86_400_000;
  let clips: Clip[] = [
    ["Counter-Strike 2", "Mirage AWP flick", 0.1, 61],
    ["VALORANT", "1v3 clutch", 0.2, 48],
    ["Overwatch 2", "5 kill streak", 0.3, 92],
    ["Rainbow Six Siege", "Scoped clutch", 0.4, 22],
    ["League of Legends", "Baron steal", 0.45, 35],
    ["Marvel Rivals", "Team-up ult", 1.1, 75],
    ["Marvel Rivals", "Portal play", 1.101, 60],
    ["Hunt Showdown", "Bayou extract", 1.2, 40],
    ["Payday The Heist", "Clean heist", 2.2, 18],
    ["Deadlock", "Late team fight", 2.4, 30],
  ].map(([folder, name, ago, mb]) => ({
    path: `C:\\Users\\you\\Videos\\Hindsight\\${folder}\\${name}.mkv`,
    name: name as string,
    folder: folder as string,
    size: (mb as number) * 1024 * 1024,
    modified: now - (ago as number) * day,
    external: false,
    location: "local",
    onNas: (ago as number) > 1,
    source: "",
  }));
  // A clip from another PC on the NAS, and one from Medal's folder.
  clips.push(
    { path: "C:\\Users\\you\\nas\\VALORANT\\VALORANT 2026-11-02 - OTHER-PC.mkv", name: "VALORANT 2026-11-02 - OTHER-PC", folder: "VALORANT", size: 52 << 20, modified: now - 0.5 * day, external: false, location: "nas", onNas: false, source: "NAS" },
    { path: "C:\\Users\\you\\Videos\\Hindsight\\OBS\\2026-11-03 21-14-09.mkv", name: "2026-11-03 21-14-09", folder: "OBS", size: 88 << 20, modified: now - 0.7 * day, external: false, location: "local", onNas: false, source: "Hindsight" },
    { path: "C:\\Users\\you\\Videos\\Hindsight\\Desktop\\Desktop 2026-11-02 18-30-00.mkv", name: "Desktop 2026-11-02 18-30-00", folder: "Desktop", size: 40 << 20, modified: now - 0.8 * day, external: false, location: "local", onNas: false, source: "" },
    { path: "C:\\Users\\you\\Medal\\Clips\\Valorant\\Medal clip.mp4", name: "Medal clip", folder: "Valorant", size: 30 << 20, modified: now - 0.6 * day, external: true, location: "linked", onNas: false, source: "Medal" },
  );
  // MP3s saved from Studio (Audio only): one next to its clip, one whose clip is gone.
  let audios: Clip[] = [
    { path: "C:\\Users\\you\\Videos\\Hindsight\\VALORANT\\1v3 clutch (Microphone).mp3", name: "1v3 clutch (Microphone)", folder: "VALORANT", size: 1.1 * 1048576, modified: now - 0.05 * day, external: false, location: "local", onNas: false, source: "" },
    { path: "C:\\Users\\you\\Videos\\Hindsight\\Overwatch 2\\Old match (audio).mp3", name: "Old match (audio)", folder: "Overwatch 2", size: 0.6 * 1048576, modified: now - 0.35 * day, external: false, location: "local", onNas: false, source: "" },
  ];
  // Clips from this date one and two years back, for "On this day".
  for (const [years, g, name] of [[1, "VALORANT", "Ace on Ascent"], [1, "VALORANT", "Operator flick"], [2, "Counter-Strike 2", "1v3 clutch"]] as const) {
    const d = new Date(now);
    d.setFullYear(d.getFullYear() - years);
    clips.push({
      path: `C:\\Users\\you\\Videos\\Hindsight\\${g}\\${name}.mkv`, name, folder: g, size: 60 << 20, modified: d.getTime() - 3600_000,
      external: false, location: "local", onNas: true, source: "",
    });
  }
  // A few months of older clips, so the date timeline has something to show.
  const games = ["VALORANT", "Counter-Strike 2", "Overwatch 2", "Rainbow Six Siege", "Marvel Rivals", "Hunt Showdown", "Payday The Heist"];
  for (let i = 0; i < 40; i++) {
    const ago = 3 + Math.floor(i * 3.1) + (i % 3) * 0.3;
    const g = games[i % games.length];
    clips.push({
      path: `C:\\Users\\you\\Videos\\Hindsight\\${g}\\${g} old ${i}.mkv`, name: `${g} ${i + 1}`, folder: g,
      size: (20 + (i * 7) % 90) << 20, modified: now - ago * day, external: false, location: "local", onNas: false, source: "",
    });
  }
  // ?many=N: a library of N clips, to time the app with a real-sized library.
  const many = Number(new URLSearchParams(location.search).get("many") || 0);
  const medal = new URLSearchParams(location.search).has("medal");
  for (let i = 0; i < many; i++) {
    const g = games[i % games.length];
    clips.push({
      path: `C:\\Users\\you\\Videos\\Hindsight\\${g}\\${g} big ${i}.mkv`, name: `${g} clip ${i + 1}`, folder: g,
      size: (40 + (i * 13) % 400) << 20, modified: now - (i * 0.37 + 0.2) * day, external: false, location: "local", onNas: i % 2 === 0, source: "",
    });
  }
  clips.sort((a, b) => b.modified - a.modified); // newest first, like Hindsight's own list
  const bin: Clip[] = [];
  /** When Run cleanup check was pressed (0: not running) */
  const checkRun = { at: 0 };
  const uploads: Record<string, unknown[]> = {};
  // ?shared: some clips have links already (Settings → Discord's clip picker, the Share box).
  if (new URLSearchParams(location.search).has("shared"))
    clips.slice(0, 7).forEach((c, i) => {
      uploads[c.path] = [{ host: ["catbox", "streamable", "litterbox"][i % 3], url: `https://files.catbox.moe/mock${i}.mp4`, at: now - i * day, bytes: 1e7, expires: i % 3 === 2 ? now + 2 * day : null }];
    });
  let liveFrameCache: Promise<ArrayBuffer | null> | null = null;
  const liveFrame = () =>
    (liveFrameCache ??= (async () => {
      try {
        const img = await createImageBitmap(await (await fetch("/thumb-cs2b.jpg")).blob());
        const c = new OffscreenCanvas(640, 360);
        c.getContext("2d")!.drawImage(img, 0, 0, 640, 360);
        const px = c.getContext("2d")!.getImageData(0, 0, 640, 360).data;
        const out = new Uint8Array(8 + px.length);
        new DataView(out.buffer).setUint32(0, 640, true);
        new DataView(out.buffer).setUint32(4, 360, true);
        out.set(px, 8);
        return out.buffer;
      } catch {
        return null;
      }
    })());
  // ?twitch: signed in to Twitch already.
  const secrets: Record<string, boolean> = new URLSearchParams(location.search).has("twitch") ? { twitch_tokens: true } : {};
  const withAutos = new URLSearchParams(location.search).has("auto");
  let autos = (withAutos ? ([
    ["Triple kill · Jinx", 0.02, 38, [10, 18, 26]],
    ["Double kill · Jinx", 0.03, 27, [10, 16]],
    ["Ace · Jinx", 0.04, 24, [10]],
    ["Pentakill · Ahri", 6.4, 51, [10, 15, 20, 26, 40]],
    ["Killed by Yasuo · Jinx", 0.05, 24, [], 20],
  ] as [string, number, number, number[], number?][]) : []).map(([title, ago, seconds, kills, death], i) => ({
    path: `C:\\Users\\you\\Videos\\Hindsight\\.hindsight-auto\\League of Legends auto ${i + 1}.mkv`,
    title, folder: "League of Legends", savedMs: now - ago * day, modified: now - ago * day, size: seconds * 1_700_000, seconds, kills, death,
  }));
  const autoBin: typeof autos = [];
  const mockLinks: Record<string, string> = {};
  const mockDismissed = new Set<string>();
  const settings = {
    autoClips: withAutos, autoMin: "double", autoLead: 10, autoDeaths: withAutos, autoDeathLead: 20, autoDays: 7, autoSound: false,
    clipsDir: "C:\\Users\\you\\Videos\\Hindsight", encoder: "auto", quality: 24, fps: 60, bufferSeconds: 120,
    setupGuide: new URLSearchParams(location.search).has("guide"), bufferInRam: true, captureEngine: "native", monitorMode: "primary", fixedMonitor: "", fixedMonitorId: "", drawCursor: true, showKeys: new URLSearchParams(location.search).has("keys"), captureArea: new URLSearchParams(location.search).has("area") ? { x: 0, y: 0, w: 1, h: 0.952 } : null, hotkey: "Alt+F10",
    recordHotkey: "Alt+F9", recordingEnabled: true, bufferEnabled: true, launchOnStartup: false, autoUpdate: true, startMinimized: true,
    saveAsMp4: false, recordAsMp4: false, replaceOriginalOnEdit: true, detailedLog: true, cameraEnabled: false, cameraId: "", cameraName: "", cameraX: 0.76, cameraY: 0.71, cameraSize: 0.22, cameraMirror: false, cameraBorder: false, cameraFill: false, cameraBackground: "off", externalFiles: [], desktopAudio: true, discordTrack: true,
    micEnabled: true, micMono: true, micDevice: "", micGainDb: 0, micClean: new URLSearchParams(location.search).get("noise") ?? "off", theme: "night", accent: "theme", customCss: "", customCssOn: false, keepWhole: [], spoilers: new URLSearchParams(location.search).has("spoiler") ? clips.slice(0, 2).map((c) => (c.path.split(/[\\/]/).pop() ?? "").toLowerCase()) : [], reduceMotion: false, sidebar: "names",
    saveSound: true, saveSoundKind: "rise", noRepeatClips: true, fileNameTemplate: "{game} {date} {time}", fileNamePc: false, nasDir: "\\\\nas\\clips", nasLibraryId: "mock", nasServer: "", nasRemoveLocal: false, nasSyncWhileGaming: false, linkedFolders: [] as string[], benchmarkMode: false, uploadHost: "catbox", litterboxTime: "72h", autoUpload: false, postLinkToDiscord: false, catboxShrink: true, catboxFallback: false, clipSize: "medium", streamableEmail: "", discordWebhookName: "", confirmUploads: true, healthCheck: true, prepareThumbnails: true, gameDetect: true, detectDismissed: [] as string[], notGameFolders: [] as string[],
    folderNames: {} as Record<string, string>, similarDismissed: [] as string[], cleanupKept: {} as Record<string, number>, dupesKept: [] as string[][], // ?tags: a few tags on the first clips (for screenshots).
    tags: (new URLSearchParams(location.search).has("tags") ? [{ id: "aim", name: "Aim", color: "#e24b4a" }, { id: "funny", name: "Funny moments", color: "#ef9f27" }, { id: "clutch", name: "Clutch", color: "#7f77dd" }] : []) as { id: string; name: string; color: string }[],
    // ?titles: titles on the first clips (for screenshots).
    clipTitles: (new URLSearchParams(location.search).has("titles") ? Object.fromEntries(clips.slice(0, 3).map((c, i) => [(c.path.split(/[\\/]/).pop() ?? "").toLowerCase(), ["reigning hell", "nice shots with kydae", "1v4 clutch on Bind"][i]])) : {}) as Record<string, string>,
    clipTags: (new URLSearchParams(location.search).has("tags") ? Object.fromEntries(clips.slice(0, 5).map((c, i) => [(c.path.split(/[\\/]/).pop() ?? "").toLowerCase(), [["aim"], ["funny"], ["aim", "clutch"], [], ["clutch"]][i]])) : {}) as Record<string, string[]>,
    // Live: ?live (on air for 1:24:07), ?reconnecting, ?streamReady (set up, not live). Otherwise the first Go live opens the setup.
    streamPlatform: "twitch", streamServer: "", streamCodec: "h264", streamHeight: 1080, streamFps: 60, streamBitrate: 6000, streamHotkey: "Alt+F8",
    streamReady: ["live", "reconnecting", "streamReady"].some((k) => new URLSearchParams(location.search).has(k)),
    // ?liveOn: Live turned on without being set up. ?ingame: a game is open, so previews pause.
    liveEnabled: ["live", "reconnecting", "streamReady", "liveOn"].some((k) => new URLSearchParams(location.search).has(k)),
    pausePreviewInGame: true, hoverPlay: true,
    // ?streamers: streamers turned on (scripts/test-lag.mjs checks the list both ways).
    streamers: new URLSearchParams(location.search).has("streamers"),
    deadlockMatches: new URLSearchParams(location.search).has("streamers"),
  };
  if (settings.streamReady) secrets.stream_key = true;
  const q = new URLSearchParams(location.search);
  const mockStream = {
    state: q.has("live") ? "live" : q.has("reconnecting") ? "reconnecting" : "off",
    started: Date.now() - (q.has("live") || q.has("reconnecting") ? 5047_000 : 0),
    mic: true,
    reconnects: q.has("reconnecting") ? 1 : 0,
    dropped: q.has("live") ? 12 : 0,
  };
  const streamPayload = () => {
    const on = mockStream.state !== "off" && mockStream.state !== "error";
    const secs = on ? Math.floor((Date.now() - mockStream.started) / 1000) : 0;
    const h = settings.streamHeight || 1080;
    return {
      state: mockStream.state, platform: settings.streamPlatform, server: on ? "live.twitch.tv" : "", seconds: secs,
      kbps: mockStream.state === "live" ? Math.round(settings.streamBitrate + 160 - 60 + Math.random() * 120) : 0, targetKbps: settings.streamBitrate,
      width: Math.round((h * 16) / 9 / 2) * 2, height: h, fps: settings.streamFps, codec: settings.streamCodec,
      frames: secs * settings.streamFps, dropped: mockStream.dropped, lagMs: mockStream.state === "live" ? 40 : 0,
      health: mockStream.state === "live" ? "good" : "", reconnects: mockStream.reconnects, mic: mockStream.mic,
      error: mockStream.state === "reconnecting" ? "The connection to live.twitch.tv dropped." : null,
    };
  };
  // Same game under two folder names (preview of the merge prompt).
  let similar = [
    { key: "tomclancysrainbowsixsiege", suggested: "Tom Clancy's Rainbow Six  Siege", names: [{ name: "Tom Clancy's Rainbow Six  Siege", here: 0, nas: 29 }, { name: "Tom Clancys Rainbow Six Siege", here: 27, nas: 0 }] },
    { key: "valorant", suggested: "VALORANT", names: [{ name: "VALORANT", here: 91, nas: 0 }, { name: "Valorant", here: 0, nas: 6 }] },
  ];
  const status = {
    enabled: true, running: true, monitor: "Display 1 · 1920×1080", width: 1920, height: 1080, encoder: "av1",
    fps: 60, bufferedSeconds: 120, bufferSeconds: 120, restarts: 0, lastError: null,
    audio: ["Desktop: Headphones", "Mic (mono): USB Mic"], audioError: null, game: null, recording: false,
    recordingSeconds: 0, inRam: true, bufferMb: 410, engine: "native",
  };
  const pendingUpdate = new URLSearchParams(location.search).has("update");
  if (pendingUpdate) Object.assign(status, { recording: true, recordingSeconds: 151, game: "VALORANT" });
  if (new URLSearchParams(location.search).has("stopped")) Object.assign(status, { running: false, bufferedSeconds: 0, lastError: "The screen could not be captured: the monitor is off." });
  const listeners = new Map<string, number[]>();
  const mockMedal = {
    signedIn: false,
    stop: false,
    pendingCleared: false,
    have: new Set<string>(["m5"]),
    clips: [
      ["m1", "how did i pull this off | Clove ULT", "Valorant", 42, 0],
      ["m2", "reigning hell", "Overwatch 2", 11.35, 1],
      ["m3", "nice shots with kydae", "Valorant", 58, 1],
      ["m4", "oh oh oh damn shetshay", "Rainbow Six Siege", 24, 2],
      ["m5", "snipe + power ammo", "Destiny 2", 31, 0],
      ["m6", "", "Counter-Strike 2", 19, 1],
    ].map(([id, title, game, seconds, privacy], i) => ({
      id: id as string,
      title: title as string,
      game: game as string,
      created: Date.now() - (i + 1) * 86400000 * 37,
      seconds: seconds as number,
      privacy: privacy as number,
      width: 1920,
      height: 1080,
      thumb: "",
      have: false,
    })),
  };
  const callbacks = new Map<number, (e: unknown) => void>();
  let nextCb = 1;
  // Screenshot helpers (preview only): ?demo=studio opens the first clip (&game=League: that game's),
  // ?demo=settings-<tab> opens that Settings tab.
  const demo = new URLSearchParams(location.search).get("demo") ?? "";
  if (demo.startsWith("settings-")) {
    try {
      localStorage.setItem("rewind.settingsTab", demo.slice(9));
    } catch {
      /* fine */
    }
  }
  if (demo === "performance") settings.benchmarkMode = true;
  if (demo === "collections") Object.assign(settings, { collections: [40, 6].map((n, i) => ({ id: `c${i}`, name: ["Best aces", "Funny moments"][i], clips: clips.slice(i, i + n).map((c) => c.path.split("\\").pop()!.toLowerCase()) })) });
  if (demo) {
    setTimeout(() => {
      const send = (event: string, payload: unknown) =>
        (listeners.get(event) ?? []).forEach((id) => callbacks.get(id)?.({ event, id: 0, payload }));
      if (demo === "studio") send("open-in-studio", (clips.find((c) => c.folder.includes(new URLSearchParams(location.search).get("game") ?? "") && !c.path.endsWith(".mp3")) ?? clips[0]).path);
      if (demo.startsWith("settings-")) send("show-view", "settings");
      if (demo === "performance") send("show-view", "performance");
      if (demo === "montage" || demo === "stats" || demo === "sensitivity" || demo === "collections") send("show-view", demo);
      if (demo === "live") send("show-view", "live");
    }, 900);
  }  const emit = (event: string, payload: unknown = null) =>
    (listeners.get(event) ?? []).forEach((id) => callbacks.get(id)?.({ event, id: 0, payload }));
  const mockOverlap = clips.slice(0, 6).map((c) => c.path);
  const mockFrozen = new URLSearchParams(location.search).get("frozen");
  // mockSave() in the console: a clip saved with the hotkey.
  w.mockSave = () => {
    const path = `${settings.clipsDir}\\VALORANT\\VALORANT new ${Date.now()}.mkv`;
    clips = [{ path, name: path.split("\\").pop()!.replace(".mkv", ""), folder: "VALORANT", size: 90_000_000, modified: Date.now(), external: false, location: "local", onNas: false, source: "" }, ...clips];
    (listeners.get("clip-saved") ?? []).forEach((id) => callbacks.get(id)?.({ event: "clip-saved", id: 0, payload: path }));
  };
  // Like the real app: the buffer's status arrives every second.
  setInterval(() => {
    (listeners.get("engine-status") ?? []).forEach((id) => callbacks.get(id)?.({ event: "engine-status", id: 0, payload: { ...status } }));
    (listeners.get("stream-status") ?? []).forEach((id) => callbacks.get(id)?.({ event: "stream-status", id: 0, payload: streamPayload() }));
  }, 1000);

  let mockVisionReady = !new URLSearchParams(location.search).has("aiSetup");
  /** ?updating: an update downloading in uneven steps, then ready. */
let mockUpdating = false;
function mockUpdateDownload() {
  if (mockUpdating) return;
  mockUpdating = true;
  const total = 38_400_000;
  let got = 0;
  const send = (p: object) => (listeners.get("update-state") ?? []).forEach((id) => callbacks.get(id)?.({ event: "update-state", id: 0, payload: { current: pkg.version, version: "9.9.9", notes: null, error: null, total, ...p } }));
  const step = () => {
    got = Math.min(total, got + 2_000_000 + Math.random() * 6_000_000);
    send({ stage: "downloading", downloaded: got });
    if (got < total) setTimeout(step, 400 + Math.random() * 500);
    else setTimeout(() => send({ stage: "ready", downloaded: got }), 600);
  };
  setTimeout(step, 800);
}
let mockAiEpoch = 0;
  const mockAiProgress = (payload:unknown) => (listeners.get("montage-ai-progress")??[]).forEach(id=>callbacks.get(id)?.({event:"montage-ai-progress",id:0,payload}));
  const handlers: Record<string, (a: Record<string, unknown>) => unknown> = {
    get_settings: () => ({ ...settings }),
    set_settings: (a) => {
      Object.assign(settings, a.settings as object);
      // Like the real app: every open settings view hears about it.
      setTimeout(() => (listeners.get("settings-changed") ?? []).forEach((id) => callbacks.get(id)?.({ event: "settings-changed", id: 0, payload: { ...settings } })));
      return null;
    },
    get_status: () => status,
    // ?update in the URL: pretend an update is downloaded while a recording runs.
    get_update_state: () =>
      new URLSearchParams(location.search).has("updating")
        ? (mockUpdateDownload(), { current: pkg.version, stage: "downloading", version: "9.9.9", notes: null, error: null, downloaded: 0, total: 38_400_000 })
        : new URLSearchParams(location.search).has("updateBlocked")
        ? { current: pkg.version, stage: "error", version: "9.9.9", notes: null, blocked: true, error: "The update didn't install: Windows stopped its installer. Smart App Control (or another security setting) stops apps that aren't code-signed. In Windows Security, open App & browser control > Smart App Control settings; if it's On, turn it Off, then update again." }
        : pendingUpdate
        ? { current: "0.1.12", stage: "ready", version: "0.1.13", notes: "Sample release notes.", error: null }
        : { current: pkg.version, stage: "up-to-date", version: null, notes: null, error: null },
    "plugin:opener|open_url": () => null,
    get_nas_state: () =>
      settings.nasDir
        ? new URLSearchParams(location.search).has("connecting")
          ? { enabled: true, reachable: false, connecting: true, pending: 0, copying: null, copied: 0, lastError: null, lastSync: null, paused: false, totalFiles: 0, doneFiles: 0, totalBytes: 0, doneBytes: 0, pendingBytes: 0, checking: false, rate: 0, etaSecs: null, freeDone: 0, freeTotal: 0, freeing: false, stopped: false }
          : new URLSearchParams(location.search).has("freeing")
          ? { enabled: true, reachable: true, pending: 0, copying: "OBS/OBS 2026-07-19 04-09-26.mp4", copied: 0, lastError: null, lastSync: Date.now() - 20_000, paused: false, totalFiles: 0, doneFiles: 0, totalBytes: 0, doneBytes: 0, pendingBytes: 0, checking: true, rate: 0, etaSecs: null, freeDone: 119, freeTotal: 298, freeing: true, stopped: false }
          : { enabled: true, reachable: true, pending: new URLSearchParams(location.search).has("synced") ? 0 : 1, copying: null, copied: 3, lastError: null, lastSync: Date.now() - 20_000, paused: false, totalFiles: 0, doneFiles: 0, totalBytes: 0, doneBytes: 0, pendingBytes: 0, checking: false, rate: 0, etaSecs: null, freeDone: 0, freeTotal: 0, freeing: false, stopped: false,
              recent: [
                { at: Date.now() - 20_000, kind: "ok", text: "Copied 3 clips to the NAS" },
                { at: Date.now() - 9 * 60_000, kind: "info", text: "Game closed: syncing again" },
                { at: Date.now() - 52 * 60_000, kind: "info", text: "Paused while you play VALORANT", game: "VALORANT" },
                { at: Date.now() - 70 * 60_000, kind: "ok", text: "Sent your edit of VALORANT 2026-11-09 00-40-07.mkv to the NAS" },
                { at: Date.now() - 3 * 3600_000, kind: "bad", text: "Lost the connection to the NAS" },
                { at: Date.now() - 3.1 * 3600_000, kind: "ok", text: "Connected to the NAS" },
              ] }
        : { enabled: false, reachable: false, pending: 0, copying: null, copied: 0, lastError: null, lastSync: null, paused: false, totalFiles: 0, doneFiles: 0, totalBytes: 0, doneBytes: 0, pendingBytes: 0, checking: false, rate: 0, etaSecs: null, freeDone: 0, freeTotal: 0, freeing: false, stopped: false },
    sync_nas_now: () => null,
    find_game_in_folder: () => null,
    // ?smooth: a clip that needs a smooth-scrubbing copy (made in 2 s, with progress).
    smooth_copy: (a) =>
      // With picture (the player showed none: ?hevc and an undecodable preview-sample.mkv):
      // a playable copy, made in 2 s.
      new URLSearchParams(location.search).has("smooth") || a.picture
        ? new Promise((done) => {
            let pct = 0;
            const t = setInterval(() => {
              pct += 25;
              (listeners.get("scrub-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "scrub-progress", id: 0, payload: { path: a.path, pct } }));
              if (pct >= 100) {
                clearInterval(t);
                done(a.picture ? "/preview-sample.mp4" : "/preview-sample.mkv");
              }
            }, 500);
          })
        : null,
    timeline_frames: () => null,
    add_mix_tracks: () => ({ addedHere: 2, failedHere: [], nasStarted: true, nasError: null }),
    mix_tracks_status: () => ({ running: true, checked: 214, total: 597, added: 131, failed: 0, lastError: null, finishedAt: null }),
    stop_nas_sync: () => null,
    "plugin:dialog|open": () => "\\\\nas\\clips",
    nas_check: (a) => ({
      dir: a.dir, reachable: true, writable: true, clips: 412, clipBytes: 268e9, games: 9, otherFiles: 0, otherExamples: [],
      toCopy: 38, toCopyBytes: 21.4e9, knownLibrary: true, serverGuess: "http://nas:8420", onThisPc: false, warnings: [],
    }),
    nas_confirm: () => "mock",
    nas_sign_in: (a) => {
      if (!a.password && a.user !== "hindsight") throw "Wrong user name or password. On TrueNAS, the user needs \"SMB User\" ticked.";
      return [
        { name: "clips", comment: "Game clips", path: `\\\\${a.host}\\clips` },
        { name: "music", comment: "", path: `\\\\${a.host}\\music` },
        { name: "personal", comment: "", path: `\\\\${a.host}\\personal` },
      ];
    },
    nas_open_share: (a) => a.path,
    nas_saved_login: (a) => (a.host === "192.168.0.113" ? { host: a.host, user: "hindsight" } : null),
    nas_forget_login: () => null,
    nas_pair: (a) => {
      if (String(a.code).replace(/\s/g, "") !== "123456") throw "That code isn't right.";
      return "Paired with the NAS app (412 clips there).";
    },
    run_diagnostics: () => "C:\\Users\\you\\Downloads\\Hindsight diagnostics 2026-11-06 12-00-00.txt",
    // ?overlap: one clip inside another, two that share 16 s, and two that can't be joined.
    find_duplicates: () =>
      new URLSearchParams(location.search).has("overlap")
        ? [
            { kind: "overlap", paths: [mockOverlap[0], mockOverlap[1]], overlap: { lead: 8, lens: [42, 28], joins: true } },
            { kind: "overlap", paths: [mockOverlap[2], mockOverlap[3]], overlap: { lead: 19, lens: [35, 51], joins: true } },
            { kind: "overlap", paths: [mockOverlap[4], mockOverlap[5]], overlap: { lead: 50, lens: [111, 102], joins: false } },
          ].filter((s) => s.paths.every(Boolean))
        : new URLSearchParams(location.search).has("remux") && clips.length > 7
        ? [
            { kind: "remux", paths: [clips[0].path, clips[1].path] },
            { kind: "remux", paths: [clips[2].path, clips[3].path] },
            { kind: "remux", paths: [clips[4].path, clips[5].path] },
            { kind: "smaller", paths: [clips[6].path, clips[7].path] },
            ...(clips.length > 9 ? [{ kind: "lookalike", paths: [clips[8].path, clips[9].path] }] : []),
          ]
        : [],
    edited_clips: () => [],
    whole_saves: () => [],
    // ?trimmed: the first clip was already trimmed into the second (To trim and Cleanup).
    known_trim_matches: () => (new URLSearchParams(location.search).has("trimmed") && clips.length > 1 ? { [clips[0].path]: clips[1].path } : {}),
    match_trims: () => ({}),
    checks_state: () => {
      const q = new URLSearchParams(location.search);
      const s = checkRun.at ? Math.min(40, (Date.now() - checkRun.at) / 1000) : 0;
      const on = !!checkRun.at && s < 40;
      const at = (n: number, secs: number): [number, number] => [Math.min(n, Math.floor((s / secs) * n)), n];
      return {
        away: q.has("away"), paused: q.has("paused"), health: on, trims: on && s < 15, alike: on && s < 25,
        trimsAt: at(38, 15), alikeAt: at(214, 25),
        healthAt: { started: true, checked: at(2522, 40)[0], total: 2522, onNas: 0, damaged: 1, paused: false, running: true, waiting: !on },
      };
    },
    start_checks: () => void (checkRun.at = Date.now()),
    stop_checks: () => void (checkRun.at = 0),
    trim_start: () => 12,
    // ?frozen=1: the VALORANT clip froze (?frozen=waiting: you're in a match); mockSave() then saves its replay.
    frozen_clips: () => (mockFrozen ? clips.filter((c) => c.name === "1v3 clutch").map((c) => c.path.split("\\").pop()) : []),
    replay_match: async (a) => {
      await new Promise((r) => setTimeout(r, 700));
      if (mockFrozen === "waiting") throw "waiting";
      return String(a.replay).includes(" new ") ? { offset: 4.31, from: 2, to: 43 } : null;
    },
    // ?oddclip: the VALORANT ones were recorded with other settings.
    cant_combine: (a) => (location.search.includes("oddclip") ? (a.paths as string[]).slice(1).filter((p) => p.includes("VALORANT")) : []),
    combine_clips: async (a) => {
      for (const pct of [20, 55, 90]) {
        await new Promise((r) => setTimeout(r, 500));
        emit("edit-progress", { path: a.dated, pct });
      }
      const made = { ...clips.find((c) => c.path === a.dated)! };
      made.path = made.path.replace(/\.(\w+)$/, " (joined).$1");
      made.name += " (joined)";
      clips = [made, ...clips];
      setTimeout(() => emit("clips-changed"));
      return made.path;
    },
    join_overlap: async (a) => {
      await new Promise((r) => setTimeout(r, 900));
      const made = { ...clips.find((c) => c.path === a.first)! };
      made.path = made.path.replace(/\.(\w+)$/, " (joined).$1");
      made.name += " (joined)";
      clips = [made, ...clips];
      setTimeout(() => emit("clips-changed"));
      return made.path;
    },
    replay_combine: async (a) => {
      await new Promise((r) => setTimeout(r, 900));
      if (a.preview) return "C:\\preview.mkv";
      const made = { ...clips.find((c) => c.path === a.clip)! };
      made.path = made.path.replace(".mkv", " (fixed).mkv");
      made.name += " (fixed)";
      clips = [made, ...clips];
      setTimeout(() => emit("clips-changed"));
      return made.path;
    },
    system_accent: () => "#4cc2ff",
    hotkey_clashes: (a) =>
      String(a.key).toLowerCase() === "alt+f10" ? ["Alt+F10 is also the NVIDIA overlay's “save Instant Replay” hotkey by default, and the NVIDIA overlay is running: both may react."] : [],
    hotkey_test: (a) =>
      new Promise((r) => setTimeout(() => r(a.key === "F8" ? { result: "caught", apps: ["Medal"] } : { result: "works", apps: [] }), 1500)),
    hotkey_problems: () => ({ save: new URLSearchParams(location.search).has("taken") ? "Alt+F10 is already used by another app (often NVIDIA's overlay, Medal or another recorder). Pick a different one, or turn it off in that app." : null, record: null }),
    media_base: () => "", // no media server in the browser preview
    old_folders: () => [{ path: "C:\\Medal", label: "Medal", moved: 42, files: 3, bytes: 18_400_000 }],
    remove_old_folder: () => null,
    set_game_logo: () => null,
    // ?startup: the background jobs before their first round; ?nothingToSort: no unsorted clips.
    detect_status: () => ({ installed: true, downloading: null, lookedAt: 0, toLookAt: new URLSearchParams(location.search).has("nothingToSort") ? 0 : 53, error: null, started: !new URLSearchParams(location.search).has("startup"), waiting: false, ...(new URLSearchParams(location.search).has("nothingToSort") ? {} : { lookedAt: 51 }) }),
    game_suggestions: () =>
      clips.filter((c) => c.folder === "Hunt Showdown").slice(0, 5).map((c, i) => {
        const game = ["VALORANT", "Counter-Strike 2", "Rainbow Six Siege", "Apex Legends", "VALORANT"][i];
        const sure = i < 3;
        const choices: [string, number][] = sure ? [[game, 0.92 - i * 0.07]] : [[game, 0.52], ["Counter-Strike 2", 0.31], ["Overwatch 2", 0.17]];
        return { path: c.path, name: c.name, folder: i === 4 ? "Desktop" : "OBS", game, confidence: choices[0][1], likeness: 0.94, sure, choices };
      }),
    apply_game_sort: (a) => ({ moved: (a.picks as unknown[]).length, failed: [] }),
    rename_clip: async (a) => {
      const c = clips.find((x) => x.path === a.path);
      if (!c) throw "That clip isn't there anymore.";
      const ext = c.path.split(".").pop();
      const to = c.path.replace(/[^\\]+$/, `${a.name}.${ext}`);
      Object.assign(c, { path: to, name: a.name });
      await new Promise((r) => setTimeout(r, 300));
      return to;
    },
    preview_file_name: (a) => {
      const now = new Date();
      const p = (n: number) => String(n).padStart(2, "0");
      const h12 = now.getHours() % 12 || 12;
      const map: Record<string, string> = {
        "{game}": "Valorant", "{date}": `${now.getFullYear()}-${p(now.getMonth() + 1)}-${p(now.getDate())}`, "{time}": `${p(now.getHours())}-${p(now.getMinutes())}-${p(now.getSeconds())}`,
        "{date-us}": `${p(now.getMonth() + 1)}-${p(now.getDate())}-${now.getFullYear()}`, "{date-eu}": `${p(now.getDate())}-${p(now.getMonth() + 1)}-${now.getFullYear()}`,
        "{time12}": `${h12}-${p(now.getMinutes())}-${p(now.getSeconds())} ${now.getHours() < 12 ? "AM" : "PM"}`, "{month}": p(now.getMonth() + 1), "{day}": p(now.getDate()), "{pc}": "GAMING-PC",
      };
      let s = String(a.template || "{game} {date} {time}");
      for (const [k, v] of Object.entries(map)) s = s.split(k).join(v);
      return `${s}${a.pc ? " - GAMING-PC" : ""}.mkv`;
    },
    move_to_folder: async (a) => (await new Promise((r) => setTimeout(r, 600)), { moved: (a.paths as unknown[]).length, failed: [] }),
    dismiss_game_suggestions: () => null,
    // A game folder check: two of its clips look like Tarkov; a full scan finds a third.
    check_game_folder: (a) => {
      const mine = clips.filter((c) => c.folder === a.folder);
      const finds = mine.slice(0, 2).map((c, i) => ({ path: c.path, name: c.name, folder: c.folder, game: "Escape From Tarkov", confidence: 0.8, likeness: 0.93, sure: i === 0, choices: [["Escape From Tarkov", 0.8]] }));
      return { suggestions: finds, lookedAt: Math.max(0, mine.length - 3), clips: mine.length, desktopLike: 1, notGame: ["OBS", "Desktop"].includes(a.folder as string) };
    },
    scan_game_folder: async (a) => {
      const mine = clips.filter((c) => c.folder === a.folder);
      for (let i = 0; i <= 3; i++) {
        (listeners.get("folder-scan-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "folder-scan-progress", id: 0, payload: [i, 3] }));
        await new Promise((r) => setTimeout(r, 500));
      }
      const finds = mine.slice(0, 3).map((c, i) => ({ path: c.path, name: c.name, folder: c.folder, game: "Escape From Tarkov", confidence: 0.8, likeness: 0.93, sure: i !== 1, choices: [["Escape From Tarkov", 0.8]] }));
      return { suggestions: finds, lookedAt: mine.length, clips: mine.length, desktopLike: 1, notGame: ["OBS", "Desktop"].includes(a.folder as string) };
    },
    cancel_folder_scan: () => null,
    render_montage: async () => (await new Promise((r) => setTimeout(r, 1200)), "C:\\Users\\you\\Videos\\Hindsight\\Montages\\Montage 2026-11-06 12-00-00.mp4"),
    cancel_montage: () => null,
    montage_ai_ready: () => true,
    montage_vision_ready: () => mockVisionReady,
    cancel_montage_prompt: () => {mockAiEpoch++;return null;},
    // A whole-montage plan for the first game; localStorage.mockGameOpen = "1" acts as if a game is open.
    montage_prompt: async (a) => {
      if (localStorage.getItem("mockGameOpen") && !a.allowGame) throw new Error("A game is open. Running the AI now can lower your FPS for a minute or two.");
      await new Promise((r) => setTimeout(r, 900));
      const game = (a.games as string[])[0] ?? "All";
      return JSON.stringify({ game, when: "week", lengthSec: 60, order: "bestLast", beatCuts: "bar", transition: "crossfade", explanation: "One minute of this week's best " + game + " moments, cut on the beat. Slow motion isn't supported yet." });
    },
    setup_montage_vision: async () => {
      const epoch=++mockAiEpoch;
      for(let n=0;n<=10;n++){if(epoch!==mockAiEpoch)throw new Error("Setup stopped");mockAiProgress({stage:"Downloading model",completed:n*330000000,total:3300000000,unit:"bytes"});await new Promise(r=>setTimeout(r,500));}
      mockVisionReady=true;
    },
    montage_highlights: async (a) => {
      const epoch=++mockAiEpoch;await new Promise(r=>setTimeout(r,1200));if(epoch!==mockAiEpoch)throw new Error("Analysis stopped");
      return (a.pieces as {start:number;end:number}[]).map((p,index)=>({index,moment:p.start+(p.end-p.start)*.6,kind:"elimination",evidence:"Demo: center kill indicator"})).filter((_,i)=>i%2===0);
    },
    // A game's logo from public/icon-<key>.jpg or .png (local only, copied from the real
    // app's icon cache) when there is one. Vite answers a missing file with the page, so
    // only an image counts.
    game_icon: async (a) => {
      const key = String(a.name ?? "").toLowerCase().replace(/[^a-z0-9]/g, "");
      for (const ext of ["jpg", "png"]) {
        const url = `/icon-${key}.${ext}`;
        const r = await fetch(url, { method: "HEAD" }).catch(() => null);
        if (r?.ok && r.headers.get("content-type")?.startsWith("image/")) return url;
      }
      return null;
    },
    gpu_encoders: () => ({ gpu: "NVIDIA GeForce RTX 3070", encoder: "NVIDIA NVENC", native: true, supported: ["hevc", "h264"], auto: "hevc" }),
    // Uploads (preview only): pretend to prepare and upload, with progress events, then give a fake link.
    upload_clip: async (a) => {
      const path = a.path as string, host = (a.host as string) ?? settings.uploadHost;
      const send = (stage: string, sent = 0, total = 0, url: string | null = null) =>
        (listeners.get("upload-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "upload-progress", id: 0, payload: { path, host, stage, sent, total, url, error: null, sound: a.sound } }));
      send("preparing");
      await new Promise((r) => setTimeout(r, 600));
      for (let i = 1; i <= 5; i++) { send("uploading", i * 2e6, 1e7); await new Promise((r) => setTimeout(r, 250)); }
      // ?uploadfail: the first host tried fails, to see the error notice and its buttons.
      // ...unless it's Catbox and "If Catbox fails, upload to Litterbox instead" is on.
      if (new URLSearchParams(location.search).has("uploadfail") && host === "catbox" && settings.catboxFallback) {
        const up = { host: "litterbox", url: "https://litter.catbox.moe/preview.mp4", at: Date.now(), bytes: 1e7, expires: Date.now() + 72 * 3600e3 };
        (uploads[path] ??= []).push(up);
        (listeners.get("upload-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "upload-progress", id: 0, payload: { path, host: "litterbox", stage: "done", sent: 1e7, total: 1e7, url: up.url, error: null, warning: null, fellBack: "Catbox came back empty" } }));
        return up;
      }
      if (new URLSearchParams(location.search).has("uploadfail") && host === settings.uploadHost) {
        (listeners.get("upload-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "upload-progress", id: 0, payload: { path, host, stage: "error", sent: 0, total: 1e7, url: null, error: `${host[0].toUpperCase()}${host.slice(1)} is having trouble right now (error 500).` } }));
        throw new Error(`${host[0].toUpperCase()}${host.slice(1)} is having trouble right now (error 500).`);
      }
      const up = { host, url: "https://files.catbox.moe/preview.mp4", at: Date.now(), bytes: 1e7, expires: null };
      if (!a.sound) (uploads[path] ??= []).push(up);
      send("done", 1e7, 1e7, up.url);
      return up;
    },
    upload_history: () => uploads,
    clip_health: (a) => Object.fromEntries((a.paths as string[]).filter((p) => p.includes("Bayou")).map((p) => [p, { state: "damaged", damaged: [[0, 70]], best: [70, 180.2], duration: 180.2 }])),
    health_progress: () => ({ started: !new URLSearchParams(location.search).has("startup"), checked: 31, total: 49, onNas: 12, damaged: 1, paused: false, running: true, waiting: !checkRun.at }),
    rescue_clip: (a) => (a.path as string).replace(/\.(\w+)$/, " (rescued).$1"),
    heal_clip: async (a) => (await new Promise((r) => setTimeout(r, 900)), a.path as string),
    // A save that takes a few seconds, to try leaving the clip while it runs.
    cut_clip: async (a) => {
      for (let pct = 0; pct <= 90; pct += 22.5) {
        (listeners.get("edit-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "edit-progress", id: 0, payload: { path: a.path, pct } }));
        await new Promise((r) => setTimeout(r, 400));
      }
      const p = a.path as string;
      const pieces = a.pieces as [number, number][];
      return a.join ? [a.replace ? p : p.replace(/\.(\w+)$/, " (cut).$1")] : pieces.map((_, i) => p.replace(/\.(\w+)$/, ` (part ${i + 1}).$1`));
    },
    make_short: async (a) => {
      for (let pct = 0; pct <= 90; pct += 15) {
        (listeners.get("edit-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "edit-progress", id: 0, payload: { path: a.path, pct } }));
        await new Promise((r) => setTimeout(r, 350));
      }
      return (a.path as string).replace(/\.(\w+)$/, " (Short).mp4");
    },
    trim_clip: async (a) => {
      // A real quick trim of a 90 s cut on the NAS (measured): quiet while the
      // keyframes are read, then the sound step's reports, then putting it in place.
      const send = (pct: number) => (listeners.get("edit-progress") ?? []).forEach((id) => callbacks.get(id)?.({ event: "edit-progress", id: 0, payload: { path: a.path, pct } }));
      await new Promise((r) => setTimeout(r, 1500));
      for (const [ms, pct] of [[0, 9], [600, 11], [300, 29], [300, 41], [200, 51], [300, 62], [300, 70], [300, 81], [300, 90]]) {
        await new Promise((r) => setTimeout(r, ms));
        send(pct);
      }
      await new Promise((r) => setTimeout(r, 700));
      return a.replace ? (a.path as string) : (a.path as string).replace(/\.(\w+)$/, " (edit).$1");
    },
    export_audio: (a) => {
      const path = (a.path as string).replace(/\.(\w+)$/, " (audio).mp3");
      const folder = path.split("\\").slice(-2)[0];
      audios = [{ path, name: path.split("\\").pop()!.replace(/\.mp3$/, ""), folder, size: 1.4 * 1048576, modified: Date.now(), external: false, location: "local", onNas: false, source: "" }, ...audios.filter((x) => x.path !== path)];
      setTimeout(() => emit("clips-changed"));
      return path;
    },
    list_audio: () => audios.map((x) => ({ ...x })),
    // "Mirage AWP flick" was saved soon after "1v3 clutch": only what was new.
    safe_start: () => false,
    read_theme: () => ":root { --accent: #ff4d8d; }",
    export_theme: () => null,
    clip_continues: () => ({ "mirage awp flick.mkv": "1v3 clutch.mkv", "team-up ult.mkv": "portal play.mkv" }),
    copy_text: () => null,
    set_secret: (a) => { secrets[a.name as string] = !!a.value; return null; },
    check_sharing: () => [["catbox", [{ host: "catbox.moe", state: "ok" }, { host: "files.catbox.moe", state: "blocked" }]], ["litterbox", [{ host: "litter.catbox.moe", state: "ok" }]], ["discord", [{ host: "discord.com", state: "ok" }]], ["streamable", [{ host: "streamable.com", state: "ok" }]]],
    secrets_set: () => ({ discordWebhook: !!secrets.discord_webhook, streamablePassword: !!secrets.streamable_password, streamKey: !!secrets.stream_key, henrikKey: !!secrets.henrik_key, twitch: !!secrets.twitch_tokens }),
    // Streamers: every Valorant clip's match had tarik (you killed him 14 s in) and kyedae on your team.
    // Siege: one same-name, one without TTV, one guess (until "not them"), and three you can link.
    streamer_link: (a) => {
      if (a.login) mockLinks[a.player as string] = String(a.login).toLowerCase();
      else delete mockLinks[a.player as string];
      return null;
    },
    streamer_dismiss: (a) => {
      mockDismissed.add(`${a.player}|${a.login}`);
      return null;
    },
    streamer_links: () => ({ ...mockLinks }),
    // Each agent's icon from public/agent-<game>-<name>.png (local only, copied from the
    // real app's cache) when there is one, else a stand-in. Vite answers a missing file
    // with the page, so only an image counts.
    agent_icons: async (a) =>
      Object.fromEntries(
        await Promise.all(
          (a.names as string[]).map(async (n, i) => {
            const url = `/agent-${a.game}-${n.toLowerCase().replace(/[^a-z0-9]/g, "")}.png`;
            const r = await fetch(url, { method: "HEAD" }).catch(() => null);
            if (r?.ok && r.headers.get("content-type")?.startsWith("image/")) return [n, url];
            return [n, `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><circle cx="10" cy="10" r="8" fill="${a.game === "siege" ? "black" : `hsl(${i * 47} 70% 60%)`}"/></svg>`)}`];
          }),
        ),
      ),
    // ?parts: combined from 20 s and 25 s recorded four minutes apart.
    clip_end: () => (new URLSearchParams(location.search).has("parts") ? [null, null, [[Date.now() - 300_000, 20], [Date.now() - 40_000, 25]]] : [0, null, []]),
    deadlock_for_clip: async (a) => {
      await new Promise((r) => setTimeout(r, a.network ? 700 : 50));
      const rows: [string, number[], number][] = [["Haze", [10, 1, 5], 23885], ["Seven", [6, 3, 8], 20310], ["Lash", [5, 3, 9], 18120], ["Abrams", [4, 5, 7], 17240], ["Kelvin", [3, 4, 11], 15020], ["Dynamo", [2, 4, 14], 14090],
        ["Infernus", [6, 5, 4], 19010], ["Wraith", [4, 4, 5], 17480], ["Vindicta", [5, 6, 3], 16790], ["Bebop", [3, 5, 6], 13930], ["Mo & Krill", [1, 5, 5], 12600], ["Paradox", [1, 5, 6], 12280]];
      return {
        matchId: "deadlock:1", map: "", streamers: [], others: 0, twitchNeeded: false, unfound: [], score: null, moments: [], won: true, lengthS: 1680, began: 0,
        gold: [[0, 0], [180, -400], [360, -1900], [540, 800], [720, 3100], [900, 4000], [1200, 8200], [1500, 13900], [1680, 16575]],
        lobby: rows.map(([agent, kda, souls], i) => ({ player: `deadlock:${i + 1}`, name: agent, tag: "", agent, ally: i < 6, me: i === 0, kda, souls, level: 24 - (i % 6), denies: 9 - (i % 6) })),
      };
    },
    streamers_for_clip: async (a) => {
      await new Promise((r) => setTimeout(r, a.network ? 700 : 50));
      if (a.league) {
        const p = (name: string, tag: string, agent: string, ally: boolean, kda: number[], me = false) => ({ level: 9 + ((kda[0] + kda[2]) % 6), vision: 8 + kda[2] * 2, cs: 60 + kda[0] * 17, items: [1055, 3006, 3031, 3094, 3036, 3340].slice(0, 2 + (kda[0] % 5)), player: `league:${name.toLowerCase()}#${tag.toLowerCase()}`, name, tag, agent, ally, me, kda });
        const lobby = [
          p("You", "EUW", "Jinx", true, [8, 2, 6], true),
          p("Thebausffs", "EUW", "Olaf", true, [3, 9, 2]),
          p("rift walker", "123", "Thresh", true, [1, 3, 14]),
          p("Mid Diff", "EUW", "Orianna", true, [6, 1, 9]),
          p("toplane", "EUW", "Darius", true, [3, 4, 2]),
          p("Caedrel", "EUW", "Ahri", false, [5, 4, 3]),
          p("xX gank Xx", "EUW", "Lee Sin", false, [4, 6, 4]),
          p("Kai'Sa main", "EUW", "Kai'Sa", false, [3, 5, 2]),
          p("shield bot", "EUW", "Lulu", false, [0, 4, 7]),
          p("Wukong OTP", "EUW", "Wukong", false, [2, 3, 1]),
        ];
        const hit = (l: (typeof lobby)[number], login: string, killAt: number | null, youKilled: boolean) => ({ name: l.name, agent: l.agent, ally: l.ally, login, display: login === "caedrel" ? "Caedrel" : "ThebausffsTV", vod: "https://www.twitch.tv/videos/3?t=1h12m40s", killAt, youKilled, how: login === "caedrel" ? "same" : "likely", player: l.player });
        const streamers = [hit(lobby[5], "caedrel", 12, true), hit(lobby[1], "thebausffs", null, false), { ...hit(lobby[3], "sneakylol", 31, false), display: "Sneaky", how: "same", vod: "https://kick.com/sneakylol/videos/01a2?t=4352", platform: "kick" }].filter((s) => !mockDismissed.has(`${s.player}|${s.login}`));
        const unfound = lobby.filter((l) => !l.me && !streamers.some((s) => s.player === l.player)).map((l) => ({ player: l.player, name: l.name, agent: l.agent, ally: l.ally }));
        return { matchId: "league:1", map: "Summoner's Rift", others: unfound.length, twitchNeeded: !secrets.twitch_tokens, streamers: secrets.twitch_tokens ? streamers : [], unfound, lobby, score: null, moments: [{ at: 12, kill: true, name: "Caedrel", agent: "Ahri" }, { at: 21.5, kill: true, name: "Kai'Sa main", agent: "Kai'Sa" }, { at: 33, kill: false, name: "xX gank Xx", agent: "Lee Sin" }], gold: Array.from({ length: 60 }, (_, i) => [i * 30 - 1200, Math.round(Math.sin(i / 7) * 1800 + i * 45 - 900)]), began: -1230 };
      }
      if (!secrets.twitch_tokens && !a.siege)
        return {
          matchId: "m1",
          map: "Ascent",
          streamers: [],
          others: 9,
          twitchNeeded: true,
          unfound: [],
          score: [13, 9],
          lobby: [
            { player: "valorant:me#na1", name: "Me", tag: "NA1", agent: "Jett", ally: true, me: true, kda: [21, 12, 4] },
            { player: "valorant:tarik#na1", name: "tarik", tag: "NA1", agent: "Jett", ally: false, me: false, kda: [19, 15, 3] },
          ],
        };
      if (a.siege) {
        const hit = (name: string, login: string, how: string, ally: boolean, agent: string) => ({ name, agent, ally, login, display: login, vod: "https://www.twitch.tv/videos/3?t=1h42m10s", killAt: null, youKilled: false, how, player: `siege:${name.toLowerCase()}#` });
        const all = [
          { name: "KingGeorge", agent: "Thermite", ally: true, login: "kinggeorge", how: "same" },
          { name: "pixel_ttv", agent: "Ash", ally: false, login: "pixel", how: "stripped" },
          { name: "snowy.R6", agent: "Jäger", ally: false, login: "snowyr6plays", how: "likely" },
          { name: "BravoSix", agent: "Sledge", ally: true, login: "", how: "" },
          { name: "mxlx-12", agent: "Mira", ally: false, login: "", how: "" },
          { name: "rattt", agent: "Smoke", ally: false, login: "", how: "" },
        ];
        const streamers = [];
        const unfound = [];
        for (const p of all) {
          const key = `siege:${p.name.toLowerCase()}#`;
          if (mockLinks[key]) streamers.push(hit(p.name, mockLinks[key], "linked", p.ally, p.agent));
          else if (p.login && !mockDismissed.has(`${key}|${p.login}`)) streamers.push(hit(p.name, p.login, p.how, p.ally, p.agent));
          else unfound.push({ player: key, name: p.name, agent: p.agent, ally: p.ally });
        }
        const lobby = [{ player: "siege:you#", name: "You", tag: "", agent: "Thermite", ally: true, me: true, kda: null }].concat(
          all.map((p) => ({ player: `siege:${p.name.toLowerCase()}#`, name: p.name, tag: "", agent: p.agent, ally: p.ally, me: false, kda: null })),
          [{ player: "siege:kenji#", name: "Kenji", tag: "", agent: "Valkyrie", ally: false, me: false, kda: null }, { player: "siege:oreo#", name: "oreo", tag: "", agent: "Hibana", ally: true, me: false, kda: null }, { player: "siege:hidden.guy#", name: "Hidden.Guy", tag: "", agent: "Ash", ally: true, me: false, kda: null }],
        );
        // Eight rounds: a pick for each, who died when, and kills and deaths.
        const OPS = ["Thermite", "Ash", "Sledge", "Jäger", "Doc", "Azami", "Kali", "Glaz", "Zofia", "Wamai"];
        const withRounds = lobby.map((l, n) => ({
          ...l,
          ops: Array.from({ length: 8 }, (_, r) => (n === 3 && r === 0 ? "" : r === 7 ? l.agent : OPS[(n + r * 3) % OPS.length])),
          died: Array.from({ length: 8 }, (_, r) => (n + r) % 3 === 0),
          kd: [9 - (n % 7), 3 + (n % 5)],
          hs: 30 + n * 4,
          firsts: n % 4,
        }));
        const rounds = [true, false, true, false, false, true, false, false].map((won, i) => ({ won, overtime: i >= 6 }));
        return { matchId: "siege:Match-1", map: "", others: 3 + unfound.length, twitchNeeded: false, streamers, unfound, lobby: withRounds, score: [3, 5], rounds, round: 6, moments: [{ at: 9, kill: true, name: "mxlx-12", agent: "Mira" }, { at: 27.4, kill: false, name: "pixel_ttv", agent: "Ash" }] };
      }
      return {
        moments: [{ at: 7.2, kill: true, name: "pixel", agent: "Raze" }, { at: 14, kill: true, name: "tarik", agent: "Jett" }, { at: 16.1, kill: true, name: "snowy", agent: "Clove" }, { at: 31, kill: false, name: "rattt", agent: "Cypher" }],
        rounds: Array.from({ length: 22 }, (_, i) => ({ won: [0, 2, 3, 6, 7, 8, 11, 13, 14, 16, 18, 20, 21].includes(i), overtime: false })),
        round: 17,
        matchId: "m1",
        map: "Ascent",
        others: 7,
        twitchNeeded: false,
        unfound: [],
        score: [13, 9],
        lobby: [
          { player: "valorant:me#na1", name: "Me", tag: "NA1", agent: "Jett", ally: true, me: true, kda: [21, 12, 4], acs: 298, hs: 31, firsts: 4 },
          { player: "valorant:kyedae#na1", name: "kyedae", tag: "NA1", agent: "Sage", ally: true, me: false, kda: [9, 14, 11], acs: 152, hs: 18 },
          { player: "valorant:sleepyfox#euw", name: "sleepyfox", tag: "EUW", agent: "Omen", ally: true, me: false, kda: [14, 15, 6], acs: 201, hs: 24 },
          { player: "valorant:dr4ke#0001", name: "dr4ke", tag: "0001", agent: "Killjoy", ally: true, me: false, kda: [12, 14, 3], acs: 176, hs: 22 },
          { player: "valorant:mxlx#na1", name: "mxlx", tag: "NA1", agent: "Sova", ally: true, me: false, kda: [9, 16, 11], acs: 160, hs: 16 },
          { player: "valorant:tarik#na1", name: "tarik", tag: "NA1", agent: "Jett", ally: false, me: false, kda: [19, 15, 3], acs: 262, hs: 27 },
          { player: "valorant:pixel#ttv", name: "pixel", tag: "TTV", agent: "Raze", ally: false, me: false, kda: [18, 13, 2], acs: 240, hs: 25 },
          { player: "valorant:rattt#0420", name: "rattt", tag: "0420", agent: "Cypher", ally: false, me: false, kda: [10, 14, 5], acs: 171, hs: 19 },
          { player: "valorant:bravosix#r6", name: "BravoSix", tag: "R6", agent: "Fade", ally: false, me: false, kda: [8, 15, 9], acs: 150, hs: 17 },
          { player: "valorant:snowy#eu1", name: "snowy", tag: "EU1", agent: "Clove", ally: false, me: false, kda: [6, 17, 7], acs: 118, hs: 14 },
        ],
        streamers: [
          { name: "tarik", agent: "Jett", ally: false, login: "tarik", display: "tarik", vod: "https://www.twitch.tv/videos/1?t=1h10m14s", killAt: 14, youKilled: true, how: "same", player: "valorant:tarik#na1" },
          { name: "kyedae", agent: "Sage", ally: true, login: "kyedae", display: "Kyedae", vod: "https://www.twitch.tv/videos/2?t=0h40m0s", killAt: null, youKilled: false, how: location.search.includes("unlikely") ? "unlikely" : "same", player: "valorant:kyedae#na1" },
          { name: "snowy", agent: "Clove", ally: false, login: "snowyone0", display: "snowyone0", vod: "https://www.twitch.tv/videos/4?t=0h20m0s", killAt: null, youKilled: false, how: "possible", player: "valorant:snowy#eu1", others: [{ login: "snowy_gg", display: "snowy_gg", how: "possible", vod: "https://www.twitch.tv/videos/5?t=0h21m0s" }, { login: "snowyking", display: "SnowyKing", how: "possible", vod: "https://www.twitch.tv/videos/6?t=0h22m0s" }] },
        ].map((s) => (mockLinks[s.player] ? { ...s, login: mockLinks[s.player], display: mockLinks[s.player], how: "linked", others: [] } : s)).filter((s) => !mockDismissed.has(`${s.player}|${s.login}`)),
      };
    },
    // Your last three weeks: a match an hour on most days, the first two with your newest clips.
    valorant_stats: () =>
      Array.from({ length: 180 }, (_, i) => {
        const near = clips.filter((c) => c.folder.toLowerCase() === "valorant" && c.path.endsWith(".mkv")).sort((a, b) => b.modified - a.modified)[i < 2 ? i * 3 : 9999];
        const day = Math.floor(i / 10);
        const startedMs = near ? near.modified - (i ? 900_000 : 30_000_000) : new Date().setHours(22 - (i % 10), 10, 0, 0) - (day + Math.floor(day / 4)) * 86_400_000;
        const won = (i * 7) % 5 < 3 ? 5 : i % 5;
        return { id: `v${i}`, owner: "you#na1", startedMs, endedMs: startedMs + (i ? 1_500_000 : 31_000_000), map: ["Bind", "Ascent", "Lotus", "Abyss", "Summit", "Pearl"][(i * 5) % 6], mode: i < 40 ? (i % 6 ? "Swiftplay" : "Competitive") : "", agent: ["Reyna", "Clove", "Jett", "Sage", "Sova"][(i * 3) % 5], kda: [6 + ((i * 5) % 9), 3 + (i % 6), i % 4], hs: 30 + ((i * 7) % 30), score: 2600, won, lost: won === 5 ? i % 5 : 5 };
      }),
    match_stats: (a) =>
      Array.from({ length: ({ siege: 37, league: 70, cs2: 24, tft: 31 } as Record<string, number>)[a.game as string] }, (_, i) => {
        const siege = a.game === "siege";
        const startedMs = new Date().setHours(21 - (i % 5) * 2, 20, 0, 0) - (Math.floor(i / 5) + 1) * 86_400_000;
        const won = (i * 7) % 5 < 3 ? 4 : i % 4;
        const base = { id: `${a.game}${i}`, startedMs, endedMs: startedMs + 1_800_000, mode: "" };
        if (a.game === "tft") {
          const place = 1 + ((i * 5) % 8);
          const agents = ["Lee Sin", "Dr Mundo", "Janna", "Miss Fortune", "Xayah", "Alune", "Leona", "Wukong"].slice(i % 3, (i % 3) + 4 + (i % 3));
          return { ...base, mode: i % 4 ? "Ranked" : "Normal", map: "", agent: agents[0], agents, kda: [], hs: null, place, won: place <= 4 ? 1 : 0, lost: place <= 4 ? 0 : 1 };
        }
        if (a.game === "cs2") return { ...base, mode: i % 6 ? "Competitive" : "Wingman", map: ["Mirage", "Dust II", "Inferno", "Ancient"][(i * 3) % 4], agent: "", agents: [], kda: [12 + (i % 11), 9 + (i % 7), 2 + (i % 5)], hs: null, won: i % 5 < 3 ? 13 : 5 + (i % 7), lost: i % 5 < 3 ? 4 + (i % 8) : 13 };
        if (!siege) return { ...base, map: i % 9 ? "Summoner's Rift" : "Howling Abyss", agent: ["Jinx", "Ahri", "Lee Sin", "Thresh", "Garen"][(i * 3) % 5], kda: [3 + (i % 9), 2 + (i % 6), 4 + (i % 8)], hs: null, cs: i < 21 ? 120 + ((i * 17) % 90) : null, won: i < 6 ? i % 2 : null, lost: i < 6 ? 1 - (i % 2) : null };
        const agents = ["Ash", "Jäger", "Thermite", "Mira", "Sledge", "Bandit"].slice(i % 4, (i % 4) + 1 + (i % 3));
        return { ...base, map: ["Outback", "Bank", "Kafe Dostoyevsky", "Lair", ""][(i * 3) % 5], agent: agents[0], agents, kda: [2 + (i % 7), 1 + (i % 5)], hs: 30 + ((i * 7) % 40), won, lost: won === 4 ? i % 4 : 4, unfinished: i % 12 === 5 };
      }),
    // Every third match only has your own numbers left.
    match_board: (a) => {
      const n = Number(String(a.id).replace(/\D/g, ""));
      if (a.game === "cs2" || a.game === "tft" || n % 3 === 2) return null;
      return handlers.streamers_for_clip({ network: false, siege: a.game === "siege", league: a.game === "league" });
    },
    streamer_badges: (a) => {
      const out: Record<string, string[]> = {};
      (a.clips as [string, number, number][]).forEach(([p], i) => {
        if (i % 3 === 0) out[p] = ["tarik"];
        else if (i % 3 === 1) out[p] = ["tarik", "Kyedae"];
      });
      return out;
    },
    siege_replays: async () => {
      await new Promise((r) => setTimeout(r, 300));
      return { folder: "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Tom Clancy's Rainbow Six Siege\\MatchReplay", matches: 2 };
    },
    league_games: async () => 12,
    streamers_refresh: async () => {
      await new Promise((r) => setTimeout(r, 300));
      return null;
    },
    twitch_sign_in: () => ({ code: "ABCD-1234", url: "https://www.twitch.tv/activate", interval: 2 }),
    discord_window: () => null,
    medal_sign_in: () => {
      setTimeout(() => (mockMedal.signedIn = true), 3000);
      return null;
    },
    medal_account: () => (mockMedal.signedIn ? { userId: "178182818", name: "shetshay" } : null),
    medal_sign_out: () => {
      mockMedal.signedIn = false;
      return null;
    },
    medal_clips: async () => {
      await new Promise((r) => setTimeout(r, 500));
      if (!mockMedal.signedIn) throw "Sign in to Medal first.";
      return mockMedal.clips.map((c) => ({ ...c, have: mockMedal.have.has(c.id) }));
    },
    medal_import: (a: Record<string, unknown>) => {
      const ids = a.ids as string[];
      const send = (payload: unknown) => (listeners.get("medal-import") ?? []).forEach((id) => callbacks.get(id)?.({ event: "medal-import", id: 0, payload }));
      let i = 0;
      mockMedal.stop = false;
      // Like the real import: once it runs, nothing is left to resume.
      mockMedal.pendingCleared = true;
      const step = () => {
        const c = mockMedal.clips.find((x) => x.id === ids[i]);
        if (mockMedal.stop || i >= ids.length) {
          send({ done: i, total: ids.length, current: "", imported: i, failed: [], finished: true, stopped: mockMedal.stop, doneIds: ids.slice(0, i) });
          return;
        }
        send({ done: i, total: ids.length, current: c?.title || c?.game || "", imported: i, failed: [], finished: false, stopped: false, doneIds: ids.slice(0, i) });
        setTimeout(() => {
          mockMedal.have.add(ids[i]);
          i++;
          emit("clips-changed");
          step();
        }, 900);
      };
      step();
      return null;
    },
    medal_stop: () => {
      mockMedal.stop = true;
      return null;
    },
    // ?medalPending: an import that was cut short, with 3 clips to go.
    medal_pending: () => (new URLSearchParams(location.search).has("medalPending") && !mockMedal.pendingCleared ? ["m1", "m2", "m3"] : []),
    medal_clear_pending: () => {
      mockMedal.pendingCleared = true;
      return null;
    },
    discord_presence_available: () => true,
    twitch_sign_in_poll: () => {
      secrets.twitch_tokens = true;
      return "done";
    },
    stream_status: () => streamPayload(),
    stream_start: () => {
      if (!settings.streamReady) throw "Set up streaming first: pick where to stream and paste your stream key.";
      Object.assign(mockStream, { state: "connecting", started: Date.now(), dropped: 0, reconnects: 0 });
      setTimeout(() => mockStream.state === "connecting" && (mockStream.state = "live"), 1500);
      return null;
    },
    stream_stop: () => {
      mockStream.state = "off";
      return null;
    },
    stream_set_mic: (a) => {
      mockStream.mic = !!a.on;
      if (a.on && !settings.micEnabled) settings.micEnabled = true;
      return null;
    },
    stream_test: async (a) => {
      await new Promise((r) => setTimeout(r, a.platform === "twitch" ? 2500 : 900));
      const kbps = a.kbps as number;
      if (a.platform === "custom" && !String(a.server).startsWith("rtmp")) return { ok: false, server: "", ms: 0, keyChecked: false, uploadKbps: null, message: "The server address has to start with rtmp:// or rtmps://" };
      return a.platform === "twitch" && (a.key || secrets.stream_key)
        ? { ok: true, server: "live.twitch.tv", ms: 23, keyChecked: true, uploadKbps: kbps, message: `Connected in 23 ms. Your key works and your upload kept up with ${(kbps / 1000).toFixed(1)} Mbps.` }
        : { ok: true, server: "a.rtmps.youtube.com", ms: 31, keyChecked: false, uploadKbps: null, message: "a.rtmps.youtube.com answered in 31 ms (secure connection). The key is checked when you go live." };
    },
    siege_aim: () => ({ sens: 26, multiplier: 0.00223, scopes: [48, 98, 100, 83, 103, 87, 94, 94, 94] }),
    clipboard_text: () => "live_123456789_aBcDeFgHiJkLmNoPqRsTuV",
    plan_move_into_rewind: () => ({
      label: "Medal", count: 42, bytes: 3.2e9, otherDrive: false,
      folders: [["VALORANT", 30], ["Tom Clancys Rainbow Six Siege", 12]],
      examples: [["Valorant_20261028_213344.mp4", "VALORANT\\VALORANT 2026-10-28 21-33-44.mp4"]],
    }),
    // Runs "in the background": move-status every 300 ms, pausing a moment like a game started.
    move_into_rewind: () =>
      new Promise((done) => {
        const send = (p: Record<string, unknown>) =>
          (listeners.get("move-status") ?? []).forEach((id) => callbacks.get(id)?.({ event: "move-status", id: 0, payload: { verb: "Moving", label: "Recordings, Clips", total: 42, stopping: false, finished: null, paused: false, ...p } }));
        let i = 0;
        const t = setInterval(() => {
          i += 3;
          if (i >= 42) {
            clearInterval(t);
            send({ running: false, done: 42, finished: "Moved 42 clips into Hindsight" });
            done({ moved: 42, failed: [], stopped: 0 });
          } else send({ running: true, done: i, paused: i > 15 && i < 24 });
        }, 300);
      }),
    move_status: () => null,
    stop_move: () => null,
    last_move: () => null,
    find_clip_folders: async () => {
      await new Promise((r) => setTimeout(r, 900));
      return [
        { path: "E:\\Old PC\\Medal", label: "Medal", drive: "E:", clips: 214, bytes: 61.4e9, shown: false },
        { path: "E:\\recording", label: "recording", drive: "E:", clips: 37, bytes: 18.9e9, shown: false },
        { path: "D:\\Videos\\Captures", label: "Captures", drive: "D:", clips: 12, bytes: 2.1e9, shown: true },
      ];
    },
    plan_import: (a) => ({
      label: (a.path as string).split("\\").pop(), count: 37, bytes: 18.9e9, otherDrive: true, copy: !!a.copy,
      folders: [["VALORANT", 20], ["recording", 17]],
      examples: [["2024-01-01 10-00-00.mkv", "recording\\recording 2024-01-01 10-00-00.mkv"]],
    }),
    import_folder: async () => (await new Promise((r) => setTimeout(r, 900)), { moved: 37, failed: [] }),
    remux_mp4: async (a) => (await new Promise((r) => setTimeout(r, 900)), (a.path as string).replace(/\.\w+$/, ".mp4")),
    export_h264: async (a) => (await new Promise((r) => setTimeout(r, 900)), (a.path as string).replace(/\.\w+$/, a.replace ? ".mp4" : " (H.264).mp4")),
    shrink_clip: async (a) => (await new Promise((r) => setTimeout(r, 900)), (a.path as string).replace(/\.\w+$/, ".mp4")),
    similar_game_folders: () => similar.filter((g) => !settings.similarDismissed.includes(g.key)),
    merge_game_folders: async (a) => {
      await new Promise((r) => setTimeout(r, 700));
      similar = similar.filter((g) => g.key !== a.key);
      settings.folderNames[a.key as string] = a.target as string;
      (listeners.get("clips-changed") ?? []).forEach((id) => callbacks.get(id)?.({ event: "clips-changed", id: 0, payload: null }));
      return { moved: 27, failed: [] };
    },
    keep_folders_separate: (a) => {
      if (a.key) settings.similarDismissed.push(a.key as string);
      else settings.similarDismissed = [];
      (listeners.get("settings-changed") ?? []).forEach((id) => callbacks.get(id)?.({ event: "settings-changed", id: 0, payload: settings }));
      return null;
    },
    undo_last_move: () => ({ moved: 42, failed: [] }),
    recorder_clip_folders: () => [
      { label: "Medal", path: "C:\\Medal", exists: true },
      { label: "OBS", path: "C:\\Users\\you\\Videos\\OBS", exists: true },
      { label: "NVIDIA", path: "C:\\Users\\you\\Videos\\NVIDIA", exists: false },
    ],
    hold_updates: () => {},
    fit_flyout: (a) => void ((window as unknown as { fit: unknown }).fit = a.ratio),
    take_intro: () => new URLSearchParams(location.search).has("intro"),
    install_update: () => {
      throw "Preview mode: nothing to install.";
    },
    show_update_installer: () => {
      (window as unknown as { __shownInstaller?: number }).__shownInstaller = ((window as unknown as { __shownInstaller?: number }).__shownInstaller ?? 0) + 1;
      return null;
    },
    // ?auto: auto clips on, with a few waiting.
    auto_clips: () => autos.map((c) => ({ ...c })),
    keep_auto_clip: (a) => {
      const c = autos.find((x) => x.path === a.path);
      if (!c) throw "That clip isn't waiting in Auto clips any more.";
      autos = autos.filter((x) => x !== c);
      const path = c.path.replace(".hindsight-auto", c.folder);
      clips = [{ path, name: path.split("\\").pop()!.replace(".mkv", ""), folder: c.folder, size: c.size, modified: c.savedMs, external: false, location: "local", onNas: false, source: "" }, ...clips];
      setTimeout(() => emit("clips-changed"));
      return path;
    },
    delete_auto_clips: (a) => {
      const paths = a.paths as string[];
      autoBin.push(...autos.filter((c) => paths.includes(c.path)));
      autos = autos.filter((c) => !paths.includes(c.path));
      return { deleted: paths, failed: [] };
    },
    list_clips: () => clips.map((c) => ({ ...c })), // fresh objects, like the real app
    // Two screens like a common setup: the main one, and a bigger one to its right.
    list_monitors: () => [
      { index: 0, name: "\\\\.\\DISPLAY1", id: "mock-1", friendly: "ROG PG248QP", x: 0, y: 0, width: 1920, height: 1080, primary: true },
      { index: 1, name: "\\\\.\\DISPLAY2", id: "mock-2", x: 1920, y: 0, width: 2560, height: 1440, primary: false },
    ],
    hover_play: () => settings.hoverPlay !== false && !q.has("ingame"),
    screen_preview: () => fetch("/thumb-cs2a.jpg").then((r) => r.arrayBuffer()),
    // A made-up screen: a colour that drifts, so the preview can be seen updating (and which screen it is).
    capture_windows: () => [{ id: { handle: 1, pid: 42 }, title: "Sample app window" }],
    capture_window: () => null,
    select_capture_window: () => undefined,
    // Live's preview: a game frame (public/thumb-cs2b.jpg, local only) when there is one.
    screen_frame: async (a) => {
      if (q.has("ingame") && settings.pausePreviewInGame && !a.force) throw "game:League of Legends";
      if (a.live) {
        const pic = await liveFrame();
        if (pic) return pic.slice(0);
      }
      const w = 320;
      const h = 180;
      const out = new Uint8Array(8 + w * h * 4);
      new DataView(out.buffer).setUint32(0, w, true);
      new DataView(out.buffer).setUint32(4, h, true);
      const t = performance.now() / 20;
      const two = String(a.name ?? "").includes("2");
      for (let i = 0; i < w * h; i++) {
        const x = i % w;
        out[8 + i * 4] = (x + t) % 255;
        out[8 + i * 4 + 1] = two ? 40 : 160;
        out[8 + i * 4 + 2] = two ? 200 : 60;
        out[8 + i * 4 + 3] = 255;
      }
      return out.buffer;
    },
    camera_note: () => null,
    // ?kills: every clip is a kept auto clip with three kills.
    preview_save_sound: () => null,
    save_sound_peaks: () => [6.4, Array.from({ length: 240 }, (_, i) => Math.min(1, 0.15 + Math.abs(Math.sin(i * 0.11) * Math.cos(i * 0.031)) + (i > 50 && i < 110 ? 0.3 : 0)))],
    preview_save_sound_part: () => null,
    add_save_sound: (a) => {
      const n = String(a.path).split(/[\\/]/).pop()!.replace(/\.[^.]+$/, "");
      mockOwnSounds.push([`custom:${n}`, n]);
      return `custom:${n}`;
    },
    own_save_sounds: () => mockOwnSounds,
    remove_save_sound: (a) => {
      mockOwnSounds = mockOwnSounds.filter(([k]) => k !== a.kind);
      return null;
    },
    // ?kills=3,8.5: at those seconds.
    clip_keys: () => (q.has("keys") && q.get("keys") !== "none" ? [["W", 0, 4.2], ["D", 1.5, 2.6], ["L", 2.2, 2.4], ["J", 3, 3.3], ["W", 5, 30], ["A", 6, 7.5], ["L", 7, 7.6], ["R", 6.8, 8], ["Q", 1, 1.4], ["E", 3.6, 4.6]] : []),
    // &deaths=1: you died too, as in a CS2 clip.
    clip_kills: () => { const q = new URLSearchParams(location.search), k = q.get("kills"); return [k?.includes(",") ? k.split(",").map(Number) : k != null ? [6.2, 11.8, 15.4] : [], q.has("deaths") ? [24.6] : []]; },
    clip_moments: async (a: Record<string, unknown>) => { await new Promise((r) => setTimeout(r, 250)); const n = [...String(a.path)].reduce((x, c) => x + c.charCodeAt(0), 0); const kinds = [["gunfire"], ["mic", "gunfire"], ["explosion"], ["friends"]]; const list = [0, 1].slice(0, 1 + (n % 2)).map((i) => { const at = 8 + i * 15 + (n % 7); return { at, start: at - 4, end: at + 3, reasons: kinds[(n + i) % 4], score: 4 + ((n + i) % 9) }; }); return [...list, ...(n % 3 === 0 ? [{ at: 30, start: 26, end: 33, reasons: ["kill"], score: 12 }] : []), { at: 43.5, start: 39.5, end: 45, reasons: ["saved"], score: 4 }]; },
    cfa_status: () => ({ on: q.has("cfa"), protectedFolder: q.has("cfa"), allowed: false, blocked: false, managed: false, needsAllow: q.has("cfa") }),
    allow_cfa: async () => { await new Promise((r) => setTimeout(r, 800)); return { on: true, protectedFolder: true, allowed: true, blocked: false, managed: false, needsAllow: false }; },
    list_cameras: () => [{ id: "cam1", name: "Insta360 Link 2C" }, { id: "cam2", name: "OBS Virtual Camera" }],
    // A made-up camera picture in the box's shape, rounded like the real one.
    camera_preview: async () => {
      const w = 320;
      const h = settings.cameraFill ? 240 : 180;
      const c = new OffscreenCanvas(w, h);
      const g = c.getContext("2d")!;
      g.beginPath();
      g.roundRect(0, 0, w, h, Math.min(w, h) * 0.12);
      g.clip();
      if (settings.cameraBackground !== "remove") {
        g.fillStyle = settings.cameraBackground === "blur" ? "#6d8399" : "#35506b";
        g.fillRect(0, 0, w, h);
      }
      g.fillStyle = "#e6c9a8";
      g.beginPath();
      g.arc(settings.cameraMirror ? w * 0.4 : w * 0.6, h * 0.45, h * 0.22, 0, Math.PI * 2);
      g.fill();
      if (settings.cameraBorder && settings.cameraBackground !== "remove") {
        g.strokeStyle = "rgba(240,240,240,0.85)";
        g.lineWidth = 4;
        g.beginPath();
        g.roundRect(0, 0, w, h, Math.min(w, h) * 0.12);
        g.stroke();
      }
      const bytes = new Uint8Array(8 + w * h * 4);
      const header = new DataView(bytes.buffer);
      header.setUint32(0, w, true);
      header.setUint32(4, h, true);
      bytes.set(g.getImageData(0, 0, w, h).data, 8);
      return bytes.buffer;
    },
    list_audio_inputs: () => [],
    search_games: (a) => ["Overwatch 2", "Overcooked! 2", "Outer Wilds", "Overload"].filter((g) => g.toLowerCase().includes(String(a.term).toLowerCase())),
    // ?trimmed: the first three are whole 2-minute saves (To trim), the first of them already trimmed.
    known_lengths: (a) => (a.clips as [string, number, number][]).map(([p]) => (new URLSearchParams(location.search).has("trimmed") && clips.slice(0, 3).some((x) => x.path === p) ? 120 : 45)),
    // ?medal: a Medal clip, "All Audio" (the others mixed) plus Game and Mic.
    // The OBS clip is sound only (no picture), like an audio recording saved as a clip.
    // ?hevc: the clips are HEVC (with a preview-sample.mkv the player can't decode, Studio says how to fix it).
    report_playback: (a) => console.log("report_playback", a.codec, a.ok),
    probe_file: (a) =>
      String(a.path).includes("21-14-09")
        ? { duration: 67, codec: "", width: 0, height: 0, fps: 0, audioTracks: 1, container: "mov,mp4" }
        : { duration: new URLSearchParams(location.search).has("trimmed") && a.path === clips[0].path ? 90 : 45, codec: new URLSearchParams(location.search).has("hevc") ? "hevc" : "av1", ...(new URLSearchParams(location.search).has("remux") && a.path === clips[8]?.path ? { width: 1280, height: 720 } : { width: 1920, height: 1080 }), fps: 60, audioTracks: medal ? 3 : 2, container: "matroska", joins: String(a.path).includes("(joined)") ? [22] : [] },
    // Thumbnails matched to each game (frames picked from real clips for the README screenshots).
    thumbnail: (a) => {
      const p = a.path as string;
      if (p.includes("21-14-09")) throw "no video stream";
      const by: [string, string[]][] = [["VALORANT", ["valorant"]], ["Counter-Strike", ["cs2a", "cs2b"]], ["Overwatch", ["ow1", "ow2"]], ["Rainbow", ["r6"]], ["Marvel", ["marvel"]], ["Hunt", ["hunt"]], ["Payday", ["payday"]]];
      const list = by.find(([k]) => p.toLowerCase().includes(k.toLowerCase()))?.[1] ?? ["cs2a"];
      return `/thumb-${list[p.length % list.length]}.jpg`;
    },
    thumbnail_sharp: async (a) => {
      await new Promise((r) => setTimeout(r, 600));
      return `${(handlers.thumbnail as (x: typeof a) => string)(a)}?sharp`;
    },
    // A song at 120 BPM, its bars starting on the first beat.
    song_tempo: async () => { await new Promise((r) => setTimeout(r, 400)); return { bpm: 120, first: 0.25, barBeat: 0, confidence: 4 }; },
    // A made-up 45 s game track (gunfire bursts) and mic (talking in stretches).
    clip_waveforms: () => {
      const n = 45 * 20;
      const game = Array.from({ length: n }, (_, i) => {
        const burst = [6, 7, 14, 22, 23, 31, 38].some((s) => i / 20 >= s && i / 20 < s + 1.2);
        return Math.round(burst ? 200 + Math.random() * 50 : 95 + Math.sin(i / 9) * 20 + Math.random() * 25);
      });
      const mic = Array.from({ length: n }, (_, i) => {
        const talk = [2, 10, 18, 27, 35].some((s) => i / 20 >= s && i / 20 < s + 4);
        return Math.round(talk ? 120 + Math.random() * 100 : Math.random() * 20);
      });
      if (medal) return [{ step: 0.05, levels: game.map((g, i) => Math.min(255, g + mic[i])) }, { step: 0.05, levels: game }, { step: 0.05, levels: mic }];
      return [{ step: 0.05, levels: game }, { step: 0.05, levels: mic }];
    },
    clean_track: () => new Promise((done) => setTimeout(() => done({ path: "C:\\Users\\you\\preview\\mic-clean.m4a", wave: { step: 0.05, levels: Array.from({ length: 900 }, (_, i) => ([2, 10, 18, 27, 35].some((s) => i / 20 >= s && i / 20 < s + 4) ? 120 + Math.random() * 100 : 2)) } }), 400)),
    preview_audio: () =>
      medal
        ? {
            firstTitle: "All Audio",
            extra: [
              { index: 1, title: "Game", path: "C:\\Users\\you\\preview\\game.m4a" },
              { index: 2, title: "Mic", path: "C:\\Users\\you\\preview\\mic.m4a" },
            ],
            mix: 0,
          }
        : {
            firstTitle: "Desktop audio",
            extra: [{ index: 1, title: "Microphone", path: "C:\\Users\\you\\preview\\mic.m4a" }],
          },
    collection_folder: async (a) => {
      await new Promise((r) => setTimeout(r, 600));
      return { path: `C:\\Clips\\${a.name}`, copied: new URLSearchParams(location.search).has("copied") ? 2 : 0, failed: 0 };
    },
    delete_clips: (a) => {
      const paths = a.paths as string[];
      audios = audios.filter((x) => !paths.includes(x.path));
      bin.push(...clips.filter((c) => paths.includes(c.path)));
      clips = clips.filter((c) => !paths.includes(c.path));
      setTimeout(() => emit("clips-changed"));
      return { deleted: paths, failed: [] };
    },
    restore_clips: (a) => {
      const paths = a.paths as string[];
      autos = [...autos, ...autoBin.filter((c) => paths.includes(c.path))].sort((x, y) => y.savedMs - x.savedMs);
      const back = bin.filter((c) => paths.includes(c.path));
      clips = [...clips, ...back].sort((x, y) => y.modified - x.modified);
      setTimeout(() => emit("clips-changed"));
      return back.length;
    },
    bench_state: () => [false, sampleBenchReport(), ["obs", "nvidia"]],
    start_bench: () => null,
    cancel_bench: () => null,
    "plugin:event|listen": (a) => {
      const ev = a.event as string;
      listeners.set(ev, [...(listeners.get(ev) ?? []), a.handler as number]);
      return a.handler;
    },
    "plugin:event|unlisten": (a) => {
      const ev = a.event as string;
      listeners.set(ev, (listeners.get(ev) ?? []).filter((id) => id !== (a.eventId as number)));
      return null;
    },
  };

  // For testing: free up a clip, as the NAS sync does (its copy on this PC goes, the NAS one stays).
  (w as unknown as { __freeUp: (path: string) => void }).__freeUp = (path) => {
    const c = clips.find((x) => x.path === path);
    if (!c) return;
    const file = path.split("\\").pop();
    c.path = ["", "", "nas", "clips", c.folder, file].join("\\");
    c.location = "nas";
    c.onNas = false;
    emit("clips-changed");
  };
  const WINDOW = new URLSearchParams(location.search).has("flyout") ? "flyout" : "main";
  w.__TAURI_INTERNALS__ = {
    // ?flyout: the tray panel instead of the main window.
    metadata: { currentWindow: { label: WINDOW }, currentWebview: { windowLabel: WINDOW, label: WINDOW } },
    transformCallback: (cb: (e: unknown) => void) => {
      const id = nextCb++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback: (id: number) => callbacks.delete(id),
    // Every sample clip plays the same generated test video (public/preview-sample.mkv:
    // AV1 1080p60 with a keyframe every second, like Hindsight's own clips).
    convertFileSrc: (p: string) =>
      p.endsWith("mic.m4a") ? "/preview-mic.m4a" : p.startsWith("C:\\Users\\you\\") || p.startsWith("\\\\nas\\") ? (new URLSearchParams(location.search).has("mp4") ? "/preview-sample.mp4" : "/preview-sample.mkv") : p,
    invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
      // ?slow=300: thumbnails and details take that long, like a hard drive or the NAS.
      const slow = Number(new URLSearchParams(location.search).get("slow") || 0);
      if (slow && (cmd === "thumbnail" || cmd === "probe_file")) await new Promise((r) => setTimeout(r, slow));
      const h = handlers[cmd];
      if (!h) {
        console.warn("[preview] no mock for", cmd);
        return null;
      }
      return h(args);
    },
  };
  w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  console.info("[preview] Hindsight UI running with fake sample clips");
}

// A believable 3-round result so the Performance page can be laid out in preview.
function sampleBenchReport() {
  const st = (mean: number, sd: number, n = 3) => ({ mean, sd, n, ci95: n > 1 ? ((n === 2 ? 12.706 : 4.303) * sd) / Math.sqrt(n) : null });
  const fr = (fps: number, gpu = 0.96) => ({
    frames: Math.round(fps * 20), avgFps: fps, low1Fps: fps * 0.71, avgFrameMs: 1000 / fps,
    gpuBusyMs: (1000 / fps) * gpu, cpuBusyMs: (1000 / fps) * 0.55, syncInterval: 0, presentMode: "Hardware: Independent Flip",
  });
  const orders = [["obs", "rewind", "medal", "nvidia"], ["rewind", "nvidia", "obs", "medal"], ["nvidia", "medal", "rewind", "obs"]];
  const hit: Record<string, number> = { rewind: 0.004, obs: 0.021, nvidia: 0.009, medal: 0.017 };
  const runs: unknown[] = [];
  let t = 0;
  let base = 282;
  const push = (round: number, app: string | null, fps: number, excluded: string | null = null) => {
    runs.push({ round, app, atSecs: t, frames: fr(fps), apps: {}, excluded });
    t += 34;
  };
  push(1, null, base);
  orders.forEach((order, ri) =>
    order.forEach((app, ai) => {
      if (app === "medal" && ri === 2) {
        push(ri + 1, app, 0, "Medal wasn't recording for the whole run.");
      } else push(ri + 1, app, base * (1 - hit[app]) + ((ai * 7 + ri * 3) % 5) - 2);
      base -= 0.35;
      push(ri + 1, null, base + ((ai * 5 + ri) % 3) - 1);
    }),
  );
  return {
    game: "VALORANT-Win64-Shipping", started: "2026-10-30 21:10", seconds: 20, rounds: 3, cores: 16, warmupSecs: 20, minutes: 17.4,
    runs,
    baseline: { runs: 13, fps: st(280.0, 1.6, 13), low1: st(198.8, 2.9, 13), noisePercent: 0.5, driftPercent: -1.5, gpuBusyShare: 0.96, cpuBusyShare: 0.55, vsync: false, presentMode: "Hardware: Independent Flip" },
    results: [
      { app: "rewind", runs: 3, fpsCost: st(0.4, 0.5), low1Cost: st(0.6, 1.2), gpuMsAdded: st(0.01, 0.01), cpuPercent: st(0.14, 0.03), gpu3dPercent: st(1.4, 0.2), encoderPercent: st(8.9, 0.4), ramMb: st(688, 4), verdict: "noMeasurableCost" },
      { app: "obs", runs: 3, fpsCost: st(2.1, 0.4), low1Cost: st(2.8, 1.1), gpuMsAdded: st(0.07, 0.01), cpuPercent: st(0.78, 0.06), gpu3dPercent: st(2.3, 0.3), encoderPercent: st(14.2, 0.6), ramMb: st(651, 9), verdict: "costs" },
      { app: "nvidia", runs: 3, fpsCost: st(0.9, 0.6), low1Cost: st(1.0, 1.4), gpuMsAdded: st(0.03, 0.01), cpuPercent: st(0.27, 0.04), gpu3dPercent: st(1.1, 0.2), encoderPercent: st(10.1, 0.5), ramMb: st(412, 6), verdict: "noMeasurableCost" },
      { app: "medal", runs: 2, fpsCost: st(1.7, 0.3, 2), low1Cost: st(2.2, 0.9, 2), gpuMsAdded: st(0.06, 0.02, 2), cpuPercent: st(1.9, 0.2, 2), gpu3dPercent: st(2.0, 0.3, 2), encoderPercent: st(11.0, 0.4, 2), ramMb: st(540, 12, 2), verdict: "noMeasurableCost" },
    ],
    settings: [
      { app: "rewind", width: 1920, height: 1080, fps: 60, codec: "AV1 (NVENC)", quality: "CQ 24", bufferSecs: 120, source: "Hindsight settings" },
      { app: "obs", width: 1920, height: 1080, fps: 60, codec: "AV1 (NVENC)", quality: "CQP 16", bufferSecs: 180, source: 'OBS profile "Untitled"' },
      { app: "nvidia", width: 1920, height: 1080, fps: 60, codec: null, quality: null, bufferSecs: 180, source: "NVIDIA Instant Replay settings (codec and bitrate aren't stored where Hindsight can read them)" },
      { app: "medal", width: null, height: null, fps: null, codec: "HEVC", quality: "7Mbps", bufferSecs: null, source: "Medal settings (resolution, FPS and clip length aren't stored where Hindsight can read them)" },
    ],
    skipped: [],
    warnings: [
      "Hindsight couldn't read Medal's resolution and frame rate. Check they match Hindsight's (1920×1080 at 60 fps).",
      "1 of 25 runs failed a check and were left out (see All runs).",
    ],
    error: null,
  };
}

