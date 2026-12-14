// The five built-in notification tones (BLUEPRINT.md 17.2), synthesised so no audio file ships. Uploads (`upload:<id>`) are not played yet:
// they need an asset route on the Wi-Fi listener. A blocked or missing AudioContext is not an error; the toast still shows.
export const TONES: Record<string, Array<[freq: number, ms: number]>> = {
  ding: [[880, 160]],
  chime: [[660, 120], [880, 120], [1320, 220]],
  pop: [[520, 60]],
  alert: [[880, 140], [660, 140], [880, 140], [660, 140]],
  soft: [[440, 260]]
};

type Ctor = new () => AudioContext;
let ctx: AudioContext | null = null;

export function playTone(name: string | null, make: Ctor | undefined = (globalThis as { AudioContext?: Ctor }).AudioContext): boolean {
  const tone = name ? TONES[name] : undefined;
  if (!tone || !make) return false;
  try {
    ctx ??= new make();
    if (ctx.state === 'suspended') void ctx.resume().catch(() => undefined);
    let at = ctx.currentTime;
    for (const [freq, ms] of tone) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.frequency.value = freq;
      gain.gain.setValueAtTime(0.0001, at);
      gain.gain.exponentialRampToValueAtTime(0.2, at + 0.01);
      gain.gain.exponentialRampToValueAtTime(0.0001, at + ms / 1000);
      osc.connect(gain).connect(ctx.destination);
      osc.start(at);
      osc.stop(at + ms / 1000 + 0.02);
      at += ms / 1000;
    }
    return true;
  } catch {
    ctx = null;
    return false;
  }
}

/** For tests: forget the shared context. */
export function resetSound(): void {
  ctx = null;
}
