<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { get } from '@rustydeck/sdk';
  import { buildDoc, createHost, MAX_HTML_BYTES, PLUGIN_STRINGS } from './sandbox';

  let { ctx, html, reads, actions, title }: {
    ctx: WidgetContext<any>; // eslint-disable-line @typescript-eslint/no-explicit-any -- the option type belongs to the widget
    html: string;
    reads: string[];
    actions: string[];
    title: string;
  } = $props();

  let frame: HTMLIFrameElement | undefined = $state();
  let broken = $state(false);
  const tooBig = $derived(html.length > MAX_HTML_BYTES);
  const doc = $derived(tooBig ? '' : buildDoc(html, readTheme()));

  function readTheme(): Record<string, string> {
    const out: Record<string, string> = {};
    if (typeof getComputedStyle !== 'function') return out;
    const cs = getComputedStyle(document.documentElement);
    for (const k of ['--text', '--text-muted', '--accent', '--surface', '--border', '--ok', '--warn', '--crit']) out[k] = cs.getPropertyValue(k).trim();
    return out;
  }

  $effect(() => {
    const el = frame;
    if (!el) return;
    let loads = 0;
    const host = createHost({
      post: (m) => el.contentWindow?.postMessage(m, '*'),
      topic: (id, cb) => ctx.topic<unknown>(id).subscribe(cb),
      act: (a, args) => ctx.act(a, args),
      options: () => get(ctx.options) as Record<string, unknown>,
      size: () => ({ ...get(ctx.size) }),
      strings: () => Object.fromEntries(PLUGIN_STRINGS.map((k) => [k, ctx.t(k)])),
      attention: (on) => ctx.attention(on),
      reads,
      actions
    });
    const onMsg = (e: MessageEvent): void => {
      if (!el.contentWindow || e.source !== el.contentWindow) return;
      host.message(e.data);
    };
    // A second load means the plugin navigated its own frame. Stop it.
    const onLoad = (): void => {
      loads += 1;
      if (loads > 1) {
        host.dispose();
        broken = true;
      }
    };
    // The frame learns the new size when the grid changes (rotation, layout edit).
    let firstSize = true;
    const offSize = ctx.size.subscribe(() => (firstSize ? (firstSize = false) : host.size()));
    window.addEventListener('message', onMsg);
    el.addEventListener('load', onLoad);
    return () => {
      offSize();
      window.removeEventListener('message', onMsg);
      el.removeEventListener('load', onLoad);
      host.dispose();
    };
  });
</script>

{#if tooBig || broken}
  <div class="w-main"><span class="w-nodata">{ctx.t(tooBig ? 'widget.customHtml.tooBig' : 'widget.customHtml.navigated')}</span></div>
{:else}
  <iframe bind:this={frame} {title} sandbox="allow-scripts" srcdoc={doc} referrerpolicy="no-referrer" loading="eager"></iframe>
{/if}

<style>
  iframe { flex: 1; min-height: 0; width: 100%; border: 0; background: transparent; }
</style>



