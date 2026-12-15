// @ts-nocheck: reads files with node:fs, as contrast.test.ts does.
// The panel's layout defaults equal what the editor shows as "inherit" (web/apps/editor/src/lib/appearance.ts RANGES):
// gap 12, padding 16, border 1. The panel only changes them when the owner sets a value.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const read = (name: string): string => readFileSync(new URL(name, import.meta.url), 'utf8');

describe('layout defaults', () => {
  it('gap 12 and padding 16 in the tokens', () => {
    expect(read('./tokens.css')).toMatch(/--gap: 12px; --pad: 16px;/);
  });
  it('border 1 on the widget frame, and a focus ring that can be switched when the accent is too weak', () => {
    expect(read('./WidgetFrame.svelte')).toContain('var(--card-border, 1px)');
    expect(read('./base.css')).toContain('var(--focus, var(--accent))');
  });
  it('a widget can set its own inner gap', () => {
    expect(read('./WidgetFrame.svelte')).toContain('var(--inner-gap, var(--space-3))');
  });
});