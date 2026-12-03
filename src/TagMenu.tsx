import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check, Minus, Plus, Trash2 } from "lucide-react";
import { closeTagMenu, TAG_COLORS, tagActions, tagIdsOf, useTagMenu, useTags } from "./tags";

/**
 * The tag menu: tick the tags a clip (or every selected clip) has, or make a new one
 * with its colour. Opened from a card's tag button, the selection bar, or T in Studio.
 */
export function TagMenu() {
  const menu = useTagMenu();
  const { defs } = useTags();
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [name, setName] = useState("");
  const [color, setColor] = useState(TAG_COLORS[0]);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);

  // A fresh menu: empty name. And the next unused colour, again after each new tag.
  const key = menu ? menu.paths.join("|") + menu.x + menu.y : "";
  useEffect(() => {
    if (menu) setName("");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useEffect(() => {
    if (menu) setColor(TAG_COLORS.find((c) => !defs.some((d) => d.color === c)) ?? TAG_COLORS[defs.length % TAG_COLORS.length]);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, defs.length]);

  // Kept on screen: flipped left / up when it would run off the window.
  useLayoutEffect(() => {
    if (!menu || !box.current) return setPos(null);
    const r = box.current.getBoundingClientRect();
    setPos({
      left: Math.max(8, Math.min(menu.x, window.innerWidth - r.width - 8)),
      top: menu.y + r.height + 8 > window.innerHeight ? Math.max(8, menu.y - r.height) : menu.y,
    });
  }, [key, defs.length]);
  // Typing goes to the name box once it's placed (it's hidden until then, so autoFocus
  // missed, and Enter "clicked" the card that still had focus, opening the clip).
  const placed = !!pos;
  useEffect(() => {
    if (menu && placed) input.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, placed]);

  // Closes on a click elsewhere or Escape.
  useEffect(() => {
    if (!menu) return;
    const down = (e: MouseEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) closeTagMenu();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        closeTagMenu();
      }
    };
    window.addEventListener("mousedown", down, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("keydown", key, true);
    };
  }, [menu]);

  if (!menu) return null;
  const n = menu.paths.length;
  const create = () => {
    const t = name.trim();
    if (!t) return;
    const same = defs.find((d) => d.name.toLowerCase() === t.toLowerCase());
    if (same) tagActions()?.toggle(menu.paths, same.id, true);
    else tagActions()?.create(t, color, menu.paths);
    setName("");
  };

  return (
    <div
      ref={box}
      className="tag-menu"
      role="menu"
      aria-label={n === 1 ? "Tags" : `Tags for ${n} clips`}
      style={pos ? { left: pos.left, top: pos.top } : { left: menu.x, top: menu.y, visibility: "hidden" }}
      onClick={(e) => e.stopPropagation()}
      // Typing a tag name never reaches the library's or Studio's keys (Enter opened the clip).
      onKeyDown={(e) => e.stopPropagation()}
    >
      <div className="tag-menu-head">{n === 1 ? "Tags" : `Tags for ${n} clips`}</div>
      {defs.map((t) => {
        const have = menu.paths.filter((p) => tagIdsOf(p).includes(t.id)).length;
        const state = have === 0 ? "off" : have === n ? "on" : "some";
        return (
          <div key={t.id} className="tag-row">
            <button
              role="menuitemcheckbox"
              aria-checked={state === "on" ? true : state === "some" ? "mixed" : false}
              className="tag-pick"
              onClick={() => tagActions()?.toggle(menu.paths, t.id, state !== "on")}
            >
              <span className={`tag-box ${state}`} style={{ "--tag": t.color } as React.CSSProperties}>
                {state === "on" && <Check size={12} strokeWidth={3} aria-hidden="true" />}
                {state === "some" && <Minus size={12} strokeWidth={3} aria-hidden="true" />}
              </span>
              {t.name}
            </button>
            <button className="tag-del" aria-label={`Delete the tag ${t.name}`} title={`Delete "${t.name}" (from every clip)`} onClick={() => tagActions()?.remove(t.id)}>
              <Trash2 size={13} aria-hidden="true" />
            </button>
          </div>
        );
      })}
      <div className="tag-new">
        <input
          ref={input}
          value={name}
          maxLength={30}
          placeholder={defs.length ? "New tag" : "Your first tag, like Aim"}
          aria-label="New tag's name"
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") create();
          }}
        />
        <button className="btn small" disabled={!name.trim()} onClick={create} aria-label="Add the tag">
          <Plus size={14} aria-hidden="true" />
        </button>
      </div>
      <div className="tag-colors" role="radiogroup" aria-label="New tag's colour">
        {TAG_COLORS.map((c) => (
          <button
            key={c}
            role="radio"
            aria-checked={c === color}
            aria-label={`Colour ${c}`}
            className={`tag-swatch ${c === color ? "on" : ""}`}
            style={{ background: c }}
            onClick={() => setColor(c)}
          />
        ))}
      </div>
    </div>
  );
}
