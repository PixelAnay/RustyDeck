// Phone care and kiosk settings: the `phone` section of the agent (docs/topics-phone.md). The keys are the names of
// CareSettings in web/packages/sdk/src/bridge.ts, plus the kiosk flags. The agent publishes them on `phone.care`, the
// panel in the Android shell hands them to the phone. Ranges here are the ones the agent checks (phone_config.rs) and the
// shell clamps to (Care.kt), so a saved value is a value the phone really uses.
import { ApiClient, type Versioned } from './api';
import { reasonOf } from './devices/errors';
import { t } from './i18n';
import { SectionSaver, type SaveState } from './section-saver';

export interface PhoneValues {
  idleDimSec: number;
  dimLevel: number;
  nightLevel: number;
  scheduleOn: boolean;
  nightStartMin: number;
  nightEndMin: number;
  lightNight: boolean;
  lightOnLux: number;
  lightOffLux: number;
  lockNight: boolean;
  aod: boolean;
  blackAtNight: boolean;
  burnIn: boolean;
  burnInPx: number;
  burnInMinutes: number;
  standby: boolean;
  standbyAfterSec: number;
  batteryReminder: boolean;
  batteryHoldMin: number;
  batteryRepeatHours: number;
  startOnBoot: boolean;
  homeApp: boolean;
  pinned: boolean;
}

export type PhoneKey = keyof PhoneValues;
export type PhoneFile = Record<string, unknown>;

/** What the phone does when the file says nothing (Care.kt CareConfig). Kiosk flags start off. */
export const PHONE_DEFAULTS: PhoneValues = {
  idleDimSec: 0,
  dimLevel: 15,
  nightLevel: 2,
  scheduleOn: false,
  nightStartMin: 22 * 60,
  nightEndMin: 7 * 60,
  lightNight: false,
  lightOnLux: 5,
  lightOffLux: 20,
  lockNight: false,
  aod: false,
  blackAtNight: true,
  burnIn: false,
  burnInPx: 2,
  burnInMinutes: 3,
  standby: false,
  standbyAfterSec: 60,
  batteryReminder: false,
  batteryHoldMin: 30,
  batteryRepeatHours: 12,
  startOnBoot: false,
  homeApp: false,
  pinned: false
};

/** Inclusive limits of the number keys, in the unit the file stores. */
export const PHONE_RANGES: Partial<Record<PhoneKey, readonly [number, number]>> = {
  idleDimSec: [0, 86_400],
  dimLevel: [1, 100],
  nightLevel: [1, 100],
  nightStartMin: [0, 1439],
  nightEndMin: [0, 1439],
  lightOnLux: [0, 10_000],
  lightOffLux: [0, 10_000],
  burnInPx: [1, 4],
  burnInMinutes: [1, 60],
  standbyAfterSec: [10, 3600],
  batteryHoldMin: [1, 1440],
  batteryRepeatHours: [1, 168]
};

const BOOLEAN_KEYS = new Set<PhoneKey>(['scheduleOn', 'lightNight', 'lockNight', 'aod', 'blackAtNight', 'burnIn', 'standby', 'batteryReminder', 'startOnBoot', 'homeApp', 'pinned']);

function isBoolKey(key: PhoneKey): boolean {
  return BOOLEAN_KEYS.has(key);
}

/** The saved values with the phone's defaults filled in. A value of the wrong type or outside its range counts as unset. */
export function readPhone(data: PhoneFile): PhoneValues {
  const out: Record<string, unknown> = { ...PHONE_DEFAULTS };
  for (const key of Object.keys(PHONE_DEFAULTS) as PhoneKey[]) {
    const v = data[key];
    if (isBoolKey(key)) {
      if (typeof v === 'boolean') out[key] = v;
      continue;
    }
    const range = PHONE_RANGES[key];
    if (typeof v === 'number' && Number.isFinite(v) && range && v >= range[0] && v <= range[1]) out[key] = v;
  }
  return out as unknown as PhoneValues;
}

export type FieldResult = { ok: true; value: number } | { ok: false; error: string };

/**
 * Reads what the owner typed for a number key. `scale` is how many file units one typed unit is (60 for minutes
 * stored as seconds). Whole numbers only, except lux values, which may have decimals.
 */
export function parseField(key: PhoneKey, raw: string, current: PhoneValues, scale = 1): FieldResult {
  const range = PHONE_RANGES[key];
  if (!range) return { ok: false, error: t('ph.err.unknown') };
  const text = raw.trim().replace(',', '.');
  const lux = key === 'lightOnLux' || key === 'lightOffLux';
  const bounds = { min: range[0] / scale, max: range[1] / scale };
  const bad = { ok: false as const, error: t('ph.err.range', bounds) };
  if (text === '' || !/^\d+(\.\d+)?$/.test(text)) return bad;
  const n = Number(text);
  if (!lux && !Number.isInteger(n)) return { ok: false, error: t('ph.err.whole') };
  const value = n * scale;
  if (value < range[0] || value > range[1]) return bad;
  if (key === 'lightOnLux' && value >= current.lightOffLux) return { ok: false, error: t('ph.err.lux') };
  if (key === 'lightOffLux' && value <= current.lightOnLux) return { ok: false, error: t('ph.err.lux') };
  return { ok: true, value };
}

/** "07:30" for minutes since midnight. */
export function minutesToTime(min: number): string {
  const m = Math.min(1439, Math.max(0, Math.round(min)));
  return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}

/** Minutes since midnight for an `HH:MM` text, or null when it is not one. */
export function timeToMinutes(text: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(text.trim());
  if (!m) return null;
  const h = Number(m[1]);
  const mm = Number(m[2]);
  return h <= 23 && mm <= 59 ? h * 60 + mm : null;
}

export class PhoneSettings {
  file = $state.raw<Versioned<PhoneFile> | null>(null);
  loadError = $state('');
  status = $state<SaveState>('saved');
  errorText = $state('');
  private api: ApiClient;
  private saver: SectionSaver<PhoneFile>;

  constructor(api: ApiClient) {
    this.api = api;
    this.saver = new SectionSaver<PhoneFile>({
      current: () => this.file,
      replace: (next) => (this.file = next),
      put: (data, revision) => this.api.putConfig<PhoneFile>('phone', data, revision),
      reload: () => this.load(),
      status: (state, text) => {
        this.status = state;
        this.errorText = text;
      }
    });
  }

  get values(): PhoneValues | null {
    return this.file ? readPhone(this.file.data) : null;
  }

  async load(): Promise<void> {
    this.loadError = '';
    try {
      this.file = await this.api.getConfig<PhoneFile>('phone');
    } catch (error) {
      this.loadError = reasonOf(error);
    }
  }

  /** Changes keys and keeps every other key of the file. Values are not checked here: the controls check them first. */
  async set(patch: Partial<PhoneValues>): Promise<void> {
    if (!this.file) return;
    this.file = { ...this.file, data: { ...this.file.data, ...patch } };
    this.status = 'pending';
    await this.saver.changed();
  }

  /** Sends the current values again after a failed save. */
  async retry(): Promise<void> {
    await this.saver.changed();
  }
}
