<script>
  import { onMount, onDestroy } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { files, selectedFiles, selectedPartition, currentPath, loading, error } from "../lib/store.js";
  import { listDirectory, copyFiles, formatSize, formatDate, fileIcon } from "../lib/api.js";
  import ContextMenu from "./ContextMenu.svelte";

  let sortCol = "name";
  let sortAsc = true;
  let ctxVisible = false;
  let ctxX = 0, ctxY = 0;
  let copyDestInput = "";
  let copyBusy = false;
  let copyProgress = null;   // null = idle, or CopyProgress payload
  let copyDoneMsg = null;    // brief success/error message after finishing
  let lastClickIdx = -1;

  let unlistenCopy;

  onMount(async () => {
    unlistenCopy = await listen("copy-progress", (event) => {
      copyProgress = event.payload;
      if (copyProgress.finished) {
        copyBusy = false;
        copyDoneMsg = copyProgress.error
          ? `Error: ${copyProgress.error}`
          : `Copied ${copyProgress.files_done} file${copyProgress.files_done !== 1 ? "s" : ""} (${formatSize(copyProgress.bytes_done)})`;
        setTimeout(() => {
          copyProgress = null;
          copyDoneMsg = null;
        }, 4000);
      }
    });
  });

  onDestroy(() => { unlistenCopy?.(); });

  $: sorted = sortFiles($files, sortCol, sortAsc);

  function sortFiles(list, col, asc) {
    return [...list].sort((a, b) => {
      // Directories first
      const ad = a.kind === "Directory" ? 0 : 1;
      const bd = b.kind === "Directory" ? 0 : 1;
      if (ad !== bd) return ad - bd;

      let cmp = 0;
      if (col === "name") cmp = a.name.localeCompare(b.name);
      else if (col === "size") cmp = (a.size || 0) - (b.size || 0);
      else if (col === "modified") cmp = (a.modified || 0) - (b.modified || 0);
      else if (col === "kind") cmp = a.kind.localeCompare(b.kind);
      return asc ? cmp : -cmp;
    });
  }

  function setSort(col) {
    if (sortCol === col) sortAsc = !sortAsc;
    else { sortCol = col; sortAsc = true; }
  }

  function sortIndicator(col) {
    if (sortCol !== col) return "";
    return sortAsc ? " ↑" : " ↓";
  }

  function handleClick(e, entry, idx) {
    if (e.ctrlKey) {
      selectedFiles.update(s => {
        const ns = new Set(s);
        ns.has(entry.name) ? ns.delete(entry.name) : ns.add(entry.name);
        return ns;
      });
      lastClickIdx = idx;
    } else if (e.shiftKey && lastClickIdx >= 0) {
      const lo = Math.min(lastClickIdx, idx);
      const hi = Math.max(lastClickIdx, idx);
      selectedFiles.update(s => {
        const ns = new Set(s);
        sorted.slice(lo, hi + 1).forEach(f => ns.add(f.name));
        return ns;
      });
    } else {
      selectedFiles.set(new Set([entry.name]));
      lastClickIdx = idx;
    }
  }

  async function handleDblClick(entry) {
    if (!$selectedPartition) return;
    if (entry.kind === "Directory") {
      const newPath = $currentPath === "/"
        ? "/" + entry.name
        : $currentPath + "/" + entry.name;
      await navigate(newPath);
    } else if (entry.kind === "Symlink") {
      // Try to navigate if it resolves to a directory
      const newPath = $currentPath === "/"
        ? "/" + entry.name
        : $currentPath + "/" + entry.name;
      await navigate(newPath).catch(() => {});
    }
  }

  async function navigate(path) {
    currentPath.set(path);
    loading.set(true);
    error.set(null);
    selectedFiles.set(new Set());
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

  function handleKeyDown(e) {
    if (!$selectedPartition) return;
    if (e.key === "Backspace") {
      const parts = $currentPath.split("/").filter(Boolean);
      if (parts.length > 0) {
        const parent = "/" + parts.slice(0, -1).join("/");
        navigate(parent || "/");
      }
    } else if (e.key === "Enter") {
      const sel = [...$selectedFiles];
      if (sel.length === 1) {
        const entry = sorted.find(f => f.name === sel[0]);
        if (entry) handleDblClick(entry);
      }
    } else if (e.key === "Escape") {
      selectedFiles.set(new Set());
    } else if (e.key === "a" && e.ctrlKey) {
      e.preventDefault();
      selectedFiles.set(new Set(sorted.map(f => f.name)));
    }
  }

  function handleContextMenu(e, entry) {
    e.preventDefault();
    if (!$selectedFiles.has(entry.name)) {
      selectedFiles.set(new Set([entry.name]));
    }
    ctxX = e.clientX;
    ctxY = e.clientY;
    ctxVisible = true;
  }

  async function handleCtxAction(action) {
    ctxVisible = false;
    if (action === "copy") {
      if (!copyDestInput) {
        const desktopPath = window.__TAURI_INTERNALS__
          ? await window.__TAURI_INTERNALS__.invoke("get_desktop_path")
          : "";
        copyDestInput = desktopPath || "C:\\Users\\Public\\Desktop";
      }
      document.getElementById("copy-panel")?.scrollIntoView({ behavior: "smooth" });
    } else if (action === "select-all") {
      selectedFiles.set(new Set(sorted.map(f => f.name)));
    }
  }

  async function doCopy() {
    if (!copyDestInput || $selectedFiles.size === 0 || !$selectedPartition) return;
    copyBusy = true;
    copyProgress = null;
    copyDoneMsg = null;
    error.set(null);
    try {
      const paths = [...$selectedFiles].map(name => {
        const f = sorted.find(e => e.name === name);
        if (!f) return null;
        return ($currentPath === "/" ? "" : $currentPath) + "/" + name;
      }).filter(Boolean);
      await copyFiles($selectedPartition.id, paths, copyDestInput);
      // copy now runs in background — progress comes via events
    } catch (e) {
      copyBusy = false;
      error.set(String(e));
    }
  }

  $: ctxItems = [
    { icon: "📋", label: "Copy to Windows…", action: "copy" },
    "---",
    { icon: "☑", label: "Select All", action: "select-all" },
  ];
</script>

<svelte:window on:keydown={handleKeyDown} />

<div class="filelist-wrap" tabindex="0" role="grid" aria-label="File list">
  {#if !$selectedPartition}
    <div class="empty-state">
      <div class="empty-icon">🐧</div>
      <div class="empty-text">Select a partition from the sidebar</div>
    </div>
  {:else}
    <div class="table-wrap">
      <table class="file-table">
        <thead>
          <tr>
            <th class="col-icon"></th>
            <th class="col-name" on:click={() => setSort("name")}>
              Name{sortIndicator("name")}
            </th>
            <th class="col-size" on:click={() => setSort("size")}>
              Size{sortIndicator("size")}
            </th>
            <th class="col-mod" on:click={() => setSort("modified")}>
              Modified{sortIndicator("modified")}
            </th>
            <th class="col-perm">Permissions</th>
          </tr>
        </thead>
        <tbody>
          {#each sorted as entry, i (entry.inode + entry.name)}
            <tr
              class="file-row"
              class:selected={$selectedFiles.has(entry.name)}
              on:click={(e) => handleClick(e, entry, i)}
              on:dblclick={() => handleDblClick(entry)}
              on:contextmenu={(e) => handleContextMenu(e, entry)}
            >
              <td class="col-icon">{fileIcon(entry)}</td>
              <td class="col-name">
                <span class="fname">{entry.name}</span>
                {#if entry.link_target}
                  <span class="symlink-target muted"> → {entry.link_target}</span>
                {/if}
              </td>
              <td class="col-size muted">
                {#if entry.kind === "Directory"}
                  {entry.child_count != null ? `${entry.child_count} item${entry.child_count !== 1 ? "s" : ""}` : "—"}
                {:else}
                  {formatSize(entry.size)}
                {/if}
              </td>
              <td class="col-mod muted">{formatDate(entry.modified)}</td>
              <td class="col-perm mono muted">{formatPerms(entry.permissions, entry.kind)}</td>
            </tr>
          {/each}

          {#if sorted.length === 0 && !$loading}
            <tr><td colspan="5" class="empty-dir muted">Empty directory</td></tr>
          {/if}
        </tbody>
      </table>
    </div>

    {#if $selectedFiles.size > 0 || copyBusy || copyDoneMsg}
      <div class="copy-panel" id="copy-panel">
        {#if !copyBusy && !copyDoneMsg}
          <span class="copy-label">Copy {$selectedFiles.size} item{$selectedFiles.size !== 1 ? "s" : ""} to:</span>
          <input
            type="text"
            bind:value={copyDestInput}
            placeholder="e.g. C:\Users\you\Desktop"
            style="flex:1"
          />
          <button class="primary" on:click={doCopy} disabled={!copyDestInput}>
            Copy
          </button>
        {:else if copyDoneMsg}
          <span class="copy-done" class:copy-err={copyProgress?.error}>{copyDoneMsg}</span>
        {:else}
          <!-- Active copy progress -->
          <div class="progress-wrap">
            <div class="progress-row">
              <span class="progress-label">
                {#if copyProgress}
                  {copyProgress.files_done} / {copyProgress.files_total} files
                  · {formatSize(copyProgress.bytes_done)}
                {:else}
                  Preparing…
                {/if}
              </span>
              {#if copyProgress?.current_name}
                <span class="progress-file muted">{copyProgress.current_name}</span>
              {/if}
            </div>
            <div class="progress-bar-wrap">
              <div
                class="progress-bar-fill"
                style="width:{copyProgress && copyProgress.files_total > 0
                  ? Math.round(copyProgress.files_done / copyProgress.files_total * 100)
                  : 0}%"
              ></div>
            </div>
          </div>
        {/if}
      </div>
    {/if}
  {/if}
</div>

{#if ctxVisible}
  <ContextMenu x={ctxX} y={ctxY} items={ctxItems}
    on:action={(e) => handleCtxAction(e.detail)}
    on:close={() => (ctxVisible = false)}
  />
{/if}

<script context="module">
  function formatPerms(mode, kind) {
    if (!mode) return "—";
    const bits = [
      (mode >> 8) & 1 ? "r" : "-",
      (mode >> 7) & 1 ? "w" : "-",
      (mode >> 6) & 1 ? "x" : "-",
      (mode >> 5) & 1 ? "r" : "-",
      (mode >> 4) & 1 ? "w" : "-",
      (mode >> 3) & 1 ? "x" : "-",
      (mode >> 2) & 1 ? "r" : "-",
      (mode >> 1) & 1 ? "w" : "-",
      (mode >> 0) & 1 ? "x" : "-",
    ];
    return bits.join("");
  }
</script>

<style>
  .filelist-wrap {
    flex: 1;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    outline: none;
  }

  .empty-state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--text2);
  }

  .empty-icon { font-size: 48px; }
  .empty-text { font-size: 14px; }

  .table-wrap {
    flex: 1;
    overflow: auto;
  }

  .file-table {
    width: 100%;
    border-collapse: collapse;
  }

  thead th {
    position: sticky;
    top: 0;
    background: var(--bg2);
    border-bottom: 1px solid var(--border);
    padding: 6px 8px;
    text-align: left;
    font-weight: 600;
    font-size: 12px;
    color: var(--text2);
    cursor: pointer;
    user-select: none;
    white-space: nowrap;
  }
  thead th:hover { color: var(--text); }
  thead th:first-child { cursor: default; }

  .file-row {
    border-bottom: 1px solid transparent;
    cursor: default;
    transition: background 0.06s;
  }
  .file-row:hover { background: var(--bg3); }
  .file-row.selected { background: var(--sel); }
  .file-row.selected td { color: var(--text); }

  td {
    padding: 4px 8px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 0;
  }

  .col-icon { width: 28px; padding: 4px 4px 4px 8px; font-size: 14px; }
  .col-name { width: 50%; min-width: 160px; }
  .col-size { width: 80px; text-align: right; }
  .col-mod  { width: 150px; }
  .col-perm { width: 90px; font-family: var(--mono); font-size: 11px; }

  .fname { font-weight: 500; }
  .symlink-target { font-size: 11px; }

  .empty-dir {
    padding: 24px;
    text-align: center;
  }

  .copy-panel {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
    background: var(--bg2);
    border-top: 1px solid var(--border);
    min-height: 38px;
  }

  .copy-label {
    white-space: nowrap;
    font-size: 12px;
    color: var(--text2);
  }

  .copy-done {
    font-size: 12px;
    color: #6fcf97;
  }
  .copy-done.copy-err {
    color: #eb5757;
  }

  .progress-wrap {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .progress-row {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 8px;
    font-size: 12px;
    min-width: 0;
  }

  .progress-label {
    white-space: nowrap;
    color: var(--text);
    flex-shrink: 0;
  }

  .progress-file {
    font-size: 11px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    text-align: right;
  }

  .progress-bar-wrap {
    height: 4px;
    background: var(--bg4);
    border-radius: 2px;
    overflow: hidden;
  }

  .progress-bar-fill {
    height: 100%;
    background: var(--accent);
    border-radius: 2px;
    transition: width 0.2s ease-out;
  }

  .mono { font-family: var(--mono); }
</style>
