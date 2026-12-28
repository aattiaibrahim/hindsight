import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ClipFile } from "./api";
import { GameIcon } from "./GameIcon";
import { Check, ChevronDown } from "lucide-react";

/** Chips for your most-clipped games; the rest are one click away in "More". */
const TOP = 4;

/** Same game, any spelling: "VALORANT" and "Valorant". */
export const gameKey = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

type Game = { name: string; key: string; count: number; latest: number };

/**
 * Choosing a game without a wall of chips: one row with "All", your most-clipped
 * games, and "More" for a searchable grid of every game with its logo and
 * clip count. The chosen game always shows as a chip.
 */
export function GamePicker({
  clips,
  folder,
  setFolder,
  onNewGame,
}: {
  clips: ClipFile[];
  folder: string;
  setFolder: (f: string) => void;
  /** "+ New game": make a game's folder and move clips into it */
  onNewGame?: () => void;
}) {
  const games = useMemo(() => {
    const by = new Map<string, Game>();
    for (const c of clips) {
      const key = gameKey(c.folder);
      const g = by.get(key) ?? { name: c.folder, key, count: 0, latest: 0 };
      g.count++;
      g.latest = Math.max(g.latest, c.modified);
      // Prefer this PC's spelling for the label.
      if (c.location === "local") g.name = c.folder;
      by.set(key, g);
    }
    return [...by.values()];
  }, [clips]);
  const recent = useMemo(() => [...games].sort((a, b) => b.count - a.count || b.latest - a.latest).slice(0, TOP), [games]);
  const chosen = folder !== "All" && !recent.some((g) => g.key === gameKey(folder)) ? games.find((g) => g.key === gameKey(folder)) : undefined;
  const chips = chosen ? [...recent, chosen] : recent;
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  // No scrollbar in the list: its edges fade out where there's more to scroll to.
  const listBox = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState({ above: false, below: false });
  const edges = () => {
    const el = listBox.current;
    if (!el) return;
    const above = el.scrollTop > 2;
    const below = el.scrollTop + el.clientHeight < el.scrollHeight - 2;
    setMore((m) => (m.above === above && m.below === below ? m : { above, below }));
  };
  const [menuLeft,setMenuLeft] = useState(0);
  useLayoutEffect(() => {
    if (!open) return;
    const position = () => {
      // Kept inside the page it's on (not just the window), so nothing is cut off.
      const rect = box.current?.getBoundingClientRect();
      const page = box.current?.closest(".page, .lib-scroll, main")?.getBoundingClientRect();
      const right = Math.min(window.innerWidth, page?.right ?? window.innerWidth) - 16;
      const width = menu.current?.offsetWidth ?? Math.min(560, window.innerWidth - 32);
      if (rect) setMenuLeft(Math.min(0, right - rect.left - width));
    };
    position(); window.addEventListener("resize",position);
    return () => window.removeEventListener("resize",position);
  },[open]);
  useEffect(() => {
    if (!open) return;
    input.current?.focus({ preventScroll: true });
    const onDown = (e: PointerEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    const onKey = (e: KeyboardEvent) => {
      if(e.key === "Escape") { setOpen(false); box.current?.querySelector<HTMLButtonElement>(".more-chip")?.focus(); }
      if(e.key === "ArrowDown" && document.activeElement === input.current) {e.preventDefault();menu.current?.querySelector<HTMLButtonElement>(".more-item")?.focus();}
    };
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);
  const searching = q.trim() !== "";
  // Which edges fade: again whenever the list opens or changes.
  useLayoutEffect(edges, [open, q, games.length]);
  const list = games.filter((g) => !searching || g.name.toLowerCase().includes(q.trim().toLowerCase())).sort((a, b) => a.name.localeCompare(b.name));
  const row = (g: Game, from: string) => {
    const on = gameKey(folder) === g.key;
    return (
      <button key={from + g.key} aria-pressed={on} className={`more-item ${on ? "on" : ""}`} onClick={() => pick(g.name)}>
        <GameIcon name={g.name} size={22} />
        <span>{g.name}</span>
        <small className="muted">{g.count}</small>
        {on && <Check size={15} strokeWidth={2.5} className="more-check" aria-hidden="true" />}
      </button>
    );
  };
  const pick = (name: string) => {
    setFolder(name);
    setOpen(false);
    setQ("");
  };
  if (games.length < 2 && !onNewGame) return null;
  return (
    <div className="chips game-picker">
      <button className={`chip ${folder === "All" ? "on" : ""}`} onClick={() => setFolder("All")}>
        All
      </button>
      {chips.map((g) => (
        <button key={g.key} className={`chip game-chip ${gameKey(folder) === g.key ? "on" : ""}`} onClick={() => setFolder(g.name)} title={`${g.count} clip${g.count === 1 ? "" : "s"}`}>
          <GameIcon name={g.name} size={16} />
          {g.name}
        </button>
      ))}
      {games.length > 1 && (
        <div className="more-games" ref={box}>
          <button className={`chip more-chip ${open ? "open" : ""}`} onClick={() => setOpen((o) => !o)} aria-expanded={open} title={`All ${games.length} games`}>
            More <ChevronDown size={14} aria-hidden="true" />
          </button>
          {open && (
            <div ref={menu} className="more-menu more-grid" style={{left:menuLeft}} role="dialog" aria-label="Choose a game">
              {/* Search first (Enter picks the top match), then every game A–Z with its
                  logo and clip count, each once; the chosen one is ticked. */}
              <input
                ref={input}
                className="text-input"
                aria-label="Search games"
                placeholder={`Search ${games.length} games…`}
                value={q}
                onChange={(e) => setQ(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && searching && list.length) pick(list[0].name);
                }}
              />
              <div ref={listBox} className={`more-list ${more.above ? "more-above" : ""} ${more.below ? "more-below" : ""}`} onScroll={edges}>
                {list.map((g) => row(g, "a-"))}
                {!list.length && <p className="muted" style={{ margin: 8 }}>No game matches “{q.trim()}”.</p>}
              </div>
              {onNewGame && (
                <button className="btn ghost" onClick={() => { setOpen(false); onNewGame(); }} title="Make a folder for a game and move clips into it">
                  + New game
                </button>
              )}
            </div>
          )}
        </div>
      )}
      {onNewGame && games.length < 2 && (
        <button className="chip new-game-chip" onClick={onNewGame} title="Make a folder for a game and move clips into it">
          + New game
        </button>
      )}
    </div>
  );
}
