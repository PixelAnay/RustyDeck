<script lang="ts">
  // A switch with its label on the left and the switch on the right (DESIGN.md section 9).
  // The parent owns the value: on change it calls `onchange`, and the switch follows `checked` again afterwards.
  let {
    label,
    hint,
    checked,
    disabled = false,
    onchange
  }: {
    label: string;
    hint?: string;
    checked: boolean;
    disabled?: boolean;
    onchange: (value: boolean) => unknown;
  } = $props();

  let input: HTMLInputElement | undefined = $state();
  const id = `toggle-${Math.random().toString(36).slice(2, 9)}`;

  async function change(): Promise<void> {
    if (!input) return;
    await onchange(input.checked);
    // If the agent refused, `checked` did not change and the box must show that.
    if (input) input.checked = checked;
  }
</script>

<div class="row">
  <label for={id}>
    <span class="label">{label}</span>
    {#if hint}<span class="hint">{hint}</span>{/if}
  </label>
  <input {id} bind:this={input} type="checkbox" role="switch" {checked} {disabled} onchange={change} />
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-5);
    min-height: 44px;
  }
  label {
    display: grid;
    gap: var(--space-1);
    flex: 1;
    min-width: 0;
  }
  .label {
    font-weight: 500;
  }
  .hint {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  input[role='switch'] {
    appearance: none;
    flex: none;
    position: relative;
    width: 44px;
    height: 26px;
    margin: 0;
    border: var(--line);
    background: var(--surface);
    cursor: pointer;
    transition: background-color 80ms var(--ease);
  }
  input[role='switch']::after {
    transform: none;
    content: '';
    position: absolute;
    top: 3px;
    inset-inline-start: 3px;
    width: 18px;
    height: 18px;
    background: var(--text-muted);
    transition: inset-inline-start 80ms var(--ease);
  }
  input[role='switch']:checked {
    background: var(--text);
    border-color: var(--text);
  }
  input[role='switch']:checked::after {
    transform: none;
    inset-inline-start: 21px;
    background: var(--bg);
  }
  input[role='switch']:hover:not(:disabled) {
    border-color: var(--text);
  }
  input[role='switch']:disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }
</style>
