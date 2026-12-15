// The single definition of the phone bridge (BLUEPRINT.md section 15.3).
// tools/check-bridge compares the name lists below with the Kotlin `@JavascriptInterface` methods and fails CI on any
// difference. Keep one name per line in each list so the check can parse them without a TypeScript parser.

/** Methods the shell exposes to the panel (JS calls native). */
export const BRIDGE_METHODS = [
  'battery',
  'haptic',
  'setBrightness',
  'setKeepOn',
  'setOrientation',
  'setNight',
  'setPinned',
  'setHomeApp',
  'setVolumeKeysPaging',
  'sensors',
  'deviceInfo',
  'pcs',
  'selectPc',
  'pairFromLink',
  'addPcHost',
  'forgetPc',
  'startQrScan',
  'wakePc',
  'updateApp',
  'openSystemSettings',
  'route',
  'vibrate',
  'wake',
  'careSettings',
  'setCareSettings',
  'careState',
  'setPcLocked',
  'setStartOnBoot'
] as const;

/** Functions the shell calls on `window.rustydeck` (native calls JS). */
export const BRIDGE_CALLBACKS = [
  'onLifecycle',
  'onKey',
  'onBack',
  'onSensor',
  'onUpdate',
  'onPair',
  'onCare',
  'onBatteryCare'
] as const;

/**
 * Transport methods of the native socket relay. The WebView never opens the agent connection itself
 * (AGENTS.md, Android rules), so native code exposes these three instead.
 */
export const TRANSPORT_METHODS = [
  'connect',
  'send',
  'close'
] as const;

export type BridgeMethod = (typeof BRIDGE_METHODS)[number];
export type BridgeCallback = (typeof BRIDGE_CALLBACKS)[number];
export type TransportMethod = (typeof TRANSPORT_METHODS)[number];

export type HapticKind = 'tick' | 'click' | 'heavy';
export type OrientationMode = 'auto' | 'landscape' | 'portrait';
export type LifecycleState = 'resumed' | 'paused' | 'screen-off' | 'screen-on';
export type SystemSettingsKind = 'wifi' | 'display' | 'battery' | 'developer' | 'webview' | 'app' | 'home';

export interface BatteryInfo {
  /** 0 to 100, or null when the phone does not report it. */
  level: number | null;
  charging: boolean | null;
}

export interface DeviceInfo {
  model: string;
  androidSdk: number;
  webview: string;
  app: string;
}

/** The agent link as the shell sees it (oute()). kind and host are null while nothing is connected. host is null for USB. */
export interface RouteInfo {
  state: 'idle' | 'connecting' | 'up' | 'down';
  kind: 'usb' | 'wifi' | 'dev' | null;
  host: string | null;
  /** How many routes the shell tries per cycle. */
  candidates: number;
}

export type CareMode = 'active' | 'dim' | 'night' | 'standby';

/** What phone care wants the panel to show. lack asks for the Black theme, clock means the shell shows its own clock on top. */
export interface CareState {
  mode: CareMode;
  black: boolean;
  clock: boolean;
}

/**
 * Phone care settings, persisted by the shell (BLUEPRINT.md section 15.5). setCareSettings merges the keys it is given over the
 * stored values and clamps them. Times are minutes since midnight. Percent values are 1 to 100.
 */
export interface CareSettings {
  /** Seconds without a touch before the screen dims. 0 turns idle dim off. */
  idleDimSec: number;
  dimLevel: number;
  nightLevel: number;
  scheduleOn: boolean;
  nightStartMin: number;
  nightEndMin: number;
  /** Night when the room is dark: on below lightOnLux, off above lightOffLux (hysteresis). */
  lightNight: boolean;
  lightOnLux: number;
  lightOffLux: number;
  /** Night while the PC is locked (the panel reports it with setPcLocked, from the pc.locked topic). */
  lockNight: boolean;
  /** Always-on clock instead of the panel while dimmed or at night and untouched. */
  aod: boolean;
  blackAtNight: boolean;
  burnIn: boolean;
  /** 1 to 4 pixels. */
  burnInPx: number;
  burnInMinutes: number;
  /** Release the screen when power is cut or the agent is gone for standbyAfterSec. */
  standby: boolean;
  standbyAfterSec: number;
  batteryReminder: boolean;
  batteryHoldMin: number;
  batteryRepeatHours: number;
}

