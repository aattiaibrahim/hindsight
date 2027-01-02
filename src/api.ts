import { convertFileSrc, invoke as tauriInvoke } from "@tauri-apps/api/core";

/** Every command, with failures written to the detailed log (Settings → Detailed log). */
function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return tauriInvoke<T>(cmd, args).catch((e) => {
    // "game…": work that waits while a game runs (expected, and asked every few seconds).
    const text = errText(e);
    if (cmd !== "log_ui" && !/^game\b/.test(text)) logUi(`${cmd} failed: ${text}`);
    throw e;
  });
}

/** A line for the detailed log (it's dropped when the log is off). */
export function logUi(text: string) {
  tauriInvoke("log_ui", { text }).catch(() => {});
}

if (typeof window !== "undefined") {
  window.addEventListener("error", (e) => logUi(`crash: ${e.message} at ${e.filename}:${e.lineno}`));
  window.addEventListener("unhandledrejection", (e) => logUi(`unhandled: ${errText(e.reason)}`));
}

/** A tag you can put on clips and filter by. */
export type Tag = { id: string; name: string; color: string };
/** A collection of clips: their file names in lower case, nothing copied. */
export type Collection = { id: string; name: string; clips: string[] };
/** The Medal account Hindsight is signed in to. */
export type MedalAccount = { userId: string; name: string };
/** One of your clips on medal.tv. privacy: 0 public, 1 unlisted, 2+ private. */
export type MedalClip = {
  id: string;
  title: string;
  game: string;
  created: number;
  seconds: number;
  privacy: number;
  width: number;
  height: number;
  thumb: string;
  have: boolean;
};
export type MedalProgress = {
  done: number;
  total: number;
  current: string;
  imported: number;
  failed: [string, string][];
  finished: boolean;
  stopped: boolean;
  /** Medal ids in your library so far this run (imported, or already there). */
  doneIds?: string[];
};
export type Encoder = "auto" | "av1" | "hevc" | "h264";
/** A recorder's folder with no clips left in it (they all moved into Hindsight). */
export type OldFolder = { path: string; label: string; moved: number; files: number; bytes: number };
/** The picture check's state. */
/** started: false until its first round (it waits after launch); waiting: holding off while you play or record. */
export type DetectStatus = { installed: boolean; downloading: number | null; lookedAt: number; toLookAt: number; error: string | null; started: boolean; waiting: boolean };
/** A clip in an unsorted folder and the game it looks like. */
/** `sure`: ticked in the review. Otherwise a close call, with its likeliest games in `choices` (best first). */
/** Checking a game's folder for clips of other games. lookedAt: clips with a fingerprint, of clips. */
/** desktopLike: clips that look like the desktop or an app, not a game. notGame: OBS, Edits… (looking for clips from a game). */
export type FolderCheck = { suggestions: GameSuggestion[]; lookedAt: number; clips: number; desktopLike: number; notGame: boolean };
/** A suggestion to move a clip to Desktop (it looks like the desktop or an app, not a game). */
export const forDesktop = (s: { game: string }) => s.game.toLowerCase() === "desktop";
export type GameSuggestion = { path: string; name: string; folder: string; game: string; confidence: number; likeness: number; sure: boolean; choices: [string, number][] };
/** A montage to render: clip pieces in order, an optional song. */
export type MontagePlan = {
  pieces: { path: string; start: number; end: number; volumeDb?: number }[];
  music: { path: string; offset: number; volumeDb: number } | null;
  clipVolumeDb: number;
  height: number;
  fps: number;
  /** Between clips: a cut, a fade through black, a crossfade, or a speed ramp */
  transition: "cut" | "fade" | "crossfade" | "ramp";
  transitionSecs: number;
  /** A speed ramp's strength */
  ramp?: "subtle" | "medium" | "strong";
};
/** What this PC's NVIDIA GPU can encode. */
/** encoder: "NVIDIA NVENC" | "AMD AMF" | "Intel Quick Sync" | "Windows Media Foundation" | "OpenH264 (CPU)"; native: the native engine works here (NVIDIA only). */
export type GpuEncoders = { gpu: string; encoder: string; native: boolean; supported: Exclude<Encoder, "auto">[]; auto: Exclude<Encoder, "auto"> };
export type MonitorMode = "primary" | "cursor" | "fixed";

export interface CameraInfo {
  id: string;
  name: string;
}

/** Under an extra that's on while Performance mode pauses it. */
export const PAUSED = "Paused by Performance mode.";

