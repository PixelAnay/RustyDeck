<script lang="ts">
  import type { AudioDevices, WidgetContext } from '@rustydeck/sdk';
  import { Icon } from '@rustydeck/ui';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';
  import { rateLimited } from './throttle';

  let { ctx }: { ctx: WidgetContext<{ label?: string; view?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<AudioDevices>(ctx, () => 'audio.devices');
  const mixer = $derived(topic.state.value);
  const devices = $derived(opts.value.view === 'devices');
  const sessions = $derived(Array.isArray(mixer?.sessions) ? mixer.sessions : []);
  const outputs = $derived(Array.isArray(mixer?.outputs) ? mixer.outputs : []);
  const capacity = $derived(Math.max(1, Math.floor((size.value.h * size.value.cellPx - 36) / 60)));
  const count = $derived(devices ? outputs.length : sessions.length);
  const shownDevices = $derived(outputs.slice(0, capacity));
  const shownSessions = $derived(sessions.slice(0, capacity));
  let failed = $state('');
  let dragging = $state<Record<string, number>>({});
  // Switching the default output is a visible change (risk confirm): the first tap arms the row, the second tap within 4 s switches.
  let armed = $state<string | null>(null);
  let armTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(armTimer));
  function pick(id: string): void {
    if (armed === id) {
      clearTimeout(armTimer);
      armed = null;
      void send('audio.default.set', { id });
      return;
    }
    armed = id;
    clearTimeout(armTimer);
    armTimer = setTimeout(() => (armed = null), 4000);
  }
  const limiters = new Map<string, ReturnType<typeof rateLimited>>();

  async function send(action: string, args: unknown): Promise<void> {
    failed = '';
    const r = await ctx.act(action, args);
    if (!r.ok) failed = ctx.t('widget.audioMixer.failed', { message: r.error?.message ?? '' });
  }
  function limiter(id: string): ReturnType<typeof rateLimited> {
    let l = limiters.get(id);
    if (!l) limiters.set(id, (l = rateLimited((v) => void send('audio.session.set', { id, value: v }))));
    return l;
  }
  const level = (id: string, v: number | null | undefined): number => dragging[id] ?? (typeof v === 'number' ? Math.round(v) : 0);
</script>

<div class="w-label">{opts.value.label ?? ctx.t(devices ? 'widget.audioMixer.devices' : 'widget.audioMixer.name')}</div>
{#if count === 0}
  <div class="w-main"><span class="empty">{ctx.t(devices ? 'widget.audioMixer.noDevices' : 'widget.audioMixer.noApps')}</span></div>
{:else if devices}
  <ul class="rows">
    {#each shownDevices as d (d.id)}
      <li class="row">
        <button class="btn grow" type="button" aria-pressed={d.default ? 'true' : 'false'} data-armed={armed === d.id ? 'true' : 'false'} onclick={() => (d.default ? undefined : pick(d.id))}>{armed === d.id ? ctx.t('widget.audioMixer.tapAgain', { name: d.name }) : d.name}</button>
      </li>
    {/each}
  </ul>
{:else}
  <ul class="rows">
    {#each shownSessions as s (s.id)}
      {@const v = level(s.id, s.volume)}
      <li class="row stack">
        <span class="name">{s.name}</span>
        <span class="row">
          <button class="btn quiet" type="button" aria-pressed={s.muted ? 'true' : 'false'} aria-label={ctx.t(s.muted ? 'widget.audioMixer.unmute' : 'widget.audioMixer.mute', { app: s.name })} onclick={() => send('audio.session.mute', { id: s.id, value: !s.muted })}>
            <Icon name={s.muted ? 'speaker-slash-fill' : 'speaker-high-fill'} />
          </button>
          <input
            class="slider"
            type="range" min="0" max="100" step="1" value={v}
            aria-label={ctx.t('widget.audioMixer.slider', { app: s.name })}
            aria-valuetext="{v} %"
            oninput={(e) => { const n = Number((e.currentTarget as HTMLInputElement).value); dragging[s.id] = n; limiter(s.id).move(n); }}
            onchange={(e) => { const n = Number((e.currentTarget as HTMLInputElement).value); delete dragging[s.id]; limiter(s.id).end(n); }}
          />
          <span class="meta">{v}</span>
        </span>
      </li>
    {/each}
  </ul>
{/if}
{#if count > capacity}<div class="more">{ctx.t('widget.audioMixer.more', { n: count - capacity })}</div>{/if}
{#if failed}<div class="fail" role="status">{failed}</div>{/if}


