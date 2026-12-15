// The per-widget look: pure helpers for the Inspector's Look tab. The data lives in the `appearance` config section
// under widgets["<pageId>/<widgetId>"] (appearance.ts).
import { BUILTIN_TOKENS, cleanAppearance, contrastRatio, isHex, resolveAppearance, type Appearance, type AppearanceFile } from './appearance';

export const widgetKey = (pageId: string, widgetId: string): string => `${pageId}/${widgetId}`;

/** Replaces the override of one widget. An empty override removes the entry. Never mutates. */
export function withWidgetLook(file: AppearanceFile, key: string, next: Appearance): AppearanceFile {
  const clean = cleanAppearance(next);
  const widgets = { ...file.widgets };
  if (Object.keys(clean).length === 0) delete widgets[key];
  else widgets[key] = clean;
  return { ...file, widgets };
}

/** What the widget would show with no override of its own: profile, then page. */
export const inheritedLook = (file: AppearanceFile, pageId: string): Appearance => resolveAppearance(file, pageId);

export interface LookContrast {
  ratio: number;
  pass: boolean;
}

/** The theme colors assumed for a color the owner has not set. The phone default theme is graphite. */
const THEME = BUILTIN_TOKENS.graphite;

/**
 * Text against background for the resolved look (own value, else inherited). Null when neither color is set
 * anywhere, because then the theme decides and it already meets the contrast rules.
 */
export function lookContrast(own: Appearance, inherited: Appearance): LookContrast | null {
  const text = own.text ?? inherited.text;
  const background = own.background ?? inherited.background;
  if (text === undefined && background === undefined) return null;
  const fg = text !== undefined && isHex(text) ? text : THEME.text;
  const bg = background === undefined ? THEME.surface : background === 'transparent' ? THEME.bg : isHex(background) ? background : THEME.surface;
  const ratio = Math.round(contrastRatio(fg, bg) * 10) / 10;
  return { ratio, pass: contrastRatio(fg, bg) >= 4.5 };
}
