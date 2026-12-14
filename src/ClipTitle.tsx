import { useEffect, useRef, useState } from "react";
import { Pencil } from "lucide-react";
import { saveTitle, titleOf, useTitles } from "./titles";

/**
 * The clip's name at the top of Studio: its title, or its file name when it has none.
 * Click it to type a title; Enter or clicking away saves, Esc cancels, and an empty
 * title takes it off. The title is kept by Hindsight: the file is never renamed here.
 */
export function ClipTitle({
  path,
  disabled,
  fallback = "",
}: {
  path: string;
  /** Shown while it has no name of its own (an auto clip's "Double kill · Ahri") */
  fallback?: string;
  /** While an edit is saving */
  disabled?: boolean;
}) {
  useTitles();
  const title = titleOf(path) || fallback;
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState("");
  const input = useRef<HTMLInputElement>(null);
  // Saving once: Enter, then the blur that follows, mustn't save twice.
  const done = useRef(false);

  useEffect(() => {
    if (editing) {
      done.current = false;
      input.current?.focus();
      input.current?.select();
    }
  }, [editing]);
  // Another clip opened: stop editing this one's name.
  useEffect(() => setEditing(false), [path]);

  const start = () => {
    setText(title);
    setEditing(true);
  };

  const save = () => {
    if (done.current) return;
    done.current = true;
    const next = text.trim();
    if (next !== title) saveTitle(path, next);
    setEditing(false);
  };

  if (editing)
    return (
      <span className="clip-title editing">
        <input
          ref={input}
          className="clip-title-input"
          value={text}
          maxLength={150}
          spellCheck
          placeholder={stem}
          aria-label="Clip name"
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            // Studio's shortcuts (Space, arrows, Esc…) don't apply while typing.
            e.stopPropagation();
            if (e.key === "Enter") {
              e.preventDefault();
              save();
            } else if (e.key === "Escape") {
              e.preventDefault();
              done.current = true;
              setEditing(false);
            }
          }}
          onBlur={() => save()}
        />
      </span>
    );

  return (
    <button
      type="button"
      className="clip-title"
      disabled={disabled}
      title={`${title ? `${title}\n` : ""}${path}\nClick to name this clip`}
      onClick={start}
    >
      <span className="clip-title-text">{title || stem}</span>
      <Pencil className="clip-title-pen" size={15} strokeWidth={2} aria-hidden="true" />
    </button>
  );
}
