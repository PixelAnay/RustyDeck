// The strings of lazy widgets and shell overlays live in messages.json, a separate chunk. It loads once per i18n instance.
import type { I18n } from '@rustydeck/sdk';

const loaded = new WeakMap<I18n, Promise<void>>();

export function loadExtMessages(i18n: I18n): Promise<void> {
  let p = loaded.get(i18n);
  if (!p) {
    p = import('./messages.json').then((m) => i18n.extend(m.default as Record<string, string>));
    loaded.set(i18n, p);
  }
  return p;
}
