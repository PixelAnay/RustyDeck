// Payload shapes of the topics the P0 widgets read. The agent is the source of truth (docs/PROTOCOL.md);
// every field that can be missing is optional, and widgets treat missing as "No data", never as zero.

export interface SysCpu { usage?: number; tempC?: number; cores?: number[]; history?: number[] }
export interface SysMem { usage?: number; usedBytes?: number; totalBytes?: number; history?: number[] }
export interface SysNet { rxBps?: number; txBps?: number; rxHistory?: number[]; txHistory?: number[] }

export interface MediaNow {
  title?: string;
  artist?: string;
  album?: string;
  playing?: boolean;
  positionMs?: number;
  durationMs?: number;
}

export interface AudioMaster { volume?: number; muted?: boolean }

export interface InboxItem { id: string; title: string; text?: string; level?: 'info' | 'ok' | 'warn' | 'error' | 'crit'; at?: number; ts?: number; page?: string }
/** inbox: newest first, at most 100 items. count is the number of items kept on the PC. */
export interface Inbox { count?: number; items?: InboxItem[] }

export type WeatherCondition = 'clear' | 'partly' | 'cloudy' | 'rain';
export interface WeatherNow {
  tempC?: number;
  condition?: WeatherCondition;
  place?: string;
  highC?: number;
  lowC?: number;
  /** Set by the provider when it serves cached data after a failed fetch. */
  stale?: boolean;
  asOf?: number;
}

/** `push.<key>` topics, written by webhooks and rules. */
export interface PushValue { value?: string | number | null; unit?: string; label?: string }


