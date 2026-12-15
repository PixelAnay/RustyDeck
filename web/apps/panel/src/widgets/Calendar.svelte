<script lang="ts">
  import type { CalendarAgenda, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { rowsThatFit, upcomingEvents, type AgendaRow } from './integrations';
  import LinkRow from './LinkRow.svelte';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; soonMin?: number }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<CalendarAgenda>(ctx, () => 'calendar.agenda');
  // The agent sends no "minutes left" (the topic would change every minute), so the panel counts from the start time.
  let now = $state(Date.now());
  $effect(() => {
    const id = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(id);
  });
  const upcoming = $derived(upcomingEvents(topic.state.value, now));
  const shown = $derived(upcoming.slice(0, rowsThatFit(size.value.h, size.value.cellPx)));
  const soonMs = $derived((typeof opts.value.soonMin === 'number' && opts.value.soonMin > 0 ? opts.value.soonMin : 10) * 60_000);
  $effect(() => ctx.attention(upcoming.some((e) => !e.allDay && e.start - now <= soonMs && e.end > now)));
  function when(e: AgendaRow): string {
    const diff = e.start - now;
    if (e.allDay) return e.start <= now ? ctx.t('widget.calendar.allDay') : ctx.fmt.date(e.start);
    if (diff <= 0) return ctx.t('widget.calendar.now');
    if (diff < 3_600_000) return ctx.t('widget.calendar.inMin', { n: Math.ceil(diff / 60_000) });
    const sameDay = new Date(e.start).toDateString() === new Date(now).toDateString();
    return sameDay ? ctx.fmt.time(e.start) : `${ctx.fmt.date(e.start)} ${ctx.fmt.time(e.start)}`;
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.calendar.name')}</div>
{#if upcoming.length === 0}
  <div class="w-main"><span class="empty">{topic.state.value?.ok === false && topic.state.value.error ? topic.state.value.error : ctx.t('widget.calendar.empty')}</span></div>
{:else}
  <ul class="rows">
    {#each shown as e (e.uid + e.start)}
      <LinkRow {ctx} topic="calendar.agenda" id={e.linkId} label={ctx.t('widget.link.open', { title: e.title })}><span class="grow"><span class="name block">{e.title}</span>{#if e.location}<span class="sub block">{e.location}</span>{/if}</span><span class="meta">{when(e)}</span></LinkRow>
    {/each}
  </ul>
  {#if upcoming.length > shown.length}<div class="more">{ctx.t('widget.inbox.more', { n: upcoming.length - shown.length })}</div>{/if}
{/if}

<style>
  .block { display: block; }
</style>
