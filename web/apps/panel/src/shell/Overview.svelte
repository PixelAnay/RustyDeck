<script lang="ts">
  import { onMount } from 'svelte';
  import { Icon } from '@rustydeck/ui';
  import type { PageCfg } from '../store/layout';
  import type { Translate } from '@rustydeck/sdk';
  import { registry } from '../widgets/registry';

  let { pages, index, t, onselect, onclose, onphone }: { pages: PageCfg[]; index: number; t: Translate; onselect: (i: number) => void; onclose: () => void; onphone?: () => void } = $props();
  let root: HTMLDivElement | undefined = $state();
  let opener: Element | null = null;

  onMount(() => {
    opener = document.activeElement;
    root?.querySelector<HTMLElement>('[aria-current="page"]')?.focus();
    return () => (opener as HTMLElement | null)?.focus?.();
  });

  // Escape closes. Tab stays inside the overview (focus trap).
  function keydown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      e.preventDefault();
      onclose();
      return;
    }
    if (e.key !== 'Tab' || !root) return;
    const items = [...root.querySelectorAll<HTMLElement>('button')];
    const first = items[0];
    const last = items[items.length - 1];
    if (!first || !last) return;
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  const names = (p: PageCfg): string => [...new Set(p.widgets.map((w) => (typeof w.options.label === 'string' && w.options.label ? w.options.label : t(registry.get(w.type)?.titleKey ?? 'widget.unknown.name'))))].join(', ');
</script>

<div class="overview" role="dialog" aria-modal="true" aria-label={t('shell.overview')} bind:this={root} onkeydown={keydown} tabindex="-1">
  <div class="head">
    <h2>{t('shell.overview')}</h2>
    <button class="btn quiet" type="button" aria-label={t('shell.closeOverview')} onclick={onclose}><Icon name="x" /></button>
  </div>
  <ul class="pages">
    {#each pages as page, i (page.id)}
      <li>
        <button class="card" type="button" aria-current={i === index ? 'page' : undefined} onclick={() => onselect(i)}>
          <span class="name">{page.title}</span>
          <span class="count">{t('shell.widgetCount', { n: page.widgets.length })}</span>
          {#if page.widgets.length > 0}<span class="what">{names(page)}</span>{/if}
          {#if i === index}<span class="here">{t('shell.current')}</span>{/if}
        </button>
      </li>
    {/each}
  </ul>
  {#if onphone}<button class="btn phone" type="button" onclick={onphone}>{t('native.overview.open')}</button>{/if}
</div>

<style>
  .overview { position: absolute; inset: 0; z-index: 10; background: var(--bg); padding: var(--edge) var(--space-5); display: flex; flex-direction: column; gap: var(--space-4); overflow-y: auto; }
  .head { display: flex; align-items: center; justify-content: space-between; }
  .phone { align-self: flex-start; }
  h2 { margin: 0; font-size: var(--fs-title); font-weight: 600; }
  .pages { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: var(--gap); }
  .card { width: 100%; min-height: 96px; text-align: start; display: flex; flex-direction: column; gap: var(--space-2); padding: var(--pad); background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-widget); color: var(--text); }
  .card:hover { background: var(--surface-raised); }
  .card:active { transform: scale(0.97); }
  .card[aria-current='page'] { border-color: var(--text); }
  .name { font-size: var(--fs-title); font-weight: 600; }
  .count, .what, .here { font-size: var(--fs-label); color: var(--text-muted); }
  .what { overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }
  .here { font-weight: 500; color: var(--text); }
</style>