<script lang="ts">
  import { combineStates, derivedList, writable, type Readable, type Size, type TopicState } from '@rustydeck/sdk';
  import { WidgetFrame } from '@rustydeck/ui';
  import type { Orientation } from '@rustydeck/grid';
  import type { WidgetCfg } from '../store/layout';
  import { createWidgetContext, type PanelDeps } from './context';
  import { registry, type WidgetComponent } from './registry';
  import { loadExtMessages } from './ext-messages';
  import { useStore } from './use.svelte';
  import { WAIT_MS } from './frame-wait';

  let { cfg, deps, cellPx, orientation, offline, page = 0 }: {
    cfg: WidgetCfg;
    deps: PanelDeps;
    cellPx: number;
    orientation: Orientation;
    offline: boolean;
    page?: number;
  } = $props();

  const t = deps.i18n.t;
  const def = $derived(registry.get(cfg.type));

  // Stores handed to the widget. They are updated in place, so the widget component is never remounted by a layout change.
  const options = writable<Record<string, unknown>>({});
  const size = writable<Size>({ w: 1, h: 1, cellPx: 64, orientation: 'landscape' });
  $effect(() => {
    options.set(cfg.options);
  });
  $effect(() => {
    size.set({ w: cfg.at.w, h: cfg.at.h, cellPx, orientation });
  });
  const prefsStore = writable('');
  const ctx = createWidgetContext(deps, cfg.id, options as Readable<Record<string, unknown>>, size, prefsStore);

  let Comp = $state.raw<WidgetComponent | null>(null);
  let loadFailed = $state(false);
  // Strings of lazy widgets arrive with their chunk. The name and setup text read this so they redraw once the strings are in.
  let extReady = $state(false);
  $effect(() => {
    const d = def;
    Comp = null;
    loadFailed = false;
    extReady = false;
    if (!d) return;
    let alive = true;
    const messages = d.ext
      ? loadExtMessages(deps.i18n).then(() => {
          if (alive) extReady = true;
        })
      : Promise.resolve();
    Promise.all([d.load(), messages]).then(
      ([m]) => {
        if (alive) Comp = m.default;
      },
      () => {
        if (alive) loadFailed = true;
      }
    );
    return () => (alive = false);
  });

  let states = $state.raw<TopicState<unknown>[]>([]);
  $effect(() => {
    const ids = def ? def.topics(cfg.options) : [];
    return derivedList(ids.map((id) => ctx.topic<unknown>(id, def?.every))).subscribe((v) => (states = v));
  });
  const setupKey = $derived(def?.setup ? def.setup(cfg.options) : null);
  const combined = $derived(combineStates(states, setupKey !== null));

  // A topic the PC never publishes (no weather source, no pushed value, a plugin that is off) would show "Waiting for data" forever.
  // After a wait the frame says what is missing instead. The wait does not run while the PC is unreachable: the panel banner covers that.
  let waited = $state(false);
  let hints = $state.raw<typeof import('./frame-hints') | null>(null);
  $effect(() => {
    const idle = combined.state === 'loading' && !offline && Comp !== null;
    waited = false;
    if (!idle) return;
    const id = setTimeout(() => (waited = true), WAIT_MS);
    return () => clearTimeout(id);
  });

  // The owner's clock and unit choices are read when a value is formatted. Remounting a widget when they change redraws it at once.
  // Widgets with running state (timer, pomodoro, checklist, stack) are never remounted: they format nothing with those choices.
  const look = useStore(deps.appearance ? deps.appearance.state : writable(null));
  const prefsKey = $derived.by(() => {
    look.value;
    const p = deps.appearance?.prefs();
    return p ? `${p.hour12}|${p.tempUnit}|${p.language}` : '';
  });
  $effect(() => {
    prefsStore.set(prefsKey);
  });
  const mountKey = $derived(def?.stateful ? '' : prefsKey);

  // The age of stale data is relative to now, so refresh the text every 30 s, and only while stale.
  let tick = $state(0);
  $effect(() => {
    if (combined.state !== 'stale') return;
    const id = setInterval(() => (tick += 1), 30_000);
    return () => clearInterval(id);
  });

  // The explanations of an empty frame live in the lazy string table, so a widget that works never pays for them.
  $effect(() => {
    if (hints || (combined.state !== 'unavailable' && combined.state !== 'needs-setup' && !waited)) return;
    let alive = true;
    void Promise.all([loadExtMessages(deps.i18n), import('./frame-hints')]).then(([, h]) => {
      if (!alive) return;
      hints = h;
      extReady = true;
    });
    return () => (alive = false);
  });

  const title = $derived.by(() => {
    extReady;
    return typeof cfg.options.label === 'string' && cfg.options.label !== '' ? cfg.options.label : t(def?.titleKey ?? 'widget.unknown.name');
  });
  const frameState = $derived.by(() => {
    if (!def) return 'unavailable' as const;
    if (loadFailed) return 'error' as const;
    if (!Comp) return combined.state === 'needs-setup' ? ('needs-setup' as const) : ('loading' as const);
    if (combined.state === 'loading' && waited) return 'unavailable' as const;
    return combined.state;
  });
  const message = $derived.by(() => {
    extReady;
    switch (frameState) {
      case 'loading':
        return t('frame.loading');
      case 'needs-setup': {
        if (setupKey) return t(setupKey);
        const r = hints?.reasonMessage(cfg.type, combined.reason);
        return !r || r.key === 'frame.unavailable' ? t('frame.setupHint') : t(r.key, { title });
      }
      case 'unavailable': {
        if (!def) return t('frame.unknownType', { type: cfg.type });
        if (!hints) return t('frame.loading');
        if (combined.state === 'loading') return `${t('frame.waiting', { title })} ${t(hints.waitingHint(cfg.type))}`;
        const r = hints.reasonMessage(cfg.type, combined.reason);
        return r.raw ? `${t('frame.unavailable', { title })} ${r.raw}` : t(r.key, { title });
      }
      case 'error':
        return loadFailed ? t('frame.loadFailed') : t('frame.error', { title });
      default:
        return '';
    }
  });
  const age = $derived.by(() => {
    tick;
    return combined.state === 'stale' ? deps.fmt.relative(combined.updatedAt) : '';
  });
</script>

<WidgetFrame
  state={frameState}
  {title}
  {message}
  {offline}
  {age}
  actionLabel={frameState === 'needs-setup' ? t('frame.openSetup') : ''}
  onaction={() => ctx.openSetup(`widget:${cfg.id}`)}
>
  {#if Comp}{#key mountKey}<Comp {ctx} />{/key}{/if}
</WidgetFrame>
