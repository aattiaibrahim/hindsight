import { createPortal } from "react-dom";
import { GameNameInput } from "./GameNameInput";

/**
 * A new game's folder: type its name (your folders and Steam games are suggested
 * as you type). Its clips move in next: the ones already selected, or the ones you
 * pick afterwards. The folder is made when the first clip moves in.
 */
export function NewGameDialog({
  folders,
  selected,
  onPick,
  onCancel,
}: {
  /** Your folders, for the suggestions */
  folders: string[];
  /** How many clips are selected (they move in straight away) */
  selected: number;
  onPick: (name: string) => void;
  onCancel: () => void;
}) {
  return createPortal(
    <div className="modal-backdrop" onClick={onCancel}>
      <div
        className="modal new-game"
        role="dialog"
        aria-modal="true"
        aria-labelledby="new-game-title"
        onClick={(e) => e.stopPropagation()}
      >
        <h2 id="new-game-title">New game</h2>
        <p className="muted" style={{ margin: 0 }}>
          {selected
            ? `Name the game. The ${selected === 1 ? "selected clip moves" : `${selected} selected clips move`} into its folder.`
            : "Name the game, then pick the clips that go in it."}
        </p>
        <div className="new-game-name">
          <GameNameInput
            games={folders}
            onPick={onPick}
            onCancel={onCancel}
            action={selected ? "Move into folder" : "Create folder"}
          />
        </div>
      </div>
    </div>,
    document.body,
  );
}