export interface PcInfo {
  id: string;
  name: string;
  current: boolean;
  checkCode?: string;
  hosts?: string[];
}

/** Methods that return a value return JSON text, because `@JavascriptInterface` methods can only return primitives. */
export interface PhoneBridge {
  battery(): BatteryInfo;
  haptic(kind: HapticKind): void;
  /** Window brightness only (no system setting): 1 to 100 (0 counts as 1), or -1 for the system default. Phone care dim/night wins while it is active. The panel applies the public setting `brightness` (0..100) through this. */
  setBrightness(level: number): void;
  setKeepOn(on: boolean): void;
  setOrientation(mode: OrientationMode): void;
  setNight(on: boolean): void;
  setPinned(on: boolean): void;
  setHomeApp(on: boolean): void;
  setVolumeKeysPaging(on: boolean): void;
  sensors(subscribe: boolean): void;
  deviceInfo(): DeviceInfo;
  pcs(): PcInfo[];
  selectPc(id: string): void;
  /** Returns false when the link is unusable. Otherwise the claim runs in the background and 'onPair' reports the result. */
  pairFromLink(link: string): boolean;
  addPcHost(id: string, host: string): boolean;
  forgetPc(id: string): boolean;
  /** Returns false when no scanner app is installed. A scanned link is handled like 'pairFromLink'. */
  startQrScan(): boolean;
  wakePc(id: string): void;
  updateApp(): void;
  openSystemSettings(kind: SystemSettingsKind): boolean;
  /** The agent link, for the connection display. */
  route(): RouteInfo;
  /**
   * Vibrates with a pattern of alternating on and off durations in milliseconds, for example [200,100,200]
   * (on 200, off 100, on 200). At most 20 entries, 2000 ms each, 5000 ms in total. Returns false for an unusable pattern or no vibrator.
   */
  vibrate(pattern: string): boolean;
  /** Lights the screen briefly and restarts the idle and standby timers. For notifications (M7.2). */
  wake(): void;
  careSettings(): CareSettings;
  /** JSON object text with any subset of CareSettings. Returns false when the text is not a JSON object. */
  setCareSettings(json: string): boolean;
  careState(): CareState;
  /** The panel forwards the pc.locked topic here; it only has an effect when lockNight is on. */
  setPcLocked(on: boolean): void;
  /** Start the app after the phone boots. Takes effect on Android 10+ only while RustyDeck is the home app (setHomeApp). */
  setStartOnBoot(on: boolean): void;
}

export interface BridgeCallbacks {
  onLifecycle(state: LifecycleState): void;
  onKey(key: 'volume-up' | 'volume-down'): void;
  onBack(): void;
  onSensor(kind: 'light' | 'proximity', value: number): void;
  onUpdate(state: 'available' | 'downloading' | 'ready' | 'none'): void;
  /** detail is the PC id when paired, otherwise a PairFailure name such as CODE_REJECTED. */
  onPair(state: 'pairing' | 'paired' | 'failed', detail: string): void;
  /** Phone care changed the display mode, the Black theme request or the clock overlay. */
  onCare(state: CareState): void;
  /** The phone has sat at 100 % on power for batteryHoldMin: the panel shows a reminder. */
  onBatteryCare(): void;
}

declare global {
  interface Window {
    /** Callbacks the shell invokes. The panel assigns the ones it handles. */
    rustydeck?: Partial<BridgeCallbacks>;
  }
}
