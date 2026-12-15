<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; zones?: string; hour12?: boolean }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  let now = $state(Date.now());
  $effect(() => {
    let id: ReturnType<typeof setTimeout>;
    const tick = (): void => {
      now = Date.now();
      id = setTimeout(tick, 60_000 - (now % 60_000) + 5);
    };
    tick();
    return () => clearTimeout(id);
  });

  interface Zone { label: string; zone: string }
  /** One per line: `Berlin=Europe/Berlin` or just `Europe/Berlin`. */
  function parseZones(v: unknown): Zone[] {
    if (typeof v !== 'string') return [];
    return v.split(/\r?\n|;/).map((l) => l.trim()).filter(Boolean).slice(0, 8).map((l) => {
      const i = l.indexOf('=');
      const zone = (i >= 0 ? l.slice(i + 1) : l).trim();
      return { zone, label: i >= 0 ? l.slice(0, i).trim() : (zone.split('/').pop() ?? zone).replace(/_/g, ' ') };
    });
  }
  function show(zone: string): { time: string; day: string } | null {
    try {
      const time = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit', hour12: opts.value.hour12 ?? ctx.fmt.prefs().hour12, timeZone: zone }).format(now);
      const day = new Intl.DateTimeFormat(undefined, { weekday: 'short', timeZone: zone }).format(now);
      return { time, day };
    } catch {
      return null;
    }
  }
  const zones = $derived(parseZones(opts.value.zones).slice(0, Math.max(1, size.value.h * 2 - 1)));
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.worldClock.name')}</div>
{#if zones.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.worldClock.setup')}</span></div>
{:else}
  <ul class="rows">
    {#each zones as z (z.zone + z.label)}
      {@const s = show(z.zone)}
      <li class="row">
        <span class="name grow">{z.label}</span>
        {#if s}<span class="meta">{s.day}</span><span class="w-value num">{s.time}</span>{:else}<span class="meta">{ctx.t('widget.worldClock.unknown')}</span>{/if}
      </li>
    {/each}
  </ul>
{/if}
