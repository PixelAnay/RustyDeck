import type { Readable } from './store';
import type { TopicState } from './topic';
import type { PhoneBridge } from './bridge';

export type Translate = (key: string, vars?: Record<string, unknown>) => string;
export type TopicId = string;
export type ActionId = string;

export interface ActionResult {
  ok: boolean;
  error?: { code: string; message: string };
  /** Reply payload of the action, when it has one (for example the nonce of `hold.begin`). */
  data?: unknown;
}

export interface Size {
  /** Width and height in grid cells. */
  w: number;
  h: number;
  /** Measured size of one grid cell in CSS pixels. */
  cellPx: number;
  orientation: 'landscape' | 'portrait';
}

export interface Formatters {
  number(v: number | null | undefined, digits?: number): string;
  percent(v: number | null | undefined): string;
  bytes(v: number | null | undefined): string;
  rate(bytesPerSecond: number | null | undefined): string;
  temperature(celsius: number | null | undefined, unit?: 'C' | 'F'): string;
  duration(seconds: number | null | undefined): string;
  time(ms: number | null | undefined, opts?: { seconds?: boolean; hour12?: boolean }): string;
  date(ms: number | null | undefined, opts?: { long?: boolean }): string;
  relative(ms: number | null | undefined): string;
  /** The owner's global choices (settings.public). Widgets use them when their own option is not set. */
  prefs(): { hour12: boolean | undefined; tempUnit: 'C' | 'F' };
}

/** Everything a widget may touch (BLUEPRINT.md section 13.2). A widget imports nothing from the panel. */
export interface WidgetContext<O = Record<string, unknown>> {
  options: Readable<O>;
  size: Readable<Size>;
  /** `every` is the wanted update interval in ms. The first caller for a topic sets it. */
  topic<T>(id: TopicId, every?: number): Readable<TopicState<T>>;
  act(action: ActionId, args?: unknown): Promise<ActionResult>;
  t: Translate;
  fmt: Formatters;
  /** Null in the browser panel and in the preview. */
  bridge: PhoneBridge | null;
  /** Opens the editor on a setup card. In the panel it shows a hint instead. */
  openSetup(target: string): void;
  /** Asks page dots (and the Smart Stack) to surface this widget. */
  attention(on: boolean): void;
  /**
   * Changes whenever the owner's clock, unit or language choice changes. The panel remounts widgets that format values
   * (unless their definition is `stateful`). A container such as the stack reads it to do the same for its children.
   */
  prefsKey?: Readable<string>;
  /** Switches the panel to a page by id, or to 
ext or prev. Missing in the editor preview. */
  goto?(page: string): void;
}
