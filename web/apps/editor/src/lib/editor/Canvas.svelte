<script lang="ts">
  import { tick } from 'svelte';
  import { findConflicts, type Rect } from '@rustydeck/grid';
  import { cellAt, cellDelta, itemsOf, resolveGesture, type Gesture, type Outcome } from '../canvas';
  import { manifestOf, pendingNeeds } from '../catalog';
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import type { EWidget } from '../layout';
  import type { PreviewStatus } from '../preview';
  import Preview from './Preview.svelte';

  let {
    ed,
    preview,
    previewStatus = $bindable('off'),
    onOpenInspector
  }: { ed: EditorState; preview: boolean; previewStatus?: PreviewStatus; onOpenInspector: () => void } = $props();

  let frame: HTMLDivElement | undefined = $state();

  const page = $derived(ed.page);
  const grid = $derived(ed.doc.grid);
  const bad = $derived(new Set(page ? findConflicts(itemsOf(page.widgets).map((i) => ({ id: i.id, rect: i.rect })), grid) : []));
  const live = $derived(previewStatus === 'ready');

  interface Drag {
    id: string;
    mode: 'move' | 'resize';
    /** Which edge or corner a resize drag holds: n, s, e, w, ne, nw, se or sw. */
    edge: string;
    x0: number;
    y0: number;
    px: number;
    py: number;
    dx: number;
    dy: number;
    outcome: Outcome | null;
    ghost: Rect | null;
  }
  const EDGES = ['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw'] as const;
  let drag = $state<Drag | null>(null);

  const pct = (r: Rect): string =>
    `left:${(r.x / grid.cols) * 100}%;top:${(r.y / grid.rows) * 100}%;width:${(r.w / grid.cols) * 100}%;height:${(r.h / grid.rows) * 100}%;`;

  function boxStyle(w: EWidget): string {
    const base = pct(w.at);
    return drag && drag.id === w.id && drag.mode === 'move' ? `${base}transform:translate(${drag.px}px,${drag.py}px);` : base;
  }

  function startDrag(e: PointerEvent, w: EWidget, mode: 'move' | 'resize', edge = 'se'): void {
    if (e.button !== 0 || !frame) return;
    e.stopPropagation();
    ed.select(w.id);
    drag = { id: w.id, mode, edge, x0: e.clientX, y0: e.clientY, px: 0, py: 0, dx: 0, dy: 0, outcome: null, ghost: null };
  }

  /** Whole-cell pointer offset to a resize that holds the dragged edge or corner and keeps the opposite one fixed. */
  function resizeGesture(id: string, edge: string, dx: number, dy: number): Gesture {
    const west = edge.includes('w');
    const north = edge.includes('n');
    return {
      kind: 'resize',
      id,
      dw: west ? -dx : edge.includes('e') ? dx : 0,
      dh: north ? -dy : edge.includes('s') ? dy : 0,
      dx: west ? dx : 0,
      dy: north ? dy : 0
    };
  }

  function onMove(e: PointerEvent): void {
    if (!drag || !frame || !page) return;
    const box = frame.getBoundingClientRect();
    const { dx, dy } = cellDelta(e.clientX - drag.x0, e.clientY - drag.y0, box.width / grid.cols, box.height / grid.rows);
    const items = itemsOf(page.widgets);
    const w = page.widgets.find((x) => x.id === drag?.id);
    if (!w) return;
    const pointer = cellAt(e.clientX - box.left, e.clientY - box.top, box.width, box.height, grid);
    const outcome =
      dx === 0 && dy === 0
        ? null
        : drag.mode === 'move'
          ? resolveGesture(items, { kind: 'move', id: w.id, dx, dy, pointer }, grid)
          : resolveGesture(items, resizeGesture(w.id, drag.edge, dx, dy), grid, ed.limitsOf(w));
    drag = {
      ...drag,
      px: e.clientX - drag.x0,
      py: e.clientY - drag.y0,
      dx,
      dy,
      outcome,
      ghost: outcome?.items.find((i) => i.id === w.id)?.rect ?? null
    };
  }

  function onUp(): void {
    const d = drag;
    drag = null;
    if (!d || (d.dx === 0 && d.dy === 0)) return;
    const w = page?.widgets.find((x) => x.id === d.id);
    if (!w) return;
    const other = d.outcome?.swappedWith ? page?.widgets.find((x) => x.id === d.outcome?.swappedWith) : undefined;
    const key = d.mode === 'resize' ? 'canvas.resized' : other ? 'canvas.swapped' : 'canvas.moved';
    ed.applyItems(d.outcome?.items ?? null, w, null, key, other ? ed.nameOf(other) : undefined);
  }

  function onWindowKey(e: KeyboardEvent): void {
    if (drag && e.key === 'Escape') {
      e.preventDefault();
      drag = null;
    }
  }

  function onKey(e: KeyboardEvent, w: EWidget): void {
    if (e.altKey) return;
    const arrows: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const step = arrows[e.key];
    const mod = e.ctrlKey || e.metaKey;
    if (step && !mod) {
      e.preventDefault();
      if (e.shiftKey) ed.resize(step[0], step[1]);
      else ed.nudge(step[0], step[1]);
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      ed.removeSelected();
    } else if (mod && e.key.toLowerCase() === 'd') {
      e.preventDefault();
      ed.duplicateSelected();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      ed.select(w.id);
      onOpenInspector();
    } else if (e.key === 'Escape') {
      ed.select(null);
    }
  }

  $effect(() => {
    const req = ed.focusRequest;
    if (req.n === 0) return;
    void tick().then(() => {
      const el = req.id ? frame?.querySelector<HTMLElement>(`[data-wid="${CSS.escape(req.id)}"]`) : frame;
      el?.focus();
    });
  });

  function needsSetup(w: EWidget): boolean {
    const m = manifestOf(w.type);
    return m ? pendingNeeds(m, w.options).some((n) => n.kind === 'setup') : false;
  }