export type Settings = {
  clipsDir: string;
  encoder: Encoder;
  quality: number;
  fps: number;
  outputHeight: number;
  bufferSeconds: number;
  bufferInRam: boolean;
  captureEngine: "native" | "ffmpeg";
  monitorMode: MonitorMode;
  fixedMonitor: string;
  fixedMonitorId: string;
  drawCursor: boolean;
  /** Note the movement keys and mouse buttons in games, for Studio */
  showKeys?: boolean;
  recordGameOnly?: boolean;
  hideWhenAway?: boolean;
  /** Part of the screen to record (fractions); null = all of it. */
  captureArea: CropRect | null;
  hotkey: string;
  /** "" = no hotkey (also for `hotkey`) */
  recordHotkey: string;
  /** Full recordings: the Record button, tray item and hotkey */
  recordingEnabled: boolean;
  bufferEnabled: boolean;
  launchOnStartup: boolean;
  autoUpdate: boolean;
  /** Get new versions from the test feed first (for testing before they go public) */
  testUpdates?: boolean;
  saveSound: boolean;
  /** Saving again soon after a clip only keeps what's new since it */
  noRepeatClips: boolean;
  /** Which sound (SAVE_SOUNDS) */
  saveSoundKind: string;
  /** New clips' file names: "{game} {date} {time}" by default (see naming.rs for the tokens) */
  fileNameTemplate: string;
  /** Add this PC's name to new clips' names */
  fileNamePc: boolean;
  nasDir: string;
  /** Id in the confirmed NAS folder's marker file. */
  nasLibraryId: string;
  /** The paired NAS app's address, "" = not paired. */
  nasServer: string;
  nasRemoveLocal: boolean;
  nasSyncWhileGaming: boolean;
  linkedFolders: string[];
  /** Game key → the folder spelling picked when merging */
  folderNames: Record<string, string>;
  /** Games kept under separate spellings (keys) */
  similarDismissed: string[];
  /** Cleanup: path → size when kept; hidden until the next cleanup check */
  cleanupKept: Record<string, number>;
  /** Duplicates you keep both copies of: each set's paths */
  dupesKept: string[][];
  benchmarkMode: boolean;
  uploadHost: UploadHost;
  litterboxTime: "1h" | "12h" | "24h" | "72h";
  autoUpload: boolean;
  postLinkToDiscord: boolean;
  /** A clip over Catbox's 200 MB is compressed to fit instead of refused. */
  catboxShrink: boolean;
  /** A Catbox upload that fails (no link, an empty file, no answer) goes to Litterbox instead */
  catboxFallback: boolean;
  streamableEmail: string;
  discordWebhookName: string;
  confirmUploads: boolean;
  healthCheck: boolean;
  /** Make every clip's thumbnail ahead of time, while no game is running */
  prepareThumbnails: boolean;
  /** Find the game in unsorted clips from the picture (downloads a model) */
  gameDetect: boolean;
  detectDismissed: string[];
  detectFolders?: string[];
  /** Folders that aren't games (your own): never learned from or offered by the game finder */
  notGameFolders?: string[];
  /** Clips taken off "To trim" */
  keepWhole: string[];
  /** Clips marked as a spoiler, by file name in lower case (see spoiler.ts) */
  spoilers: string[];
  /** Your tags, in the order they're shown */
  tags: Tag[];
  /** Each clip's tag ids, by file name in lower case */
  clipTags: Record<string, string[]>;
  /** Each clip's title (shown instead of its file name; the file isn't changed), by file name in lower case */
  clipTitles: Record<string, string>;
  /** Your collections of clips (no copies) */
  collections?: Collection[];
  /** Game logos from Steam (only the game's name is sent) */
  onlineGameLogos: boolean;
  startMinimized: boolean;
  /** Clips are changed to MP4 once saved */
  saveAsMp4: boolean;
  /** Recordings are joined into an MP4 when they stop */
  recordAsMp4: boolean;
  replaceOriginalOnEdit: boolean;
  detailedLog: boolean;
  /** A camera drawn into clips and recordings (Native engine only) */
  cameraEnabled: boolean;
  /** Which camera: its device link ("" = the first one found), and its name */
  cameraId: string;
  cameraName: string;
  /** The box's top-left corner and width, as fractions of the clip */
  cameraX: number;
  cameraY: number;
  cameraSize: number;
  cameraMirror: boolean;
  cameraBorder: boolean;
  /** Zoomed in to fill a 4:3 box */
  cameraFill: boolean;
  /** Live (stream.rs). The key itself is a secret: never in settings. */
  streamPlatform: StreamPlatform;
  /** Kick's "Stream URL", or your own RTMP server */
  streamServer: string;
  streamCodec: "h264" | "hevc" | "av1";
  /** 0 = same as clips, or 720 / 1080 / 1440 */
  streamHeight: number;
  streamFps: number;
  /** Video bitrate, kbit/s */
  streamBitrate: number;
  /** Go live / end stream ("" = none) */
  streamHotkey: string;
  /** Set up once: the first Go live opens the setup */
  streamReady: boolean;
  /** Live streaming shown: the Live page, Go live in the status bar, its hotkey. Off for new installs. */
  liveEnabled?: boolean;
  /** Pause the Live and recording-area previews while a game is open. On by default. */
  pausePreviewInGame?: boolean;
  /** A clip plays in its picture while the mouse is on it. On by default. */
  hoverPlay?: boolean;
  cfaAllowed?: string[];
  markHotkey?: string;
  /** Auto clips: your League, CS2, Siege and Fortnite kills, and TFT moments, saved by themselves. Off by default. */
  autoClips?: boolean;
  autoMin?: "kill" | "double" | "triple" | "ace";
  /** Seconds kept before the first kill */
  autoLead?: number;
  /** League deaths too, each its own clip, with this many seconds before it */
  autoDeaths?: boolean;
  autoDeathLead?: number;
  /** Days until one you didn't keep is deleted (0 = never) */
  autoDays?: number;
  autoSound?: boolean;
  /** Behind you: as it is, blurred, or removed (only you show) */
  cameraBackground: "off" | "blur" | "remove";
  externalFiles: string[];
  desktopAudio: boolean;
  /** Discord on its own track, left out of desktop audio */
  discordTrack: boolean;
  /** While a game runs: the game alone on desktop audio, other apps on tracks of their own */
  splitApps?: boolean;
  /** The extras that work while you play stay off */
  performanceMode?: boolean;
  micEnabled: boolean;
  micMono: boolean;
  micDevice: string;
  /** Mic volume while recording, dB (-20..+20). */
  micGainDb: number;
  /** Background noise in the mic of new clips: kept, some of it or most of it removed */
  micClean?: "off" | "some" | "most";
  theme: Theme;
  accent: Accent;
  /** Settings › Look › Custom theme: your own CSS over the look, and whether it's on */
  customCss: string;
  customCssOn: boolean;
  reduceMotion: boolean;
  showAudioControls?: boolean;
  /** Studio opens a clip with its editing tools showing (off: focus view, T shows them) */
  showStudioTools?: boolean;
  /** Show the first-run setup guide (new installs only) */
  setupGuide?: boolean;
  /** One-time tips already seen (Studio: "tools", "audio", "hold"; Clips: "continues"; side menu: "ready", "look"). Each shows once ever. */
  tipsSeen?: string[];
  /** "system" (follow Windows), "on" (always, even if Windows has them off), "off". Empty: from reduceMotion. */
  animations?: "" | "system" | "on" | "off";
  /** "names" (always open, the default) or "icons" (names on hover of each icon). "Open on hover" is gone: it reads as "names". */
  sidebar?: "icons" | "names";
  /** How big clips are in the clip lists (Settings → Look, or the slider by the clips) */
  clipSize?: ClipSize;
  /** Streamers in your Valorant matches (Settings → Streamers) */
  streamers?: boolean;
  /** Also look for the players on Kick (on unless turned off) */
  kickStreamers?: boolean;
  /** Show what you're clipping as your Discord status */
  discordPresence?: boolean;
  /** On that status, the match being played: Siege's score and K/D, Valorant's mode, score and map, CS2's all of them (on unless turned off) */
  discordMatchOn?: boolean;
  /** On that status, the name of the project open in an Adobe program (off until turned on) */
  discordProject?: boolean;
  /** Show the song playing in a music app on your Discord status (on for new installs) */
  discordListening?: boolean;
  /** Look up the song's album cover online by its name and artist (off until turned on) */
  discordListeningCovers?: boolean;
  /** Upload the music app's own cover to Litterbox when the song isn't online (off until turned on) */
  discordListeningOwnCovers?: boolean;
  /** The clip button on your Discord status in a game: none until chosen, a favorite (its link in discordClipUrl) or the newest shared */
  discordClip?: "none" | "favorite" | "newest";
  discordClipUrl?: string;
  /** Your Riot ID, "Name#TAG" */
  riotId?: string;
  riotRegion?: RiotRegion;
  /** League of Legends region, for players' op.gg pages ("" = not set). */
  leagueRegion?: string;
  /** Look your Deadlock matches up on deadlock-api.com, which sends it your Steam ID (off until turned on) */
  deadlockMatches?: boolean;
  /** Sidebar icons: no colour (default), each page's colour, on coloured tiles, or the accent */
  iconStyle?: "plain" | "color" | "tiles" | "accent";
};

export type Theme = "night" | "ink" | "ember" | "tinted" | "midnight" | "graphite" | "oled" | "darkmodern" | "dracula" | "onedark" | "monokai" | "nord" | "tokyonight" | "catppuccin" | "githubdark" | "solarized" | "gruvbox";
export type Accent = "winblue" | "system" | "theme" | "cyan" | "rose" | "lime" | "amber" | "violet" | "emerald" | "gold" | "pink" | "teal" | "mono" | "green" | `#${string}`;

export type StreamPlatform = "twitch" | "youtube" | "kick" | "custom";

/** The live stream, pushed every second ("stream-status"). */
export type StreamStatus = {
  state: "off" | "connecting" | "live" | "reconnecting" | "error";
  platform: StreamPlatform;
  /** Host name only, never the key */
  server: string;
  seconds: number;
  /** Measured upload (video and sound) */
  kbps: number;
  targetKbps: number;
  width: number;
  height: number;
  fps: number;
  codec: string;
  frames: number;
  dropped: number;
  lagMs: number;
  health: "" | "good" | "fair" | "poor";
  reconnects: number;
  /** Mic in the stream mix */
  mic: boolean;
  error: string | null;
};

export type StreamTest = { ok: boolean; server: string; ms: number; keyChecked: boolean; uploadKbps: number | null; message: string };

export type CaptureWindowId = { handle: number; pid: number };

export type Status = {
  enabled: boolean;
  running: boolean;
  monitor: string | null;
  width: number;
  height: number;
  encoder: string;
  fps: number;
  bufferedSeconds: number;
  bufferSeconds: number;
  restarts: number;
  lastError: string | null;
  audio: string[];
  audioError: string | null;
  game: string | null;
  recording: boolean;
  recordingSeconds: number;
  inRam: boolean;
  bufferMb: number;
  engine: "native" | "ffmpeg";
};

/** Where anyone can download Hindsight (the same installer the updates use). */
export const DOWNLOAD_PAGE = "https://aattiaibrahim.github.io/hindsight/";

export type UpdateState = {
  current: string;
  stage: "idle" | "checking" | "available" | "downloading" | "ready" | "up-to-date" | "error" | "";
  version: string | null;
  notes: string | null;
  error: string | null;
  /** While downloading: bytes so far, and of how many (null: not known). */
  downloaded?: number;
  total?: number | null;
  /** Windows refused to start this version's installer (Smart App Control and the like). */
  blocked?: boolean;
};

export type BenchApp = "rewind" | "obs" | "nvidia" | "medal" | "ascent";
export type AppUse = { cpuPercent: number; ramMb: number; gpu3dPercent: number; encoderPercent: number };
export type BenchFrames = {
  frames: number;
  avgFps: number;
  low1Fps: number;
  avgFrameMs: number;
  gpuBusyMs: number | null;
  cpuBusyMs: number | null;
  syncInterval: number | null;
  presentMode: string | null;
};
export type Stat = { mean: number; sd: number; n: number; ci95: number | null };
export type BenchRun = {
  round: number;
  app: BenchApp | null;
  atSecs: number;
  frames: BenchFrames | null;
  apps: Partial<Record<BenchApp, AppUse>>;
  excluded: string | null;
};
export type Verdict = "oneRun" | "noMeasurableCost" | "costs" | "faster" | "noData";
export type Comparison = {
  app: BenchApp;
  runs: number;
  fpsCost: Stat | null;
  low1Cost: Stat | null;
  gpuMsAdded: Stat | null;
  cpuPercent: Stat | null;
  gpu3dPercent: Stat | null;
  encoderPercent: Stat | null;
  ramMb: Stat | null;
  verdict: Verdict;
};
export type Baseline = {
  runs: number;
  fps: Stat | null;
  low1: Stat | null;
  noisePercent: number | null;
  driftPercent: number | null;
  gpuBusyShare: number | null;
  cpuBusyShare: number | null;
  vsync: boolean;
  presentMode: string | null;
};
export type RecorderSettings = {
  app: BenchApp;
  width: number | null;
  height: number | null;
  fps: number | null;
  codec: string | null;
  quality: string | null;
  bufferSecs: number | null;
  source: string;
};
export type BenchReport = {
  game: string;
  started: string;
  seconds: number;
  rounds: number;
  cores: number;
  warmupSecs: number;
  minutes: number;
  runs: BenchRun[];
  baseline: Baseline;
  results: Comparison[];
  settings: RecorderSettings[];
  skipped: { app: BenchApp; reason: string }[];
  warnings: string[];
  error: string | null;
};
export type BenchProgress = { step: string; detail: string; waitingForUser: boolean; done: number; total: number };

