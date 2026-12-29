<script lang="ts">
  let { label, hint, checked, disabled = false, onchange }: { label: string; hint?: string; checked: boolean; disabled?: boolean; onchange: (on: boolean) => void } = $props();
</script>

<label>
  <span>{label}{#if hint}<small>{hint}</small>{/if}</span>
  <input type="checkbox" role="switch" {checked} {disabled} onchange={(e) => onchange(e.currentTarget.checked)} />
</label>

<style>
  label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 34px;
    padding: 5px 0;
  }
  input {
    appearance: none;
    position: relative;
    width: 40px;
    height: 22px;
    flex: none;
    margin: 0;
    border-radius: 99px;
    background: var(--track);
    transition: background 0.2s;
  }
  input::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 16px;
    height: 16px;
    border-radius: 99px;
    background: var(--text);
    transform-origin: left;
    transition: transform 0.5s var(--spring), background 0.2s;
  }
  small {
    display: block;
    color: var(--dim);
    font-size: 13px;
    line-height: 1.35;
  }
  input:disabled {
    opacity: 0.4;
  }
  label:active input:enabled::after {
    transform: scaleX(1.25);
  }
  label:active input:enabled:checked::after {
    transform: translateX(14px) scaleX(1.25);
  }
  input:checked {
    background: var(--a);
  }
  input:checked::after {
    background: var(--on-a);
    transform: translateX(18px);
  }
</style>
