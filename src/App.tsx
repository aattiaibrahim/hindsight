import { listen } from "@tauri-apps/api/event";
import { requestNasSignIn } from "./NasConnect";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ShareConfirm, ShareRequest, useUploads } from "./Share";
import { useHealth } from "./Health";
import type { UploadHost, UploadProgress } from "./api";
import { Fragment, lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import "./App.css";
import { AutoClip, api, ClipFile, DOWNLOAD_PAGE, errText, forDesktop, GameSuggestion, logUi, studioUnsaved } from "./api";
import { finished, leave, progress, started, stay, useJobs } from "./activity";
import { wholeSaves } from "./trimRules";
import { setTagActions, setTagState, tagIdsOf, tagKey } from "./tags";
import { setTitleSaver, setTitleState } from "./titles";
import { setDiscordClipSaver } from "./DiscordClip";
import { TagMenu } from "./TagMenu";
import { Intro } from "./Intro";
import { SideStatus } from "./SideStatus";
import { LivePage, StreamSetupDialog, useStreamStatus } from "./Live";
import { Tip } from "./Tip";
import { NavIcon, NavIconName } from "./navIcons";
import { LookContext, LookTab, LookView } from "./LookTabs";
import { AutoClipsPage, Kept, useAutoClips } from "./AutoClips";
import { canFly, flyToClips } from "./flyToClips";
import { Cleanup } from "./Cleanup";
import { ConfirmDelete } from "./ConfirmDelete";
import { CollectionsPage, CollectPicker } from "./Collections";
import { ConfirmDialog, ConfirmUpdate, updateInterrupts } from "./ConfirmUpdate";
import { MakeMp4 } from "./MakeMp4";
import { MergeDialog, spellings, useSimilarFolders } from "./FolderMerge";
import { Notice, NotificationsPage, useActivityLog, useNoticeState, useWhatsNew } from "./Notifications";
import { GameSortDialog, useGameSuggestions } from "./GameSort";
import { useNasState } from "./NasProgress";
import type { CfaStatus, MoveOutcome, OldFolder, ReplayMatch, Settings } from "./api";
import { fmtSize, hostRefuses, inNasFolder, UPLOAD_HOSTS } from "./api";
import { hideAll, setMarked, spoilerKey } from "./spoiler";
import { OldFolderDialog } from "./OldFolder";
import { useAppearance, useClips, useMediaReady, useSettings, useStatus, useUpdate } from "./hooks";
import { settingsGoTo } from "./settingsPages";
import { Library } from "./Library";
import { ReplayFix, watchForReplays } from "./ReplayFix";
import { clipWhen } from "./miniClip";
import logo from "./logo.svg";
import { flashClip } from "./flash";
import { besideClip } from "./besideClip";
import { asked, driveChecks, unfinished } from "./checks";
import { overlapPairs } from "./overlapPairs";
import { dupeKey, lastDupes, liveSets, lookForDupes, useDupesVersion, keptTogether } from "./dupes";

// The big pages load when first opened, so the window comes up sooner. They're
// fetched in the background a moment after start, so opening one doesn't wait.
const loadStudio = () => import("./Studio");
const loadMontage = () => import("./Montage");
const loadSettings = () => import("./SettingsView");
const loadStats = () => import("./Stats");
const loadPerformance = () => import("./Performance");
const loadSensitivity = () => import("./Sensitivity");
const Studio = lazy(() => loadStudio().then((m) => ({ default: m.Studio })));
const MontageView = lazy(() => loadMontage().then((m) => ({ default: m.MontageView })));
const StatsPage = lazy(() => loadStats().then((m) => ({ default: m.StatsPage })));
const SensitivityPage = lazy(() => loadSensitivity().then((m) => ({ default: m.SensitivityPage })));
const SettingsView = lazy(() => loadSettings().then((m) => ({ default: m.SettingsView })));
// Only a new install sees it; it also brings the settings page along.
const SetupGuide = lazy(() => import("./SetupGuide").then((m) => ({ default: m.SetupGuide })));
const Performance = lazy(() => loadPerformance().then((m) => ({ default: m.Performance })));
function usePreloadPages() {
  useEffect(() => {
    const t = setTimeout(() => {
      // Only a head start: opening the page loads it anyway.
      for (const load of [loadStudio, loadSettings, loadMontage]) load().catch(() => {});
    }, 1500);
    return () => clearTimeout(t);
  }, []);
}

/** The side menu's items: "look" stands for the pages behind "Review". */
type NavId = View | "look";
type View = "clips" | "collections" | "auto" | "totrim" | "damaged" | "cleanup" | "montage" | "stats" | "sensitivity" | "live" | "notifications" | "studio" | "performance" | "settings";
/** The clip lists (Studio goes back to whichever you came from). */
// Where a clip is (this PC, the NAS) shows on its card, so there's no separate list for each.
type ListView = "clips" | "totrim" | "damaged";
const LIST_VIEWS: ListView[] = ["clips", "totrim", "damaged"];
const isList = (v: View): v is ListView => v === "clips" || v === "totrim" || v === "damaged";

/** Files an edit made (trims, exports, repairs…), not clips waiting for one. */
const MADE_BY_EDIT = /\((trim|remux|H\.264|repaired|smoothed|audio|\d+ MB)( \(\d+\))?\)|\((trimmed|good part)\)/i;
/** Two weeks: how long after a clip a shorter one of the same game may have been cut from it. */
const CUT_WINDOW = 14 * 86_400_000;
const EDIT_FOLDERS = new Set(["edits", "exports", "montages"]);
type ToastAction = { label: string; run: () => void };
type Toast = { id: number; text: string; sub?: string; err?: boolean; action?: ToastAction; actions?: ToastAction[] };

/** The nearest other host to try when an upload to `failed` didn't work (one that needs
 *  no setup and takes a clip this size), or null. */
function fallbackHost(failed: UploadHost, bytes: number | undefined, catboxShrink: boolean): UploadHost | null {
  const order: UploadHost[] = failed === "catbox" ? ["litterbox"] : ["catbox", "litterbox"];
  return order.find((h) => h !== failed && !hostRefuses(h, bytes, catboxShrink)) ?? null;
}
type PendingDelete = { paths: string[]; resolve: (deleted: boolean) => void };

/** Hindsight's own game folders (not other recorders', not the NAS) every clip of which is in `paths`. */
function wholeFoldersOf(paths: string[], clips: ClipFile[]): string[] {
  const picked = new Set(paths);
  const by = new Map<string, ClipFile[]>();
  for (const c of clips) if (c.location === "local" && !c.external) (by.get(c.folder) ?? by.set(c.folder, []).get(c.folder)!).push(c);
  return [...by.entries()].filter(([, list]) => list.length > 0 && list.every((c) => picked.has(c.path))).map(([f]) => f);
}

export default function App() {
  usePreloadPages();
  const [view, setViewNow] = useState<View>("clips");
  const viewNow = useRef(view);
  viewNow.current = view;
  // Leaving Studio with edits that aren't saved asks first.
  const [askLeave, setAskLeave] = useState<{ go: () => void } | null>(null);
  const setView = useCallback((v: View) => {
    if (viewNow.current === "studio" && v !== "studio" && studioUnsaved.current) setAskLeave({ go: () => setViewNow(v) });
    else setViewNow(v);
  }, []);
  useEffect(() => {
    logUi(`navigation: section rendered: ${view}`);
  }, [view]);
  // What's new cards' "Try it" buttons (Notifications.tsx) go to a page.
  useEffect(() => {
    const go = (e: Event) => setView((e as CustomEvent<View>).detail);
    window.addEventListener("hindsight-go", go);
    return () => window.removeEventListener("hindsight-go", go);
  }, [setView]);
  const [studioPath, setStudioPath] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const navRef = useRef<HTMLElement>(null);
  const nextId = useRef(1);
  const status = useStatus();
  const [settings, save] = useSettings();
  // Wherever the replay buffer is turned off in this window, it asks first: without it, no clips.
  const [askOff, setAskOff] = useState(false);
  const bufferIsOn = !!settings?.bufferEnabled;
  const update = useCallback(
    async (patch: Partial<Settings>) => {
      if (bufferIsOn && patch.bufferEnabled === false) return setAskOff(true);
      return save(patch);
    },
    [save, bufferIsOn],
  );
  const stream = useStreamStatus();
  useAppearance(settings);
  const [clips, refresh] = useClips();
  const [autoList, refreshAuto] = useAutoClips();
  // At launch the window stays hidden until your clips are on the page (then a moment to
  // draw them), so it never opens empty and fills in. A timer, not animation frames: a
  // hidden window gets none. lib.rs opens it anyway after 2 s.
  const told = useRef(false);
  useEffect(() => {
    if (clips === null || told.current) return;
    told.current = true;
    // No cleanup: React's dev double-run would cancel it and never send it again.
    window.setTimeout(() => api.mainReady().catch(() => {}), 60);
  }, [clips]);
  // Everything that plays (Studio, previews) re-renders once the media server's address is known.
  useMediaReady();
  const uploads = useUploads();
  const health = useHealth(clips);
  const [shareReq, setShareReq] = useState<ShareRequest | null>(null);
  const upd = useUpdate();
  // Windows' ransomware protection (Controlled folder access) blocking saves in Videos:
  // a notice, and an "Allow Hindsight" button on any blocked save, instead of steps in
  // Windows Security. Checked at start, when the clips folder changes and after a block.
  const [cfa, setCfa] = useState<CfaStatus | null>(null);
  const checkCfa = useCallback(() => {
    api.cfaStatus().then(setCfa).catch(() => {});
  }, []);
  useEffect(() => checkCfa(), [checkCfa, settings?.clipsDir]);
  const allowRef = useRef<() => void>(() => {});
  const whatsNew = useWhatsNew();
  const [installing, setInstalling] = useState(false);
  // Hiding an update notice is remembered by the notification center.
  const [pendingDelete, setPendingDelete] = useState<PendingDelete | null>(null);
  const [deleting, setDeleting] = useState(false);

  const toast = useCallback((text: string, err = false, sub?: string, action?: ToastAction, actions?: ToastAction[]) => {
    const id = nextId.current++;
    if (err && text.includes("Controlled folder access")) {
      action ??= { label: "Allow Hindsight", run: () => allowRef.current() };
      checkCfa();
    }
    // The same message already showing (a failed upload reports both as an event and as
    // the call's error): keep the first, which has the buttons.
    setToasts((t) => (t.some((x) => x.text === text && !!x.err === err) ? t : [...t.slice(-2), { id, text, err, sub, action, actions }]));
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), actions ? 12000 : err || action ? 8000 : 4500);
  }, [checkCfa]);
  const [allowing, setAllowing] = useState(false);
  const allowCfa = useCallback(() => {
    setAllowing(true);
    api
      .allowCfa()
      .then((st) => {
        setCfa(st);
        toast("Hindsight is allowed", false, "Windows lets it save and edit clips in your folder now.");
      })
      .catch((e) => toast(errText(e), true))
      .finally(() => setAllowing(false));
  }, [toast]);
  allowRef.current = allowCfa;
  // For the upload error notice: the clip's size and the Catbox setting, read when it fails.
  const clipsNow = useRef(clips);
  clipsNow.current = clips;
  const settingsNow = useRef(settings);
  settingsNow.current = settings;
  const dropToast = (id: number) => setToasts((t) => t.filter((x) => x.id !== id));

  // Same game under different folder names (this PC vs the NAS): a notice once,
  // a banner until it's dealt with, and the merge dialog.
  const [similar] = useSimilarFolders();
  const [mergeOpen, setMergeOpen] = useState(false);
  const onMerged = useCallback(
    (target: string, out: MoveOutcome) => {
      if (out.failed.length) {
        const [file, why] = out.failed[0];
        toast(`${out.failed.length} file${out.failed.length === 1 ? "" : "s"} couldn't be moved into “${target}”`, true, `${file.split("\\").pop()}: ${why}`);
      } else {
        const undo = () =>
          api
            .undoLastMove()
            .then(() => toast("Put the folders back as they were"))
            .catch((e) => toast(errText(e), true));
        toast(`Merged into “${target}”`, false, "On this PC and the NAS. New clips go there too.", { label: "Undo", run: undo });
      }
    },
    [toast],
  );
  // Share: ask first (unless turned off in Settings → Sharing), then upload.
  // Share always asks first: nothing uploads until Upload is pressed in the dialog.
  const requestShare = useCallback((r: ShareRequest) => setShareReq(r), []);

  const showBanner =
    upd && !upd.blocked && (upd.stage === "ready" || upd.stage === "available") && upd.version;
  const [askUpdate, setAskUpdate] = useState(false);
  const interrupts = updateInterrupts(status);
  const jobsNow = useJobs();
  // An update waits for every save the window has going (between its steps too).
  const holding = jobsNow.length > 0;
  useEffect(() => {
    api.holdUpdates(holding).catch(() => {});
  }, [holding]);
  const installNow = async () => {
    setInstalling(true);
    // Never mid-trim: Hindsight waits for it, then restarts.
    if (jobsNow.length) toast("Updating once the trim is done", false, "Hindsight restarts when it's saved.");
    try {
      await api.installUpdate();
    } catch (e) {
      toast(errText(e), true);
      setInstalling(false);
      setAskUpdate(false);
    }
  };
  // Restarting would stop a recording or pause capture mid-game: say so and ask first.
  const requestInstall = () => (interrupts.length ? setAskUpdate(true) : installNow());
  const closeAskUpdate = useCallback(() => setAskUpdate(false), []);

  // Studio's Back goes to the page the clip was opened from (a list, Cleanup, Montage…),
  // where that clip flickers for a moment (Library does its own, with its scroll spot).
  const [backView, setBackView] = useState<View>("clips");
  // The list it was opened from, in the order it shows there: Studio's previous and next clip.
  const [openedFrom, setOpenedFrom] = useState<string[]>([]);
  const openInStudio = useCallback((path: string, list?: string[]) => {
    if (viewNow.current !== "studio") {
      setBackView(viewNow.current);
      // Clips draws only the cards in sight, so it says its list itself; the other pages draw them all.
      const drawn = () => [...document.querySelectorAll<HTMLElement>(".main > .page:not([hidden]) [data-path]")].map((el) => el.dataset.path!);
      setOpenedFrom(list ?? (isList(viewNow.current) ? [] : [...new Set(drawn())]));
    }
    setStudioPath(path);
    setView("studio");
  }, [setView]);
  // The Discord status says "Editing clips" in the Studio and "Browsing clips" elsewhere,
  // while the window shows.
  useEffect(() => {
    const tell = () => api.discordWindow(document.hidden ? null : view === "studio").catch(() => {});
    tell();
    document.addEventListener("visibilitychange", tell);
    return () => document.removeEventListener("visibilitychange", tell);
  }, [view]);
  const beside = useMemo(
    () => besideClip(studioPath, openedFrom, [...(clips ?? []), ...(autoList ?? [])].map((c) => c.path)),
    [studioPath, openedFrom, clips, autoList],
  );
  const stepClip = useCallback((to: string) => {
    const go = () => setStudioPath(to);
    if (studioUnsaved.current) setAskLeave({ go });
    else go();
  }, []);
  const cameFromStudio = useRef(false);
  useEffect(() => {
    const was = cameFromStudio.current;
    cameFromStudio.current = view === "studio";
    if (!was || view === "studio" || isList(view) || !studioPath) return;
    const f = requestAnimationFrame(() => {
      const page = document.querySelector<HTMLElement>(".main > .page:not([hidden])");
      if (page) flashClip(page, studioPath);
    });
    return () => cancelAnimationFrame(f);
  }, [view, studioPath]);

  // Auto clips: kept (they move to Clips, with the name, tags and spoiler mark they have
  // here) or deleted, from their page or with one open in Studio.
  const studioNow = useRef(studioPath);
  studioNow.current = studioPath;
  const autoOpen = (studioPath && autoList?.find((c) => c.path === studioPath)) || null;
  const keepAutos = useCallback(
    async (list: AutoClip[]): Promise<Kept> => {
      const out: Kept = { kept: [], failed: "" };
      for (const clip of list) {
        try {
          out.kept.push({ clip, path: await api.keepAutoClip(clip.path) });
        } catch (e) {
          out.failed ||= errText(e);
        }
      }
      if (out.kept.length) {
        const s = settingsNow.current;
        const clipTitles = { ...(s?.clipTitles ?? {}) };
        const clipTags = { ...(s?.clipTags ?? {}) };
        const spoilers = [...(s?.spoilers ?? [])];
        let renamed = false;
        for (const { clip, path } of out.kept) {
          const [was, now] = [tagKey(clip.path), tagKey(path)];
          clipTitles[now] = clipTitles[was] || clip.title;
          if (was === now) continue;
          // Its name was taken in the game's folder, so it got another one.
          renamed = true;
          if (clipTags[was]) clipTags[now] = clipTags[was];
          if (spoilers.includes(was)) spoilers.push(now);
        }
        // Open in Studio (or the one you just left): carry on with the clip where it is now.
        const open = out.kept.find((k) => k.clip.path === studioNow.current);
        if (open) {
          setMovedFrom({ from: open.clip.path, to: open.path });
          setStudioPath(open.path);
        }
        await update(renamed ? { clipTitles, clipTags, spoilers } : { clipTitles }).catch((e) => toast(errText(e), true));
      }
      await refreshAuto();
      return out;
    },
    [update, refreshAuto, toast],
  );
  const deleteAutos = useCallback(
    async (list: AutoClip[]) => {
      // Let go of one that's open in Studio, or Windows won't let it be moved.
      if (list.some((c) => c.path === studioNow.current)) {
        setStudioPath(null);
        await new Promise((r) => setTimeout(r, 200));
      }
      try {
        const res = await api.deleteAutoClips(list.map((c) => c.path));
        const n = res.deleted.length;
        if (n)
          toast(`Deleted ${n} auto clip${n === 1 ? "" : "s"}`, false, undefined, {
            label: "Undo",
            run: () =>
              void api
                .restoreClips(res.deleted)
                .then(() => refreshAuto())
                .catch((e) => toast(errText(e), true)),
          });
        if (res.failed.length) toast(`Couldn't delete ${res.failed.length} auto clip${res.failed.length === 1 ? "" : "s"}`, true, res.failed[0][1]);
      } catch (e) {
        toast(errText(e), true);
      }
      await refreshAuto();
    },
    [refreshAuto, toast],
  );
  // A clip just saved flies into Clips too, once it's in the list. Its picture is the one
  // its card shows; while you play none is made for this, a plain tile flies instead.
  const arriving = useRef<string[]>([]);
  const [arrived, setArrived] = useState(0);
  const gameNow = useRef(false);
  gameNow.current = !!status?.game;
  useEffect(() => {
    const here = clips?.filter((c) => arriving.current.includes(c.path)) ?? [];
    if (!here.length) return;
    arriving.current = arriving.current.filter((p) => !here.some((c) => c.path === p));
    if (!canFly()) return;
    const { path, modified } = here[0];
    const key = String(modified);
    void (async () => {
      let src = api.thumbNow(path, key);
      if (!src && !gameNow.current) src = await Promise.race([api.thumbnail(path, key).catch(() => null), new Promise<null>((r) => setTimeout(() => r(null), 3000))]);
      for (let i = 0; !src && gameNow.current && i < 8; i++) {
        await new Promise((r) => setTimeout(r, 250));
        src = api.thumbNow(path, key);
      }
      const pic = src ? new Image() : null;
      if (pic && src) {
        pic.src = src;
        await pic.decode().catch(() => {});
      }
      const at = document.querySelector(".toasts")?.getBoundingClientRect();
      const width = 208;
      const height = 117;
      const bottom = at?.height ? at.top - 12 : window.innerHeight - 32;
      flyToClips({ left: window.innerWidth - width - 20, top: Math.max(20, bottom - height), width, height }, pic, { appear: true, plus: here.length });
    })();
  }, [clips, arrived]);

  /** Ask first; resolves true if the clips were deleted. */
  const requestDelete = useCallback(
    (paths: string[]) => new Promise<boolean>((resolve) => setPendingDelete({ paths, resolve })),
    [],
  );

  // Clips to add to a collection (the picker is open while set).
  const [collecting, setCollecting] = useState<string[] | null>(null);
  /** The collections any of these clips are in, by name. */
  const collectionsWith = (paths: string[]) => {
    const keys = new Set(paths.map(spoilerKey));
    return (settings?.collections ?? []).filter((c) => c.clips.some((k) => keys.has(k))).map((c) => c.name);
  };

  const confirmDelete = async () => {
    if (!pendingDelete) return;
    const { paths, resolve } = pendingDelete;
    setDeleting(true);
    // Let go of a clip that's open in Studio, or Windows won't let it be moved.
    if (studioPath && paths.includes(studioPath)) {
      setStudioPath(null);
      await new Promise((r) => setTimeout(r, 200));
    }
    resolve(await removeClips(paths));
    setDeleting(false);
    setPendingDelete(null);
  };

  /** Deletes them (with Undo); true if any were. */
  const removeClips = async (paths: string[]) => {
    leave(paths);
    try {
      const res = await api.deleteClips(paths);
      stay(res.failed.map(([p]) => p));
      const n = res.deleted.length;
      // Deleted clips leave your collections (Undo puts them back).
      const collBefore = settings?.collections ?? [];
      if (n && collBefore.length) {
        const gone = new Set(res.deleted.map(spoilerKey));
        if (collBefore.some((c) => c.clips.some((k) => gone.has(k)))) update({ collections: collBefore.map((c) => ({ ...c, clips: c.clips.filter((k) => !gone.has(k)) })) });
      }
      if (n) {
        const restore = () =>
          api
            .restoreClips(res.deleted)
            .then((k) => {
              if (collBefore.length) update({ collections: collBefore });
              toast(`Restored ${k} clip${k === 1 ? "" : "s"}`);
            })
            .catch((e) => toast(errText(e), true));
        toast(`Deleted ${n} clip${n === 1 ? "" : "s"}`, false, undefined, { label: "Undo", run: restore });
      }
      if (res.failed.length) {
        const [path, why] = res.failed[0];
        toast(
          `Couldn't delete ${res.failed.length} clip${res.failed.length === 1 ? "" : "s"}`,
          true,
          `${path.split("\\").pop()}: ${why}`,
        );
      }
      refresh();
      return n > 0;
    } catch (e) {
      stay(paths);
      toast(errText(e), true);
      return false;
    }
  };

  const removeNow = useRef(removeClips);
  removeNow.current = removeClips;

  // Clips made into one: it takes over their tags, title, spoiler mark and places in collections.
  const joined = useCallback(
    (made: string, from: string[]) => {
      const s = settingsNow.current;
      if (!s) return;
      const [key, keys] = [tagKey(made), from.map(tagKey)];
      const tags = [...new Set(from.flatMap(tagIdsOf))];
      const title = keys.map((k) => s.clipTitles?.[k]).find(Boolean);
      const spoilers = s.spoilers ?? [];
      const into = (clips: string[]) => {
        const at = clips.findIndex((k) => keys.includes(k));
        return at < 0 ? clips : [...clips.slice(0, at), key, ...clips.slice(at)];
      };
      return update({
        ...(tags.length ? { clipTags: { ...s.clipTags, [key]: tags } } : {}),
        ...(title ? { clipTitles: { ...s.clipTitles, [key]: title } } : {}),
        ...(keys.some((k) => spoilers.includes(k)) ? { spoilers: [...new Set([...spoilers, key])] } : {}),
        ...(s.collections?.length ? { collections: s.collections.map((c) => ({ ...c, clips: into(c.clips) })) } : {}),
      });
    },
    [update],
  );
  const combineClips = useCallback(
    async (paths: string[]) => {
      // It takes the newest one's name and date (dates set when they were saved).
      const list = clipsNow.current?.filter((c) => paths.includes(c.path)) ?? [];
      if (list.length !== paths.length) return false;
      const dated = list.reduce((a, b) => (b.modified > a.modified ? b : a)).path;
      started(paths, "Combining");
      const un = listen<{ path: string; pct: number }>("edit-progress", (e) => {
        if (e.payload.path === dated) paths.forEach((p) => progress(p, e.payload.pct));
      });
      let made = "";
      try {
        made = await api.combineClips(paths, dated);
        await joined(made, paths);
      } catch (e) {
        // Made, but what it takes over wasn't saved: the originals stay.
        toast(made ? "Combined, but the originals were kept" : "Couldn't combine them", true, errText(e));
        return false;
      } finally {
        finished(paths, made ? [made] : []);
        void un.then((f) => f());
        refresh();
      }
      toast(`Combined ${paths.length} clips into one`, false, made.split("\\").pop());
      return removeNow.current(paths);
    },
    [joined, refresh, toast],
  );

  // An MP3 just saved: the Clips page goes to its card, which comes in a moment.
  const seeInClips = useCallback(
    (path: string) => {
      setView("clips");
      let tries = 40;
      const look = () => {
        const page = document.querySelector(".lib-page");
        if (!(page && flashClip(document, path)) && --tries > 0) window.setTimeout(look, 100);
      };
      window.setTimeout(look, 100);
    },
    [setView],
  );
  // A clip's menu: "Save as MP3", and "Save as MP4…" once you've said which kind (MakeMp4).
  const [mp4Of, setMp4Of] = useState<{ clip: ClipFile; codec: string } | null>(null);
  const convert = useCallback(
    async (path: string, label: string, make: () => Promise<string>) => {
      started([path], label);
      const un = listen<{ path: string; pct: number }>("edit-progress", (e) => e.payload.path === path && progress(path, e.payload.pct));
      let made = "";
      try {
        made = await make();
        const file = made;
        const sound = /\.mp3$/i.test(file);
        toast("Saved", false, file.split("\\").pop(), sound ? { label: "See it", run: () => seeInClips(file) } : { label: "Show", run: () => void api.reveal(file).catch(() => {}) });
        if (sound && viewNow.current === "clips") seeInClips(file);
      } catch (e) {
        toast(errText(e), true, path.split("\\").pop());
      } finally {
        finished([path], made ? [made] : []);
        void un.then((f) => f());
        refresh();
      }
    },
    [refresh, toast, seeInClips],
  );
  const convertClip = useCallback(
    (clip: ClipFile, to: "mp3" | "mp4", codec: string) =>
      to === "mp4" ? setMp4Of({ clip, codec }) : void convert(clip.path, "Saving MP3", () => api.exportAudio(clip.path, 0, 0, null, "audio")),
    [convert],
  );

  const cancelDelete = useCallback(() => {
    setPendingDelete((p) => {
      p?.resolve(false);
      return null;
    });
  }, []);

  // A frozen clip getting its picture from the match's replay.
  const [replayFix, setReplayFix] = useState<{ clip: string; found?: { replay: string; at: ReplayMatch } } | null>(null);
  useEffect(
    () =>
      watchForReplays(
        () => clipsNow.current ?? [],
        (clip, replay, at) =>
          toast(`This matches a clip that froze (${clipWhen(clip.modified)})`, false, "Same moment, matched by its sound. Put your sound on this picture?", undefined, [
            { label: "Combine them", run: () => setReplayFix({ clip: clip.path, found: { replay, at } }) },
            { label: "Not now", run: () => {} },
          ]),
      ),
    [toast],
  );

  useEffect(() => {
    const a = listen<string>("clip-saved", (e) => {
      // Not shown later if the window is hidden now: only clips you see arrive.
      if (canFly()) {
        arriving.current.push(e.payload);
        setArrived((n) => n + 1);
      }
      toast("Clip saved", false, e.payload.split("\\").pop(), { label: "Trim", run: () => openInStudio(e.payload) });
    });
    const b = listen<string>("clip-error", (e) => toast(e.payload, true));
    // A League match just ended: how many auto clips it left.
    const ac = listen<number>("auto-clips-ready", (e) =>
      toast(`${e.payload} auto clip${e.payload === 1 ? "" : "s"} from your last match`, false, undefined, { label: "Look", run: () => setView("auto") }),
    );
    // Live: back on air after a drop (drops and the end of a stream come as clip-error).
    const sn = listen<string>("stream-notice", (e) => toast(e.payload));
    // Go live pressed (Alt+F8) before streaming was set up: the setup opens.
    const ss = listen("stream-setup", () => {
      setView("live");
      setStreamSetup(true);
    });
    const c = listen<string>("open-in-studio", (e) => openInStudio(e.payload));
    const d = listen<View | "updates">("show-view", (e) => {
      // The tray's Check for updates: Settings → App, where the result shows.
      if (e.payload === "updates") settingsGoTo("app");
      setView(e.payload === "updates" ? "settings" : e.payload);
    });
    // Uploads (also automatic ones): say when the link is ready, or why it failed.
    const u = listen<UploadProgress>("upload-progress", (e) => {
      const p = e.payload;
      const name = p.path.split("\\").pop();
      if (p.stage === "done" && p.url && p.fellBack) {
        // Catbox failed, so it went to Litterbox (Settings → Sharing): say so, and how long it lasts.
        const url = p.url;
        const path = p.path;
        const lasts = ({ "1h": "1 hour", "12h": "12 hours", "24h": "24 hours", "72h": "72 hours" } as Record<string, string>)[settingsNow.current?.litterboxTime ?? "72h"] ?? "72 hours";
        toast("Link copied · from Litterbox", false, `${p.fellBack}. Link lasts ${lasts}.`, undefined, [
          { label: "Open", run: () => openUrl(url).catch(() => {}) },
          { label: "Try Catbox again", run: () => api.uploadClip(path, "catbox", p.sound).catch((err) => toast(errText(err), true, name)) },
        ]);
      } else if (p.stage === "done" && p.url) {
        const url = p.url;
        toast(p.warning ? "Link copied, but it won't open on this network" : "Link copied", !!p.warning, p.warning ?? `${name} · ${url.replace(/^https?:\/\//, "").split("?")[0]}`, {
          label: "Open",
          run: () => openUrl(url).catch(() => {}),
        });
      } else if (p.stage === "error") {
        // Try another host, or the same one again, from the notice itself.
        const path = p.path;
        const bytes = p.sound ? undefined : (clipsNow.current?.find((c) => c.path === path)?.size ?? (p.total || undefined));
        const alt = fallbackHost(p.host, bytes, !!settingsNow.current?.catboxShrink);
        const send = (h: UploadHost) => api.uploadClip(path, h, p.sound).catch((err) => toast(errText(err), true, name));
        const label = (h: UploadHost) => UPLOAD_HOSTS.find((x) => x.id === h)?.label ?? h;
        toast(p.error ?? "Upload failed", true, name, undefined, [
          ...(alt ? [{ label: `Try ${label(alt)}`, run: () => send(alt) }] : []),
          { label: "Retry", run: () => send(p.host) },
        ]);
      }
    });
    return () => {
      [a, b, ac, c, d, u, sn, ss].forEach((p) => p.then((f) => f()));
    };
  }, [toast, openInStudio, setView]);

  // Live: Go live (the first time, the setup opens instead).
  const [streamSetup, setStreamSetup] = useState(false);
  const goLive = useCallback(async () => {
    const s = await api.getSettings().catch(() => settings);
    if (!s?.streamReady) {
      setStreamSetup(true);
      return;
    }
    try {
      await api.streamStart();
    } catch (e) {
      toast(errText(e), true);
    }
  }, [settings, toast]);

  // Live is hidden until it's turned on in Settings → Stream (a stream still on air keeps it).
  const liveOn = !!settings?.liveEnabled || stream?.state === "live" || stream?.state === "reconnecting";
  useEffect(() => {
    if (settings && ((!liveOn && view === "live") || (!settings.streamers && view === "stats"))) setView("clips");
  }, [settings, liveOn, view, setView]);

  // Studio has no tab of its own: it opens when you click a clip. Performance
  // only shows in Benchmark mode (Settings → Advanced).
  // Damaged clips (found by the background health check), for their own section.
  const damagedClips = useMemo(
    () => (clips ? clips.filter((c) => health[c.path] && (health[c.path].state === "damaged" || health[c.path].state === "unreadable")) : null),
    [clips, health],
  );

  // Duplicates on this PC (worked out ahead of time, so this is quick).
  const dupes = lastDupes()?.sets.length ?? 0;
  const nasNow = useNasState();
  // Notifications' feed: what the NAS did and the versions that ran here, noted as they happen.
  const activityLog = useActivityLog(nasNow, whatsNew.version);
  const [sortList] = useGameSuggestions(!!settings?.gameDetect);
  const [sortOpen, setSortOpen] = useState(false);
  // A game folder's check: its finds, reviewed in the same dialog (instead of the finder's list).
  const [folderFinds, setFolderFinds] = useState<{ list: GameSuggestion[]; heading: string } | null>(null);
  // Recorder folders that moving into Hindsight emptied: offer to remove them.
  const [oldFolders, setOldFolders] = useState<OldFolder[]>([]);
  const [oldAsk, setOldAsk] = useState<OldFolder | null>(null);
  useEffect(() => {
    if (!clips) return;
    const t = setTimeout(() => api.oldFolders().then((l) => setOldFolders(Array.isArray(l) ? l : [])).catch(() => {}), 1500);
    return () => clearTimeout(t);
  }, [clips, settings?.linkedFolders]);
  // Everything that used to be a banner or a pop-up, in the notification center.
  const notices: Notice[] = [];
  if (showBanner && upd?.version)
    notices.push({
      id: `update:${upd.version}`,
      kind: "update",
      title: `Hindsight ${upd.version} is ${upd.stage === "ready" ? "ready" : "available"}`,
      detail: status?.recording ? "Restarting stops and saves your recording." : "It also installs by itself the next time Hindsight closes.",
      tone: "good",
      actions: [{ label: "Restart to update", run: () => requestInstall(), primary: true }],
    });
  if (cfa?.needsAllow)
    notices.push({
      id: `cfa:${cfa.blocked ? "blocked" : "protected"}`,
      kind: "blocked",
      title: "Windows is blocking Hindsight from saving clips",
      detail: cfa.managed
        ? "Windows' ransomware protection is on and set by your PC's administrator, so allowing Hindsight may not stick. If saves still fail, choose a clips folder outside Videos, Documents and Desktop in Settings."
        : "Windows' ransomware protection is on and guards your clips folder. Allow Hindsight once (Windows asks you to confirm) and your clips stay right where they are.",
      tone: "warn",
      actions: [{ label: allowing ? "Waiting for Windows…" : "Allow Hindsight", run: () => !allowing && allowCfa(), primary: true }],
    });
  // Windows wouldn't start the installer: say why and how, instead of retrying.
  if (upd?.blocked && upd.version)
    notices.push({
      id: `update-blocked:${upd.version}`,
      kind: "update",
      title: `Windows blocked the update to ${upd.version}`,
      detail:
        "Smart App Control (or another Windows security setting) stops apps that aren't code-signed. In Windows Security, open App & browser control > Smart App Control settings; if it's On, turn it Off, then try again. Hindsight keeps recording meanwhile.",
      tone: "warn",
      actions: [
        { label: "Try again", run: () => requestInstall(), primary: true },
        // From Explorer, Windows shows its own message, and a way past it where it has one.
        { label: "Run the installer myself", run: () => void api.showUpdateInstaller().catch((e) => toast(errText(e), true)) },
        { label: "Download page", run: () => void openUrl(DOWNLOAD_PAGE).catch(() => {}) },
      ],
    });
  if (similar.length)
    notices.push({
      id: `similar:${similar.map((s) => s.key).join(",")}`,
      kind: "folders",
      title: similar.length === 1 ? "One game is saved under different folder names" : `${similar.length} games are saved under different folder names`,
      detail: spellings(similar[0]) + (similar.length > 1 ? ", and more" : ""),
      actions: [{ label: "Review", run: () => setMergeOpen(true), primary: true }],
    });
  if (damagedClips?.length)
    notices.push({
      id: `damaged:${damagedClips.length}`,
      kind: "damaged",
      title: `${damagedClips.length} damaged clip${damagedClips.length === 1 ? "" : "s"}`,
      detail: "They won't play properly all the way through. You can try to repair them or keep their good part.",
      tone: "warn",
      actions: [{ label: "Open Damaged", run: () => setView("damaged"), primary: true }],
    });
  if (dupes)
    notices.push({
      id: `dupes:${dupes}`,
      kind: "dupes",
      title: `${dupes} clip${dupes === 1 ? " is" : "s are"} saved twice on this PC`,
      detail: "Checked byte for byte. Copies on the NAS never count.",
      actions: [{ label: "Open Cleanup", run: () => setView("cleanup"), primary: true }],
    });
  // Clips offered for Desktop (Discord, the desktop…) are in Cleanup's list, but don't make a notice or the badge.
  const gameSorts = sortList.filter((s) => !forDesktop(s));
  const sureSorts = gameSorts.filter((s) => s.sure).length;
  const closeSorts = gameSorts.length - sureSorts;
  if (gameSorts.length)
    notices.push({
      id: `sort:${sureSorts}:${closeSorts}`,
      kind: "sort",
      title: sureSorts
        ? `Found the game for ${sureSorts} unsorted clip${sureSorts === 1 ? "" : "s"}${closeSorts ? ` (and ${closeSorts} to check)` : ""}`
        : `${closeSorts} unsorted clip${closeSorts === 1 ? "" : "s"} might be a game you play`,
      detail: [...new Set(gameSorts.map((s) => s.game))].slice(0, 3).join(", ") + " and more, from what's on screen. Check them before they move.",
      actions: [
        { label: "Review", run: () => setSortOpen(true), primary: true },
        { label: "Open Cleanup", run: () => setView("cleanup") },
      ],
    });
  for (const f of oldFolders)
    notices.push({
      id: `old:${f.path}`,
      kind: "folders",
      title: `Your ${f.label} folder has no clips left in it`,
      detail: `${f.moved ? `All ${f.moved} of its clips moved into Hindsight. ` : ""}${f.files ? `Only ${f.files} other file${f.files === 1 ? "" : "s"} (${fmtSize(f.bytes)}) ${f.files === 1 ? "is" : "are"} left in it.` : "It's empty."}`,
      // Look inside first: what's left may be worth keeping.
      actions: [
        { label: "Open folder", run: () => api.reveal(f.path).catch((e) => toast(errText(e), true)) },
        { label: "Delete folder…", run: () => setOldAsk(f), primary: true },
      ],
    });
  if (nasNow?.enabled && !nasNow.reachable)
    notices.push(
      nasNow.loginRejected
        ? {
            id: "nas:login-rejected",
            kind: "nas",
            title: "The NAS turned down the saved password",
            detail: "It was probably changed on the NAS. Sign in again; clips keep saving on this PC meanwhile.",
            tone: "warn",
            actions: [
              {
                label: "Sign in again",
                primary: true,
                run: () => {
                  settingsGoTo("nas");
                  setView("settings");
                  requestNasSignIn();
                },
              },
            ],
          }
        : {
            id: `nas:${nasNow.lastError ?? ""}`,
            kind: "nas",
            title: "Can't reach the NAS",
            detail: "Clips keep saving on this PC and copy over once it's back.",
            tone: "warn",
            actions: [{ label: "NAS settings", run: () => (settingsGoTo("nas"), setView("settings")) }],
          },
    );
  const noticeState = useNoticeState(notices);

  // To trim: saved clips nobody has trimmed or edited yet (and not marked "Keep whole").
  const [edited, setEdited] = useState<Set<string>>(new Set());
  const [saves, setSaves] = useState<Set<string>>(new Set());
  useEffect(() => {
    api.wholeSaves().then((l) => setSaves(new Set(l))).catch(() => {});
    api.editedClips().then((l) => setEdited(new Set(l.map((p) => p.toLowerCase())))).catch(() => {});
  }, [clips]);
  const keepWhole = settings?.keepWhole;
  // Each clip's length, from the cache (instant): a clip shorter than its buffer was trimmed.
  const [lengths, setLengths] = useState<Map<string, number>>(new Map());
  useEffect(() => {
    if (!clips?.length) return;
    let alive = true;
    api
      .knownLengths(clips)
      .then((l) => alive && setLengths(new Map(clips.map((c, i) => [c.path, l[i] ?? 0]))))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [clips]);
  const bufferLength = settings?.bufferSeconds;
  // Originals already trimmed into a separate file (another app's "Edits", or a trim saved
  // as a new file): found by their pictures (trim_match.rs), remembered across restarts.
  const [trimmedInto, setTrimmedInto] = useState<Map<string, string>>(new Map());
  useEffect(() => {
    api
      .knownTrimMatches()
      .then((m) => setTrimmedInto((cur) => new Map([...Object.entries(m), ...cur])))
      .catch(() => {});
    const un = listen<{ original: string; into: string }>("trim-matched", (e) =>
      setTrimmedInto((m) => new Map(m).set(e.payload.original, e.payload.into)),
    );
    return () => {
      un.then((f) => f());
    };
  }, []);
  const byLength = useMemo(() => {
    if (!clips) return null;
    // Matched by "<game folder>\<file>", not the whole path: a clip whose copy here
    // was freed up (it's only on the NAS now) is still the same clip, so it stays on
    // To trim, and one trimmed or kept whole before it was freed stays off it.
    const tail = (p: string) => p.replace(/\//g, "\\").toLowerCase().split("\\").slice(-2).join("\\");
    const keep = new Set((keepWhole ?? []).map(tail));
    const done = new Set([...edited].map(tail));
    const untouched = clips.filter(
      (c) => !EDIT_FOLDERS.has(c.folder.toLowerCase()) && !MADE_BY_EDIT.test(c.name) && !done.has(tail(c.path)) && !keep.has(tail(c.path)),
    );
    const whole = wholeSaves(untouched.map((c) => ({ ...c, seconds: lengths.get(c.path) ?? 0 })), saves, bufferLength);
    return untouched.filter((c) => whole.has(c.path));
  }, [clips, edited, saves, keepWhole, lengths, bufferLength]);
  // Same "<game folder>\<file>" matching as above. Both the original and the cut leave
  // To trim: a cut of 55 seconds would otherwise pass for a whole 1-minute save.
  const tailOf = (p: string) => p.replace(/\//g, "\\").toLowerCase().split("\\").slice(-2).join("\\");
  const matchedTails = useMemo(() => new Set([...trimmedInto].flatMap(([o, i]) => [tailOf(o), tailOf(i)])), [trimmedInto]);
  const trimClips = useMemo(() => byLength && byLength.filter((c) => !matchedTails.has(tailOf(c.path))), [byLength, matchedTails]);
  // What each untrimmed clip may have been cut into: shorter clips of the same game saved
  // from a minute before to two weeks after it, nearest first. Checked by their pictures.
  const trimCandidates = useMemo(() => {
    if (!byLength || !clips || !lengths.size) return null;
    const byFolder = new Map<string, ClipFile[]>();
    for (const c of clips) {
      const f = c.folder.toLowerCase();
      (byFolder.get(f) ?? byFolder.set(f, []).get(f)!).push(c);
    }
    const out: { original: string; edits: string[] }[] = [];
    for (const o of byLength) {
      const ol = lengths.get(o.path) ?? 0;
      const shorter = (c: ClipFile) => {
        const l = lengths.get(c.path) ?? 0;
        return l > 0 && ol > 0 ? l < ol - 5 : c.size < o.size * 0.9;
      };
      const edits = (byFolder.get(o.folder.toLowerCase()) ?? [])
        .filter((c) => c.path !== o.path && c.modified >= o.modified - 60_000 && c.modified <= o.modified + CUT_WINDOW && shorter(c))
        .sort((a, b) => a.modified - b.modified)
        .slice(0, 15)
        .map((c) => c.path);
      if (edits.length) out.push({ original: o.path, edits });
    }
    return out;
  }, [byLength, clips, lengths]);
  const candidatesKey = useMemo(() => JSON.stringify(trimCandidates ?? []), [trimCandidates]);
  useEffect(() => {
    if (!trimCandidates?.length) return;
    let alive = true;
    let t = 0;
    // It reads the originals: a little after start-up, and again later if a game is
    // running (or a check is already going), picking up where it left off.
    const run = () =>
      api
        .matchTrims(trimCandidates)
        .then((m) => alive && setTrimmedInto((cur) => new Map([...cur, ...Object.entries(m)])))
        .catch((e) => {
          if (alive && (String(e) === "game" || String(e) === "busy")) t = window.setTimeout(run, 60_000);
        });
    t = window.setTimeout(run, 90_000);
    return () => {
      alive = false;
      clearTimeout(t);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [candidatesKey]);
  // The slow checks go on whenever they may: nobody is using the PC, or you pressed
  // Run cleanup check. The app starts these two; the damage check runs by itself.
  const toCheck = useRef({ clips, trimCandidates });
  toCheck.current = { clips, trimCandidates };
  useEffect(() => {
    let trims = false;
    let alike = false;
    return driveChecks((s) => {
      const { clips, trimCandidates } = toCheck.current;
      if (!clips || s.paused || !(s.away || asked(s))) return;
      if (!trims && (s.trims || unfinished(s.trimsAt))) {
        trims = true;
        api
          .matchTrims(trimCandidates ?? [])
          .then((m) => setTrimmedInto((cur) => new Map([...cur, ...Object.entries(m)])))
          .catch(() => {}) // a game started, or one is already going: looked at again later
          .finally(() => (trims = false));
      }
      if (!alike && (s.alike || unfinished(s.alikeAt))) {
        alike = true;
        // The quick part first, so exact copies show at once.
        const key = dupeKey(clips);
        lookForDupes(key)
          .then(() => lookForDupes(key, true, true))
          .catch(() => {})
          .finally(() => (alike = false));
      }
    });
  }, []);
  // For Cleanup: full-length originals that have their cut in the library too.
  const alreadyTrimmed = useMemo(() => {
    if (!clips) return [];
    const byTail = new Map(clips.map((c) => [tailOf(c.path), c]));
    return [...trimmedInto]
      .map(([o, i]) => ({ original: byTail.get(tailOf(o)), into: byTail.get(tailOf(i)) }))
      .filter((p): p is { original: ClipFile; into: ClipFile } => !!p.original && !!p.into && p.original.path !== p.into.path);
  }, [clips, trimmedInto]);
  // Cleanup's number on the sidebar: duplicates, originals already trimmed, and clips
  // to sort into game folders. Duplicates are looked for in the background a little
  // after the clips change (never while a game runs: it tries again later).
  const dupesVersion = useDupesVersion();
  useEffect(() => {
    if (!clips) return;
    const key = dupeKey(clips);
    if (lastDupes()?.key === key) return;
    let timer = 0;
    const look = () =>
      lookForDupes(key).catch((e) => {
        if (String(e) === "game") timer = window.setTimeout(look, 120_000);
      });
    timer = window.setTimeout(look, 60_000);
    return () => clearTimeout(timer);
  }, [clips]);
  const cleanupCounts = useMemo(() => {
    const kept = settings?.cleanupKept ?? {};
    const known = lastDupes();
    const both = keptTogether(settings?.dupesKept);
    const here = new Set(clips?.map((c) => c.path));
    return {
      overlaps: known && clips ? overlapPairs(known.sets, clips, both, alreadyTrimmed.map((p) => p.original.path)).length : 0,
      dupes: known && clips ? liveSets(known.sets, clips).filter((s) => s.kind !== "overlap" && !both(s.paths.filter((p) => here.has(p)))).length : 0,
      trimmed: alreadyTrimmed.filter((p) => kept[p.original.path] !== p.original.size).length,
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [clips, alreadyTrimmed, settings?.cleanupKept, settings?.dupesKept, dupesVersion]);
  // Cleanup stays loaded once opened, so coming back from Studio finds it as you left it.
  const [cleanupOpened, setCleanupOpened] = useState(false);
  useEffect(() => {
    if (view === "cleanup") setCleanupOpened(true);
  }, [view]);
  // Spoilers: the marks from Settings, blurred again each time you leave a page (but
  // not when you open a clip in Studio, so one you just showed stays shown there).
  useEffect(() => setMarked(settings?.spoilers ?? []), [settings?.spoilers]);
  // Tags: read everywhere from tags.ts, saved here (Settings is App's).
  useEffect(() => setTagState(settings?.tags, settings?.clipTags), [settings?.tags, settings?.clipTags]);
  useEffect(() => setTitleState(settings?.clipTitles), [settings?.clipTitles]);
  useEffect(() => {
    if (!settings) return;
    setDiscordClipSaver(update);
    setTitleSaver((path, title) => {
      const next = { ...(settings.clipTitles ?? {}) };
      const t = title.replace(/\s+/g, " ").trim();
      if (t) next[tagKey(path)] = t;
      else delete next[tagKey(path)];
      update({ clipTitles: next });
    });
  }, [settings, update]);
  useEffect(() => {
    if (!settings) return;
    const withTag = (clipTags: Record<string, string[]>, paths: string[], id: string, on: boolean) => {
      const next = { ...clipTags };
      for (const k of new Set(paths.map(tagKey))) {
        const have = (next[k] ?? []).filter((t) => t !== id);
        if (on) have.push(id);
        if (have.length) next[k] = have;
        else delete next[k];
      }
      return next;
    };
    setTagActions({
      toggle: (paths, id, on) => update({ clipTags: withTag(settings.clipTags ?? {}, paths, id, on) }),
      create: (name, color, paths) => {
        const id = `t${Date.now().toString(36)}`;
        update({ tags: [...(settings.tags ?? []), { id, name, color }], clipTags: withTag(settings.clipTags ?? {}, paths, id, true) });
      },
      remove: (id) => {
        const before = { tags: settings.tags ?? [], clipTags: settings.clipTags ?? {} };
        const tag = before.tags.find((t) => t.id === id);
        const clipTags: Record<string, string[]> = {};
        let n = 0;
        for (const [k, ids] of Object.entries(before.clipTags)) {
          if (ids.includes(id)) n++;
          const rest = ids.filter((t) => t !== id);
          if (rest.length) clipTags[k] = rest;
        }
        update({ tags: before.tags.filter((t) => t.id !== id), clipTags });
        toast(`Deleted the tag ${tag?.name ?? ""}`, false, n ? `Taken off ${n} clip${n === 1 ? "" : "s"}.` : undefined, { label: "Undo", run: () => update(before) });
      },
    });
  }, [settings, update, toast]);
  useEffect(() => {
    if (view !== "studio") hideAll();
  }, [view]);
  const markSpoiler = useCallback(
    (paths: string[], on: boolean) => {
      if (!settings) return;
      const before = settings.spoilers ?? [];
      const keys = paths.map(spoilerKey);
      const next = on ? [...new Set([...before, ...keys])] : before.filter((k) => !keys.includes(k));
      update({ spoilers: next });
      const n = paths.length;
      toast(
        on ? (n === 1 ? "Marked as a spoiler" : `Marked ${n} clips as spoilers`) : n === 1 ? "Not a spoiler any more" : `${n} clips aren't spoilers any more`,
        false,
        on ? "Blurred until clicked, and posted to Discord as a spoiler." : undefined,
        { label: "Undo", run: () => update({ spoilers: before }) },
      );
    },
    [settings, update, toast],
  );
  const [pendingKeepWhole, setPendingKeepWhole] = useState<{ paths: string[]; resolve: (confirmed: boolean) => void } | null>(null);
  const keepClipsWhole = useCallback(
    (paths: string[]) => {
      if (!settings) return;
      update({ keepWhole: [...new Set([...(settings.keepWhole ?? []), ...paths])] });
      toast(paths.length === 1 ? "Kept whole" : `Kept ${paths.length} clips whole`, false, "Taken off To trim.", {
        label: "Undo",
        run: () => update({ keepWhole: (settings.keepWhole ?? []).filter((p) => !paths.includes(p)) }),
      });
    },
    [settings, update, toast],
  );
  const askKeepWhole = useCallback((paths: string[]) => new Promise<boolean>((resolve) => {
    if (!paths.length) { resolve(false); return; }
    setPendingKeepWhole({ paths, resolve });
  }), []);

  // Library → select clips → Move to…: one folder, PC and NAS together, with Undo.
  const moveClipsTo = useCallback(
    async (paths: string[], folder: string) => {
      started(paths); // their cards shimmer while they move
      try {
        const out = await api.moveToFolder(paths, folder);
        finished(paths);
        refresh();
        const failed = out.failed.length;
        toast(
          out.moved ? `Moved ${out.moved} clip${out.moved === 1 ? "" : "s"} to ${folder}` : `Nothing moved: they're already in ${folder}`,
          failed > 0,
          failed ? `${failed} file${failed === 1 ? "" : "s"} couldn't be moved: ${out.failed[0][1]}` : undefined,
          out.moved
            ? {
                label: "Undo",
                run: () =>
                  api
                    .undoLastMove()
                    .then(() => refresh())
                    .catch((e) => toast(errText(e), true)),
              }
            : undefined,
        );
        return true;
      } catch (e) {
        finished(paths);
        toast(errText(e), true);
        return false;
      }
    },
    [refresh, toast],
  );

  // Which list Studio goes back to.
  const [listView, setListView] = useState<ListView>("clips");
  // Lists opened so far (they stay loaded) and the save hotkey they show.
  const [openedLists, setOpenedLists] = useState<Set<ListView>>(() => new Set(["clips"]));
  useEffect(() => {
    setOpenedLists((s) => (s.has(listView) ? s : new Set([...s, listView])));
  }, [listView]);
  const hotkey = settings?.hotkey ?? "Alt+F10";
  useEffect(() => {
    if (isList(view)) setListView(view);
  }, [view]);
  // Behind "Review". Auto clips: only for those who use them (or still have some waiting).
  const showAuto = !!settings?.autoClips || !!autoList?.length || view === "auto";
  const look = useMemo(() => {
    const s = (n: number) => (n === 1 ? "" : "s");
    const { dupes, overlaps, trimmed } = cleanupCounts;
    const autos = autoList?.length ?? 0, trims = trimClips?.length ?? 0, damaged = damagedClips?.length ?? 0;
    const tabs: LookTab[] = [
      ...(showAuto ? [{ id: "auto" as const, label: "Auto clips", n: autos, title: `${autos} auto clip${s(autos)} to keep or delete` }] : []),
      { id: "totrim", label: "To trim", n: trims, title: `${trims} clip${s(trims)} not trimmed yet` },
      {
        id: "cleanup",
        label: "Cleanup",
        n: dupes + overlaps + trimmed + gameSorts.length,
        title:
          [
            dupes && `${dupes} clip${s(dupes)} saved more than once`,
            overlaps && `${overlaps} pair${s(overlaps)} of clips that overlap`,
            trimmed && `${trimmed} original${s(trimmed)} already trimmed`,
            gameSorts.length && `${gameSorts.length} clip${s(gameSorts.length)} to sort into game folders`,
          ]
            .filter(Boolean)
            .join(", ") || "Nothing to clean up",
      },
      { id: "damaged", label: "Damaged", n: damaged, title: `${damaged} damaged clip${s(damaged)}` },
    ];
    return { tabs, go: (id: LookView) => setView(id) };
  }, [showAuto, autoList, trimClips, cleanupCounts, gameSorts, damagedClips, setView]);
  const isLook = (v: View) => look.tabs.some((t) => t.id === v);
  // It opens the one you were on last, unless that's empty and another isn't.
  const lastLook = useRef<View>("totrim");
  useEffect(() => {
    if (view === "auto" || view === "totrim" || view === "cleanup" || view === "damaged") lastLook.current = view;
  }, [view]);
  const lookWaiting = look.tabs.filter((t) => t.n > 0);
  const openLook = () => setView((lookWaiting.find((t) => t.id === lastLook.current) ?? lookWaiting[0])?.id ?? "totrim");
  /** The count on an item, and what it counts */
  const waiting: Partial<Record<NavId, [number, string]>> = {
    look: [lookWaiting.reduce((n, t) => n + t.n, 0), lookWaiting.map((t) => `${t.label} ${t.n}`).join(", ")],
    notifications: [noticeState.shown.length, `${noticeState.shown.length} new`],
  };
  /** [view, label] */
  const nav: [NavId, string][] = [
    ["clips", "Clips"],
    ["collections", "Collections"],
    ["montage", "Montage"],
    // Its matches come from looking up your clips' lobbies.
    ...(settings?.streamers ? ([["stats", "Stats"]] as [NavId, string][]) : []),
    ["sensitivity", "Sensitivity"],
    ...(liveOn ? ([["live", "Live"]] as [NavId, string][]) : []),
    ...(settings?.benchmarkMode ? ([["performance", "Performance"]] as [NavId, string][]) : []),
    ["look", "Review"],
    ["notifications", "Notifications"],
    ["settings", "Settings"],
  ];
  // Each section's tile colour in the sidebar (like Settings' own tiles).
  const navTile: Partial<Record<NavId, string>> = {
    clips: "#2f86e6",
    collections: "#5b6ee1",
    look: "#e08e1a",
    montage: "#a356cc",
    stats: "#3f8f5f",
    sensitivity: "#c2485a",
    live: "#f2542d",
    notifications: "#d9568f",
    performance: "#1f9fb0",
    settings: "#6b7a90",
  };
  // Where Studio's Back goes: the page it was opened from (a list goes back to the list you were on).
  const backTo: View = isList(backView) ? listView : backView;
  const shown = view === "studio" ? backTo : view;
  const navOn = (id: NavId) => (id === "look" ? isLook(shown) : id === shown || id === view);
  const backToClips = useCallback(() => setView(backTo), [backTo, setView]);
  // Mouse back / forward (buttons 4 and 5) and Alt+← / Alt+→, like a browser:
  // back = Studio → your clips, and on the clips → the top;
  // forward = from the clips, reopen the clip you just left.
  useEffect(() => {
    const back = () => {
      if (document.querySelector(".modal-backdrop")) return;
      if (view === "studio") setView(backTo);
      else if (isList(view)) window.dispatchEvent(new Event("rewind-top"));
      else setView("clips");
    };
    const forward = () => {
      if (document.querySelector(".modal-backdrop")) return;
      if (view === backTo && studioPath) setView("studio");
    };
    const onMouse = (e: MouseEvent) => {
      if (e.button === 3 || e.button === 4) {
        e.preventDefault();
        if (e.button === 3) back();
        else forward();
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
        e.preventDefault();
        if (e.key === "ArrowLeft") back();
        else forward();
      }
    };
    window.addEventListener("mouseup", onMouse);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mouseup", onMouse);
      window.removeEventListener("keydown", onKey);
    };
  }, [view, studioPath, backTo, setView]);
  // The open clip's copy on this PC was freed up (it's safely on the NAS): carry on
  // with the NAS copy, same game folder and file name, instead of a dead player.
  const [movedFrom, setMovedFrom] = useState<{ from: string; to: string } | null>(null);
  useEffect(() => {
    if (!studioPath || !clips || clips.some((c) => c.path === studioPath)) return;
    const tail = (p: string) => p.replace(/\//g, "\\").split("\\").slice(-2).join("\\").toLowerCase();
    const want = tail(studioPath);
    const twin = clips.find((c) => c.location === "nas" && tail(c.path) === want);
    if (twin) {
      setMovedFrom({ from: studioPath, to: twin.path });
      setStudioPath(twin.path);
    }
  }, [clips, studioPath]);
  // Turning Benchmark mode off while on its page, or the open clip going away
  // (deleted): go back to the clips.
  useEffect(() => {
    if (view === "performance" && settings && !settings.benchmarkMode) setView("clips");
    // The clip open in Studio was deleted: back to the list you opened it from (NAS
    // clips, To trim, a folder…), not always Clips.
    else if (view === "studio" && !studioPath) setView(backTo);
  }, [view, settings, studioPath, backTo, setView]);

  const seenTip = (id: string) => void update({ tipsSeen: [...new Set([...(settings?.tipsSeen ?? []), id])] }).catch(() => {});
  // One tip at a time: Ready's comes first.
  const lookTip = !!settings && !settings.setupGuide && view !== "studio" && !!settings.tipsSeen?.includes("ready") && !settings.tipsSeen.includes("look");

  return (
    // In Studio the clip gets the room: the sidebar shows icons only
    // (App.css, .in-studio). The names come back on the other pages.
    <div className={`shell side-${view === "studio" || settings?.sidebar === "icons" ? "icons" : "names"} ${view === "studio" ? "in-studio" : ""}`}>
      {/* The sidebar, open with the names next to the icons; or (Settings → Look) a slim
          rail of icons, each one's name showing on hover or keyboard focus. */}
      <nav className="nav" aria-label="Hindsight" ref={navRef}>
        <div className="brand" title={`Hindsight${upd?.current ? ` ${upd.current}` : ""} (beta)`}>
          <img src={logo} alt="Hindsight" width={32} height={32} />
        </div>
        {nav.map(([id, label]) => (
          <Fragment key={id}>
          {id === "notifications" && (
          <SideStatus
            status={status}
            hotkey={settings?.hotkey ?? "Alt+F10"}
            recordHotkey={settings?.recordingEnabled ? settings.recordHotkey : null}
            stream={stream}
            streamHotkey={settings?.streamHotkey ?? "Alt+F8"}
            onGoLive={liveOn ? goLive : undefined}
            camera={settings ? settings.cameraEnabled : null}
            onCamera={(on) => update({ cameraEnabled: on }).catch((e) => toast(errText(e), true))}
            onToast={(t, err) => toast(t, !!err)}
            onOpenClip={openInStudio}
            tip={!!settings && !settings.setupGuide && view !== "studio" && !settings.tipsSeen?.includes("ready")}
            onTipDone={() => seenTip("ready")}
            buffer={settings?.bufferEnabled ?? null}
            onBuffer={(on) => update({ bufferEnabled: on }).catch((e) => toast(errText(e), true))}
            customArea={!!settings?.captureArea}
            onSyncWhilePlaying={() => update({ nasSyncWhileGaming: true }).then(() => toast("Syncing to the NAS while you play (turn it off in Settings → Storage → NAS)")).catch((e) => toast(errText(e), true))}
            onFitScreen={() => update({ captureArea: null }).then(() => toast("Recording the whole screen again")).catch((e) => toast(errText(e), true))}
          />
          )}
          <button
            className={`nav-item ${navOn(id) ? "on" : ""}`}
            onClick={() => {
              logUi(`navigation: section clicked: ${id}`);
              if (id === "look") {
                if (lookTip) seenTip("look");
                if (isList(view) && isLook(view)) window.dispatchEvent(new Event("rewind-top"));
                else if (!isLook(view)) openLook();
              } else if (id === view && isList(id)) window.dispatchEvent(new Event("rewind-top"));
              else setView(id);
            }}
            data-view={id}
            style={id === "look" ? ({ anchorName: "--look" } as React.CSSProperties) : undefined}
            aria-label={waiting[id]?.[0] ? `${label}, ${waiting[id][1]}` : label}
            aria-current={navOn(id) ? "page" : undefined}
          >
            <span className="nav-tile" style={{ "--tile": navTile[id] ?? "#6b7a90" } as React.CSSProperties} aria-hidden="true">
              <NavIcon name={id as NavIconName} />
            </span>
            <span className="nav-label" role="tooltip">
              {label}
              {id === "montage" && <span className="beta-tag">BETA</span>}
              {!!waiting[id]?.[0] && <small className="nav-counts">{waiting[id][1]}</small>}
            </span>
            {!!waiting[id]?.[0] && <span className="nav-badge" title={waiting[id][1]}>{waiting[id][0]}</span>}
          </button>
          {id === "look" && lookTip && (
            <div className="look-tip">
              <Tip place="right" title="To trim, Cleanup and Damaged" pulses={6} onDone={() => seenTip("look")}>
                They're all behind this one icon now. Switch between them at the top of the page.
              </Tip>
            </div>
          )}
          </Fragment>
        ))}
      </nav>
      <LookContext.Provider value={look}>
      <main className="main">
        {/* Every clip list you've opened stays loaded (hidden) behind the others,
            Studio and Settings, so switching back to it is instant. */}
        {LIST_VIEWS.filter((v) => v === listView || openedLists.has(v)).map((v) => (
          <Library
            key={v}
            active={isList(view) && listView === v}
            clips={v === "damaged" ? damagedClips : v === "totrim" ? trimClips : clips}
            mode={v}
            onOpen={openInStudio}
            onToast={toast}
            onChanged={refresh}
            onDelete={requestDelete}
            hotkey={hotkey}
            uploads={uploads.progress}
            links={uploads.history}
            focusPath={listView === v ? studioPath : null}
            onShare={requestShare}
            onConvert={convertClip}
            health={health}
            onKeepWhole={v === "totrim" ? askKeepWhole : undefined}
            onSpoiler={markSpoiler}
            onCollect={setCollecting}
            onCombine={v === "damaged" ? undefined : combineClips}
            onMoveTo={v === "damaged" ? undefined : moveClipsTo}
            sortList={sortList}
            onSettings={() => setView("settings")}
            onSortReview={() => setSortOpen(true)}
            onReviewList={(list, heading) => {
              setFolderFinds({ list, heading });
              setSortOpen(true);
            }}
          />
        ))}
        {(view === "cleanup" || cleanupOpened) && settings && (
          <Cleanup
            active={view === "cleanup"}
            clips={clips}
            settings={settings}
            update={update}
            onOpen={openInStudio}
            onDelete={requestDelete}
            onRemove={(p) => void removeNow.current(p)}
            onJoined={(made, from) => void joined(made, from)?.catch((e) => toast(errText(e), true))}
            onToast={toast}
            onChanged={refresh}
            sortList={sortList}
            onSortReview={() => setSortOpen(true)}
            alreadyTrimmed={alreadyTrimmed}
          />
        )}
        <Suspense fallback={null}>
        {view === "auto" && settings && (
          <AutoClipsPage list={autoList} settings={settings} onKeep={keepAutos} onDelete={deleteAutos} onToast={toast} onOpen={openInStudio} onSettings={() => {
              settingsGoTo("auto");
              setView("settings");
            }} />
        )}
        {view === "montage" && <MontageView clips={clips} untrimmed={trimClips} onOpen={openInStudio} />}
        {view === "collections" && settings && <CollectionsPage clips={clips} settings={settings} update={update} onOpen={openInStudio} onToast={toast} />}
        {view === "stats" && settings?.streamers && <StatsPage clips={clips} onOpen={openInStudio} />}
        {view === "sensitivity" && <SensitivityPage clips={clips} />}
        {view === "live" && settings && (
          <LivePage
            settings={settings}
            update={update}
            status={status}
            stream={stream}
            onGoLive={goLive}
            onSetup={() => setStreamSetup(true)}
            onToast={(t, err) => toast(t, !!err)}
          />
        )}
        {view === "notifications" && <NotificationsPage state={noticeState} whatsNew={whatsNew} clips={clips} log={activityLog} onOpen={openInStudio} />}
        {askOff && (
          <ConfirmDialog
            title="Turn off the replay buffer?"
            confirmLabel="Turn off"
            cancelLabel="Keep it on"
            danger
            onConfirm={() => {
              setAskOff(false);
              save({ bufferEnabled: false }).catch((e) => toast(errText(e), true));
            }}
            onCancel={() => setAskOff(false)}
          >
            You can't save clips until you turn it back on. Your saved clips stay as they are.
          </ConfirmDialog>
        )}
        {askLeave && (
          <ConfirmDialog
            title="Leave without saving?"
            confirmLabel="Leave"
            cancelLabel="Keep editing"
            danger
            onConfirm={() => {
              studioUnsaved.current = false;
              askLeave.go();
              setAskLeave(null);
            }}
            onCancel={() => setAskLeave(null)}
          >
            Your changes to this clip aren't saved. Leaving drops them.
          </ConfirmDialog>
        )}
        {view === "studio" && (
          <Studio
            path={studioPath}
            auto={autoOpen}
            onKeepAuto={keepAutos}
            onDeleteAuto={deleteAutos}
            movedFrom={movedFrom && movedFrom.to === studioPath ? movedFrom.from : null}
            clips={clips}
            onOpen={openInStudio}
            onSeeInClips={seeInClips}
            onDone={refresh}
            onDelete={requestDelete}
            onMoveTo={moveClipsTo}
            settings={settings}
            update={update}
            beside={beside}
            onStep={stepClip}
            onBack={backToClips}
            backLabel={nav.find(([id]) => id === backTo)?.[1] ?? "Clips"}
            onSpoiler={markSpoiler}
            uploads={uploads.progress}
            links={uploads.history}
            onShare={requestShare}
            health={health[studioPath ?? ""]}
            onFixReplay={(clip) => setReplayFix({ clip })}
            onSavedElsewhere={(text, out, err) =>
              toast(text, !!err, out ? out.split("\\").pop() : undefined, out ? { label: "Open", run: () => openInStudio(out) } : undefined)
            }
            onRescued={(p) => {
              refresh();
              openInStudio(p);
              toast("Rescued the good part", false, p.split("\\").pop());
            }}
          />
        )}
        {view === "performance" && <Performance />}
        {view === "settings" && settings && (
          <SettingsView
            settings={settings}
            update={update}
            clips={clips}
            onError={(m) => toast(m, true)}
            onInstall={requestInstall}
            installing={installing}
          />
        )}
        </Suspense>
      </main>
      </LookContext.Provider>
      <TagMenu />
      <Intro />
      {streamSetup && settings && (
        <StreamSetupDialog settings={settings} update={update} onClose={() => setStreamSetup(false)} onGoLive={goLive} />
      )}
      {mp4Of && (
        <MakeMp4
          path={mp4Of.clip.path}
          codec={mp4Of.codec}
          start="same"
          noReplace={(mp4Of.clip.path.startsWith("\\\\") || mp4Of.clip.location === "nas") && !inNasFolder(settings, mp4Of.clip.path)}
          inNas={inNasFolder(settings, mp4Of.clip.path)}
          edited={false}
          onMake={(kind, over) => {
            const { path } = mp4Of.clip;
            setMp4Of(null);
            void convert(path, kind === "same" ? "Converting" : "Exporting", () => (kind === "same" ? api.remuxMp4(path, over) : api.exportH264(path, over)));
          }}
          onClose={() => setMp4Of(null)}
        />
      )}
      {shareReq && settings && (
        <ShareConfirm
          req={shareReq}
          settings={settings}
          onClose={() => setShareReq(null)}
          onOpenSettings={() => {
            settingsGoTo("share");
            setView("settings");
          }}
          onError={(m) => toast(m, true)}
        />
      )}
      {askUpdate && upd?.version && (
        <ConfirmUpdate
          version={upd.version}
          reasons={interrupts.length ? interrupts : ["Hindsight closes and reopens on the new version."]}
          busy={installing}
          onConfirm={installNow}
          onCancel={closeAskUpdate}
        />
      )}
      {sortOpen && clips && (
        <GameSortDialog
          list={folderFinds?.list ?? sortList}
          heading={folderFinds?.heading}
          clips={clips}
          onClose={() => {
            setSortOpen(false);
            setFolderFinds(null);
          }}
          onDone={(moved, failed) => {
            setSortOpen(false);
            setFolderFinds(null);
            refresh();
            toast(
              `Moved ${moved} clip${moved === 1 ? "" : "s"} into their game folders`,
              failed > 0,
              failed ? `${failed} couldn't be moved` : undefined,
              {
                label: "Undo",
                run: () =>
                  api
                    .undoLastMove()
                    .then(() => refresh())
                    .catch((e) => toast(errText(e), true)),
              },
            );
          }}
        />
      )}
      {oldAsk && (
        <OldFolderDialog
          folder={oldAsk}
          onClose={() => setOldAsk(null)}
          onDone={() => {
            setOldAsk(null);
            setOldFolders((l) => l.filter((f) => f.path !== oldAsk.path));
            toast(`Moved the old ${oldAsk.label} folder to the Recycle Bin`, false, "Restore it from there if you need it.");
          }}
        />
      )}
      {mergeOpen && (
        <MergeDialog list={similar} onClose={() => setMergeOpen(false)} onMerged={onMerged} onError={(m) => toast(m, true)} />
      )}
      {pendingKeepWhole && (
        <div className="modal-backdrop" onClick={() => { pendingKeepWhole.resolve(false); setPendingKeepWhole(null); }}>
          <div className="modal" role="dialog" aria-modal="true" aria-labelledby="keep-whole-title" onClick={(e) => e.stopPropagation()} onKeyDown={(e) => {
            if (e.key === "Escape") { e.stopPropagation(); pendingKeepWhole.resolve(false); setPendingKeepWhole(null); }
          }}>
            <h2 id="keep-whole-title">{pendingKeepWhole.paths.length === 1 ? "Keep this clip whole?" : `Keep ${pendingKeepWhole.paths.length} clips whole?`}</h2>
            <p className="muted">{pendingKeepWhole.paths.length === 1 ? "This clip will be removed" : "These clips will be removed"} from To trim. The original {pendingKeepWhole.paths.length === 1 ? "file stays" : "files stay"} unchanged.</p>
            <div className="row" style={{ justifyContent: "flex-end" }}>
              <button className="btn" autoFocus onClick={() => { pendingKeepWhole.resolve(false); setPendingKeepWhole(null); }}>Cancel</button>
              <button className="btn primary" onClick={() => { keepClipsWhole(pendingKeepWhole.paths); pendingKeepWhole.resolve(true); setPendingKeepWhole(null); }}>Keep whole</button>
            </div>
          </div>
        </div>
      )}
      {settings?.setupGuide && (
        <Suspense fallback={null}>
          <SetupGuide settings={settings} update={update} onToast={toast} />
        </Suspense>
      )}
      {collecting && settings && <CollectPicker paths={collecting} settings={settings} update={update} onClose={() => setCollecting(null)} onToast={toast} />}
      {pendingDelete && (
        <ConfirmDelete
          paths={pendingDelete.paths}
          collections={collectionsWith(pendingDelete.paths)}
          busy={deleting}
          onConfirm={confirmDelete}
          onCancel={cancelDelete}
          nas={pendingDelete.paths.some((p) => clips?.find((c) => c.path === p && (c.onNas || c.location === "nas")))}
          wholeFolders={wholeFoldersOf(pendingDelete.paths, clips ?? [])}
        />
      )}
      {replayFix && (
        <ReplayFix
          key={replayFix.clip}
          clip={replayFix.clip}
          clips={clips ?? []}
          found={replayFix.found}
          onClose={() => setReplayFix(null)}
          onSaved={(p, done) => {
            setReplayFix(null);
            // Once the players have let go of them.
            if (done.length) setTimeout(() => void removeClips(done), 500);
            refresh();
            openInStudio(p);
            toast("Saved with your sound", false, p.split("\\").pop());
          }}
        />
      )}
      <div className="toasts" aria-live="polite">
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.err ? "err" : ""}`}>
            <div className="toast-bar" />
            <div className="toast-body">
              <span>{t.text}</span>
              {t.sub && <small>{t.sub}</small>}
            </div>
            {t.actions && (
              <div className="toast-actions">
                {t.actions.map((a, i) => (
                  <button
                    key={a.label}
                    className={`btn small ${i === 0 ? "primary" : ""}`}
                    onClick={() => {
                      a.run();
                      dropToast(t.id);
                    }}
                  >
                    {a.label}
                  </button>
                ))}
              </div>
            )}
            {t.action && (
              <button
                className="btn small"
                onClick={() => {
                  t.action!.run();
                  dropToast(t.id);
                }}
              >
                {t.action.label}
              </button>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}

// Make the flyout close itself on Escape.
export function useEscapeToHide() {
  useEffect(() => {
    const f = (e: KeyboardEvent) => e.key === "Escape" && api.hideFlyout();
    window.addEventListener("keydown", f);
    return () => window.removeEventListener("keydown", f);
  }, []);
}
