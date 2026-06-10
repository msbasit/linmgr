<script>
  import { breadcrumbs, currentPath, selectedPartition, files, loading, error } from "../lib/store.js";
  import { listDirectory } from "../lib/api.js";

  async function navigate(path) {
    if (!$selectedPartition) return;
    currentPath.set(path);
    loading.set(true);
    error.set(null);
    try {
      const result = await listDirectory($selectedPartition.id, path);
      files.set(result);
    } catch (e) {
      error.set(String(e));
      files.set([]);
    } finally {
      loading.set(false);
    }
  }
</script>

<div class="pathbar">
  <div class="breadcrumbs">
    {#each $breadcrumbs as crumb, i}
      {#if i > 0}<span class="sep">/</span>{/if}
      <button class="crumb" on:click={() => navigate(crumb.path)}>
        {crumb.label}
      </button>
    {/each}
  </div>
  {#if $loading}
    <span class="spinner muted">Loading…</span>
  {/if}
</div>

<style>
  .pathbar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 12px;
    background: var(--bg2);
    border-bottom: 1px solid var(--border);
    min-height: 32px;
    overflow: hidden;
  }

  .breadcrumbs {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-wrap: nowrap;
    overflow: hidden;
    flex: 1;
  }

  .crumb {
    background: transparent;
    border: none;
    color: var(--text);
    padding: 2px 5px;
    border-radius: var(--radius);
    cursor: pointer;
    white-space: nowrap;
    font: inherit;
    font-size: 13px;
  }
  .crumb:hover { color: var(--accent); background: var(--bg3); }

  .sep {
    color: var(--text3);
    font-size: 11px;
    padding: 0 1px;
    user-select: none;
  }

  .spinner {
    font-size: 12px;
    white-space: nowrap;
  }
</style>