</script>

<svelte:window onpointermove={onMove} onpointerup={onUp} onpointercancel={() => (drag = null)} onkeydown={onWindowKey} />

<div class="wrap">
  <div class="stage">
  <div
    class="frame"
    class:dragging={drag !== null}
    class:fallback={!live}
    style:aspect-ratio="{grid.cols} / {grid.rows}"
    style:--cols={grid.cols}
    style:--rows={grid.rows}
    role="group"
    aria-label={t('canvas.label', { page: page?.title ?? '' })}
    aria-describedby="canvas-help"
    tabindex="-1"
    bind:this={frame}
  >
    <Preview {ed} enabled={preview} bind:status={previewStatus} />
    <!-- Cell guides only show while a widget is held or the canvas has focus: they show where a drop will snap. -->
    <div
      class="guides"
      aria-hidden="true"
      style:background-size="{100 / grid.cols}% {100 / grid.rows}%"
    ></div>

    {#if page}
      {#each page.widgets as w (w.id)}
        {@const selected = ed.selectedId === w.id}
        {@const conflict = bad.has(w.id)}
        <button
          type="button"
          class="box"
          class:selected
          class:conflict
          class:held={drag?.id === w.id}
          style={boxStyle(w)}
          data-wid={w.id}
          data-type={w.type}
          aria-pressed={selected}
          aria-label="{ed.nameOf(w)}, {ed.where(w)}{conflict ? ', ' + t('canvas.conflict') : ''}"
          aria-keyshortcuts="ArrowUp ArrowDown ArrowLeft ArrowRight Shift+ArrowUp Delete Control+D"
          onpointerdown={(e) => startDrag(e, w, 'move')}
          onfocus={() => ed.select(w.id)}
          onkeydown={(e) => onKey(e, w)}
        >
          <span class="chip">
            <span class="name">{ed.nameOf(w)}</span>
            {#if !manifestOf(w.type)}<span class="tag">{t('canvas.unknownType', { type: w.type })}</span>{/if}
            {#if conflict}<span class="tag crit">{t('canvas.conflict')}</span>{/if}
            {#if needsSetup(w)}<span class="tag warn">{t('badge.setup')}</span>{/if}
          </span>
          {#if selected}
            <!-- Pointer-only affordance; the keyboard resizes with Shift and the arrow keys. -->
            {#each EDGES as edge (edge)}
              <span class="handle h-{edge}" aria-hidden="true" onpointerdown={(e) => startDrag(e, w, 'resize', edge)}></span>
            {/each}
          {/if}
        </button>
      {/each}
      {#if drag?.ghost}
        <div class="ghost" style={pct(drag.ghost)} aria-hidden="true"></div>
      {/if}
      {#if page.widgets.length === 0}
        <p class="empty-page"><span>{t('canvas.emptyPage')}</span></p>
      {/if}
    {/if}
  </div>
  </div>

  <p id="canvas-help" class="help">{t('canvas.help')}</p>
  {#if previewStatus === 'unavailable'}
    <p class="help" role="status">{t('preview.unavailable')}</p>
  {:else if previewStatus === 'waiting'}
    <p class="help" role="status">{t('preview.waiting')}</p>
  {/if}
</div>

<style>
  .wrap {
    display: grid;
    gap: var(--space-3);
    align-content: start;
    min-width: 0;
    min-height: 0;
  }
  /* The stage is the space the canvas may use. On wide windows the canvas is the largest grid-shaped
     rectangle that fits it, so the page never needs to scroll to see the whole canvas. */
  .stage {
    min-width: 0;
  }
  @media (min-width: 900px) {
    .wrap {
      grid-template-rows: minmax(0, 1fr) auto;
      height: 100%;
    }
    .stage {
      container-type: size;
      min-height: 12rem;
    }
    .frame {
      width: min(100cqw, calc(100cqh * var(--cols) / var(--rows)));
    }
  }
  .frame {
    position: relative;
    width: 100%;
    background: var(--surface);
    border: var(--line);
    touch-action: none;
    user-select: none;
  }
  .frame:focus {
    outline: none;
  }
  .frame:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .guides {
    position: absolute;
    inset: 0;
    pointer-events: none;
    opacity: 0;
    background-image:
      linear-gradient(to right, var(--border) 1px, transparent 1px),
      linear-gradient(to bottom, var(--border) 1px, transparent 1px);
  }
  .frame.dragging .guides,
  .frame:focus-within .guides {
    opacity: 1;
  }

  .box {
    position: absolute;
    display: block;
    margin: 0;
    padding: 0;
    font: inherit;
    color: var(--text);
    text-align: start;
    background: transparent;
    border: var(--line);
    border-radius: 0;
    cursor: grab;
    transition:
      left 120ms var(--ease),
      top 120ms var(--ease),
      width 120ms var(--ease),
      height 120ms var(--ease);
  }
  .fallback .box {
    background: var(--surface-raised);
  }
  .box:hover {
    border-color: var(--text);
  }
  /* Selection: the one place the accent outlines a widget. The dotted edge stays, so it reads in any theme. */
  .box.selected {
    border-color: var(--accent);
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .box.conflict {
    border-color: var(--crit);
  }
  .box.held {
    z-index: 3;
    cursor: grabbing;
    transition: none;
    box-shadow: var(--shadow);
  }
  .chip {
    position: absolute;
    inset-block-start: var(--space-2);
    inset-inline-start: var(--space-2);
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    max-width: calc(100% - var(--space-4));
    padding: var(--space-1) var(--space-3);
    background: var(--surface-raised);
    border: var(--line-soft);
    font-size: 0.8125rem;
    line-height: 1.3;
  }
  .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    color: var(--text-muted);
    font-size: 0.75rem;
    font-weight: 500;
    white-space: nowrap;
  }
  .tag.warn {
    color: var(--warn);
  }
  .tag.crit {
    color: var(--crit);
  }
  /* Eight resize handles: squares on the corners, thin hit strips along the edges. Pointer only. */
  .handle {
    position: absolute;
    z-index: 1;
  }
  .h-ne,
  .h-nw,
  .h-se,
  .h-sw {
    width: 14px;
    height: 14px;
    background: var(--accent);
  }
  .h-ne { inset-block-start: -1px; inset-inline-end: -1px; cursor: nesw-resize; }
  .h-nw { inset-block-start: -1px; inset-inline-start: -1px; cursor: nwse-resize; }
  .h-se { inset-block-end: -1px; inset-inline-end: -1px; cursor: nwse-resize; }
  .h-sw { inset-block-end: -1px; inset-inline-start: -1px; cursor: nesw-resize; }
  .h-n,
  .h-s {
    inset-inline: 14px;
    height: 10px;
    cursor: ns-resize;
  }
  .h-e,
  .h-w {
    inset-block: 14px;
    width: 10px;
    cursor: ew-resize;
  }
  .h-n { inset-block-start: -1px; }
  .h-s { inset-block-end: -1px; }
  .h-e { inset-inline-end: -1px; }
  .h-w { inset-inline-start: -1px; }
  .ghost {
    position: absolute;
    z-index: 2;
    border: var(--line);
    border-color: var(--text);
    outline: 1px dotted var(--text);
    outline-offset: -3px;
    pointer-events: none;
  }
  .empty-page {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: var(--space-6);
    text-align: center;
    pointer-events: none;
  }
  .empty-page span {
    max-width: 28rem;
    padding: var(--space-3) var(--space-5);
    color: var(--text-muted);
    background: var(--surface-raised);
    border: var(--line);
  }
  .help {
    color: var(--text-muted);
    font-size: 0.8125rem;
    max-width: 70ch;
  }
</style>
