<script lang="ts">
  import { chartPoints } from './metrics';

  /** One canvas per chart, redrawn only when the values or the size change (BLUEPRINT.md section 12.2). */
  let { values, max, label }: { values: number[]; max?: number; label: string } = $props();
  let canvas: HTMLCanvasElement | undefined = $state();
  let w = $state(0);
  let h = $state(0);

  $effect(() => {
    const c = canvas;
    if (!c || w < 2 || h < 2) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    c.width = Math.round(w * dpr);
    c.height = Math.round(h * dpr);
    const g = c.getContext('2d');
    if (!g) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const css = getComputedStyle(c);
    const line = css.getPropertyValue('--text').trim() || '#fff';
    const muted = css.getPropertyValue('--text-muted').trim() || '#999';
    const accent = css.getPropertyValue('--accent').trim() || '#e0763a';
    const plotH = h - 8;
    // Tick marks on the axis instead of grid lines across the plot (DESIGN.md section 6).
    g.strokeStyle = muted;
    g.lineWidth = 1;
    g.beginPath();
    g.moveTo(0, h - 0.5);
    g.lineTo(w, h - 0.5);
    for (let i = 0; i <= 10; i++) {
      const x = Math.min(w - 0.5, Math.round((w * i) / 10) + 0.5);
      g.moveTo(x, h - 0.5);
      g.lineTo(x, h - (i % 5 === 0 ? 6 : 3));
    }
    g.stroke();
    const pts = chartPoints(values, w - 6, plotH - 4, max);
    if (pts.length === 0) return;
    g.strokeStyle = line;
    g.lineWidth = 1.5;
    g.lineJoin = 'round';
    g.beginPath();
    pts.forEach(([x, y], i) => (i === 0 ? g.moveTo(x, y + 2) : g.lineTo(x, y + 2)));
    g.stroke();
    const last = pts[pts.length - 1] as [number, number];
    g.fillStyle = accent;
    g.beginPath();
    g.arc(last[0], last[1] + 2, 3.5, 0, Math.PI * 2);
    g.fill();
  });
</script>

<div class="chart" role="img" aria-label={label} bind:clientWidth={w} bind:clientHeight={h}>
  <canvas bind:this={canvas} aria-hidden="true" style:width="{w}px" style:height="{h}px"></canvas>
</div>

<style>
  .chart { flex: 1; min-height: 24px; min-width: 0; position: relative; }
  canvas { position: absolute; inset: 0; display: block; }
</style>