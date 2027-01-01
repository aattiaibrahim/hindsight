import { useEffect, useRef, useState } from "react";
import { api, type ClipFile } from "./api";
import { GameIcon } from "./GameIcon";
import { Icon } from "./icons";
import { Select } from "./Select";
import { SENS_GAMES, SIEGE_MULTIPLIER, type SensGame, fullTurn, isSiege, scopeIn, sensIn, typed, withFov, withMultiplier } from "./aimMath";

const KEY = "rewind.sensitivity";
/** `scoped`: one per scope of the game. `multiplier`: Siege's; "" is its settings file's. `fov`: by game, where it counts. */
type Saved = { game: string; sens: string; scoped: string[]; dpi: string; multiplier: string; fov: Record<string, string> };
const neutral = (g: SensGame) => g.scopes?.map((c) => String(c.same)) ?? [];
const EMPTY: Saved = { game: SENS_GAMES[0].name, sens: "", scoped: neutral(SENS_GAMES[0]), dpi: "800", multiplier: "", fov: {} };
function load(): Saved {
  try {
    const s = { ...EMPTY, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
    // 0.1.315 kept one scope setting for every game.
    return Array.isArray(s.scoped) ? s : { ...s, scoped: [String(s.scoped)] };
  } catch {
    return EMPTY;
  }
}

/** A number with a button to copy it. */
function Copy({ value, unit = "", label, exact }: { value: string; unit?: string; label: string; exact?: string }) {
  const [done, setDone] = useState<boolean | null>(null);
  const timer = useRef(0);
  useEffect(() => () => clearTimeout(timer.current), []);
  const say = (ok: boolean) => {
    setDone(ok);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setDone(null), 1500);
  };
  return (
    <span>
      <button type="button" className="sens-copy" aria-label={`Copy ${label}: ${value}${unit}`} title={done === false ? "Couldn't copy it" : "Copy"}
        onClick={() => navigator.clipboard.writeText(value).then(() => say(true), () => say(false))}>
        <b>{value}{unit}</b>
        <Icon name={done ? "check" : done === false ? "close" : "copy"} size={14} />
        <span className="sr-only" role="status">{done ? "Copied" : done === false ? "Couldn't copy it" : ""}</span>
      </button>
      {exact && <small>Closest it goes. Exact is {exact}{unit}</small>}
    </span>
  );
}

