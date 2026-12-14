import { api, mediaSrc, TimelineFrames } from "./api";

/** A clip's small ready-made pictures (scrub.rs), in one blob the web view keeps. */
export type ClipFrames = TimelineFrames & { blob: Blob };

export async function loadFrames(path: string): Promise<ClipFrames | null> {
  const f = await api.timelineFrames(path);
  const url = f && mediaSrc(f.file);
  if (!url) return null;
  const r = await fetch(url);
  if (!r.ok) return null;
  const blob = await r.blob();
  // Cut short: the last pictures would be missing.
  return blob.size === f.starts[f.starts.length - 1] ? { ...f, blob } : null;
}

/** Which picture shows this moment. */
export function frameAt(f: Pick<TimelineFrames, "starts" | "step">, t: number): number {
  return Math.max(0, Math.min(f.starts.length - 2, Math.round(t / f.step)));
}

/**
 * Draws those pictures on a canvas: one at a time, then the newest one asked for, so it
 * never falls behind the mouse. The canvas has the class "on" while it shows one.
 */
export class Shower {
  private want: number | null = null;
  private shown = -1;
  private busy = false;
  private stopped = false;
  constructor(
    private f: ClipFrames,
    private canvas: HTMLCanvasElement,
  ) {}

  show(t: number) {
    this.want = frameAt(this.f, t);
    this.next();
  }

  hide() {
    this.want = null;
    this.canvas.classList.remove("on");
  }

  stop() {
    this.stopped = true;
    this.hide();
  }

  private async next() {
    if (this.busy || this.stopped || this.want == null) return;
    const i = this.want;
    if (i !== this.shown) {
      this.busy = true;
      try {
        const pic = await createImageBitmap(this.f.blob.slice(this.f.starts[i], this.f.starts[i + 1], "image/jpeg"));
        if (!this.stopped) {
          const c = this.canvas;
          // (Setting a size clears it, even the same one.)
          if (c.width !== pic.width || c.height !== pic.height) {
            c.width = pic.width;
            c.height = pic.height;
          }
          c.getContext("2d")?.drawImage(pic, 0, 0);
          this.shown = i;
        }
        pic.close();
      } catch {
        this.busy = false;
        return;
      }
      this.busy = false;
    }
    if (this.stopped || this.want == null) return;
    this.canvas.classList.add("on");
    if (this.want !== i) void this.next();
  }
}
