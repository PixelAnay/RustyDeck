// Logic of the approval cards (BLUEPRINT.md 16.6, M9.8). The agent owns the truth: it publishes the pending list on `approvals`,
// denies a request by itself when `expiresAt` passes, and refuses an Allow of a high-risk request that has no hold nonce.
import type { ApprovalRequest } from '@rustydeck/sdk';

/** High risk needs a hold to allow. The agent sets `holdRequired` for it, and either field alone is enough. */
export const isHigh = (a: ApprovalRequest): boolean => a.risk === 'high' || a.holdRequired === true;

/** The agent's action ids: `approval.answer` is a plain action, `approval.answerHigh` is dangerous and needs a hold nonce. */
export const ANSWER = 'approval.answer';
export const ANSWER_HIGH = 'approval.answerHigh';

/**
 * When the card stops being answerable, in local ms. The phone clock can differ from the PC clock, so the time to live
 * (`expiresAt - createdAt`, both from the PC) is counted from the moment this panel first saw the request. Without
 * `createdAt` the PC timestamp is used as it is.
 */
export function deadline(a: ApprovalRequest, firstSeenLocal: number): number | null {
  if (typeof a.expiresAt !== 'number') return null;
  if (typeof a.createdAt === 'number' && a.expiresAt > a.createdAt) return firstSeenLocal + (a.expiresAt - a.createdAt);
  return a.expiresAt;
}

/** Whole seconds left, never negative. Null when the request has no expiry. */
export function secondsLeft(deadlineMs: number | null, now: number): number | null {
  return deadlineMs === null ? null : Math.max(0, Math.ceil((deadlineMs - now) / 1000));
}
