// WCAG contrast helpers. Pure, no DOM. The panel uses them for the accent and for the per-widget text and
// background warning; the editor may import them from '@rustydeck/sdk' (docs/topics-appearance.md).

const HEX6 = /^#[0-9a-f]{6}$/i;

export function isHexColor(v: unknown): v is string {
  return typeof v === 'string' && HEX6.test(v);
}

/** Relative luminance of `#rrggbb`, 0 (black) to 1 (white). */
export function relativeLuminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const ch = (v: number): number => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * ch((n >> 16) & 255) + 0.7152 * ch((n >> 8) & 255) + 0.0722 * ch(n & 255);
}

/** WCAG contrast ratio of two `#rrggbb` colors, 1 to 21. */
export function contrastRatio(a: string, b: string): number {
  const [hi, lo] = [relativeLuminance(a), relativeLuminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/** Mix `fg` over `bg` at `alpha` (0 to 1). Both `#rrggbb`. */
export function mixHex(fg: string, bg: string, alpha: number): string {
  const f = parseInt(fg.slice(1), 16);
  const b = parseInt(bg.slice(1), 16);
  const part = (shift: number): string => {
    const x = Math.round(((f >> shift) & 255) * alpha + ((b >> shift) & 255) * (1 - alpha));
    return x.toString(16).padStart(2, '0');
  };
  return `#${part(16)}${part(8)}${part(0)}`;
}

/** Minimum ratio for normal text (WCAG AA). */
export const MIN_TEXT_CONTRAST = 4.5;

export interface ContrastReport {
  ratio: number;
  /** True when the ratio is under 4.5:1. The choice is kept; this is only a warning. */
  warn: boolean;
}

export function contrastReport(text: string, background: string): ContrastReport {
  const ratio = Math.round(contrastRatio(text, background) * 100) / 100;
  return { ratio, warn: ratio < MIN_TEXT_CONTRAST };
}
