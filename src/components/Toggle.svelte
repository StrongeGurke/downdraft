<script lang="ts">
  let { label, checked, onchange }: { label: string; checked: boolean; onchange: (on: boolean) => void } = $props();
</script>

<label>
  <span>{label}</span>
  <input type="checkbox" role="switch" {checked} onchange={(e) => onchange(e.currentTarget.checked)} />
</label>

<style>
  label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 34px;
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
    transition: transform 0.28s var(--ease), background 0.2s;
  }
  input:checked {
    background: var(--a);
  }
  input:checked::after {
    background: var(--on-a);
    transform: translateX(18px);
  }
</style>
