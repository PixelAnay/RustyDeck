<script lang="ts">
  import type { Orientation } from '@rustydeck/grid';
  import { gridForOrientation, placePage, type LayoutCfg, type PageCfg } from '../store/layout';
  import type { PanelDeps } from '../widgets/context';
  import WidgetHost from '../widgets/WidgetHost.svelte';

  let { page, layout, orientation, cellPx, deps, offline, message, overflowMessage }: {
    page: PageCfg;
    layout: LayoutCfg;
    orientation: Orientation;
    cellPx: number;
    deps: PanelDeps;
    offline: boolean;
    message: string;
    overflowMessage: (n: number) => string;
  } = $props();

  const grid = $derived(gridForOrientation(layout, orientation));
  const placed = $derived(placePage(page, layout, orientation));
</script>

{#if page.widgets.length === 0}
  <div class="empty">{message}</div>
{:else}
  <div class="grid" style:grid-template-columns="repeat({grid.cols}, minmax(0, 1fr))" style:grid-template-rows="repeat({grid.rows}, minmax(0, 1fr))">
    {#each placed.placed as p (p.id)}
      <div class="slot" style:grid-column="{p.rect.x + 1} / span {p.rect.w}" style:grid-row="{p.rect.y + 1} / span {p.rect.h}" style:--span={Math.min(p.rect.w, p.rect.h)}>
        <WidgetHost cfg={p.cfg} {deps} {cellPx} {orientation} {offline} />
      </div>
    {/each}
  </div>
  {#if placed.overflow.length > 0}<div class="overflow" role="status">{overflowMessage(placed.overflow.length)}</div>{/if}
{/if}

<style>
  .grid { height: 100%; display: grid; gap: var(--gap); }
  .slot { min-width: 0; min-height: 0; }
  .empty { height: 100%; display: flex; align-items: center; justify-content: center; text-align: center; padding: var(--space-6); color: var(--text-muted); }
  .overflow { position: absolute; inset: auto var(--edge) var(--edge); background: var(--surface-raised); border: 1px solid var(--border); border-radius: var(--radius-control); padding: var(--space-3) var(--space-4); font-size: var(--fs-label); }
</style>