<script>
  import { files, selectedFiles, error, statusMessage } from "../lib/store.js";
  import { formatSize } from "../lib/api.js";

  $: totalSelected = $selectedFiles.size;
  $: selectedSize = [...$selectedFiles].reduce((sum, name) => {
    const f = $files.find(e => e.name === name);
    return sum + (f ? f.size : 0);
  }, 0);
  $: fileCount = $files.filter(f => f.kind !== "Directory").length;
  $: dirCount  = $files.filter(f => f.kind === "Directory").length;
</script>

<div class="statusbar">
  {#if $error}
    <span class="error-msg">⚠ {$error}</span>
  {:else if $statusMessage}
    <span class="status-msg">{$statusMessage}</span>
  {:else}
    <span class="muted">
      {fileCount} file{fileCount !== 1 ? "s" : ""},
      {dirCount} folder{dirCount !== 1 ? "s" : ""}
    </span>
  {/if}

  {#if totalSelected > 0}
    <span class="sel-info">
      {totalSelected} selected · {formatSize(selectedSize)}
    </span>
  {/if}
</div>

<style>
  .statusbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 3px 12px;
    background: var(--bg2);
    border-top: 1px solid var(--border);
    min-height: 24px;
    font-size: 12px;
    color: var(--text2);
    gap: 12px;
  }

  .error-msg { color: var(--red); }
  .status-msg { color: var(--green); }
  .sel-info { color: var(--accent); }
</style>
