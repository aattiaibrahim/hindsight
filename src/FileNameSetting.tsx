import { useEffect, useState } from "react";
import { api, Settings } from "./api";
import { Select } from "./Select";
import { SettingLabel } from "./SettingLabel";

/** The same presets as naming.rs (the template, and what it's called). */
const PRESETS: [string, string][] = [
  ["{game} {date} {time}", "Game, date, time"],
  ["{date} {time} {game}", "Date, time, game"],
  ["{game} {date-us} {time12}", "Game, US date, 12-hour time"],
  ["{game} {date-eu} {time}", "Game, day-month-year, time"],
  ["{game} {month}-{day} {time12}", "Game, month-day, 12-hour time"],
];
const CUSTOM = "custom";
/** The last example: each time Storage opens it's there at once, not a moment later. */
let lastExample = "";
const TOKENS = "{game} {date} {time} {date-us} {date-eu} {time12} {year} {month} {day} {hour} {minute} {second} {pc}";

/** Settings → Storage, more options: this PC's name at the end of each file name. */
export function FileNamePc({ s, set }: { s: Settings; set: (p: Partial<Settings>) => void }) {
  return (
    <label className="setting">
      <span>
        <SettingLabel help={<>Adds this PC's name to the end (like " - GAMING-PC"). Only useful if several PCs save to the same NAS folder; without
          it, a name that's already taken there gets " (2)".</>}>Add this PC's name</SettingLabel>
      </span>
      <input
        type="checkbox"
        className="switch"
        aria-label="Add this PC's name"
        checked={s.fileNamePc}
        onChange={(e) => set({ fileNamePc: e.target.checked })}
      />
    </label>
  );
}

/**
 * Settings → Storage: what new clips are called. A preset, or your own template,
 * with an example of the name a clip saved now would get. This PC's name is left
 * out unless you turn that on (FileNamePc).
 */
export function FileNameSetting({ s, set }: { s: Settings; set: (p: Partial<Settings>) => void }) {
  const isPreset = PRESETS.some(([t]) => t === s.fileNameTemplate);
  const [custom, setCustom] = useState(!isPreset);
  const [draft, setDraft] = useState(s.fileNameTemplate);
  const [example, setExample] = useState(lastExample);
  const template = custom ? draft : s.fileNameTemplate;

  useEffect(() => setDraft(s.fileNameTemplate), [s.fileNameTemplate]);
  // The example, a moment after typing stops.
  useEffect(() => {
    const t = setTimeout(() => {
      api
        .previewFileName(template, s.fileNamePc)
        .then((e) => setExample((lastExample = e)))
        .catch(() => {});
    }, 150);
    return () => clearTimeout(t);
  }, [template, s.fileNamePc, s.saveAsMp4]);
  // Save a custom template a moment after typing stops (not on every key).
  useEffect(() => {
    if (!custom || draft === s.fileNameTemplate || !draft.trim()) return;
    const t = setTimeout(() => set({ fileNameTemplate: draft }), 500);
    return () => clearTimeout(t);
  }, [custom, draft, s.fileNameTemplate, set]);

  return (
    <>
      <div className="setting">
        <span>
          <SettingLabel help="What new clips and recordings are called. Clips already saved keep their names (click a clip's name in Studio to rename it).">File names</SettingLabel>
          <small className="file-example" title={example}>
            Example: <b>{example}</b>
          </small>
        </span>
        <Select
          className="select"
          aria-label="File name format"
          value={custom ? CUSTOM : s.fileNameTemplate}
          onChange={(e) => {
            const v = e.target.value;
            if (v === CUSTOM) {
              setCustom(true);
              setDraft(s.fileNameTemplate);
            } else {
              setCustom(false);
              set({ fileNameTemplate: v });
            }
          }}
        >
          {PRESETS.map(([t, label]) => (
            <option key={t} value={t}>
              {label}
            </option>
          ))}
          <option value={CUSTOM}>Custom…</option>
        </Select>
      </div>
      {custom && (
        <div className="setting sub stack-setting">
          <input
            className="text-input"
            style={{ width: "100%", maxWidth: "none" }}
            value={draft}
            maxLength={120}
            spellCheck={false}
            aria-label="Custom file name"
            placeholder="{game} {date} {time}"
            onChange={(e) => setDraft(e.target.value)}
          />
          <small className="muted">You can use {TOKENS}. Anything else is kept as you type it.</small>
        </div>
      )}
    </>
  );
}
