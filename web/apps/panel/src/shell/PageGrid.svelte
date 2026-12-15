<script lang="ts">
  import type { Orientation } from '@rustydeck/grid';
  import { gridForOrientation, placePage, type LayoutCfg, type PageCfg } from '../store/layout';
  import type { PanelDeps } from '../widgets/context';
  import WidgetHost from '../widgets/WidgetHost.svelte';
  import { useStore } from '../widgets/use.svelte';
  import { writable } from '@rustydeck/sdk';

  let { page, layout, orientation, cellPx, deps, offline, message, overflowMessage, closeLabel = 'Close' }: {
    page: PageCfg;
    layout: LayoutCfg;
    orientation: Orientation;
    cellPx: number;
    deps: PanelDeps;
    offline: boolean;
    message: string;
    overflowMessage: (n: number) => string;
    closeLabel?: string;
  } = $props();

  const grid = $derived(gridForOrientation(layout, orientation));
  const placed = $derived(placePage(page, layout, orientation));
  // Portrait stacks widgets without a row limit, so the page needs more rows than the grid declares.
  const rows = $derived(Math.max(grid.rows, placed.rows));
  let dismissed = $state(false);
  const look = useStore(deps.appearance ? deps.appearance.state : writable(null));
  const widgetStyle = (id: string): string => (look.value ? (deps.appearance?.style(page.id, id) ?? '') : '');
  const contrast = (id: string): string | undefined => (look.value && deps.appearance?.contrast(page.id, id)?.warn ? 'low' : undefined);
  const surface = (id: string): string => (look.value ? (deps.appearance?.surface(page.id, id) ?? 'card') : 'card');
</script>

{#if page.widgets.length === 0}
  <div class="empty">{message}</div>
{:else}
  <div class="page-body">
    {#if placed.overflow.length > 0 && !dismissed}
      <div class="overflow" role="status">
        <span>{overflowMessage(placed.overflow.length)}</span>
        <button class="btn quiet" type="button" aria-label={closeLabel} onclick={() => (dismissed = true)}>&times;</button>
      </div>
    {/if}
    <div class="scroll" data-testid="page-scroll">
      <div
        class="grid"
        data-cols={grid.cols}
        data-rows={rows}
        style:height="max(100%, calc({rows} * var(--minrow) + {rows - 1} * var(--gap)))"
        style:grid-template-columns="repeat({grid.cols}, minmax(0, 1fr))"
        style:grid-template-rows="repeat({rows}, minmax(0, 1fr))"
      >
        {#each placed.placed as p (p.id)}
          <div class="slot" data-surface={surface(p.id)} data-contrast={contrast(p.id)} style={widgetStyle(p.id)} style:grid-column="{p.rect.x + 1} / span {p.rect.w}" style:grid-row="{p.rect.y + 1} / span {p.rect.h}" style:--span={Math.min(p.rect.w, p.rect.h)}>
            <WidgetHost cfg={p.cfg} {deps} {cellPx} {orientation} {offline} />
          </div>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .page-body { height: 100%; display: flex; flex-direction: column; gap: var(--gap); }
  /* The grid fills the page when its rows fit; when they need more room (portrait stacks), the page scrolls. */
  .scroll { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; overscroll-behavior: contain; }
  .grid { display: grid; gap: var(--gap); }
  .slot { min-width: 0; min-height: 0; }
  .empty { height: 100%; display: flex; align-items: center; justify-content: center; text-align: center; padding: var(--space-6); color: var(--text-muted); }
  .overflow { flex-shrink: 0; display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); background: var(--surface-raised); border: 1px solid var(--border); border-radius: var(--radius-control); padding: var(--space-1) var(--space-2) var(--space-1) var(--space-4); font-size: var(--fs-label); }
</style>

