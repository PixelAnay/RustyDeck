<script lang="ts">
  import { agent } from '../agent.svelte';
  import { deleteFont, uploadFont } from '../automation-api';
  import { reasonOf } from '../devices/errors';
  import { t } from '../i18n';
  import { FONT_EXTENSIONS, MAX_FONT_BYTES, familyFromFile, fontProblem, formatBytes, type FontEntry } from '../appearance';

  let { fonts, onchange }: { fonts: FontEntry[]; onchange: () => void | Promise<void> } = $props();

  let busy = $state(false);
  let message = $state<{ ok: boolean; text: string } | null>(null);

  async function pick(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const problem = fontProblem(file);
    if (problem) {
      message = { ok: false, text: t(problem, { max: formatBytes(MAX_FONT_BYTES) }) };
      return;
    }
    busy = true;
    message = null;
    try {
      await uploadFont(agent.api, familyFromFile(file.name), file);
      await onchange();
      message = { ok: true, text: t('font.added', { name: familyFromFile(file.name) }) };
    } catch (error) {
      message = { ok: false, text: t('font.err.upload', { reason: reasonOf(error) }) };
    } finally {
      busy = false;
    }
  }

  async function remove(font: FontEntry): Promise<void> {
    busy = true;
    message = null;
    try {
      await deleteFont(agent.api, font.id);
      await onchange();
    } catch (error) {
      message = { ok: false, text: t('font.err.upload', { reason: reasonOf(error) }) };
    } finally {
      busy = false;
    }
  }
</script>

<section class="stack" aria-labelledby="font-title">
  <h2 id="font-title">{t('font.title')}</h2>
  <p class="hint">{t('font.lead', { max: formatBytes(MAX_FONT_BYTES) })}</p>
  {#if fonts.length > 0}
    <ul class="items">
      {#each fonts as f (f.id)}
        <li>
          <div class="main">
            <strong>{f.family}</strong>
            <span class="hint">{formatBytes(f.bytes)}</span>
          </div>
          <button type="button" class="btn btn-danger" disabled={busy} onclick={() => remove(f)}>{t('auto.remove')}</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="hint">{t('font.none')}</p>
  {/if}
  <label class="btn upload" class:disabled={busy}>
    <span>{t('font.add')}</span>
    <input type="file" class="visually-hidden" accept={FONT_EXTENSIONS.map((e) => '.' + e).join(',')} disabled={busy} onchange={pick} />
  </label>
  {#if message}<p class={message.ok ? 'msg-ok' : 'msg-err'} role="status">{message.text}</p>{/if}
</section>

<style>
  section {
    padding-top: var(--space-6);
    border-top: var(--line);
  }
  h2 {
    margin: 0;
    font-size: 1rem;
  }
  .upload {
    justify-self: start;
    position: relative;
  }
  .upload:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .upload.disabled {
    color: var(--text-muted);
  }
</style>
