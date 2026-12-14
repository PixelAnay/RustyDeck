<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { Icon } from '@rustydeck/ui';
  import './ext.css';
  import { useStore } from './use.svelte';

  // Items come from the options (one per line). Ticks are stored on this device only, keyed by the item text.
  let { ctx }: { ctx: WidgetContext<{ label?: string; items?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const items = $derived(typeof opts.value.items === 'string' ? opts.value.items.split(/\r?\n/).map((s) => s.trim()).filter(Boolean).slice(0, 50) : []);
  const key = $derived(`rd.checklist.${opts.value.label ?? ''}.${items.length}.${items.join('|').length}`);
  function load(k: string): string[] {
    try {
      const v = JSON.parse(localStorage.getItem(k) ?? '[]') as unknown;
      return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
    } catch {
      return [];
    }
  }
  let done = $state<string[]>([]);
  $effect(() => {
    done = load(key);
  });
  function toggle(item: string): void {
    done = done.includes(item) ? done.filter((d) => d !== item) : [...done, item];
    try {
      localStorage.setItem(key, JSON.stringify(done));
    } catch {
      // Storage is full or blocked. The ticks then last until the panel reloads.
    }
  }
  const shown = $derived(items.slice(0, Math.max(1, Math.floor((size.value.h * size.value.cellPx - 36) / 44))));
  const count = $derived(items.filter((i) => done.includes(i)).length);
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.checklist.name')}{items.length ? ` (${count}/${items.length})` : ''}</div>
<ul class="rows">
  {#each shown as item (item)}
    {@const on = done.includes(item)}
    <li class="row">
      <button class="btn quiet grow item" type="button" role="checkbox" aria-checked={on ? 'true' : 'false'} onclick={() => toggle(item)}>
        <span class="mark">{#if on}<Icon name="check-circle-fill" size={24} />{:else}<Icon name="check-circle" size={24} />{/if}</span>
        <span class="name" class:struck={on}>{item}</span>
      </button>
    </li>
  {/each}
</ul>
{#if items.length > shown.length}<div class="more">{ctx.t('widget.checklist.more', { n: items.length - shown.length })}</div>{/if}

<style>
  .item { justify-content: flex-start; text-align: start; padding: 0 var(--space-2); }
  .struck { color: var(--text-muted); text-decoration: line-through; }
</style>
