// Weather settings: the `weather` section of the agent and its place search (docs/topics-weather.md).
// Weather is off until the owner turns it on. Searching sends only the typed text to Open-Meteo, and only after the
// owner types it. Choosing a place saves its name and coordinates.
import { ApiClient, ApiError, type Versioned } from './api';
import { reasonOf } from './devices/errors';
import { t } from './i18n';
import { SectionSaver, type SaveState } from './section-saver';

export const MIN_QUERY = 2;
export const MAX_QUERY = 80;
export const MAX_RESULTS = 8;
export const DEBOUNCE_MS = 400;

export interface Place {
  name: string;
  lat: number;
  lon: number;
}

/** A search hit: the place plus where it is, so two towns with one name can be told apart. */
export interface PlaceHit extends Place {
  region: string | null;
  country: string | null;
}

export interface WeatherFile {
  schema?: number;
  enabled?: boolean;
  place?: Place;
  [key: string]: unknown;
}

export interface WeatherValues {
  enabled: boolean;
  place: Place | null;
}

function isPlace(v: unknown): v is Place {
  if (v === null || typeof v !== 'object') return false;
  const p = v as Record<string, unknown>;
  return (
    typeof p.name === 'string' &&
    p.name !== '' &&
    typeof p.lat === 'number' &&
    Number.isFinite(p.lat) &&
    p.lat >= -90 &&
    p.lat <= 90 &&
    typeof p.lon === 'number' &&
    Number.isFinite(p.lon) &&
    p.lon >= -180 &&
    p.lon <= 180
  );
}

/** The saved values with the agent's defaults filled in: off, no place. */
export function readWeather(data: WeatherFile): WeatherValues {
  return {
    enabled: data.enabled === true,
    place: isPlace(data.place) ? { name: data.place.name, lat: data.place.lat, lon: data.place.lon } : null
  };
}

/** Reads the agent's search answer. Entries that are not places are dropped; at most 8 are kept. */
export function parsePlaces(body: unknown): PlaceHit[] {
  if (!Array.isArray(body)) throw new ApiError('Unreadable search response', 200);
  const out: PlaceHit[] = [];
  for (const item of body) {
    if (!isPlace(item)) continue;
    const o = item as unknown as Record<string, unknown>;
    out.push({
      name: item.name.slice(0, 80),
      lat: item.lat,
      lon: item.lon,
      region: typeof o.region === 'string' && o.region !== '' ? o.region : null,
      country: typeof o.country === 'string' && o.country !== '' ? o.country : null
    });
    if (out.length === MAX_RESULTS) break;
  }
  return out;
}

/** "Region, Country" for a hit, leaving out what is unknown or repeats the name. */
export function placeWhere(hit: { name: string; region: string | null; country: string | null }): string {
  const parts: string[] = [];
  if (hit.region && hit.region !== hit.name) parts.push(hit.region);
  if (hit.country) parts.push(hit.country);
  return parts.join(', ');
}

export function coordsText(place: Place): string {
  return `${place.lat.toFixed(2)}, ${place.lon.toFixed(2)}`;
}

/** The sentence for a failed search: what happened and what to do next. */
export function searchErrorText(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 429) return t('wx.err.rate');
    if (error.status === 400) return t('wx.err.text');
    if (error.status === 502) return t('wx.err.upstream');
  }
  return t('wx.err.search', { reason: reasonOf(error) });
}

export type SearchState = 'idle' | 'short' | 'waiting' | 'searching' | 'done' | 'error';

export interface Timers {
  set(fn: () => void, ms: number): unknown;
  clear(handle: unknown): void;
}

const realTimers: Timers = {
  set: (fn, ms) => setTimeout(fn, ms),
  clear: (h) => clearTimeout(h as ReturnType<typeof setTimeout>)
};

export class WeatherSettings {
  file = $state.raw<Versioned<WeatherFile> | null>(null);
  loadError = $state('');
  status = $state<SaveState>('saved');
  errorText = $state('');

