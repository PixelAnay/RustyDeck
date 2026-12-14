<script lang="ts">
  import { Connection } from './lib/connection';
  import { topicsOf, type WidgetCfg } from './lib/widgets';
  import Metric from './lib/Metric.svelte';
  import Net from './lib/Net.svelte';
  import Clock from './lib/Clock.svelte';
  import ActionGrid from './lib/ActionGrid.svelte';

  let tick = $state(0);
  const conn = new Connection(() => (tick += 1));
  conn.subscribe(['layout']);
  conn.start();

  const layout = $derived.by(() => {
    tick;
    return conn.store.topics.get('layout')?.data as { pages: { widgets: WidgetCfg[] }[] } | undefined;
  });
  const widgets = $derived(layout?.pages[0]?.widgets ?? []);
  $effect(() => {
    conn.subscribe(topicsOf(widgets));
  });
  const offline = $derived.by(() => {
    tick;
    return conn.status === 'offline';
  });
  function dataOf(topic: string | undefined): any {
    tick;
    return topic ? conn.store.topics.get(topic)?.data : undefined;
  }
</script>

<div class="shell">
  {#if offline}<div class="banner" role="status">Cannot reach the agent. Retrying.</div>{/if}
  {#if widgets.length === 0}
    <div class="center">{offline ? 'Offline' : 'Loading layout'}</div>
  {:else}
    <div class="grid">
      {#each widgets as w (w.id)}
        <section class="widget" style="grid-column:{w.x + 1} / span {w.w};grid-row:{w.y + 1} / span {w.h}">
          {#if w.type === 'metric'}<Metric cfg={w} data={dataOf(w.topic)} />
          {:else if w.type === 'net'}<Net cfg={w} data={dataOf(w.topic)} />
          {:else if w.type === 'clock'}<Clock />
          {:else if w.type === 'action-grid'}<ActionGrid cfg={w} onact={(id) => conn.act(id)} />
          {:else}<div class="empty">Unknown widget: {w.type}</div>{/if}
        </section>
      {/each}
    </div>
  {/if}
</div>
