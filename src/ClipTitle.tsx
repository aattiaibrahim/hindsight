import { useEffect, useRef, useState } from "react";
import { Pencil } from "lucide-react";
import { api, errText } from "./api";
import { saveTitle, titleOf, useTitles } from "./titles";

/**
 * The clip's name at the top of Studio: its title, or its file name when it has none.
 * Click it to type a title; Enter or clicking away saves, Esc cancels, and an empty
 * title takes it off. The title is kept by Hindsight: the file isn't changed. The file
 * name, small beside a title, can still be clicked to rename the file itself (on this
 * PC and its NAS copy together; the extension stays).
 */
export function ClipTitle({
  path,
  onRenamed,
  onError,
  disabled,
}: {
  path: string;
  onRenamed: (newPath: string) => void;
  onError: (message: string) => void;
  /** While an edit is saving (the file mustn't change name under it) */
  disabled?: boolean;
}) {
  useTitles();
  const title = titleOf(path);
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const ext = dot > 0 ? name.slice(dot) : "";
  const [editing, setEditing] = useState<"title" | "file" | null>(null);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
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
  useEffect(() => setEditing(null), [path]);

  const start = (what: "title" | "file") => {
    setText(what === "title" ? title : stem);
    setEditing(what);
  };

  const save = async () => {
    if (done.current) return;
    done.current = true;
    const next = text.trim();
    if (editing === "title") {
      if (next !== title) saveTitle(path, next);
      setEditing(null);
      return;
    }
    if (!next || next === stem) {
      setEditing(null);
      return;
    }
    setBusy(true);
    try {
      const to = await api.renameClip(path, next);
      setEditing(null);
      onRenamed(to);
    } catch (e) {
      onError(errText(e));
      done.current = false;
      input.current?.focus();
    } finally {
      setBusy(false);
    }
  };

  if (editing)
    return (
      <span className="clip-title editing">
        <input
          ref={input}
          className="clip-title-input"
          value={text}
          disabled={busy}
          maxLength={150}
          spellCheck={editing === "title"}
          placeholder={editing === "title" ? stem : undefined}
          aria-label={editing === "title" ? "Clip title" : "File name"}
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
              setEditing(null);
            }
          }}
          onBlur={() => save()}
        />
        <span className="clip-title-ext">{editing === "title" ? "Title, kept by Hindsight" : busy ? "Renaming…" : ext}</span>
      </span>
    );

  return (
    <span className="clip-title-wrap">
      <button
        type="button"
        className="clip-title"
        disabled={disabled}
        title={title ? `${title}\nClick to change the title (the file keeps its name)` : `${path}\nClick to give it a title (the file keeps its name)`}
        onClick={() => start("title")}
      >
        <span className="clip-title-text">{title || name}</span>
        <Pencil className="clip-title-pen" size={15} strokeWidth={2} aria-hidden="true" />
      </button>
      <button type="button" className={`clip-title-file ${title ? "" : "hint"}`} disabled={disabled} title={`${path}\nClick to rename the file`} onClick={() => start("file")}>
        {title ? name : "Rename file"}
      </button>
    </span>
  );
}