  query = $state('');
  hits = $state.raw<PlaceHit[]>([]);
  searchState = $state<SearchState>('idle');
  searchError = $state('');
  /** True while the owner is picking a different place (or the first one). */
  choosing = $state(false);

  private api: ApiClient;
  private saver: SectionSaver<WeatherFile>;
  private timers: Timers;
  private handle: unknown = null;
  private seq = 0;

  constructor(api: ApiClient, timers: Timers = realTimers) {
    this.api = api;
    this.timers = timers;
    this.saver = new SectionSaver<WeatherFile>({
      current: () => this.file,
      replace: (next) => (this.file = next),
      put: (data, revision) => this.api.putConfig<WeatherFile>('weather', data, revision),
      reload: () => this.load(),
      status: (state, text) => {
        this.status = state;
        this.errorText = text;
      }
    });
  }

  get values(): WeatherValues | null {
    return this.file ? readWeather(this.file.data) : null;
  }

  async load(): Promise<void> {
    this.loadError = '';
    try {
      this.file = await this.api.getConfig<WeatherFile>('weather');
    } catch (error) {
      this.loadError = reasonOf(error);
    }
  }

  async setEnabled(enabled: boolean): Promise<void> {
    if (!this.file) return;
    this.file = { ...this.file, data: { ...this.file.data, enabled } };
    this.status = 'pending';
    await this.saver.changed();
  }

  /** Saves the chosen hit as the place and closes the search. */
  async choose(hit: PlaceHit): Promise<void> {
    if (!this.file) return;
    const place: Place = { name: hit.name, lat: hit.lat, lon: hit.lon };
    this.file = { ...this.file, data: { ...this.file.data, place } };
    this.closeSearch();
    this.status = 'pending';
    await this.saver.changed();
  }

  /** Removes the place. The weather widgets then count as not set up. */
  async clearPlace(): Promise<void> {
    if (!this.file) return;
    const { place: _gone, ...rest } = this.file.data;
    this.file = { ...this.file, data: rest };
    this.closeSearch();
    this.status = 'pending';
    await this.saver.changed();
  }

  async retry(): Promise<void> {
    await this.saver.changed();
  }

  openSearch(): void {
    this.choosing = true;
  }

  closeSearch(): void {
    this.cancelPending();
    this.choosing = false;
    this.query = '';
    this.hits = [];
    this.searchState = 'idle';
    this.searchError = '';
  }

  /** Called on every keystroke. A search starts when the owner pauses, and never for text that is too short. */
  typed(text: string): void {
    this.query = text;
    this.cancelPending();
    this.hits = [];
    this.searchError = '';
    const q = text.trim();
    if (q === '') {
      this.searchState = 'idle';
      return;
    }
    if (q.length < MIN_QUERY) {
      this.searchState = 'short';
      return;
    }
    this.searchState = 'waiting';
    this.handle = this.timers.set(() => void this.search(), DEBOUNCE_MS);
  }

  /** Runs the search for the current text now (Enter, or the debounce). */
  async search(): Promise<void> {
    this.cancelPending();
    const q = this.query.trim().slice(0, MAX_QUERY);
    if (q.length < MIN_QUERY) {
      this.searchState = q === '' ? 'idle' : 'short';
      return;
    }
    const mine = ++this.seq;
    this.searchState = 'searching';
    this.searchError = '';
    try {
      const hits = parsePlaces(await this.api.send('GET', `/api/weather/search?q=${encodeURIComponent(q)}`));
      if (mine !== this.seq) return;
      this.hits = hits;
      this.searchState = 'done';
    } catch (error) {
      if (mine !== this.seq) return;
      this.hits = [];
      this.searchError = searchErrorText(error);
      this.searchState = 'error';
    }
  }

  private cancelPending(): void {
    if (this.handle !== null) this.timers.clear(this.handle);
    this.handle = null;
    // An answer that is still on its way belongs to text the owner has since changed.
    this.seq++;
  }
}
