<script lang="ts">
  import { orientationOf, gridForOrientation, type LayoutCfg } from '../store/layout';
  import type { Orientation } from '@rustydeck/grid';
  import type { PanelDeps } from '../widgets/context';
  import PageGrid from './PageGrid.svelte';
  import { dampAtEdge, decideSwipe } from './gesture';
  import { useStore } from '../widgets/use.svelte';
  import { writable } from '@rustydeck/sdk';

  let { layout, index, deps, offline, onindex, onorientation }: {
    layout: LayoutCfg;
    index: number;
    deps: PanelDeps;
    offline: boolean;
    onindex: (i: number) => void;
    onorientation?: (o: Orientation) => void;
  } = $props();

  const t = deps.i18n.t;
  // Per-page overrides from the owner's appearance settings. Reading the state first makes the style follow live changes.
  const look = useStore(deps.appearance ? deps.appearance.state : writable(null));
  const pageStyle = (id: string): string => (look.value ? (deps.appearance?.style(id) ?? '') : '');
  /** Shortest row, in CSS px. A 2-row widget stays tall enough for a title, a value and a 44 px control. */
  const MIN_ROW_PORTRAIT = 60;
  /** Landscape pages are short and have few rows, so they get a lower floor and fit on a phone without scrolling. */
  const MIN_ROW_LANDSCAPE = 48;
  let vw = $state(0);
  let vh = $state(0);
  const orientation = $derived<Orientation>(vw > 0 ? orientationOf(vw, vh) : 'landscape');
  $effect(() => onorientation?.(orientation));
  const minRow = $derived(orientation === 'portrait' ? MIN_ROW_PORTRAIT : MIN_ROW_LANDSCAPE);

  // Cell size drives the hero font size of every widget (set as CSS variables, no container queries on Chromium 80).
  const cellPx = $derived.by(() => {
    const g = gridForOrientation(layout, orientation);
    if (vw <= 0 || vh <= 0) return 64;
    const byWidth = (vw - 16) / g.cols;
    // Portrait pages scroll, so only the width limits the cell there.
    return Math.max(16, orientation === 'portrait' ? byWidth : Math.min(byWidth, (vh - 16) / g.rows));
  });

  let drag = $state(0);
  let dragging = $state(false);
  let start: { x: number; y: number; at: number; id: number } | null = null;

  function down(e: PointerEvent): void {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    if ((e.target as Element).closest('input[type="range"], [data-no-swipe]')) return;
    start = { x: e.clientX, y: e.clientY, at: e.timeStamp, id: e.pointerId };
  }

  function move(e: PointerEvent): void {
    if (!start || e.pointerId !== start.id) return;
    const dx = e.clientX - start.x;
    const dy = e.clientY - start.y;
    if (!dragging) {
      if (Math.abs(dy) > 12 && Math.abs(dy) > Math.abs(dx)) {
        start = null;
        return;
      }
      if (Math.abs(dx) < 10) return;
      dragging = true;
      (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    }
    drag = dampAtEdge(dx, index, layout.pages.length);
  }

  function up(e: PointerEvent): void {
    if (!start || e.pointerId !== start.id) return;
    const s = start;
    start = null;
    if (!dragging) return;
    dragging = false;
    const move = decideSwipe(e.clientX - s.x, e.timeStamp - s.at, vw);
    drag = 0;
    const next = Math.min(layout.pages.length - 1, Math.max(0, index - move));
    if (next !== index) onindex(next);
  }

  function cancel(): void {
    start = null;
    dragging = false;
    drag = 0;
  }
</script>

<div
  class="viewport"
  bind:clientWidth={vw}
  bind:clientHeight={vh}
  style:--cell="{cellPx}px"
  style:--minrow="{minRow}px"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={cancel}
  role="group"
  aria-roledescription="pages"
  aria-label={t('shell.overview')}
>
  <div class="track" class:dragging style:--i={index} style:--drag="{drag}px">
    {#each layout.pages as page, i (page.id)}
      <div class="page" class:current={i === index} style={pageStyle(page.id)} aria-hidden={i === index ? undefined : 'true'}>
        {#if Math.abs(i - index) <= 1}
          <PageGrid {page} {layout} {orientation} {cellPx} {deps} {offline} message={t('shell.emptyPage')} overflowMessage={(n) => t('shell.overflow', { n })} closeLabel={t('common.close')} />
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .viewport { flex: 1; min-height: 0; overflow: hidden; touch-action: pan-y; position: relative; }
  .track { display: flex; height: 100%; width: 100%; transform: translate3d(calc(var(--i) * -100% + var(--drag)), 0, 0); transition: transform var(--dur-settle) var(--ease); }
  .track.dragging { transition: none; }
  .page { flex: 0 0 100%; min-width: 0; height: 100%; padding: var(--edge); position: relative; }
  /* Pages that are not current stay out of the tab order once they have slid away, but remain visible while sliding or dragging. */
  .page:not(.current) { visibility: hidden; transition: visibility 0s linear var(--dur-settle); }
  .track.dragging .page { visibility: visible; transition: none; }
</style>