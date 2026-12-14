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
  'openSystemSettings'
] as const;

/** Functions the shell calls on `window.rustydeck` (native calls JS). */
export const BRIDGE_CALLBACKS = [
  'onLifecycle',
  'onKey',
  'onBack',
  'onSensor',
  'onUpdate',
  'onPair'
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
export type SystemSettingsKind = 'wifi' | 'display' | 'battery' | 'developer' | 'webview';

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
  /** 0 to 100, or -1 for the system default. */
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
  openSystemSettings(kind: SystemSettingsKind): void;
}

export interface BridgeCallbacks {
  onLifecycle(state: LifecycleState): void;
  onKey(key: 'volume-up' | 'volume-down'): void;
  onBack(): void;
  onSensor(kind: 'light' | 'proximity', value: number): void;
  onUpdate(state: 'available' | 'downloading' | 'ready' | 'none'): void;
  /** detail is the PC id when paired, otherwise a PairFailure name such as CODE_REJECTED. */
  onPair(state: 'pairing' | 'paired' | 'failed', detail: string): void;
}

declare global {
  interface Window {
    /** Callbacks the shell invokes. The panel assigns the ones it handles. */
    rustydeck?: Partial<BridgeCallbacks>;
  }
}