export type PreviewAudio ={ firstTitle: string; extra: { index: number; title: string; path: string }[]; /** a track that's the others already mixed */ mix?: number | null };

/** The same clip more than once: "copy" (byte for byte) or "remux" (same recording, another format, e.g. OBS's MKV and MP4). */
/** The NAS app adding All audio tracks to older clips (server/src/mixtracks.js). */
export type MixTracksStatus = { running: boolean; checked: number; total: number; added: number; failed: number; lastError: string | null; finishedAt: number | null };

/** "lookalike": the same clip by its pictures, under another name or in another folder. */
/** "overlap": two clips that share some footage, the one that starts first first. */
export type DupeSet = {
  paths: string[];
  kind: "copy" | "remux" | "smaller" | "lookalike" | "overlap";
  /** `lead`: seconds into the first that the second starts; `joins`: they can be made one clip */
  overlap?: { lead: number; lens: [number, number]; joins: boolean };
};

export type DeleteResult ={ deleted: string[]; failed: [string, string][] };

export type ClipFile = {
  path: string;
  name: string;
  folder: string;
  size: number;
  modified: number;
  external: boolean;
  /** "local" = this PC, "nas" = only on the NAS, "linked" = another recorder's folder */
  location: "local" | "nas" | "linked";
  onNas: boolean;
  source: string;
};

export type MoveStatus = { running: boolean; verb: string; label: string; done: number; total: number; paused: boolean; pausedFor?: string | null; forced?: boolean; stopping: boolean; finished: string | null };
export type NasEvent = { at: number; kind: "ok" | "info" | "bad"; text: string; game?: string };
export type NasState = {
  /** Just started: still looking for the NAS. */
  connecting?: boolean;
  /** What happened lately, newest first (nas::NasEvent). */
  recent?: NasEvent[];
  /** The game the copying is waiting for */
  pausedFor?: string | null;
  /** Can't reach it because the NAS turned down the saved password (changed on the NAS) */
  loginRejected?: boolean;
  enabled: boolean;
  reachable: boolean;
  pending: number;
  copying: string | null;
  copied: number;
  lastError: string | null;
  lastSync: number | null;
  /** Waiting because a game is running or a recording is going */
  paused: boolean;
  /** This pass: clips and bytes to copy, and how many are done */
  totalFiles: number;
  doneFiles: number;
  totalBytes: number;
  doneBytes: number;
  /** Bytes still to copy (stays set while paused) */
  pendingBytes: number;
  /** Reading the NAS copy back to check it */
  checking: boolean;
  /** Freeing up space on this PC: clips done of this many (this pass) */
  freeDone: number;
  freeTotal: number;
  /** Checking a clip before freeing up its local copy (vs copying one) */
  freeing: boolean;
  /** Stopped from the status bar until Resume */
  stopped: boolean;
  /** Bytes per second this pass */
  rate: number;
  etaSecs: number | null;
};

export type ClipFolder = { label: string; path: string; exists: boolean };

export type Health = {
  state: "ok" | "damaged" | "unreadable" | "novideo";
  damaged: [number, number][];
  best: [number, number] | null;
  duration: number;
};
/** started: false until its first round. total/checked: clips on this PC; onNas: clips only on the NAS (not checked). */
export type HealthProgress = { started: boolean; checked: number; total: number; onNas: number; damaged: number; paused: boolean; running: boolean; /** Until nobody uses the PC, or Check now */ waiting: boolean };

/** The checks that read whole clips (see checks.ts). `…At` is [done, to do]. */
export type ChecksState = {
  away: boolean;
  paused: boolean;
  health: boolean;
  trims: boolean;
  alike: boolean;
  trimsAt: [number, number] | null;
  alikeAt: [number, number] | null;
  healthAt: HealthProgress;
};

