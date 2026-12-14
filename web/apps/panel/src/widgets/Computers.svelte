<script lang="ts">
  import type { PcInfo, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const pcs = $derived.by((): PcInfo[] => {
    try {
      const raw = ctx.bridge?.pcs() as unknown;
      const v = typeof raw === 'string' ? (JSON.parse(raw) as unknown) : raw;
      return Array.isArray(v) ? (v as PcInfo[]) : [];
    } catch {
      return [];
    }
  });
  let rev = $state(0);
  function pick(id: string): void {
    ctx.bridge?.selectPc(id);
    rev += 1;
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.computers.name')}</div>
{#if !ctx.bridge}
  <div class="w-main"><span class="empty">{ctx.t('widget.computers.phoneOnly')}</span></div>
{:else if pcs.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.computers.empty')}</span></div>
{:else}
  <div class="btns" data-rev={rev}>
    {#each pcs as pc (pc.id)}
      <button class="btn" type="button" aria-pressed={pc.current ? 'true' : 'false'} title={pc.name} onclick={() => pick(pc.id)}>{pc.name}</button>
    {/each}
  </div>
{/if}
