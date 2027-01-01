import { useEffect, useRef, useState } from "react";
import type { ClipFile } from "./api";
import { GameIcon } from "./GameIcon";
import { Icon } from "./icons";
import { Select } from "./Select";
import { SENS_GAMES, fullTurn, scopeIn, sensIn, typed } from "./aimMath";

const KEY = "rewind.sensitivity";
type Saved = { game: string; sens: string; scoped: string; dpi: string };
const EMPTY: Saved = { game: SENS_GAMES[0].name, sens: "", scoped: "1", dpi: "800" };
function load(): Saved {
  try {
    return { ...EMPTY, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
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
  const from = SENS_GAMES.find((g) => g.name === s.game) ?? SENS_GAMES[0];
  const [sens, scoped, dpi] = [s.sens, s.scoped, s.dpi].map(typed);
  const logo = (name: string, size: number) => {
    const key = SENS_GAMES.find((g) => g.name === name)!.folder;
    return <GameIcon name={clips?.find((c) => c.folder.toLowerCase().includes(key))?.folder ?? name} size={size} />;
  };
  // Another game: the same aim in it, not the same number.
  const pick = (name: string) => {
    const to = SENS_GAMES.find((g) => g.name === name)!;
    save({ game: name, sens: sens ? sensIn(to, from, sens).value : "", ...(to.scopes && { scoped: scopeIn(to.scopes[0], from, scoped).value }) });
  };
  const box = (k: "sens" | "scoped" | "dpi", label: string, hint: string) => (
    <label>
      <span>{label}</span>
      <input className="text-input" inputMode="decimal" spellCheck={false} maxLength={8} placeholder={hint} value={s[k]} aria-invalid={s[k].trim() !== "" && !typed(s[k])} onChange={(e) => save({ [k]: e.target.value })} />
    </label>
  );
  return (
    <div className="page sens-page">
      <h1>Sensitivity</h1>
      <div>
        <div className="sens-mine">
          <div>
            <span>Your game</span>
            <Select value={from.name} aria-label="Your game" icon={(n) => logo(n, 18)} onChange={(e) => pick(e.target.value)}>
              {SENS_GAMES.map((g) => <option key={g.name} value={g.name}>{g.name}</option>)}
            </Select>
          </div>
          {box("sens", "Sensitivity", "0.35")}
          {from.scopes && box("scoped", from.scopes[0].label, String(from.scopes[0].same))}
          {box("dpi", "Mouse DPI", "800")}
        </div>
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
        {SENS_GAMES.filter((g) => g !== from).map((g) => (
          <div role="row" key={g.name}>
            <span role="cell" className="sens-game">{logo(g.name, 24)}{g.name}</span>
            <span role="cell" className="sens-main">{sens ? <Copy {...sensIn(g, from, sens)} unit={g.unit} label={`${g.name} sensitivity`} /> : <span className="muted">–</span>}</span>
            <span role="cell" className="sens-scopes">
              {g.scopes?.map((c) => <span key={c.label}><span className="muted">{c.label}</span><Copy {...scopeIn(c, from, scoped)} label={`${g.name}, ${c.label}`} /></span>) ?? <span className="muted">Hip-fire only for now</span>}
            </span>
          </div>
        ))}
      </div>
      <p className="muted">Scopes are matched so small movements at the crosshair feel the same scoped and unscoped.</p>
    </div>
  );
}
