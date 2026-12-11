import type { ClipFile } from "./api";
import { titleOf, useTitles } from "./titles";

/** A clip's name on its card: its title first, with the file name small underneath; just the file name when it has no title. */
export function ClipName({ clip }: { clip: ClipFile }) {
  useTitles();
  const title = titleOf(clip.path);
  if (!title) return <div className="card-title">{clip.name}</div>;
  return (
    <>
      <div className="card-title">{title}</div>
      <div className="card-file">{clip.name}</div>
    </>
  );
}
