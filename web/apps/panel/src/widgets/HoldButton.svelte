<script lang="ts">
  // A button that must be held. With `local` the hold is only a pause for the finger (approvals); otherwise the agent
  // issues a single-use nonce at `hold.begin` and accepts it only after its minimum hold time (docs/pairing-api.md, D-020).
  import type { WidgetContext } from '@rustydeck/sdk';

  let { ctx, action, args = {}, label, holdLabel, danger = false, local = false, holdMs = 900, disabled = false, ondone, onfail }: {
    ctx: WidgetContext<any>; // eslint-disable-line @typescript-eslint/no-explicit-any -- widgets pass their own option type
    action: string;
    args?: Record<string, unknown>;
    label: string;
    holdLabel: string;
    danger?: boolean;
    local?: boolean;
    holdMs?: number;
    disabled?: boolean;
    ondone?: () => void;
    onfail?: (message: string) => void;
  } = $props();

  let phase = $state<'idle' | 'asking' | 'holding' | 'sending'>('idle');
  let ms = $state(holdMs);
  let nonce: string | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gen = 0;

  function reset(): void {
    gen += 1;
    clearTimeout(timer);
    nonce = null;
    phase = 'idle';
  }

  async function start(): Promise<void> {
    if (phase !== 'idle' || disabled) return;
    const g = ++gen;
    if (local) {
      ms = holdMs;
      phase = 'holding';
      timer = setTimeout(() => void finish(g), holdMs);
      return;
    }
    phase = 'asking';
    const r = await ctx.act('hold.begin', { action });
    if (g !== gen) return;
    const d = r.data as { nonce?: unknown; minHoldMs?: unknown } | undefined;
    if (!r.ok || typeof d?.nonce !== 'string') {
      reset();
      onfail?.(r.error?.message ?? '');
      return;
    }
    nonce = d.nonce;
    ms = Math.max(holdMs, typeof d.minHoldMs === 'number' ? d.minHoldMs + 100 : 0);
    phase = 'holding';
    timer = setTimeout(() => void finish(g), ms);
  }

  async function finish(g: number): Promise<void> {
    if (g !== gen) return;
    phase = 'sending';
    const r = await ctx.act(action, nonce ? { ...args, nonce } : args);
    reset();
    if (r.ok) ondone?.();
    else onfail?.(r.error?.message ?? '');
  }

  function keydown(e: KeyboardEvent): void {
    if ((e.key === ' ' || e.key === 'Enter') && !e.repeat) {
      e.preventDefault();
      void start();
    }
  }
  function keyup(e: KeyboardEvent): void {
    if (e.key === ' ' || e.key === 'Enter') reset();
  }
</script>

<button
  class="btn hold"
  class:danger
  type="button"
  {disabled}
  data-phase={phase}
  aria-busy={phase === 'asking' || phase === 'sending' ? 'true' : 'false'}
  onpointerdown={() => void start()}
  onpointerup={reset}
  onpointerleave={reset}
  onpointercancel={reset}
  onkeydown={keydown}
  onkeyup={keyup}
  onblur={reset}
  oncontextmenu={(e) => e.preventDefault()}
>
  <span class="fill" style="transition-duration: {ms}ms" aria-hidden="true"></span>
  <span class="text">{phase === 'holding' ? holdLabel : label}</span>
</button>

<style>
  .hold { position: relative; overflow: hidden; touch-action: none; -webkit-user-select: none; user-select: none; }
  .fill { position: absolute; inset: 0; background: var(--border); transform: scaleX(0); transform-origin: left; transition-property: transform; transition-timing-function: linear; }
  .hold[data-phase='holding'] .fill, .hold[data-phase='sending'] .fill { transform: scaleX(1); }
  .hold:not([data-phase='holding']) .fill { transition-duration: 0s !important; }
  .text { position: relative; }
</style>