export type UploadHost = "catbox" | "litterbox" | "discord" | "streamable";
export const UPLOAD_HOSTS: { id: UploadHost; label: string; hint: string }[] = [
  { id: "catbox", label: "Catbox", hint: "Free, no account, keeps the clip. Discord previews may not always load. Up to 200 MB." },
  { id: "litterbox", label: "Litterbox", hint: "Free, no account, deletes the clip after a while. Up to 1 GB." },
  { id: "discord", label: "Discord webhook", hint: "Posts the clip into your channel. Compressed under Discord's 20 MB." },
  { id: "streamable", label: "Streamable", hint: "Clip page with a player. Needs a Streamable account." },
];
/** In your NAS folder: replacing a clip there sets the original aside for 30 days (other network folders have no Recycle Bin). */
export function inNasFolder(settings: Settings | null, path: string): boolean {
  const root = (settings?.nasDir ?? "").replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
  return !!root && path.replace(/\//g, "\\").toLowerCase().startsWith(root + "\\");
}
/** Catbox takes clips up to this size (bytes); bigger ones go to Litterbox. */
export const CATBOX_LIMIT = 200 * 1_000_000;
/** Why a host can't take a clip of this size, or null if it can. */
export function hostRefuses(host: UploadHost, bytes: number | undefined, catboxShrink = false): string | null {
  if (host === "catbox" && bytes != null && bytes > CATBOX_LIMIT && !catboxShrink)
    return `This clip is ${Math.ceil(bytes / 1_000_000)} MB, and Catbox takes up to 200 MB. Use Litterbox (up to 1 GB), or trim it first.`;
  return null;
}
export type Upload = { host: UploadHost; url: string; at: number; bytes: number; expires: number | null };
export type UploadProgress = {
  path: string;
  host: UploadHost;
  stage: "preparing" | "uploading" | "done" | "error";
  sent: number;
  total: number;
  url: string | null;
  error: string | null;
  warning: string | null;
  /** Sent to Litterbox because Catbox failed: why, e.g. "Catbox came back empty" */
  fellBack?: string | null;
  /** Only the clip's sound, as an MP3 */
  sound?: boolean;
};
export type RiotRegion = "na" | "eu" | "ap" | "kr" | "br" | "latam";
/** A streamer in a clip's match (streamers.rs). */
/** How a player was matched to a channel: your link, the same name, the name without "TTV"
 *  (and Twitch's spelling), or a similar channel streaming that game then. */
export type StreamerHow = "linked" | "same" | "stripped" | "likely" | "possible" | "unlikely";
/** Another channel that could be the same player, to pick from */
export type StreamerAlt = { login: string; display: string; how: StreamerHow; vod: string };
export type StreamerHit = { name: string; agent: string; ally: boolean; login: string; display: string; vod: string | null; killAt: number | null; youKilled: boolean; how: StreamerHow; player: string; platform?: "twitch" | "kick"; others?: StreamerAlt[] };
/** A player not found on Twitch, to link by hand (`player` is their key). */
export type StreamerUnfound = { player: string; name: string; agent: string; ally: boolean };
/** Everyone in a clip's match, your team first and you at its top. `kda`: Valorant only. */
export type LobbyPlayer = { player: string; name: string; tag: string; agent: string; ally: boolean; me: boolean; kda: [number, number, number] | null; acs?: number | null; hs?: number | null; cs?: number | null; /** Operator each round (Siege) */ ops?: string[]; /** Died each round (Siege) */ died?: boolean[]; /** Kills, deaths (Siege) */ kd?: [number, number] | null; /** Rounds opened with the first kill (Valorant, Siege) */ firsts?: number | null; /** League */ level?: number | null; vision?: number | null; items?: number[]; /** Deadlock */ souls?: number; denies?: number };
/** One of your kills or deaths, seconds into the clip. */
export type MatchMoment = { at: number; kill: boolean; name: string; agent: string };
/** One of your Valorant matches, for the Stats page (streamers.rs). */
export type ValorantStat = { id: string; owner: string; startedMs: number; endedMs: number; map: string; mode: string; agent: string; kda: [number, number, number]; hs: number | null; score: number; won: number; lost: number };

/** A match on the Stats page, any game. Empty `kda` / null `won`: not known. */
export type MatchStat = { id: string; startedMs: number; endedMs: number; map: string; mode: string; agent: string; agents?: string[]; kda: number[]; hs: number | null; score?: number; cs?: number | null; /** TFT: 1 to 8 */ place?: number | null; won: number | null; lost: number | null; unfinished?: boolean };

/** A stretch of a clip: when it was recorded (Unix ms) and its seconds */
export type ClipPart = [began: number, seconds: number];

export type StreamersFound = {
  matchId: string;
  map: string;
  streamers: StreamerHit[];
  others: number;
  twitchNeeded: boolean;
  unfound: StreamerUnfound[];
  lobby: LobbyPlayer[];
  /** Your team's rounds won and lost (Valorant, Siege) */
  score: [number, number] | null;
  /** Your kills and deaths in the clip, in order */
  moments?: MatchMoment[];
  /** Your team's item gold lead over the game: [seconds from the clip's start, gold] (League, an estimate);
   *  or its soul lead: [seconds into the match, souls] (Deadlock) */
  gold?: [number, number][];
  /** When the game began, in `gold`'s seconds */
  began?: number;
  /** Whether you won, and how long the match was (Deadlock) */
  won?: boolean;
  lengthS?: number;
  /** Every round and whether your team won it (Valorant, Siege) */
  rounds?: { won: boolean | null; overtime: boolean }[];
  /** The clip's round, an index into rounds */
  round?: number | null;
};
export type ClipSize = "small" | "medium" | "large";
/** Clip sizes, smallest first: the name, and the narrowest a card gets (px) in the clip lists. */
export const CLIP_SIZES: { id: ClipSize; label: string; min: number }[] = [
  { id: "small", label: "Small", min: 160 },
  { id: "medium", label: "Medium", min: 210 },
  { id: "large", label: "Large", min: 300 },
];
export const clipSizeOf = (s: string | undefined) => CLIP_SIZES.find((c) => c.id === s) ?? CLIP_SIZES[1];
export type Reach = { host: string; state: "ok" | "blocked" | "unreachable" | "webhook" };

export type MovePlan = {
  label: string;
  count: number;
  bytes: number;
  folders: [string, number][];
  examples: [string, string][];
  otherDrive: boolean;
  /** Copying: the originals stay where they are */
  copy: boolean;
};
/** A folder with clips found on one of the drives (an external HDD too). */
export type FoundFolder = { path: string; label: string; drive: string; clips: number; bytes: number; shown: boolean };
export type MoveOutcome = { moved: number; failed: [string, string][]; stopped?: number };
export type LastMove = { label: string; count: number; when: number };

/** Part of the picture to keep, as fractions of the frame. */
/** A Short's picture: "crop" (a 9:16 window, `x` its centre across, 0-1), "fit" (the
 * whole picture over a blurred fill) or "cam" (the camera's box `cam` on top, the game under it). */
export type ShortOpts = { layout: "crop" | "fit" | "cam"; x: number; cam?: CropRect | null };

export type CropRect = { x: number; y: number; w: number; h: number };

/** What's in a folder picked as the NAS folder (before anything syncs). */
/** A shared folder on the NAS, from signing in. */
export type NasShare = {
  name: string;
  comment: string;
  /** `\\host\name` */
  path: string;
};

/** The login Windows has saved for a NAS (the user name only). */
export type NasSavedLogin = {
  host: string;
  user: string;
};

export type NasFolderCheck = {
  dir: string;
  reachable: boolean;
  writable: boolean;
  clips: number;
  clipBytes: number;
  games: number;
  otherFiles: number;
  otherExamples: string[];
  toCopy: number;
  toCopyBytes: number;
  knownLibrary: boolean;
  serverGuess: string;
  onThisPc: boolean;
  warnings: string[];
};

export type Probe = {
  duration: number;
  codec: string;
  width: number;
  height: number;
  fps: number;
  audioTracks: number;
  container: string;
  /** Combined from several clips: where each one after the first starts (seconds) */
  joins?: number[];
};

/** A screen as people know it: its model name ("ROG PG248QP"), else "Display 7". */
export const monitorLabel = (m: { name: string; friendly?: string }) =>
  m.friendly || m.name.replace(/^.*?DISPLAY/i, "Display ");

export type Monitor = {
  index: number;
  name: string;
  /** The screen's hardware id: stays the same when Windows renumbers the displays. */
  id: string;
  /** The monitor's own name ("ROG PG248QP"), "" if Windows doesn't know it */
  friendly?: string;
  x: number;
  y: number;
  width: number;
  height: number;
  primary: boolean;
};

// Thumbnails and probes spawn ffmpeg, so only run a few at a time. Newest
// first: the clips just scrolled into view matter more than ones scrolled past.
/**
 * Thumbnails and probes, a few at a time, newest request first (the cards you
 * just scrolled to). Clips on the NAS have their own lane: reading them over the
 * network can be slow (more so while the NAS is busy checking copies), and they
 * must never hold up the clips on this PC.
 */
type Waiter = { go: () => void; key: string };
type Lane = { active: number; max: number; waiting: Waiter[] };

/**
 * Cards actually on screen (not just near it): their requests go first. Without
 * this, after a quick scroll the cards you're looking at waited behind ones 900 px
 * below (asked for more recently) and ones already scrolled past.
 */
const onScreen = new Set<string>();
export function markOnScreen(keys: string[], on: boolean) {
  for (const k of keys) {
    if (on) onScreen.add(k);
    else onScreen.delete(k);
  }
}
/** The next request to go: the newest one on screen, else the newest one. */
function next(lane: Lane) {
  for (let i = lane.waiting.length - 1; i >= 0; i--) {
    if (onScreen.has(lane.waiting[i].key)) return lane.waiting.splice(i, 1)[0].go();
  }
  lane.waiting.pop()?.go();
}
const LANES: Record<"local" | "net", Lane> = { local: { active: 0, max: 3, waiting: [] }, net: { active: 0, max: 3, waiting: [] } };
const laneOf = (path: string): Lane => (/^(\\\\|\/\/)/.test(path) ? LANES.net : LANES.local);

/** Thrown for a request whose card left the screen before its turn came. */
export const NOT_NEEDED = "not needed any more";

async function limited<T>(path: string, job: () => Promise<T>, stillWanted: () => boolean = () => true, key = ""): Promise<T> {
  const lane = laneOf(path);
  if (lane.active >= lane.max) await new Promise<void>((go) => lane.waiting.push({ go, key }));
  if (!stillWanted()) {
    next(lane); // pass the turn on
    throw new Error(NOT_NEEDED);
  }
  lane.active++;
  // A request that hangs (a network drive that stopped answering) mustn't hold its
  // turn forever: after SLOT_LIMIT_MS the next one goes ahead, and this one still
  // delivers its answer whenever it comes. Before, a few stuck ones froze every card.
  let released = false;
  const release = () => {
    if (released) return;
    released = true;
    lane.active--;
    next(lane);
  };
  const timer = setTimeout(release, SLOT_LIMIT_MS);
  let giveUp = 0;
  try {
    // A request that never answers is given up on, so the card asks again.
    return await Promise.race([
      job(),
      new Promise<never>((_, no) => (giveUp = window.setTimeout(() => no(new Error(TIMED_OUT)), REQUEST_LIMIT_MS))),
    ]);
  } finally {
    clearTimeout(giveUp);
    clearTimeout(timer);
    release();
  }
}
const SLOT_LIMIT_MS = 20_000;
const REQUEST_LIMIT_MS = 30_000;
const TIMED_OUT = "timed out";

/**
 * Who still wants a thumbnail or probe: cards add themselves while they're near
 * the screen and remove themselves when they leave. Something nobody registered
 * for (other views) always counts as wanted.
 */
const wants = new Map<string, number>();
export function want(key: string, delta: 1 | -1) {
  wants.set(key, Math.max(0, (wants.get(key) ?? 0) + delta));
}
/** Asked for by something other than a card (Studio, the To trim estimate): always wanted. */
const always = new Set<string>();
const wanted = (key: string) => always.has(key) || !wants.has(key) || (wants.get(key) ?? 0) > 0;

const thumbCache = new Map<string, Promise<string>>();
const thumbReady = new Map<string, string>();
const sharpCache = new Map<string, Promise<string>>();
const sharpReady = new Map<string, string>();
const iconCache = new Map<string, Promise<string | null>>();
const probeCache = new Map<string, Promise<Probe>>();

// The app's player loads clips from a local server that streams only what it
// needs (Tauri's file protocol read whole 400 MB clips into memory first).
// Asked until it answers: right at startup the server may not be listening yet, and
// asking only once left the player on Tauri's file protocol for the whole session,
// which can't play clips on the NAS (and is limited to the app's own data folder).
// If it never starts (about 15 s of asking, or an empty answer meaning "none"), clips
// fall back to the file protocol rather than waiting forever.
let mediaBase: string | null = null;
let noMediaServer = false;
const mediaWaiters = new Set<() => void>();
const mediaSettled = () => {
  mediaWaiters.forEach((f) => f());
  mediaWaiters.clear();
};
const askMediaBase = (tries = 0) => {
  const again = () => {
    if (tries >= 12) {
      noMediaServer = true;
      mediaSettled();
    } else setTimeout(() => askMediaBase(tries + 1), Math.min(2000, 100 * 2 ** tries));
  };
  invoke<string | null>("media_base")
    .then((b) => {
      if (typeof b === "string" && b) {
        mediaBase = b;
        mediaSettled();
      } else if (b === "") {
        noMediaServer = true;
        mediaSettled();
      } else again();
    })
    .catch(again);
};
askMediaBase();
/** Is it known yet where the player loads clips from? */
export const mediaReady = () => !!mediaBase || noMediaServer;
/** Call `f` once the player's address is known (right away if it is). */
export function whenMediaReady(f: () => void) {
  if (mediaReady()) f();
  else mediaWaiters.add(f);
  return () => {
    mediaWaiters.delete(f);
  };
}

/** The address the player loads a clip (or audio track) from. */
export function mediaSrc(path: string, bust?: string | number): string | undefined {
  if (noMediaServer) return `${convertFileSrc(path)}${bust != null ? `?v=${bust}` : ""}`;
  if (!mediaBase) return undefined; // App re-renders once it's known (useMediaReady)
  return `${mediaBase}${encodeURIComponent(path)}${bust != null ? `&v=${encodeURIComponent(String(bust))}` : ""}`;
}

/** Windows' Controlled folder access, as it affects saving clips (cfa.rs). */
export type CfaStatus = { on: boolean; protectedFolder: boolean; allowed: boolean; blocked: boolean; managed: boolean; needsAllow: boolean };

/** A file of small JPEGs of a clip, `step` seconds apart; `starts`: where each begins, then the end (scrub.rs). */
export type TimelineFrames = { file: string; starts: number[]; step: number };

/** The sounds a save can make: [id, name], as in sound.rs's SOUNDS. */
/** New installs' save sound (sound.rs DEFAULT). */
export const DEFAULT_SAVE_SOUND = "warp";
export const SAVE_SOUNDS: [string, string][] = [["warp", "Warp blink"], ["chime", "Chime"], ["pop", "Bubble pop"], ["shutter", "Shutter"], ["rise", "Three-note rise"], ["glass", "Glass ding"], ["marimba", "Marimba"], ["whoosh", "Whoosh in"], ["sparkle", "Sparkle"], ["lockin", "Lock-in"], ["pluck", "Pluck"], ["blip", "Game blip"]];

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),
  getStatus: () => invoke<Status>("get_status"),
  /** May a clip play in its picture while the mouse is on it: on in Settings, and no game in front. */
  hoverPlay: () => invoke<boolean>("hover_play"),
  restartCapture: () => invoke<void>("restart_capture"),
  /** What the player showed for a clip in `codec`: a picture or not ("auto" recording avoids a codec it can't show). */
  reportPlayback: (codec: string, ok: boolean) => invoke<void>("report_playback", { codec, ok }),
  listMonitors: () => invoke<Monitor[]>("list_monitors"),
  nasCheck: (dir: string) => invoke<NasFolderCheck>("nas_check", { dir }),
  /** Marks the folder as the library; returns its id. */
  nasConfirm: (dir: string) => invoke<string>("nas_confirm", { dir }),
  nasPair: (dir: string, server: string, code: string) => invoke<string>("nas_pair", { dir, server, code }),
  /** Sign in to the NAS (saving the password in Credential Manager with `remember`) and list its shared folders. Empty password: use the saved one. */
  nasSignIn: (host: string, user: string, password: string, remember: boolean) =>
    invoke<NasShare[]>("nas_sign_in", { host, user, password, remember }),
  /** Open a share (or a folder in it, made if needed); returns the folder's path. */
  nasOpenShare: (path: string, user: string, password: string) => invoke<string>("nas_open_share", { path, user, password }),
  nasSavedLogin: (host: string) => invoke<NasSavedLogin | null>("nas_saved_login", { host }),
  nasForgetLogin: (host: string) => invoke<void>("nas_forget_login", { host }),
  /** A small PNG of the screen being recorded (refused while a game runs). */
  screenPreview: () => invoke<ArrayBuffer>("screen_preview"),
  /** The live preview's frame: width, height (u32 LE each), then RGBA. For this screen, else the one recorded. */
  captureWindows: () => invoke<{ id: CaptureWindowId; title: string }[]>("capture_windows"),
  captureWindow: () => invoke<CaptureWindowId | null>("capture_window"),
  selectCaptureWindow: (window: CaptureWindowId | null) => invoke<void>("select_capture_window", { window }),
  /** force: show it even while a game is open (Show anyway). */
  screenFrame: (name?: string, id?: string, live = false, force = false) => invoke<ArrayBuffer>("screen_frame", { name: name ?? null, id: id ?? null, live, force }),
  listCameras: () => invoke<CameraInfo[]>("list_cameras"),
  /** The camera box as it will look (PNG); fails with "starting" while the camera opens. */
  cameraPreview: () => invoke<ArrayBuffer>("camera_preview"),
  /** The background effect getting ready (download), or why it can't run; null = nothing to say. */
  cameraNote: () => invoke<string | null>("camera_note"),
  /** Is Windows' ransomware protection (Controlled folder access) stopping clips saving? */
  cfaStatus: () => invoke<CfaStatus>("cfa_status"),
  /** Allow Hindsight and ffmpeg through it: Windows asks for an admin OK. */
  allowCfa: () => invoke<CfaStatus>("allow_cfa"),
  autoClips: () => invoke<AutoClip[]>("auto_clips"),
  /** Moves it into your library; returns its new path. */
  keepAutoClip: (path: string) => invoke<string>("keep_auto_clip", { path }),
  deleteAutoClips: (paths: string[]) => invoke<DeleteResult>("delete_auto_clips", { paths }),
  saveClip: (seconds?: number) => invoke<string>("save_clip", { seconds: seconds ?? null }),
  toggleRecording: () => invoke<string | null>("toggle_recording"),
  /** Why a hotkey couldn't be used (another app has it), per hotkey; null = fine */
  /** Running apps known to use the same hotkey by default, one line each. */
  hotkeyClashes: (key: string) => invoke<string[]>("hotkey_clashes", { key }),
  /** Listens up to 10 s for the hotkey: works, caught (another app got it first), none (not pressed), off, busy. */
  hotkeyTest: (key: string) => invoke<{ result: "works" | "caught" | "none" | "off" | "busy"; apps: string[] }>("hotkey_test", { key }),
  hotkeyProblems: () => invoke<{ save: string | null; record: string | null; stream: string | null; mark?: string | null }>("hotkey_problems"),
  streamStatus: () => invoke<StreamStatus>("stream_status"),
  /** Go live with the saved setup (fails with a reason: not set up, no key…). */
  streamStart: () => invoke<void>("stream_start"),
  streamStop: () => invoke<void>("stream_stop"),
  /** The mic in the stream (off mutes it there at once, no reconnect). */
  streamSetMic: (on: boolean) => invoke<void>("stream_set_mic", { on }),
  /** Reach the server (Twitch: also the key and upload). key: one typed but not saved; null = the saved one. */
  streamTest: (platform: StreamPlatform, server: string, key: string | null, kbps: number) =>
    invoke<StreamTest>("stream_test", { platform, server, key, kbps }),
  clipboardText: () => invoke<string>("clipboard_text"),
  listClips: () => invoke<ClipFile[]>("list_clips"),
  /** MP3s saved from Studio ("Audio only") in the clips folder: shown on the Clips page only. */
  listAudio: () => invoke<ClipFile[]>("list_audio"),
  /** Which clip each clip continues: file name (lower case) → file name */
  clipContinues: () => invoke<Record<string, string>>("clip_continues"),
  /** Shift was held as Hindsight started: no custom theme this time */
  safeStart: () => invoke<boolean>("safe_start"),
  readTheme: (path: string) => invoke<string>("read_theme", { path }),
  exportTheme: (path: string, css: string) => invoke<void>("export_theme", { path, css }),
  /** `tracked`: the caller registers with `want` (cards); anyone else always gets an answer. */
  /** Lengths already known for these clips (0 = not yet), in one call that reads no files. */
  /** Steam games named like what you typed (empty when Online game logos is off). */
  searchGames: (term: string) => invoke<string[]>("search_games", { term }),
  knownLengths: (clips: ClipFile[]) => invoke<number[]>("known_lengths", { clips: clips.map((c) => [c.path, c.size, c.modified]) }),
  probe: (path: string, key = "", now = false, tracked = false) => {
    const k = path + key;
    // Before, this deleted the cards' count for the clip, so cards still on screen
    // looked unwanted, were told "not needed" and never showed their details.
    if (!tracked) always.add("p:" + k);
    if (!probeCache.has(k)) {
      const p = now ? invoke<Probe>("probe_file", { path }) : limited(path, () => invoke<Probe>("probe_file", { path }), () => wanted("p:" + k), "p:" + k);
      p.catch(() => probeCache.delete(k));
      probeCache.set(k, p);
    }
    return probeCache.get(k)!;
  },
  thumbnail: (path: string, key = "", tracked = false) => {
    const k = path + key;
    if (!tracked) always.add("t:" + k);
    if (!thumbCache.has(k)) {
      const p = limited(path, () => invoke<string>("thumbnail", { path }), () => wanted("t:" + k), "t:" + k).then(convertFileSrc);
      p.then((src) => thumbReady.set(k, src)).catch(() => thumbCache.delete(k));
      thumbCache.set(k, p);
    }
    return thumbCache.get(k)!;
  },
  /** A thumbnail that's already loaded this session (no waiting, no flash). */
  thumbNow: (path: string, key = "") => thumbReady.get(path + key) ?? null,
  /** The sharper (960 px) thumbnail, for a card bigger than the usual one fills sharply.
   *  Waits its turn with the others, and is dropped if the card leaves first ("s:" + key). */
  thumbnailSharp: (path: string, key = "") => {
    const k = path + key;
    if (!sharpCache.has(k)) {
      const p = limited(path, () => invoke<string>("thumbnail_sharp", { path }), () => wanted("s:" + k), "s:" + k).then(convertFileSrc);
      p.then((src) => sharpReady.set(k, src)).catch(() => sharpCache.delete(k));
      sharpCache.set(k, p);
    }
    return sharpCache.get(k)!;
  },
  sharpNow: (path: string, key = "") => sharpReady.get(path + key) ?? null,
  /** `furmark`: its furmark.exe, to run the whole test by itself; null = in the game they switch to. */
  startBench: (compare: BenchApp[], seconds: number, rounds: number, furmark: string | null) =>
    invoke<void>("start_bench", { options: { compare, seconds, rounds, furmark } }),
  cancelBench: () => invoke<void>("cancel_bench"),
  benchState: () => invoke<[boolean, BenchReport | null, BenchApp[]]>("bench_state"),
  previewAudio: (path: string) => invoke<PreviewAudio>("preview_audio", { path }),
  /** A track without its background noise, to play in Studio, and its waveform. */
  cleanTrack: (path: string, track: number) => invoke<{ path: string; wave: Waveform }>("clean_track", { path, track }),
  remuxMp4: (path: string, replace: boolean) => invoke<string>("remux_mp4", { path, replace }),
  trim: (path: string, start: number, end: number, exact: boolean, replace = false, audio?: TrackEdit[], crop?: CropRect) =>
    invoke<string>("trim_clip", { path, start, end, exact, replace, audio: audio ?? null, crop: crop ?? null }),
  /** Cut parts out: `pieces` are the parts kept. `join`: one clip; else each piece on its own. */
  /** `ramp`: join the pieces with speed ramps ("subtle" / "medium" / "strong") instead of hard cuts. */
  /** `fast`: each piece's top speed when it's sped through instead of played normally (0: normal). */
  /** `quiet`: which pieces are sped through without their sound. */
  /** `hides`: parts covered with a plain screen. */
  cutClip: (path: string, pieces: [number, number][], join: boolean, replace = false, audio?: TrackEdit[], crop?: CropRect, ramp?: string | null, fast?: number[], quiet?: boolean[], hides?: Hide[]) =>
    invoke<string[]>("cut_clip", { path, pieces, join, replace, audio: audio ?? null, crop: crop ?? null, ramp: ramp ?? null, fast: fast ?? null, quiet: quiet ?? null, hides: hides ?? null }),
  /** Make a Short: a 9:16 copy next to the clip ("… (Short).mp4"), of all of it or of a trim
   * (`pieces` with `fast` / `quiet` / `ramp` as in cutClip). `title`: a PNG laid at the top. */
  makeShort: (path: string, short: ShortOpts, trim?: { pieces: [number, number][]; ramp?: string | null; fast?: number[]; quiet?: boolean[]; hides?: Hide[] }, audio?: TrackEdit[], title?: Uint8Array) =>
    invoke<string>("make_short", {
      path,
      short,
      pieces: trim?.pieces ?? null,
      ramp: trim?.ramp ?? null,
      fast: trim?.fast ?? null,
      quiet: trim?.quiet ?? null,
      hides: trim?.hides ?? null,
      audio: audio ?? null,
      title: title ? Array.from(title) : null,
    }),
  /** The big moments in a clip by sound, its save and marks (Montage). */
  /** Where the kills are in a kept auto clip, in seconds from the start (none for other clips). */
  /** Play a save sound (SAVE_SOUNDS), to hear it. */
  previewSaveSound: (kind: string) => invoke<void>("preview_save_sound", { kind }),
  /** Upload your own…: a file's length (s) and loudness along it (0..1). */
  saveSoundPeaks: (path: string) => invoke<[number, number[]]>("save_sound_peaks", { path }),
  previewSaveSoundPart: (path: string, start: number, length: number, volume: number) => invoke<void>("preview_save_sound_part", { path, start, length, volume }),
  /** Keeps a part (2 s at most) as your own sound; its id. */
  addSaveSound: (path: string, start: number, length: number, volume: number) => invoke<string>("add_save_sound", { path, start, length, volume }),
  ownSaveSounds: () => invoke<[string, string][]>("own_save_sounds"),
  removeSaveSound: (kind: string) => invoke<void>("remove_save_sound", { kind }),
  clipKeys: (path: string) => invoke<KeySpan[]>("clip_keys", { path }),
  /** From Siege's settings file; its nine scopes from 1x to 12x. */
  siegeAim: () => invoke<{ sens: number; multiplier: number; scopes: number[] } | null>("siege_aim"),
  clipKills: (path: string) => invoke<[kills: number[], deaths: number[]]>("clip_kills", { path }),
  clipMoments: (path: string) => invoke<import("./montageMoments").Moment[]>("clip_moments", { path }),
  clipWaveforms: (path: string) => invoke<Waveform[]>("clip_waveforms", { path }),
  /** A song's steady beat (Montage's cuts on the beat). null: no beat found. */
  songTempo: (path: string) => invoke<import("./beatGrid").Tempo | null>("song_tempo", { path }),
  exportH264: (path: string, replace = false, audio?: TrackEdit[], crop?: CropRect) =>
    invoke<string>("export_h264", { path, replace, audio: audio ?? null, crop: crop ?? null }),
  /** MP3 of [start, end]: every track mixed (track null) or one track alone. */
  exportAudio: (path: string, start: number, end: number, track: number | null, label: string, audio?: TrackEdit[]) =>
    invoke<string>("export_audio", { path, start, end, track, label, audio: audio ?? null }),
  compress: (path: string, targetMb: number, replace = false, audio?: TrackEdit[], crop?: CropRect) =>
    invoke<string>("compress_clip", { path, targetMb, replace, audio: audio ?? null, crop: crop ?? null }),
  gpuEncoders: () => invoke<GpuEncoders>("gpu_encoders"),
  /** Sets of paths holding the very same clip */
  /** `full`: read the pictures of clips not read yet too (only while that's allowed). */
  findDuplicates: (full = false) => invoke<DupeSet[]>("find_duplicates", { full }),
  checksState: () => invoke<ChecksState>("checks_state"),
  startChecks: () => invoke<void>("start_checks"),
  stopChecks: () => invoke<void>("stop_checks"),
  addMixTracks: () => invoke<{ addedHere: number; failedHere: [string, string][]; nasStarted: boolean; nasError: string | null }>("add_mix_tracks"),
  mixTracksStatus: () => invoke<MixTracksStatus | null>("mix_tracks_status"),
  detectStatus: () => invoke<DetectStatus>("detect_status"),
  detectInstall: () => invoke<void>("detect_install"),
  gameSuggestions: () => invoke<GameSuggestion[]>("game_suggestions"),
  applyGameSort: (picks: [string, string][]) => invoke<MoveOutcome>("apply_game_sort", { picks }),
  /** Selected clips into one folder (new or existing), on this PC and the NAS together; undoable. */
  moveToFolder: (paths: string[], folder: string) => invoke<MoveOutcome>("move_to_folder", { paths, folder }),
  /** Rename a clip (and its NAS copy); `name` without the extension. Returns its new path. */
  renameClip: (path: string, name: string) => invoke<string>("rename_clip", { path, name }),
  /** What a clip saved now would be called with this template. */
  previewFileName: (template: string, pc: boolean) => invoke<string>("preview_file_name", { template, pc }),
  dismissGameSuggestions: (paths: string[]) => invoke<void>("dismiss_game_suggestions", { paths }),
  /** Save a diagnostics report in Downloads (about one clip, if given); returns its path. */
  /** Remove this PC's copy of a clip that's identical on the NAS (the NAS copy stays). */
  freeLocalCopy: (path: string) => invoke<void>("free_local_copy", { path }),
  runDiagnostics: (clip?: string) => invoke<string>("run_diagnostics", { clip: clip ?? null }),
  renderMontage: (montage: MontagePlan) => invoke<string>("render_montage", { montage }),
  montagePrompt: (prompt: string, hasSong: boolean, songDb: number, clipDb: number, games: string[], allowGame = false) => invoke<string>("montage_prompt", { prompt, hasSong, songDb, clipDb, games, allowGame }),
  cancelMontagePrompt: () => invoke<void>("cancel_montage_prompt"),
  montageVisionReady: () => invoke<boolean>("montage_vision_ready"),
  setupMontageVision: (allowGame = false) => invoke<void>("setup_montage_vision", { allowGame }),
  montageHighlights: (pieces: { path: string; start: number; end: number }[], allowGame = false) => invoke<{ index: number; moment: number; kind: "elimination" | "ace" | "win"; evidence: string }[]>("montage_highlights", { pieces, allowGame }),
  montageAiReady: () => invoke<boolean>("montage_ai_ready"),
  setupMontageAi: (allowGame = false) => invoke<void>("setup_montage_ai", { allowGame }),
  configureMontageAi: (runtime: string, models: string) => invoke<void>("configure_montage_ai", { runtime, models }),
  cancelMontage: () => invoke<void>("cancel_montage"),
  /** Clips changed in the app (trimmed, healed, exported) */
  editedClips: () => invoke<string[]>("edited_clips"),
  /** File names (lower case) of clips saved whole from the buffer. */
  wholeSaves: () => invoke<string[]>("whole_saves"),
  /** Originals already found trimmed into another file: original path → the cut's path. */
  knownTrimMatches: () => invoke<Record<string, string>>("known_trim_matches"),
  /** Where a trim starts in its original, in seconds (null: can't tell, or not now: a game is running). */
  trimStart: (original: string, into: string) => invoke<number | null>("trim_start", { original, into }),
  /** File names of saved clips whose picture froze in a game. */
  frozenClips: () => invoke<string[]>("frozen_clips"),
  /** Where a recording of the match's replay has the frozen clip's moment (null: another moment). Fails with "waiting" in a match. */
  replayMatch: (clip: string, replay: string) => invoke<ReplayMatch | null>("replay_match", { clip, replay }),
  /** The replay's picture with the clip's sound, moved `later` seconds: a new clip, or a copy to play first. */
  /** Two clips that share footage as one new clip; both originals stay. */
  /** Whole clips as one new clip, in this order; named and dated like `dated`. The originals stay. */
  combineClips: (paths: string[], dated: string) => invoke<string>("combine_clips", { paths, dated }),
  /** Which can't be combined with the first one (recorded with other settings) */
  cantCombine: (paths: string[]) => invoke<string[]>("cant_combine", { paths }),
  joinOverlap: (first: string, second: string, lead: number) => invoke<string>("join_overlap", { first, second, lead }),
  replayCombine: (clip: string, replay: string, at: ReplayMatch, later: number, preview: boolean) => invoke<string>("replay_combine", { clip, replay, at, later, preview }),
  /** Check which originals were cut into one of their candidates (reads them; "game" / "busy": try later). */
  matchTrims: (list: { original: string; edits: string[] }[]) => invoke<Record<string, string>>("match_trims", { list }),
  /** Windows' accent colour ("#rrggbb"), for "Follow Windows" */
  systemAccent: () => invoke<string | null>("system_accent"),
  /** A picture as a game's logo (null: back to the automatic one) */
  setGameLogo: (name: string, picture: string | null) => {
    iconCache.clear();
    return invoke<void>("set_game_logo", { name, picture });
  },
  gameIcon: (name: string) => {
    if (!iconCache.has(name)) iconCache.set(name, invoke<string | null>("game_icon", { name }).then((p) => (p ? convertFileSrc(p) : null)).catch(() => null));
    return iconCache.get(name)!;
  },
  listAudioInputs: () => invoke<string[]>("list_audio_inputs"),
  reveal: (path: string) => invoke<void>("reveal_file", { path }),
  /** A collection as a folder with only its clips (links, so no extra space), made or brought up to date.
   *  `keep`: all its clips' names. None: the collection was deleted, and so is what was made for it. */
  collectionFolder: (id: string, name: string, keep: string[], paths: string[]) => invoke<{ path: string; copied: number; failed: number }>("collection_folder", { id, name, keep, paths }),
  deleteClips: (paths: string[]) => invoke<DeleteResult>("delete_clips", { paths }),
  restoreClips: (paths: string[]) => invoke<number>("restore_clips", { paths }),
  addExternal: (paths: string[]) => invoke<void>("add_external_files", { paths }),
  removeExternal: (path: string) => invoke<void>("remove_external_file", { path }),
  openInStudio: (path: string) => invoke<void>("open_in_studio", { path }),
  showMain: () => invoke<void>("show_main_window"),
  /** The library is drawn: at launch, the window opens now (lib.rs main_ready). */
  mainReady: () => invoke<void>("main_ready"),
  /** Play the start-up animation? Once, and only when this launch opens the window. */
  takeIntro: () => invoke<boolean>("take_intro"),
  hideFlyout: () => invoke<void>("hide_flyout"),
  /** The tray panel's height, as a share of its width (so display and text scaling don't matter). */
  fitFlyout: (ratio: number) => invoke<void>("fit_flyout", { ratio }),
  getUpdateState: () => invoke<UpdateState>("get_update_state"),
  /** The installed version's release notes and date, from GitHub. */
  checkForUpdates: () => invoke<string | null>("check_for_updates"),
  installUpdate: () => invoke<void>("install_update"),
  /** The blocked update's installer, shown selected in Explorer to run by hand */
  showUpdateInstaller: () => invoke<void>("show_update_installer"),
  /** Any save running in the window: an update waits until it's done. */
  holdUpdates: (on: boolean) => invoke<void>("hold_updates", { on }),
  getNasState: () => invoke<NasState>("get_nas_state"),
  openLogFolder: () => invoke<void>("open_log_folder"),
  /** `sound`: only its sound, as an MP3 */
  uploadClip: (path: string, host?: UploadHost, sound = false) => invoke<Upload>("upload_clip", { path, host: host ?? null, sound }),
  uploadHistory: () => invoke<Record<string, Upload[]>>("upload_history"),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  setSecret: (name: "discord_webhook" | "streamable_password" | "stream_key" | "henrik_key" | "twitch_tokens", value: string) =>
    invoke<{ name: string; channelId: string } | null>("set_secret", { name, value }),
  checkSharing: () => invoke<[UploadHost, Reach[]][]>("check_sharing"),
  clipHealth: (paths: string[]) => invoke<Record<string, Health>>("clip_health", { paths }),
  healthProgress: () => invoke<HealthProgress>("health_progress"),
  rescueClip: (path: string) => invoke<string>("rescue_clip", { path }),
  /** Replace a damaged clip with its longest good part (original to the Recycle Bin). */
  healClip: (path: string) => invoke<string>("heal_clip", { path }),
  /** A full-length repaired copy, "<name> (repaired)"; the original stays. */
  repairClip: (path: string) => invoke<string>("repair_clip", { path }),
  secretsSet: () => invoke<{ discordWebhook: boolean; streamablePassword: boolean; streamKey?: boolean; henrikKey?: boolean; twitch?: boolean }>("secrets_set"),
  /** The streamers in the match of a clip that ran from startMs to endMs (null: no match found).
   *  With network, what isn't known yet is looked up (never while a game is running). */
  /** What the window shows, for the Discord status: the Studio (true), another page (false), or nothing (null). */
  discordWindow: (studio: boolean | null) => invoke<void>("discord_window", { studio }),
  /** This build can show a Discord status. */
  discordPresenceAvailable: () => invoke<boolean>("discord_presence_available"),
  /** `siege`: a Rainbow Six Siege clip, its match from Siege's replays on this PC.
   *  `league`: a League of Legends clip, its game from what was noted while League ran. */
  streamersForClip: (startMs: number, endMs: number, network: boolean, siege = false, league = false) =>
    invoke<StreamersFound | null>("streamers_for_clip", { startMs, endMs, network, siege, league }),
  /** A Deadlock clip's match, from deadlock-api.com (null: none it knows of). */
  deadlockForClip: (startMs: number, endMs: number, network: boolean) => invoke<StreamersFound | null>("deadlock_for_clip", { startMs, endMs, network }),
  /** Seconds trims cut off a clip's end (null: it was cut inside, so when things happened is
   *  unknown), and exactly when it ended before them (ms; null: unknown). */
  clipEnd: (path: string) => invoke<[cut: number | null, ended: number | null, parts: ClipPart[]]>("clip_end", { path }),
  /** Your Valorant matches, newest first: no network. */
  valorantStats: () => invoke<ValorantStat[]>("valorant_stats"),
  matchStats: (game: "siege" | "league" | "cs2" | "tft") => invoke<MatchStat[]>("match_stats", { game }),
  /** One of those matches, opened: both teams and the rounds. Null: only your own numbers are kept. */
  matchBoard: (game: string, id: string) => invoke<StreamersFound | null>("match_board", { game, id }),
  /** Streamers already known per clip [path, start, end] (Valorant, Siege, League): no network. */
  streamerBadges: (clips: [string, number, number][], siegeClips: [string, number, number][] = [], leagueClips: [string, number, number][] = []) =>
    invoke<Record<string, string[]>>("streamer_badges", { clips, siegeClips, leagueClips }),
  /** Look up recent clips' matches [start, end] (for the badges). */
  streamersRefresh: (clips: [number, number][], siegeClips: [number, number][] = [], leagueClips: [number, number][] = []) =>
    invoke<void>("streamers_refresh", { clips, siegeClips, leagueClips }),
  /** Link a player to their Twitch channel ("" removes it); remembered for every clip. */
  streamerLink: (player: string, login: string) => invoke<void>("streamer_link", { player, login }),
  /** "Not them": a guessed channel isn't shown for that player again. */
  streamerDismiss: (player: string, login: string) => invoke<void>("streamer_dismiss", { player, login }),
  /** The players you linked: player key → Twitch channel. */
  streamerLinks: () => invoke<Record<string, string>>("streamer_links"),
  /** Agent (Valorant), operator (Siege) or champion (League) icons, name → image address; downloaded once. */
  agentIcons: (game: "valorant" | "siege" | "league" | "items" | "deadlock", names: string[]) =>
    invoke<Record<string, string>>("agent_icons", { game, names }).then((m) =>
      Object.fromEntries(Object.entries(m).map(([k, p]) => [k, p.startsWith("data:") ? p : convertFileSrc(p)])),
    ),
  /** Where Siege's match replays are, and how many matches are saved there. */
  siegeReplays: () => invoke<{ folder: string | null; matches: number }>("siege_replays"),
  /** How many League games were noted while League ran. */
  leagueGames: () => invoke<number>("league_games"),
  twitchSignIn: () => invoke<{ code: string; url: string; interval: number }>("twitch_sign_in"),
  twitchSignInPoll: () => invoke<"pending" | "done">("twitch_sign_in_poll"),
  medalSignIn: () => invoke<null>("medal_sign_in"),
  medalAccount: () => invoke<MedalAccount | null>("medal_account"),
  medalSignOut: () => invoke<null>("medal_sign_out"),
  medalClips: () => invoke<MedalClip[]>("medal_clips"),
  medalImport: (ids: string[]) => invoke<null>("medal_import", { ids }),
  medalStop: () => invoke<null>("medal_stop"),
  /** The clips an import cut short (Hindsight closed or crashed) still had to do */
  medalPending: () => invoke<string[]>("medal_pending"),
  /** Forget that import, and the half-downloaded clip it left */
  medalClearPending: () => invoke<null>("medal_clear_pending"),
  syncNasNow: () => invoke<void>("sync_nas_now"),
  /** Let the game finder look through one of your own folders */
  findGameInFolder: (folder: string) => invoke<void>("find_game_in_folder", { folder }),
  /** A game's folder: its clips that look like another game, from what's been looked at (instant). */
  checkGameFolder: (folder: string) => invoke<FolderCheck>("check_game_folder", { folder }),
  /** The same after looking at every clip in it ("folder-scan-progress" (done, total)). */
  scanGameFolder: (folder: string) => invoke<FolderCheck>("scan_game_folder", { folder }),
  cancelFolderScan: () => invoke<void>("cancel_folder_scan"),
  /** A move into Hindsight running in the background (or the last one's result). */
  moveStatus: () => invoke<MoveStatus | null>("move_status"),
  stopMove: () => invoke<void>("stop_move"),
  /** Carry on with the background move while a game is open */
  moveAnyway: () => invoke<void>("move_anyway"),
  /** A copy of the clip that scrubs smoothly (keyframes close together), or null when it doesn't need one. */
  /** The H.264 copy Studio plays instead (scrub.rs), or null. `picture`: the player showed no picture. */
  smoothCopy: (path: string, picture = false) => invoke<string | null>("smooth_copy", { path, picture }),
  /** The clip's frames for its timeline, or null (a long recording, or a game is on). */
  timelineFrames: (path: string) => invoke<TimelineFrames | null>("timeline_frames", { path }),
  /** Stop (true) or resume (false) NAS copying and freeing up. */
  stopNasSync: (stop: boolean) => invoke<void>("stop_nas_sync", { stop }),
  recorderClipFolders: () => invoke<ClipFolder[]>("recorder_clip_folders"),
  planMoveIntoRewind: (folders: string[]) => invoke<MovePlan>("plan_move_into_rewind", { folders }),
  moveIntoRewind: (folders: string[]) => invoke<MoveOutcome>("move_into_rewind", { folders }),
  /** Recorder folders that moving into Hindsight emptied */
  oldFolders: () => invoke<OldFolder[]>("old_folders"),
  removeOldFolder: (path: string) => invoke<void>("remove_old_folder", { path }),
  lastMove: () => invoke<LastMove | null>("last_move"),
  undoLastMove: () => invoke<MoveOutcome>("undo_last_move"),
  similarGameFolders: () => invoke<SimilarFolders[]>("similar_game_folders"),
  mergeGameFolders: (key: string, target: string) => invoke<MoveOutcome>("merge_game_folders", { key, target }),
  /** Stop asking about one game, or (no key) ask about every game again. */
  keepFoldersSeparate: (key: string | null) => invoke<void>("keep_folders_separate", { key }),
  findClipFolders: () => invoke<FoundFolder[]>("find_clip_folders"),
  /** Cleanup: compress to ~40%, replacing the original (Recycle Bin), keeping its date. */
  shrinkClip: (path: string) => invoke<string>("shrink_clip", { path }),
  planImport: (path: string, copy: boolean) => invoke<MovePlan>("plan_import", { path, copy }),
  importFolder: (path: string, copy: boolean) => invoke<MoveOutcome>("import_folder", { path, copy }),
};

