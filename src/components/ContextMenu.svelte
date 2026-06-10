<script>
  import { createEventDispatcher } from "svelte";
  export let x = 0;
  export let y = 0;
  export let items = [];

  const dispatch = createEventDispatcher();

  function choose(action) {
    dispatch("action", action);
  }

  function clamp(val, min, max) { return Math.max(min, Math.min(max, val)); }

  $: cx = clamp(x, 4, window.innerWidth - 180);
  $: cy = clamp(y, 4, window.innerHeight - items.length * 32 - 8);
</script>

<svelte:window on:mousedown={() => dispatch("close")} on:contextmenu|capture={() => dispatch("close")} />

<div class="ctx-menu" style="left:{cx}px;top:{cy}px">
  {#each items as item}
    {#if item === "---"}
      <div class="ctx-sep"></div>
    {:else}
      <button class="ctx-item" on:click={() => choose(item.action)}>
        <span class="ctx-icon">{item.icon}</span>
        {item.label}
      </button>
    {/if}
  {/each}
</div>

<style>
  .ctx-menu {
    position: fixed;
    z-index: 1000;
    background: var(--bg3);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 24px rgba(0,0,0,0.5);
    padding: 4px;
    min-width: 170px;
    animation: pop 0.08s ease-out;
  }

  @keyframes pop {
    from { opacity: 0; transform: scale(0.96); }
    to   { opacity: 1; transform: scale(1); }
  }

  .ctx-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    text-align: left;
    background: transparent;
    border: none;
    padding: 5px 10px;
    border-radius: var(--radius);
    cursor: pointer;
    color: var(--text);
    font: inherit;
    font-size: 13px;
  }
  .ctx-item:hover { background: var(--sel); color: #fff; }

  .ctx-icon { font-size: 14px; width: 18px; text-align: center; }

  .ctx-sep {
    height: 1px;
    background: var(--border);
    margin: 4px 0;
  }
</style>
