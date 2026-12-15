// Payload shapes of the topics read by the M6 to M10 widgets. The agent is the source of truth: docs/topics-m6.md and
// docs/topics-m10.md, and the Rust modules for `approvals`, `rules.state`, `inbox` and `notify`. Every field that can be
// missing is optional or nullable, and widgets show "No data" for a missing value, never zero.
// Integration payloads (m10) use snake_case, as the agent publishes them.

export interface AudioDevice { id: string; name: string; default?: boolean; volume?: number | null; muted?: boolean | null }
export interface AudioSession { id: string; name: string; pid?: number; volume?: number | null; muted?: boolean | null; peak?: number | null; active?: boolean; system?: boolean }
/** `audio.devices`: output and input devices plus the per-app sessions of the default output. */
export interface AudioDevices { outputs?: AudioDevice[]; inputs?: AudioDevice[]; sessions?: AudioSession[] }
/** `audio.mic`: the default input device. With no device `available` is false and the rest is null. */
export interface AudioMic { available?: boolean; id?: string | null; name?: string | null; volume?: number | null; muted?: boolean | null }

export interface ProcessRow { name: string; cpu?: number | null; memBytes?: number | null; count?: number }
/** `sys.procs`: grouped by program name, at most 8 rows per list. */
export interface SysProcs { count?: number; byCpu?: ProcessRow[]; byMem?: ProcessRow[] }
export interface GpuAdapter { name?: string; load?: number | null; vramUsedBytes?: number | null; vramTotalBytes?: number | null; tempC?: number | null; powerW?: number | null; clockMhz?: number | null; fanPct?: number | null }
export interface SysGpu { vendor?: string; adapters?: GpuAdapter[] }
/** `sys.privacy`: whether the microphone or camera is in use on the PC. Null when Windows gives no answer. */
export interface SysPrivacy { micInUse?: boolean | null; cameraInUse?: boolean | null; micApps?: string[]; cameraApps?: string[] }
export interface PcWindow { name: string; title?: string; pid?: number }
/** `sys.apps`: the window in front and up to 24 visible windows. */
export interface SysApps { foreground?: { name: string; title?: string } | null; windows?: PcWindow[] }
/** `sys.power`: AC and battery state of the PC. */
export interface SysPower { onAc?: boolean | null; hasBattery?: boolean | null; batteryPercent?: number | null; charging?: boolean | null; batterySaver?: boolean | null; secondsLeft?: number | null }

export interface RuleRow { id: string; name: string; sentence?: string; enabled?: boolean; active?: boolean; pending?: boolean; lastFiredMs?: number | null }
/** `rules.state`: the rules engine state. `pausedUntil` is a ms timestamp or null. */
export interface RulesState { paused?: boolean; pausedUntil?: number | null; rules?: RuleRow[]; errors?: Record<string, string> }

export interface ApprovalRequest {
  id: string;
  /** The plugin that asks, for example "ai-claude-code". */
  plugin?: string;
  tool?: string;
  title?: string;
  risk?: 'normal' | 'high';
  /** True when allowing needs a hold (high risk). */
  holdRequired?: boolean;
  createdAt?: number;
  /** Ms timestamp after which the agent denies the request by itself. */
  expiresAt?: number;
  /** Present only when the user turned prompt text on. */
  detail?: string;
}
/** `approvals`: open permission requests from AI tools. */
export interface Approvals { seq?: number; pending?: ApprovalRequest[] }

export interface ForecastDay { at?: number; highC?: number; lowC?: number; condition?: WeatherCondition }
export interface WeatherForecast { days?: ForecastDay[]; place?: string }

/** `calendar.agenda`. Timed start and end are RFC 3339 UTC. All-day start is a date and end is the first day after. */
export interface AgendaEvent { id?: string; uid: string; title: string; location?: string | null; calendar?: string | null; all_day?: boolean; start: string; end?: string | null }
export interface CalendarAgenda { ok?: boolean; error?: string | null; days?: Array<{ date: string; events: AgendaEvent[] }>; next_up?: AgendaEvent | null }

export interface FeedEntry { id?: string; feed?: string; title: string; link?: string | null; published?: string | null; summary?: string | null }
export interface FeedsItems { ok?: boolean; error?: string | null; feeds?: Array<{ id: string; title?: string; ok?: boolean; error?: string | null }>; items?: FeedEntry[] }

export interface GithubPr { id?: string; repo: string; number: number; title: string; author?: string; url?: string; draft?: boolean; updated?: string }
export interface GithubCi { id?: string; repo: string; workflow: string; branch?: string; state: 'running' | 'passing' | 'failing' | 'cancelled' | 'unknown'; url?: string; created?: string }
export interface GithubState { ok?: boolean; error?: string | null; review_requests?: GithubPr[]; my_prs?: GithubPr[]; ci?: GithubCi[] }

export interface HaEntity { id: string; name: string; domain?: string; state: string; on?: boolean | null; unit?: string | null; device_class?: string | null; can_toggle?: boolean }
export interface HaEntities { ok?: boolean; error?: string | null; entities?: HaEntity[] }

export interface MqttValues { connected?: boolean; error?: string | null; values?: Record<string, string> }

export interface ObsState { connected?: boolean; error?: string | null; scenes?: string[]; current_scene?: string | null; recording?: boolean | null; record_paused?: boolean | null; streaming?: boolean | null }
/** The full `push.<key>` payload (docs/topics-m7.md). After a ttl or a delete `value` is null and `expired` or `deleted` is true. */
export interface PushFull {
  value?: string | number | boolean | null | unknown[] | Record<string, unknown>;
  title?: string;
  sub?: string;
  unit?: string;
  icon?: string;
  level?: 'info' | 'ok' | 'warn' | 'error' | 'crit';
  progress?: number;
  items?: Array<string | { text: string; done?: boolean }>;
  label?: string;
  updatedMs?: number;
  expiresMs?: number;
  expired?: boolean;
  deleted?: boolean;
}

export type NotifyLevel = 'info' | 'ok' | 'warn' | 'error' | 'crit';
export type VibratePreset = 'none' | 'short' | 'long' | 'double' | 'sos';
/** The normalised body of a notification (docs/topics-m7.md). */
export interface NotifyData {
  title?: string;
  text?: string;
  level?: NotifyLevel;
  sound?: string;
  vibrate?: VibratePreset | number[];
  seconds?: number;
  wake?: boolean;
  inbox?: boolean;
  page?: string;
}
export type EventKind = 'notify' | 'page' | 'refresh' | 'night';
export interface EventItem { seq: number; kind: EventKind | string; data?: unknown; ts?: number }
/** `events` (all kinds) and `notify` (only notifications). A client handles only items newer than the highest seq it has seen. */
export interface EventsTopic { seq?: number; items?: EventItem[] }
export interface PageEventData { page?: string; countdown?: number }
export interface NightEventData { on?: boolean }
/** `pc.locked`: a bare boolean or an object. The panel forwards it to the phone's setPcLocked. */
export type PcLocked = boolean | { locked?: boolean | null; on?: boolean | null } | null;


import type { WeatherCondition } from './topics';
