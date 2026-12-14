<script lang="ts">
  import type { SysApps, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<SysApps>(ctx, () => 'sys.apps');
  const apps = $derived(topic.state.value);
  const front = $derived(apps?.foreground ?? null);
  // The agent has no action to switch windows yet, so the list is read-only. Each program shows once.
  const open = $derived.by(() => {
    const names: string[] = [];
    for (const w of Array.isArray(apps?.windows) ? apps.windows : []) if (!names.includes(w.name)) names.push(w.name);
    return names.slice(0, Math.max(2, size.value.h * 3));
  });
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.pcApps.name')}</div>
<div class="front">
  <span class="name">{front?.name ?? ctx.t('widget.pcApps.none')}</span>
  {#if front?.title}<span class="sub">{front.title}</span>{/if}
</div>
<div class="chips">
  {#each open as n (n)}
    <span class="chip" data-on={front?.name === n ? 'true' : 'false'}>{n}</span>
  {/each}
</div>

<style>
  .front { display: flex; flex-direction: column; min-width: 0; margin-bottom: var(--space-3); }
</style>