/** One game saved under several folder spellings, on this PC and/or the NAS. */
export type SimilarFolders = {
  key: string;
  /** Most clips first */
  names: { name: string; here: number; nas: number }[];
  suggested: string;
};

export const VIDEO_EXTENSIONS = ["mkv", "mp4", "mov", "webm", "m4v", "avi", "ts", "flv"];

/** A replay length in words: "30 seconds", "2 minutes", "1 min 30 s". */
export function fmtReplayLength(sec: number) {
  if (sec < 60) return `${sec} seconds`;
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return s ? `${m} min ${s} s` : `${m} minute${m === 1 ? "" : "s"}`;
}

/** A clip saved by itself, waiting to be kept or deleted. */
export interface AutoClip {
  path: string;
  title: string;
  folder: string;
  savedMs: number;
  modified: number;
  size: number;
  seconds: number;
  /** Where each kill is, seconds from the start */
  kills: number[];
  /** Your death instead of a kill, seconds from the start */
  death?: number | null;
}

// Rounded, not cut down: a save starts on the nearest keyframe, so a 2-minute clip
// is 1:59.7 or 2:00.4, and both should read 2:00.
export function fmtDuration(sec: number) {
  if (!isFinite(sec) || sec < 0) sec = 0;
  sec = Math.round(sec);
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${m}:${s.toString().padStart(2, "0")}`;
}

/** One audio track's loudness over time: levels[i] (0-255) covers `step` seconds. */
/** Where a replay lines up with a frozen clip (replay_fix.rs): the clip's time minus the replay's, and the replay's part that has the moment. */
export type ReplayMatch = { offset: number; from: number; to: number };
export type Waveform = { step: number; levels: number[] };
/** Studio's changes to one audio track: volume in dB and muted stretches (seconds of the original). */
/** A part of a clip hidden behind a plain screen with `text`, `start` to `end` in seconds. `quiet`: its sound too. */
export type Hide = { start: number; end: number; text: string; quiet: boolean; /** not a hidden part: the clip's keys drawn on it, in this corner */ keys?: "left" | "right" };
/** A key noted with the clip (W A S D, Q, E, J: Space, L and R: the mouse buttons), down from and to (seconds). */
export type KeySpan = [string, number, number];

export type TrackEdit = { gainDb: number; mutes: [number, number][]; /** background noise taken out */ clean?: boolean };

export function fmtDb(db: number) {
  return db === 0 ? "0 dB" : `${db > 0 ? "+" : ""}${db.toFixed(1).replace(/\.0$/, "")} dB`;
}

/** A time as people read it: 0:07, 2:00, 1:02:05. `fine` adds tenths (0:07.4) for placing a handle exactly. */
export function fmtTime(sec: number, fine = false) {
  if (!isFinite(sec) || sec < 0) sec = 0;
  // Rounded like fmtDuration, so a clip's end and its length read the same.
  const whole = fine ? Math.round(sec * 10) / 10 : Math.round(sec);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = Math.floor(whole % 60);
  const ss = s.toString().padStart(2, "0") + (fine ? "." + Math.round((whole % 1) * 10) % 10 : "");
  return h ? `${h}:${m.toString().padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function fmtSize(bytes: number) {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${Math.round(bytes / 1024 ** 2)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

export function codecLabel(codec: string) {
  return ({ av1: "AV1", hevc: "HEVC", h264: "H.264", vp9: "VP9" } as Record<string, string>)[codec] ?? codec.toUpperCase();
}

export function errText(e: unknown) {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

/** Rough RAM-free disk use of the buffer, for the settings hint (MB). */
export function bufferEstimateMb(s: Pick<Settings, "bufferSeconds" | "quality" | "encoder"> & { fps?: number }) {
  return Math.round((estimateMbps(s) * s.bufferSeconds) / 8);
}

/** Roughly how many megabits a second a clip takes, for a busy 1440p game. More frames a
 *  second cost less than in proportion (each frame changes less from the one before):
 *  about 1.7× at 120 fps and 2× at 144, against 60. */
export function estimateMbps(s: Pick<Settings, "quality" | "encoder"> & { fps?: number }) {
  const base = { auto: 22, av1: 22, hevc: 28, h264: 40 }[s.encoder] ?? 22; // Mbps at CQ 20, busy 1440p60 game
  return base * Math.pow(0.88, s.quality - 20) * Math.pow((s.fps ?? 60) / 60, 0.75);
}

/** True while the clip open in Studio has edits that aren't saved: the app asks before leaving Studio. */
export const studioUnsaved = { current: false };
