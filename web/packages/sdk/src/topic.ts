import type { Readable } from './store';

export type TopicStatus = 'loading' | 'live' | 'stale' | 'unavailable' | 'error';

/** Reasons the agent gives in a `gone` message (BLUEPRINT.md section 9.2). */
export type GoneReason = 'not_supported' | 'needs_setup' | 'not_configured' | 'invalid_config' | 'not_available' | 'error' | 'permission';

/** Reasons that mean the owner has to finish something on the PC (an integration that is off or set up wrongly). */
export function isSetupReason(reason: string | null | undefined): boolean {
  return reason === 'needs_setup' || reason === 'not_configured' || reason === 'invalid_config';
}

export interface TopicState<T> {
  status: TopicStatus;
  /** Last known value. `null` means unknown, never zero. */
  value: T | null;
  /** Client time (ms) when the value last arrived, or the provider's own `asOf` for stale data. */
  updatedAt: number | null;
  /** The agent's reason when the topic is unavailable or failed. */
  reason: GoneReason | string | null;
}

export const LOADING: TopicState<never> = Object.freeze({ status: 'loading', value: null, updatedAt: null, reason: null });

export interface TopicInput {
  /** Latest value from the store, if any. */
  data?: unknown;
  /** Client time (ms) the value arrived. */
  at?: number | null;
  /** Reason of a `gone` message, if the agent dropped the topic. */
  gone?: string | null;
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

/**
 * Turns the raw store entry into a TopicState.
 * - `gone` with an earlier value and reason "error": stale (last value is kept).
 * - `gone` with reason "error" and no value: error. Any other reason: unavailable.
 * - A payload that carries `stale: true` (a provider serving cached data) is stale. `asOf` (ms) is its age.
 * Quiet topics are not stale: the agent sends nothing when a value did not change.
 */
export function deriveTopicState<T>(input: TopicInput): TopicState<T> {
  const has = input.data !== undefined;
  if (input.gone) {
    if (has && input.gone === 'error') return { status: 'stale', value: input.data as T, updatedAt: input.at ?? null, reason: input.gone };
    return { status: input.gone === 'error' ? 'error' : 'unavailable', value: null, updatedAt: null, reason: input.gone };
  }
  if (!has) return LOADING;
  const data = input.data;
  if (isRecord(data) && data.stale === true) {
    const asOf = typeof data.asOf === 'number' ? data.asOf : (input.at ?? null);
    return { status: 'stale', value: data as T, updatedAt: asOf, reason: null };
  }
  return { status: 'live', value: data as T, updatedAt: input.at ?? null, reason: null };
}

/** What a widget frame shows for a set of topic states (DESIGN.md section 10). */
export type ViewState = 'live' | 'loading' | 'stale' | 'needs-setup' | 'unavailable' | 'error';

/** Precedence: needs setup, unavailable, error, loading, stale, live. */
export function combineStates(states: ReadonlyArray<TopicState<unknown>>, needsSetup = false): { state: ViewState; reason: string | null; updatedAt: number | null } {
  if (needsSetup) return { state: 'needs-setup', reason: 'needs_setup', updatedAt: null };
  const setup = states.find((s) => isSetupReason(s.reason));
  if (setup) return { state: 'needs-setup', reason: setup.reason, updatedAt: null };
  const pick = (status: TopicStatus): TopicState<unknown> | undefined => states.find((s) => s.status === status);
  const un = pick('unavailable');
  if (un) return { state: 'unavailable', reason: un.reason, updatedAt: null };
  const err = pick('error');
  if (err) return { state: 'error', reason: err.reason, updatedAt: null };
  if (states.some((s) => s.status === 'loading')) return { state: 'loading', reason: null, updatedAt: null };
  const stale = pick('stale');
  if (stale) return { state: 'stale', reason: stale.reason, updatedAt: stale.updatedAt };
  return { state: 'live', reason: null, updatedAt: null };
}

export type TopicReadable<T> = Readable<TopicState<T>>;
