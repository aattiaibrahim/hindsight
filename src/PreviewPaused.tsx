/** The preview's stand-in while a game is open: why it's paused, and Show anyway. */
export function PreviewPaused({ game, onShow, compact = false }: { game: string; onShow: () => void; compact?: boolean }) {
  const title = game ? `Preview paused: ${game} is open` : "Preview paused while the game is in front";
  if (compact) {
    return (
      <div className="rec-area-paused preview-paused-compact">
        {title}
        <button className="btn small" onClick={onShow}>Show anyway</button>
      </div>
    );
  }
  return (
    <div className="live-preview-note preview-paused">
      <b>{title}</b>
      <span>So the game gets your graphics card. Recording and the replay buffer keep going.</span>
      <button className="btn small" onClick={onShow}>Show anyway</button>
    </div>
  );
}
