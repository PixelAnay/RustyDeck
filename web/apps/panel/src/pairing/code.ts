// Pairing code helpers. The agent accepts any case, dashes and spaces, so the panel only has to make typing easy.

export const CODE_LENGTH = 8;

/** Uppercase letters and digits only, at most 8. Pasted `abcd-efgh` or `ABCD EFGH` both give `ABCDEFGH`. */
export function normalizeCode(raw: string): string {
  return raw.toUpperCase().replace(/[^A-Z0-9]/g, '').slice(0, CODE_LENGTH);
}

/** `ABCDEFGH` becomes `ABCD-EFGH`. Four characters or fewer get no dash, so Backspace never fights the formatting. */
export function formatCode(raw: string): string {
  const c = normalizeCode(raw);
  return c.length > 4 ? `${c.slice(0, 4)}-${c.slice(4)}` : c;
}

export function isCompleteCode(raw: string): boolean {
  return normalizeCode(raw).length === CODE_LENGTH;
}

/** Caret position in `formatted` that sits after `count` letters or digits. Keeps the caret in place while editing mid-code. */
export function caretAfter(formatted: string, count: number): number {
  if (count <= 0) return 0;
  let seen = 0;
  for (let i = 0; i < formatted.length; i++) {
    if (formatted[i] !== '-') seen++;
    if (seen === count) return i + 1;
  }
  return formatted.length;
}

/** Letters and digits in `text` before `caret`, counted the way `normalizeCode` would keep them. */
export function countBefore(text: string, caret: number): number {
  return text.slice(0, caret).toUpperCase().replace(/[^A-Z0-9]/g, '').length;
}
