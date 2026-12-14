// Turns the agent's `devices.usb` topic into the checklist the setup flow shows (BLUEPRINT.md 8.2, 14.3).
// The topic is a list of `{ serial, model, state, linked, problem }`. `state` is the adb state, `problem` is the
// device loop's short code while a ready phone is not linked (`app_missing`, `adb_error`, `bad_reply`).
import type { MessageKey } from './i18n';

export const USB_TOPIC = 'devices.usb';

export interface UsbDevice {
  serial: string;
  model: string | null;
  state: string;
  linked: boolean;
  problem: string | null;
}

/** Reads the topic payload. Anything that is not a well-formed entry is dropped. */
export function parseUsbDevices(data: unknown): UsbDevice[] {
  if (!Array.isArray(data)) return [];
  const out: UsbDevice[] = [];
  for (const item of data) {
    if (item === null || typeof item !== 'object') continue;
    const d = item as Record<string, unknown>;
    if (typeof d.serial !== 'string' || d.serial === '' || typeof d.state !== 'string') continue;
    out.push({
      serial: d.serial,
      model: typeof d.model === 'string' && d.model !== '' ? d.model.replace(/_/g, ' ') : null,
      state: d.state,
      linked: d.linked === true,
      problem: typeof d.problem === 'string' ? d.problem : null
    });
  }
  return out;
}

export type StepId = 'detected' | 'authorized' | 'app' | 'linked';
/** done: passed. problem: needs the user. working: the agent is on it. blocked: waits for an earlier step. */
export type StepStatus = 'done' | 'problem' | 'working' | 'blocked';

export interface CheckStep {
  id: StepId;
  status: StepStatus;
  /** The real reason behind a problem or a wait: `no_phone`, `unauthorized`, `offline`, `app_missing`, ... */
  code: string | null;
}

/** What the user should do next. `install` is the one action the editor can do for them. */
export type NextAction =
  | { kind: 'plug' }
  | { kind: 'authorize' }
  | { kind: 'replug'; state: string }
  | { kind: 'install'; serial: string }
  | { kind: 'wait'; why: 'authorizing' | 'linking' | 'retrying' }
  | { kind: 'done' };

export interface Checklist {
  device: UsbDevice | null;
  steps: CheckStep[];
  next: NextAction;
}

/** The phone to guide: linked first, then ready, then whatever is plugged in first. */
export function pickDevice(devices: readonly UsbDevice[]): UsbDevice | null {
  return devices.find((d) => d.linked) ?? devices.find((d) => d.state === 'device') ?? devices[0] ?? null;
}

const STEP_IDS: readonly StepId[] = ['detected', 'authorized', 'app', 'linked'];

function steps(statuses: readonly [StepStatus, StepStatus, StepStatus, StepStatus], codes: Partial<Record<StepId, string>> = {}): CheckStep[] {
  return STEP_IDS.map((id, i) => ({ id, status: statuses[i] as StepStatus, code: codes[id] ?? null }));
}

export function checklist(devices: readonly UsbDevice[]): Checklist {
  const d = pickDevice(devices);
  if (!d) {
    return {
      device: null,
      steps: steps(['problem', 'blocked', 'blocked', 'blocked'], { detected: 'no_phone' }),
      next: { kind: 'plug' }
    };
  }
  if (d.state === 'unauthorized') {
    return {
      device: d,
      steps: steps(['done', 'problem', 'blocked', 'blocked'], { authorized: 'unauthorized' }),
      next: { kind: 'authorize' }
    };
  }
  if (d.state === 'authorizing' || d.state === 'connecting') {
    return {
      device: d,
      steps: steps(['done', 'working', 'blocked', 'blocked'], { authorized: d.state }),
      next: { kind: 'wait', why: 'authorizing' }
    };
  }
  if (d.state !== 'device') {
    // offline, recovery, bootloader and anything adb adds later: the cable or the phone mode is the problem.
    return {
      device: d,
      steps: steps(['done', 'problem', 'blocked', 'blocked'], { authorized: d.state }),
      next: { kind: 'replug', state: d.state }
    };
  }
  if (d.linked) {
    return { device: d, steps: steps(['done', 'done', 'done', 'done']), next: { kind: 'done' } };
  }
  if (d.problem === 'app_missing') {
    return {
      device: d,
      steps: steps(['done', 'done', 'problem', 'blocked'], { app: 'app_missing' }),
      next: { kind: 'install', serial: d.serial }
    };
  }
  if (d.problem === 'bad_reply') {
    // The app answers, but not as RustyDeck: another build or package. Installing ours over it is the fix.
    return {
      device: d,
      steps: steps(['done', 'done', 'problem', 'blocked'], { app: 'bad_reply' }),
      next: { kind: 'install', serial: d.serial }
    };
  }
  if (d.problem === 'adb_error') {
    return {
      device: d,
      steps: steps(['done', 'done', 'working', 'blocked'], { app: 'adb_error' }),
      next: { kind: 'wait', why: 'retrying' }
    };
  }
  return {
    device: d,
    steps: steps(['done', 'done', 'done', 'working'], { linked: d.problem ?? 'linking' }),
    next: { kind: 'wait', why: 'linking' }
  };
}

export const STEP_LABEL: Record<StepId, MessageKey> = {
  detected: 'usb.step.detected',
  authorized: 'usb.step.authorized',
  app: 'usb.step.app',
  linked: 'usb.step.linked'
};

/** The sentence under a step: what the agent reported, in plain words. Null when there is nothing to add. */
export function stepDetail(step: CheckStep): MessageKey | null {
  switch (step.status) {
    case 'done':
      return `usb.done.${step.id}`;
    case 'blocked':
      return null;
    default:
  }
  switch (step.code) {
    case 'no_phone':
      return 'usb.problem.no_phone';
    case 'unauthorized':
      return 'usb.problem.unauthorized';
    case 'authorizing':
    case 'connecting':
      return 'usb.working.authorizing';
    case 'app_missing':
      return 'usb.problem.app_missing';
    case 'bad_reply':
      return 'usb.problem.bad_reply';
    case 'adb_error':
      return 'usb.working.adb_error';
    case 'linking':
      return 'usb.working.linking';
    default:
      return step.id === 'authorized' ? 'usb.problem.state' : 'usb.working.linking';
  }
}

export const NEXT_TEXT: Record<NextAction['kind'], MessageKey> = {
  plug: 'usb.next.plug',
  authorize: 'usb.next.authorize',
  replug: 'usb.next.replug',
  install: 'usb.next.install',
  wait: 'usb.next.wait',
  done: 'usb.next.done'
};
