<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { clock, createCountdown } from './countdown.svelte';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; workMin?: number; breakMin?: number; longMin?: number }> } = $props();
  const opts = useStore(ctx.options);
  const mins = (v: unknown, d: number): number => (typeof v === 'number' && v >= 1 && v <= 180 ? v : d);
  type Phase = 'work' | 'break' | 'long';
  let phase = $state<Phase>('work');
  let rounds = $state(0);
  let waiting = $state(false);
  const length = (p: Phase): number => (p === 'work' ? mins(opts.value.workMin, 25) : p === 'break' ? mins(opts.value.breakMin, 5) : mins(opts.value.longMin, 15)) * 60_000;

  const cd = createCountdown(() => {
    waiting = true;
    ctx.attention(true);
    ctx.bridge?.haptic('heavy');
  });
  cd.set(length('work'));
  $effect(() => () => {
    cd.destroy();
    ctx.attention(false);
  });

  function next(): void {
    ctx.attention(false);
    waiting = false;
    if (phase === 'work') {
      rounds += 1;
      phase = rounds % 4 === 0 ? 'long' : 'break';
    } else phase = 'work';
    cd.set(length(phase));
    cd.start();
  }
  function reset(): void {
    ctx.attention(false);
    waiting = false;
    phase = 'work';
    rounds = 0;
    cd.set(length('work'));
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.pomodoro.name')}: {ctx.t(`widget.pomodoro.${phase}`)}</div>
<div class="w-main"><span class="w-hero num" role="timer" aria-live="off">{waiting ? ctx.t('widget.pomodoro.over') : clock(cd.ms)}</span></div>
<div class="meta">{ctx.t('widget.pomodoro.rounds', { n: rounds })}</div>
<div class="btns">
  {#if waiting}
    <button class="btn primary" type="button" onclick={next}>{ctx.t(phase === 'work' ? 'widget.pomodoro.startBreak' : 'widget.pomodoro.startWork')}</button>
  {:else if cd.running}
    <button class="btn" type="button" onclick={() => cd.pause()}>{ctx.t('widget.timer.pause')}</button>
  {:else}
    <button class="btn primary" type="button" onclick={() => cd.start()}>{ctx.t('widget.timer.start')}</button>
  {/if}
  <button class="btn" type="button" onclick={reset}>{ctx.t('widget.timer.reset')}</button>
</div>
