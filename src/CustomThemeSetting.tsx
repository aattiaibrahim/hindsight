import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, errText, Settings } from "./api";
import { MAX_THEME_BYTES, themePrompt, themeSafeStart } from "./customTheme";

/** Settings › Look › Custom theme: CSS you (or an AI) wrote, laid over Hindsight's look. */
export function CustomThemeSetting({ s, set }: { s: Settings; set: (p: Partial<Settings>) => void }) {
  const [text, setText] = useState(s.customCss ?? "");
  const [note, setNote] = useState<{ bad: boolean; text: string } | null>(null);
  // Changed elsewhere (an import, another window): show what's saved.
  useEffect(() => setText(s.customCss ?? ""), [s.customCss]);
  const changed = text !== (s.customCss ?? "");
  const say = (t: string, bad = false) => setNote({ bad, text: t });

  const apply = () => {
    if (text.length > MAX_THEME_BYTES) return say("That's too long to be a theme.", true);
    set({ customCss: text, customCssOn: text.trim() !== "" });
    say(text.trim() ? "Theme on." : "Nothing to put on: the box is empty.");
  };
  const copyPrompt = () =>
    navigator.clipboard
      .writeText(themePrompt())
      .then(() => say("Copied. Paste it into an AI, describe the look you want after it, then paste its answer here."))
      .catch(() => say("Couldn't copy it.", true));
  const importFile = async () => {
    const path = await open({ multiple: false, filters: [{ name: "Theme", extensions: ["css"] }] });
    if (typeof path !== "string") return;
    try {
      const css = await api.readTheme(path);
      setText(css);
      set({ customCss: css, customCssOn: css.trim() !== "" });
      say("Theme loaded and on.");
    } catch (e) {
      say(errText(e), true);
    }
  };
  const exportFile = async () => {
    const path = await save({ defaultPath: "hindsight-theme.css", filters: [{ name: "Theme", extensions: ["css"] }] });
    if (!path) return;
    try {
      await api.exportTheme(path, text);
      say("Saved.");
    } catch (e) {
      say(errText(e), true);
    }
  };

  return (
    <div className="custom-theme">
      <div className="custom-theme-top">
        <span>
          Custom theme
          <small>
            {s.customCssOn && s.customCss?.trim() ? (themeSafeStart() ? "Off for now: Hindsight started with Shift held" : "On") : "Off"}
          </small>
        </span>
        <button className="btn small" onClick={copyPrompt} title="A ready-made request for an AI: Hindsight's colour names and what each one paints">
          Copy prompt for AI
        </button>
      </div>
      <textarea
        className="text-input custom-theme-css"
        aria-label="Custom theme CSS"
        spellCheck={false}
        placeholder={":root {\n  --accent: #ff4d8d;\n  --bg: #120c14;\n}"}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setNote(null);
        }}
      />
      <div className="custom-theme-row">
        <button className="btn small primary" onClick={apply} disabled={!changed && !!s.customCssOn === (text.trim() !== "")}>
          Apply
        </button>
        {s.customCssOn && (
          <button className="btn small" onClick={() => (set({ customCssOn: false }), say("Theme off. Your CSS is kept: Apply puts it back on."))}>
            Turn off
          </button>
        )}
        <button className="btn small" onClick={() => void importFile()}>
          Import file…
        </button>
        <button className="btn small" onClick={() => void exportFile()} disabled={!text.trim()}>
          Export
        </button>
        {note && <span className={`custom-theme-note ${note.bad ? "err-text" : "muted"}`}>{note.text}</span>}
      </div>
      <p className="muted custom-theme-help">
        Colours, fonts, corners and spacing, in CSS. Copy prompt for AI gives an AI what it needs, so you only describe the look. Links to the web are left out. If a theme makes Hindsight hard to
        use, hold Shift while Hindsight starts to open it without the theme.
      </p>
    </div>
  );
}
