<script lang="ts">
  import type { SysProcs, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; sort?: string; count?: number }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<SysProcs>(ctx, () => 'sys.procs');
  const byMem = $derived(opts.value.sort === 'memory');
  const rows = $derived.by(() => {
    const list = byMem ? topic.state.value?.byMem : topic.state.value?.byCpu;
    const top = Array.isArray(list) ? list : [];
    const fit = Math.max(1, size.value.h * 2 - 1);
    const want = typeof opts.value.count === 'number' && opts.value.count > 0 ? Math.floor(opts.value.count) : fit;
    return top.slice(0, Math.min(want, fit));
  });
</script>

<div class="w-label">{opts.value.label ?? ctx.t(byMem ? 'widget.processes.byMemory' : 'widget.processes.byCpu')}</div>
{#if rows.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.processes.empty')}</span></div>
{:else}
  <ul class="rows">
    {#each rows as p (p.name)}
      <li class="row">
        <span class="name grow">{p.name}</span>
        <span class="meta">{byMem ? (typeof p.memBytes === 'number' ? ctx.fmt.bytes(p.memBytes) : ctx.t('common.noData')) : typeof p.cpu === 'number' ? ctx.fmt.percent(p.cpu) : ctx.t('common.noData')}</span>
      </li>
    {/each}
  </ul>
{/if}

