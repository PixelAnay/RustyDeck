import type { ActionResult, Formatters, I18n, PhoneBridge, Readable, Size, WidgetContext } from '@rustydeck/sdk';
import type { Session } from '../store/session';

export interface PanelDeps {
  session: Session;
  i18n: I18n;
  fmt: Formatters;
  bridge: PhoneBridge | null;
  /** Shows a hint in the panel, or opens the editor when the panel is the editor preview. */
  openSetup(target: string): void;
  /** A widget asks to be surfaced on its page dot. */
  attention(widgetId: string, on: boolean): void;
}

/** The only object a widget gets. It never sees the session, the DOM of the shell or other widgets. */
export function createWidgetContext<O>(deps: PanelDeps, widgetId: string, options: Readable<O>, size: Readable<Size>): WidgetContext<O> {
  return {
    options,
    size,
    topic: (id, every) => deps.session.topic(id, every),
    act: (action, args): Promise<ActionResult> => deps.session.act(action, args),
    t: deps.i18n.t,
    fmt: deps.fmt,
    bridge: deps.bridge,
    openSetup: (target) => deps.openSetup(target),
    attention: (on) => deps.attention(widgetId, on)
  };
}