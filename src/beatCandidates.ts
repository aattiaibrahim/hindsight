/** Suggest audible onsets. These are candidates, not guaranteed musical beats. */
export function findBeatCandidates(samples: Float32Array, sampleRate: number): number[] {
  if (!Number.isFinite(sampleRate) || sampleRate <= 0 || samples.length === 0) return [];
  const hop = Math.max(1, Math.round(sampleRate * 0.02));
  const energy: number[] = [];
  for (let i = 0; i < samples.length; i += hop) {
    const end = Math.min(samples.length, i + hop);
    let sum = 0;
    for (let j = i; j < end; j++) sum += samples[j] * samples[j];
    energy.push(Math.sqrt(sum / (end - i)));
  }
  const beats: number[] = [];
  let last = -Infinity;
  for (let i = 5; i < energy.length - 1; i++) {
    let sum = 0;
    const from = Math.max(0, i - 25);
    for (let j = from; j < i; j++) sum += energy[j];
    const baseline = sum / (i - from);
    const time = i * hop / sampleRate;
    if (energy[i] > 0.015 && energy[i] > baseline * 1.65 &&
        energy[i] >= energy[i - 1] && energy[i] > energy[i + 1] && time - last >= 0.25) {
      beats.push(time);
      last = time;
    }
  }
  return beats;
}

/** Song offset to put a song beat at a moment on the montage timeline. */
export function beatOffset(moment: number, beat: number, duration: number): number | null {
  if (![moment, beat, duration].every(Number.isFinite) || moment < 0 || beat < 0 || duration <= 0 || beat >= duration) return null;
  const offset = beat - moment;
  return offset >= 0 && offset < duration ? offset : null;
}

/** Hindsight's cached waveform uses a -54..0 dB peak scale. */
export function beatsFromWaveform(levels: number[], step: number, duration: number): number[] {
  if (!Number.isFinite(step) || step <= 0 || !Number.isFinite(duration) || duration <= 0) return [];
  const samples = Float32Array.from(levels, (level) =>
    Number.isFinite(level) && level > 0 ? 10 ** ((Math.min(255, level) / 255 * 54 - 54) / 20) : 0);
  return findBeatCandidates(samples, 1 / step).filter((b) => b < duration);
}

/** Peak over a timeline interval, wrapping around when the song loops. */
export function waveformPeak(levels: number[], step: number, duration: number, start: number, end: number): number {
  if (![step, duration, start, end].every(Number.isFinite) || step <= 0 || duration <= 0 || start < 0 || end < start) return 0;
  const count = Math.max(1, Math.ceil((end - start) / step));
  let peak = 0;
  for (let i = 0; i < count; i++) {
    const at = (start + (i / count) * (end - start)) % duration;
    peak = Math.max(peak, levels[Math.floor(at / step)] ?? 0);
  }
  return peak;
}
