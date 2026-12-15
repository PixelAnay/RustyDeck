// The `phone` section of the demo agent: the same checks as the real agent (crates/rustydeck-agent/src/phone_config.rs).
const BOOLS = ['scheduleOn', 'lightNight', 'lockNight', 'aod', 'blackAtNight', 'burnIn', 'standby', 'batteryReminder', 'startOnBoot', 'homeApp', 'pinned'];
const INTS: Record<string, [number, number]> = {
  idleDimSec: [0, 86_400],
  dimLevel: [1, 100],
  nightLevel: [1, 100],
  nightStartMin: [0, 1439],
  nightEndMin: [0, 1439],
  burnInPx: [1, 4],
  burnInMinutes: [1, 60],
  standbyAfterSec: [10, 3600],
  batteryHoldMin: [1, 1440],
  batteryRepeatHours: [1, 168]
};
const LUX = ['lightOnLux', 'lightOffLux'];

/** Returns the reason a body is refused, or null when the agent would accept it. */
export function phoneProblem(data: unknown): string | null {
  if (data === null || typeof data !== 'object' || Array.isArray(data)) return 'the body must be a JSON object';
  const o = data as Record<string, unknown>;
  for (const [key, v] of Object.entries(o)) {
    if (key === 'schema') continue;
    if (BOOLS.includes(key)) {
      if (typeof v !== 'boolean') return `\`${key}\` must be true or false`;
    } else if (key in INTS) {
      const [lo, hi] = INTS[key] as [number, number];
      if (typeof v !== 'number' || !Number.isInteger(v) || v < lo || v > hi) return `\`${key}\` must be a whole number from ${lo} to ${hi}`;
    } else if (LUX.includes(key)) {
      if (typeof v !== 'number' || !Number.isFinite(v) || v < 0 || v > 10_000) return `\`${key}\` must be a number from 0 to 10000`;
    } else return `unknown phone setting \`${key}\``;
  }
  const on = o.lightOnLux;
  const off = o.lightOffLux;
  if (typeof on === 'number' && typeof off === 'number' && off <= on) return '`lightOffLux` must be higher than `lightOnLux`';
  return null;
}