export function SensitivityPage({ clips }: { clips: ClipFile[] | null }) {
  const [s, setS] = useState(load);
  const save = (p: Partial<Saved>) => {
    const next = { ...s, ...p };
    setS(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {
      // Only remembered for next time.
    }
  };
  const [siege, setSiege] = useState<Awaited<ReturnType<typeof api.siegeAim>>>(null);
  useEffect(() => {
    api.siegeAim().then(setSiege, () => {});
  }, []);
  const multiplier = s.multiplier || String(siege?.multiplier ?? SIEGE_MULTIPLIER);
  // The games you have clips of first.
  const has = (g: SensGame) => !!clips?.some((c) => c.folder.toLowerCase().includes(g.folder));
  const games = SENS_GAMES.map((g) => withFov(withMultiplier(g, typed(multiplier) ?? SIEGE_MULTIPLIER), typed(s.fov[g.folder] ?? "") ?? g.fov)).sort((a, b) => Number(has(b)) - Number(has(a)));
  const from = games.find((g) => g.name === s.game) ?? games.find((g) => g.name === EMPTY.game)!;
  const [sens, dpi] = [s.sens, s.dpi].map(typed);
  const scoped = s.scoped.map(typed);
  const logo = (name: string, size: number) => {
    const key = SENS_GAMES.find((g) => g.name === name)!.folder;
    return <GameIcon name={clips?.find((c) => c.folder.toLowerCase().includes(key))?.folder ?? name} size={size} />;
  };
  // Another game: the same aim in it, not the same number.
  const pick = (name: string) => {
    const to = games.find((g) => g.name === name)!;
    save({ game: name, sens: sens ? sensIn(to, from, sens).value : "", scoped: to.scopes?.map((c) => scopeIn(c, from, scoped).value) ?? [] });
  };
  const box = (label: string, hint: string, value: string, change: (v: string) => void) => (
    <label key={label}>
      <span>{label}</span>
      <input className="text-input" inputMode="decimal" spellCheck={false} maxLength={8} placeholder={hint} value={value} aria-invalid={value.trim() !== "" && !typed(value)} onChange={(e) => change(e.target.value)} />
    </label>
  );
  const extraBox = (g: SensGame) => (isSiege(g) ? multiplierBox : g.fov ? box("FOV", String(g.fov), s.fov[g.folder] ?? String(g.fov), (v) => save({ fov: { ...s.fov, [g.folder]: v } })) : null);
  const multiplierBox = box("Multiplier", String(siege?.multiplier ?? SIEGE_MULTIPLIER), multiplier, (v) => save({ multiplier: v }));
  const scopeBoxes = from.scopes?.map((c, i) => box(c.label, String(c.same), s.scoped[i] ?? "", (v) => save({ scoped: from.scopes!.map((_, j) => (j === i ? v : s.scoped[j] ?? "")) })));
  const manyScopes = (from.scopes?.length ?? 0) > 2;
  return (
    <div className="page sens-page">
      <h1>Sensitivity</h1>
      <div>
        <div className="sens-mine">
          <div>
            <span>Your game</span>
            <Select value={from.name} aria-label="Your game" icon={(n) => logo(n, 18)} onChange={(e) => pick(e.target.value)}>
              {games.map((g) => <option key={g.name} value={g.name}>{g.name}</option>)}
            </Select>
          </div>
          {box("Sensitivity", from.digits ? "0.35" : "50", s.sens, (v) => save({ sens: v }))}
          {extraBox(from)}
          {!manyScopes && scopeBoxes}
          {box("Mouse DPI", "800", s.dpi, (v) => save({ dpi: v }))}
          {isSiege(from) && siege && (
            <button type="button" className="btn" title="Read from Siege's settings file, which isn't changed" onClick={() => save({ sens: String(siege.sens), multiplier: "", scoped: siege.scopes.map(String) })}>
              Use my Siege settings
            </button>
          )}
        </div>
        {manyScopes && <div className="sens-mine sens-each">{scopeBoxes}</div>}
        <p className="muted">
          {!sens ? "Type your sensitivity to see it in every other game." : dpi ? <>A full turn takes <b>{fullTurn(from, sens, dpi).toFixed(1)} cm</b> of mouse movement. Use the same DPI in every game.</> : "Use the same DPI in every game."}
        </p>
      </div>
      <div className="sens-list" role="table" aria-label="The same aim in other games">
        <div role="row" className="sens-head">
          <span role="columnheader">Same aim in</span>
          <span role="columnheader">Sensitivity</span>
          <span role="columnheader">Scopes</span>
        </div>
        {games.filter((g) => g !== from).map((g) => (
          <div role="row" key={g.name}>
            <span role="cell" className="sens-game">{logo(g.name, 24)}{g.name}{extraBox(g) && <span className="sens-mult">{extraBox(g)}</span>}</span>
            <span role="cell" className="sens-main">{sens ? <Copy {...sensIn(g, from, sens)} unit={g.unit} label={`${g.name} sensitivity`} /> : <span className="muted">–</span>}</span>
            <span role="cell" className={(g.scopes?.length ?? 0) > 2 ? "sens-scopes many" : "sens-scopes"}>
              {g.scopes?.map((c) => <span key={c.label}><span className="muted">{c.label}</span><Copy {...scopeIn(c, from, scoped)} label={`${g.name}, ${c.label}`} /></span>) ?? <span className="muted" title="Hip-fire only for now">–</span>}
            </span>
          </div>
        ))}
      </div>
      <p className="muted">Scopes are matched so small movements at the crosshair feel the same scoped and unscoped. Games with no scopes listed are hip-fire only for now.</p>
    </div>
  );
}
