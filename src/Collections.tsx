import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Layers, Plus, X } from "lucide-react";
import { ClipFile, Collection, Settings } from "./api";
import { HoverPreview } from "./ClipPreview";
import { before, dealOut, stackUp } from "./collectionDeal";
import { useThumb } from "./hooks";
import { spoilerKey } from "./spoiler";

/**
 * Collections: your own groups of clips. Nothing is copied: a collection is a list of
 * clip names (lower case, like spoiler marks), so a clip can be in any number of them
 * and they take no space.
 */

const newId = () => `c${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

/** The clips in a collection that are still there, in the order they were added. */
function clipsOf(c: Collection, byKey: Map<string, ClipFile>) {
  return c.clips.map((k) => byKey.get(k)).filter((x): x is ClipFile => !!x);
}

const shownName = (clip: ClipFile, titles: Record<string, string> | undefined) => titles?.[spoilerKey(clip.path)] || clip.name.replace(/\.[^.]+$/, "");

function Cover({ clips }: { clips: ClipFile[] }) {
  const a = useThumb(clips[0]?.path ?? "", clips[0]?.modified, !!clips[0]);
  const b = useThumb(clips[1]?.path ?? "", clips[1]?.modified, !!clips[1]);
  const c = useThumb(clips[2]?.path ?? "", clips[2]?.modified, !!clips[2]);
  const pics = [c, b, a];
  return (
    <span className="coll-cover" aria-hidden="true">
      {pics.map((src, i) => (
        <span key={i} className={`coll-pic p${i}`} data-path={clips[2 - i]?.path}>
          {src && <img src={src} alt="" draggable={false} />}
        </span>
      ))}
      {!clips.length && <Layers size={26} strokeWidth={1.6} className="coll-empty-icon" />}
    </span>
  );
}

/** The open collection, and how far down each page was ("": the list), kept while you're on other pages. */
const memory = { open: null as string | null, tops: {} as Record<string, number> };

export function CollectionsPage({
  clips,
  settings,
  update,
  onOpen,
  onToast,
}: {
  clips: ClipFile[] | null;
  settings: Settings;
  update: (patch: Partial<Settings>) => void;
  onOpen: (path: string) => void;
  onToast: (text: string, err?: boolean, sub?: string, action?: { label: string; run: () => void }) => void;
}) {
  const list = settings.collections ?? [];
  const byKey = useMemo(() => new Map((clips ?? []).map((c) => [spoilerKey(c.path), c])), [clips]);
  const [openId, setOpenId] = useState<string | null>(memory.open);
  const [naming, setNaming] = useState(false);
  const open = list.find((c) => c.id === openId) ?? null;

  // Opening deals the clips out of the cover's stack; going back stacks them up again.
  const page = useRef<HTMLDivElement>(null);
  const turning = useRef<{ id: string; was: ReturnType<typeof before> } | null>(null);
  const clearFlying = useRef(() => {});
  const go = (id: string | null) => {
    clearFlying.current();
    if (page.current) {
      turning.current = { id: id ?? openId ?? "", was: before(page.current, id ?? openId ?? "") };
    }
    setOpenId(id);
  };
  useLayoutEffect(() => {
    const t = turning.current;
    turning.current = null;
    memory.open = openId;
    if (!page.current) return;
    page.current.scrollTop = memory.tops[openId ?? ""] ?? 0;
    if (!t?.was) return;
    if (openId) dealOut(page.current, t.was);
    else clearFlying.current = stackUp(page.current, t.id, t.was);
  }, [openId]);
  useEffect(() => () => clearFlying.current(), []);

  const keepTop = (e: React.UIEvent<HTMLDivElement>) => {
    memory.tops[openId ?? ""] = e.currentTarget.scrollTop;
  };

  const save = (next: Collection[]) => update({ collections: next });
  const create = (name: string) => {
    const c = { id: newId(), name, clips: [] };
    save([...list, c]);
    setNaming(false);
  };

  if (open) {
    const inIt = clipsOf(open, byKey);
    const gone = open.clips.length - inIt.length;
    return (
      <div className="page coll-page" ref={page} onScroll={keepTop}>
        <div className="toolbar">
          <button className="btn small" onClick={() => go(null)}>
            ← Collections
          </button>
          <h1 className="coll-title">
            <input
              className="coll-name"
              defaultValue={open.name}
              key={open.id}
              aria-label="Collection name"
              onBlur={(e) => {
                const name = e.currentTarget.value.trim();
                if (name && name !== open.name) save(list.map((c) => (c.id === open.id ? { ...c, name } : c)));
                else e.currentTarget.value = open.name;
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") e.currentTarget.blur();
              }}
            />
          </h1>
          <span className="muted">
            {inIt.length} clip{inIt.length === 1 ? "" : "s"}
          </span>
          <button
            className="btn small danger-text"
            style={{ marginLeft: "auto" }}
            onClick={() => {
              const before = list;
              save(list.filter((c) => c.id !== open.id));
              setOpenId(null);
              onToast(`Deleted the collection ${open.name}`, false, "Its clips are still in Clips.", { label: "Undo", run: () => save(before) });
            }}
            title="Delete this collection. Its clips stay where they are."
          >
            Delete collection
          </button>
        </div>
        {inIt.length === 0 ? (
          <p className="muted coll-hint">Add clips from Clips: select them, or use a clip's ⋮ menu, then Add to collection…</p>
        ) : (
          <div className="coll-grid">
            {inIt.map((clip) => (
              <div key={clip.path} className="coll-clip" data-path={clip.path}>
                <HoverPreview path={clip.path} modified={clip.modified} className="coll-thumb" onOpen={() => onOpen(clip.path)} />
                <div className="coll-clip-row">
                  <span className="coll-clip-name">{shownName(clip, settings.clipTitles)}</span>
                  <button
                    className="notif-x"
                    title="Take it out of this collection (the clip stays in Clips)"
                    aria-label={`Take ${clip.name} out of ${open.name}`}
                    onClick={() => {
                      const k = spoilerKey(clip.path);
                      save(list.map((c) => (c.id === open.id ? { ...c, clips: c.clips.filter((x) => x !== k) } : c)));
                    }}
                  >
                    <X size={14} />
                  </button>
                </div>
                <small className="muted">
                  {clip.folder || "Clips"}
                </small>
              </div>
            ))}
          </div>
        )}
        {gone > 0 && (
          <p className="muted coll-hint">
            {gone} clip{gone === 1 ? " isn't" : "s aren't"} here right now (on the NAS only, or moved out of your clips folder).
          </p>
        )}
      </div>
    );
  }

  return (
    <div className="page coll-page" ref={page} onScroll={keepTop}>
      <div className="toolbar">
        <h1>Collections</h1>
      </div>
      <div className="coll-intro">
        <p>
          A collection is a list of clips you pick, like <b>Best aces</b> or <b>Funny moments</b>. Clips can come from any game.
        </p>
        <ul>
          <li>
            <b>Nothing is copied or moved.</b> Your clips stay where they are, so collections take up no extra space.
          </li>
          <li>
            <b>One clip can be in many collections.</b> Taking a clip out of a collection doesn't delete it.
          </li>
          <li>
            <b>To add clips:</b> in Clips, select them and press <b>Add to collection…</b>, or use a clip's ⋮ menu.
          </li>
          <li>
            <b>Deleting a clip</b> (in Clips) takes it out of every collection it's in. You'll be told first.
          </li>
        </ul>
      </div>
      <div className="coll-tiles">
        {list.map((c) => {
          const inIt = clipsOf(c, byKey);
          return (
            <button key={c.id} className="coll-tile" data-coll={c.id} onClick={() => go(c.id)}>
              <Cover clips={inIt.slice(-3).reverse()} />
              <b>{c.name}</b>
              <small className="muted">
                {inIt.length} clip{inIt.length === 1 ? "" : "s"}
              </small>
            </button>
          );
        })}
        {naming ? (
          <NewName onDone={(n) => (n ? create(n) : setNaming(false))} />
        ) : (
          <button className="coll-tile coll-new" onClick={() => setNaming(true)}>
            <Plus size={20} strokeWidth={2} aria-hidden="true" />
            New collection
          </button>
        )}
      </div>
    </div>
  );
}

function NewName({ onDone, placeholder = "Best aces" }: { onDone: (name: string | null) => void; placeholder?: string }) {
  const [v, setV] = useState("");
  const done = useRef(false);
  const finish = (name: string | null) => {
    if (done.current) return;
    done.current = true;
    onDone(name);
  };
  return (
    <form
      className="coll-tile coll-new naming"
      onSubmit={(e) => {
        e.preventDefault();
        finish(v.trim() || null);
      }}
    >
      <input
        className="text-input"
        autoFocus
        value={v}
        placeholder={placeholder}
        aria-label="New collection's name"
        onChange={(e) => setV(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") finish(null);
        }}
        onBlur={() => finish(v.trim() || null)}
      />
    </form>
  );
}

/** "Add to a collection": pick one, or name a new one. */
export function CollectPicker({
  paths,
  settings,
  update,
  onClose,
  onToast,
}: {
  paths: string[];
  settings: Settings;
  update: (patch: Partial<Settings>) => void;
  onClose: () => void;
  onToast: (text: string, err?: boolean, sub?: string, action?: { label: string; run: () => void }) => void;
}) {
  const list = settings.collections ?? [];
  const [name, setName] = useState("");
  const keys = paths.map(spoilerKey);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  const n = paths.length;
  const what = n === 1 ? "1 clip" : `${n} clips`;
  const addTo = (c: Collection | null, newName?: string) => {
    const before = list;
    let next: Collection[];
    let target: string;
    if (c) {
      next = list.map((x) => (x.id === c.id ? { ...x, clips: [...x.clips, ...keys.filter((k) => !x.clips.includes(k))] } : x));
      target = c.name;
    } else {
      next = [...list, { id: newId(), name: newName!, clips: [...new Set(keys)] }];
      target = newName!;
    }
    update({ collections: next });
    onToast(`Added ${what} to ${target}`, false, "Nothing was copied.", { label: "Undo", run: () => update({ collections: before }) });
    onClose();
  };
  return createPortal(
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal coll-picker" role="dialog" aria-modal="true" aria-labelledby="coll-pick-title" onClick={(e) => e.stopPropagation()}>
        <h2 id="coll-pick-title">Add {what} to a collection</h2>
        <p className="muted">Nothing is copied: the clips stay where they are and use no extra space.</p>
        {list.length > 0 && (
          <div className="coll-pick-list">
            {list.map((c) => {
              const all = keys.every((k) => c.clips.includes(k));
              return (
                <button key={c.id} className="coll-pick" onClick={() => addTo(c)} disabled={all} title={all ? "Already in it" : undefined}>
                  <Layers size={15} strokeWidth={2} aria-hidden="true" />
                  <span>{c.name}</span>
                  <small className="muted">{all ? "Already in it" : `${c.clips.length} clip${c.clips.length === 1 ? "" : "s"}`}</small>
                </button>
              );
            })}
          </div>
        )}
        <form
          className="row coll-pick-new"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) addTo(null, name.trim());
          }}
        >
          <input className="text-input" autoFocus={!list.length} value={name} onChange={(e) => setName(e.target.value)} placeholder="New collection's name" aria-label="New collection's name" style={{ flex: 1 }} />
          <button className="btn primary" type="submit" disabled={!name.trim()}>
            Create and add
          </button>
        </form>
        <div className="row" style={{ justifyContent: "flex-end" }}>
          <button className="btn" onClick={onClose}>
            Cancel
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
