<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const layout = useTopic<unknown>(ctx, () => 'layout');
  interface PageRef { id: string; title: string }
  const pages = $derived.by((): PageRef[] => {
    const raw = layout.state.value as { pages?: unknown } | undefined;
    if (!raw || !Array.isArray(raw.pages)) return [];
    const out: PageRef[] = [];
    for (const p of raw.pages as Array<Record<string, unknown>>) {
      if (!p || typeof p.id !== 'string' || p.hidden === true) continue;
      out.push({ id: p.id, title: typeof p.title === 'string' ? p.title : typeof p.name === 'string' ? p.name : p.id });
    }
    return out;
  });
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.pageButtons.name')}</div>
{#if pages.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.pageButtons.empty')}</span></div>
{:else}
  <div class="btns">
    {#each pages as p (p.id)}
      <button class="btn" type="button" disabled={!ctx.goto} title={p.title} onclick={() => ctx.goto?.(p.id)}>{p.title}</button>
    {/each}
  </div>
{/if}
