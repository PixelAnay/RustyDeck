import { createI18n, type MessageModule } from '@rustydeck/sdk';
import en from './locales/en.json';

/** Other languages load on demand: `locales/<tag>.json` becomes its own chunk, fetched only when that language is used. */
const loaders = import.meta.glob<MessageModule>(['./locales/*.json', '!./locales/en.json'], { import: 'default' });

export function createPanelI18n(locale?: string) {
  const byTag: Record<string, () => Promise<MessageModule>> = {};
  for (const [path, load] of Object.entries(loaders)) {
    const tag = /\/([^/]+)\.json$/.exec(path)?.[1];
    if (tag) byTag[tag] = load;
  }
  return createI18n({ source: en, loaders: byTag, locale });
}