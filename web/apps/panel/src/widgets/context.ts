import type { ActionResult, Formatters, I18n, PhoneBridge, Readable, Size, Translate, WidgetContext } from '@rustydeck/sdk';
import type { Session } from '../store/session';
import type { AppearanceController } from '../shell/appearance';

export interface PanelDeps {
  session: Session;
  /** Themes, appearance overrides, fonts and the public settings from the agent. Missing in tests and the demo shell. */
  appearance?: AppearanceController;
  i18n: I18n;
  fmt: Formatters;
  bridge: PhoneBridge | null;
  /** Shows a hint in the panel, or opens the editor when the panel is the editor preview. */
  openSetup(target: string): void;
  /** A widget asks to be surfaced on its page dot. */
  attention(widgetId: string, on: boolean): void;
  /** Switches page by id, 
ext or prev. Set by the shell. */
  goto?(page: string): void;
}

/**
 * Turns the agent's refusal codes into words the user can act on. Browsers cannot run dangerous actions or start a hold
 * (docs/pairing-api.md), so for them both codes read as one clear 
ot allowed from a browser message.
 */
export function describeActionError(t: Translate, code: string, message: string, clientKind: string): string {
  if (clientKind === 'browser' && (code === 'not_allowed' || code === 'hold_required')) return t('action.notAllowedBrowser');
  if (code === 'not_allowed') return t('action.notAllowed');
  if (code === 'hold_required') return t('action.holdRequired');
  return message;
}

/** The only object a widget gets. It never sees the session, the DOM of the shell or other widgets. */
export function createWidgetContext<O>(deps: PanelDeps, widgetId: string, options: Readable<O>, size: Readable<Size>, prefsKey?: Readable<string>): WidgetContext<O> {
  return {
    prefsKey,
    options,
    size,
    topic: (id, every) => deps.session.topic(id, every),
    act: async (action, args): Promise<ActionResult> => {
      const r = await deps.session.act(action, args);
      if (r.ok || !r.error) return r;
      return { ok: false, error: { code: r.error.code, message: describeActionError(deps.i18n.t, r.error.code, r.error.message, deps.session.kind) } };
    },
    t: deps.i18n.t,
    fmt: deps.fmt,
    bridge: deps.bridge,
    openSetup: (target) => deps.openSetup(target),
    attention: (on) => deps.attention(widgetId, on),
    goto: (page) => deps.goto?.(page)
  };
}