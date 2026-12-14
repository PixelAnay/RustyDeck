<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; weekStart?: string }> } = $props();
  const opts = useStore(ctx.options);
  let now = $state(Date.now());
  // The grid only changes at midnight, so check once a minute.
  $effect(() => {
    const id = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(id);
  });
  const d = $derived(new Date(now));
  const first = $derived(opts.value.weekStart === 'sun' ? 0 : 1);
  const title = $derived(new Intl.DateTimeFormat(undefined, { month: 'long', year: 'numeric' }).format(d));
  const names = $derived.by(() => {
    const f = new Intl.DateTimeFormat(undefined, { weekday: 'narrow' });
    // 2023-01-01 was a Sunday.
    return [0, 1, 2, 3, 4, 5, 6].map((i) => f.format(new Date(2023, 0, 1 + ((i + first) % 7))));
  });
  const cells = $derived.by(() => {
    const y = d.getFullYear();
    const m = d.getMonth();
    const lead = (new Date(y, m, 1).getDay() - first + 7) % 7;
    const days = new Date(y, m + 1, 0).getDate();
    const out: Array<number | null> = Array(lead).fill(null);
    for (let i = 1; i <= days; i++) out.push(i);
    while (out.length % 7 !== 0) out.push(null);
    return out;
  });
</script>

<div class="w-label">{opts.value.label ?? title}</div>
<div class="grid" role="grid" aria-label={title}>
  {#each names as n, i (i)}<span class="h" role="columnheader">{n}</span>{/each}
  {#each cells as c, i (i)}<span class="c num" role="gridcell" data-today={c === d.getDate() ? 'true' : 'false'}>{c ?? ''}</span>{/each}
</div>

<style>
  .grid { flex: 1; min-height: 0; display: grid; grid-template-columns: repeat(7, 1fr); align-content: space-around; text-align: center; font-size: var(--fs-label); }
  .h { color: var(--text-muted); font-size: var(--fs-micro); }
  .c[data-today='true'] { background: var(--accent); color: var(--accent-contrast); border-radius: var(--radius-chip); font-weight: 600; }
</style>
