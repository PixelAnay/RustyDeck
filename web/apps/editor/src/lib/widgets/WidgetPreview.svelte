<script lang="ts">
  import { t } from '../i18n';
  import { PREVIEW_URL, isReadyMessage, layoutMessage, type PreviewStatus } from '../preview';

  // One widget in the panel's own preview frame, the same mechanism the Layout canvas uses.
  // `layout` is the one-widget document; `demo` is true when the editor runs on the in-memory demo agent.
  let { layout, ratio, size, demo }: { layout: Record<string, unknown>; ratio: number; size: [number, number]; demo: boolean } = $props();

  let frame: HTMLIFrameElement | undefined = $state();
  let status = $state<PreviewStatus>('off');
  let attempt = $state(0);

  let latest: Record<string, unknown> | null = null;
  $effect(() => {
    latest = layout;
    if (status === 'ready') frame?.contentWindow?.postMessage(layoutMessage(layout), window.location.origin);
  });

  $effect(() => {
    void attempt;
    if (demo || !frame) {
      status = 'off';
      return;
    }
    status = 'waiting';
    const target = frame;
    const onMessage = (ev: MessageEvent): void => {
      if (!isReadyMessage(ev, target.contentWindow, window.location.origin)) return;
      status = 'ready';
      if (latest) target.contentWindow?.postMessage(layoutMessage(latest), window.location.origin);
    };
    window.addEventListener('message', onMessage);
    const timer = setTimeout(() => {
      if (status !== 'ready') status = 'unavailable';
    }, 4000);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('message', onMessage);
    };
  });
</script>

<div class="preview">
  <div class="stage" style:aspect-ratio={ratio}>
    {#if !demo}
      {#key attempt}
        <iframe
          bind:this={frame}
          class:shown={status === 'ready'}
          src={PREVIEW_URL}
          title={t('preview.frameTitle')}
          tabindex="-1"
          inert
        ></iframe>
      {/key}
    {/if}
    {#if status !== 'ready'}
      <div class="state" role="status">
        {#if demo}
          <p>{t('wd.preview.demo')}</p>
        {:else if status === 'unavailable'}
          <p>{t('wd.preview.unavailable')}</p>
          <button type="button" class="btn" onclick={() => (attempt += 1)}>{t('wd.preview.retry')}</button>
        {:else}
          <p>{t('wd.preview.waiting')}</p>
        {/if}
      </div>
    {/if}
  </div>
  {#if status === 'ready'}
    <p class="caption">{t('wd.preview.caption', { w: size[0], h: size[1] })}</p>
  {/if}
</div>

<style>
  .preview {
    display: grid;
    gap: var(--space-3);
  }
  .stage {
    position: relative;
    width: 100%;
    max-width: 34rem;
    min-height: 8rem;
    border: var(--line);
    background: var(--bg);
  }
  iframe {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border: 0;
    background: var(--bg);
    visibility: hidden;
    pointer-events: none;
  }
  iframe.shown {
    visibility: visible;
  }
  .state {
    position: absolute;
    inset: 0;
    display: grid;
    align-content: center;
    justify-items: start;
    gap: var(--space-3);
    padding: var(--space-5);
    overflow: auto;
  }
  .state p,
  .caption {
    color: var(--text-muted);
    max-width: 48ch;
  }
  .caption {
    font-size: 0.8125rem;
  }
</style>
