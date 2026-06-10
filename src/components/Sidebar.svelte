<script>
  import { onMount } from "svelte";
  import { partitions, selectedPartition, currentPath, files, error, loading } from "../lib/store.js";
  import { listLinuxPartitions, listDirectory, formatSize, diagnoseDrives } from "../lib/api.js";

  let scanning   = false;
  let diagnosing = false;
  let diagReport = null;   // null = not run, [] = ran but empty, [...] = results

  async function scan() {
    scanning   = true;
    diagReport = null;
    error.set(null);
    try {
      const result = await listLinuxPartitions();
      partitions.set(result);
      if (result.length === 0) {
        error.set(null);
        // Auto-run diagnostics so the user can see exactly what happened
        runDiagnose();
      } else {
        const browseable = result.filter(p => p.browseable);
        if (browseable.length === 1) await selectPartition(browseable[0]);
      }
    } catch (e) {
      error.set(String(e));
    } finally {
      scanning = false;
    }
  }

  async function runDiagnose() {
    diagnosing = true;
    try {
      diagReport = await diagnoseDrives();
    } catch (e) {
      diagReport = [{ drive: -1, status: String(e), sector_size: 0, table: "—", candidates: 0, partitions: [] }];
    } finally {
      diagnosing = false;
    }
  }

  async function selectPartition(p) {
    if (!p.browseable) return;
    selectedPartition.set(p);
    currentPath.set("/");
    await loadDir(p, "/");
  }

  async function loadDir(p, path) {
    loading.set(true);
    error.set(null);
    try {
      const result = await listDirectory(p.id, path);
      files.set(result);
    } catch (e) {
      error.set(String(e));
      files.set([]);
    } finally {
      loading.set(false);
    }
  }

  onMount(() => { scan(); });

  function usedPct(p) {
    if (!p.total_bytes) return 0;
    return Math.round((1 - p.free_bytes / p.total_bytes) * 100);
  }

  function probeIcon(probe) {
    if (probe.includes("✓")) return "✅";
    if (probe.toLowerCase().includes("denied") || probe.toLowerCase().includes("error")) return "❌";
    return "⚪";
  }
</script>

<aside class="sidebar">
  <div class="sidebar-header">
    <span class="sidebar-title">Linux Drives</span>
    <button class="scan-btn" on:click={scan} disabled={scanning || diagnosing} title="Re-scan for Linux partitions">
      {scanning || diagnosing ? "⏳" : "⟳"}
    </button>
  </div>

  {#if scanning}
    <div class="empty-hint">
      <span class="spin">⟳</span> Scanning drives…
    </div>

  {:else if $partitions.length === 0}
    <div class="empty-hint">
      No Linux partitions found.<br/>
      <span class="hint-sub">Run as Administrator · click ⟳ to retry</span>
    </div>

    {#if diagnosing}
      <div class="diag-section">
        <div class="diag-title"><span class="spin">⟳</span> Running diagnostics…</div>
      </div>

    {:else if diagReport !== null}
      <div class="diag-section">
        <div class="diag-title">🔍 Drive scan report</div>

        {#if diagReport.length === 0}
          <div class="diag-row">No physical drives were found. Is the app running as Administrator?</div>
        {/if}

        {#each diagReport as d}
          <div class="diag-drive">
            <div class="diag-drive-head">
              <strong>PhysicalDrive{d.drive}</strong>
              <span class="diag-status" class:ok={d.status === 'ok'} class:err={d.status !== 'ok'}>{d.status}</span>
            </div>
            {#if d.model}
              <div class="diag-model">{d.model}</div>
            {/if}
            <div class="diag-meta">
              {d.size_gb.toFixed(1)} GB · {d.table} · {d.sector_size}B sectors
            </div>

            {#if d.status !== 'ok'}
              <div class="diag-err">{d.status}</div>
            {:else if d.partitions.length === 0}
              <div class="diag-part muted">— no partitions visible to WMI</div>
            {:else}
              {#each d.partitions as p}
                <div class="diag-part" class:dimmed={!!p.skipped}>
                  <span class="diag-icon">{p.skipped ? '⊘' : probeIcon(p.probe)}</span>
                  <div class="diag-part-body">
                    <div class="diag-part-head">
                      <span class="diag-pname">{p.name}</span>
                      <span class="diag-sz">{p.size_gb.toFixed(1)} GB</span>
                    </div>
                    <div class="diag-part-sub">
                      <span class="diag-ptype">{p.part_type || '—'}</span>
                    </div>
                    <div class="diag-probe-line">
                      {p.skipped ?? (p.probe || '—')}
                    </div>
                  </div>
                </div>
              {/each}
            {/if}
          </div>
        {/each}

        <button class="diag-copy-btn" on:click={() => navigator.clipboard.writeText(JSON.stringify(diagReport, null, 2))}>
          Copy report as JSON
        </button>
      </div>
    {/if}
  {/if}

  <div class="partition-list">
    {#each $partitions as p (p.id)}
      <div
        class="partition-item"
        class:active={$selectedPartition?.id === p.id}
        class:disabled={!p.browseable}
        role="button"
        tabindex={p.browseable ? 0 : -1}
        on:click={() => selectPartition(p)}
        on:keypress={(e) => e.key === 'Enter' && selectPartition(p)}
        title={p.browseable
          ? `Drive ${p.drive} · ${formatSize(p.total_bytes)} · ${p.uuid_str}`
          : p.browse_hint || `${p.fs_type} — not browseable`}
      >
        <span class="p-icon">{p.browseable ? "🐧" : "💾"}</span>
        <div class="p-info">
          <div class="p-top">
            <span class="p-label">{p.label || (p.browseable ? "Linux" : p.fs_type)}</span>
            <span class="p-badge" class:badge-dim={!p.browseable}>{p.fs_type}</span>
          </div>
          <span class="p-meta">Drive {p.drive} · {formatSize(p.total_bytes)}</span>
          {#if !p.browseable && p.browse_hint}
            <span class="p-hint">{p.browse_hint}</span>
          {/if}
          {#if p.browseable && p.free_bytes > 0}
            <div class="p-bar-wrap">
              <div class="p-bar" style="width:{usedPct(p)}%"></div>
            </div>
          {/if}
        </div>
      </div>
    {/each}
  </div>

  <div class="sidebar-footer">
    {#if $selectedPartition}
      <div class="p-stats">
        <span>Free: {formatSize($selectedPartition.free_bytes)}</span>
        <span>/ {formatSize($selectedPartition.total_bytes)}</span>
      </div>
    {/if}
  </div>
</aside>

<style>
  .sidebar {
    width: 220px;
    min-width: 180px;
    background: var(--bg2);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .sidebar-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 10px 8px;
    border-bottom: 1px solid var(--border);
  }

  .sidebar-title {
    font-weight: 600;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text2);
  }

  .scan-btn {
    background: transparent;
    border: none;
    padding: 2px 4px;
    font-size: 14px;
    color: var(--text2);
    cursor: pointer;
    border-radius: var(--radius);
  }
  .scan-btn:hover { color: var(--accent); background: var(--bg3); }
  .scan-btn:disabled { opacity: 0.5; cursor: wait; }

  .empty-hint {
    padding: 16px 12px 8px;
    color: var(--text2);
    font-size: 12px;
    text-align: center;
    line-height: 1.6;
  }
  .hint-sub { color: var(--text3); font-size: 11px; }

  .spin {
    display: inline-block;
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    from { transform: rotate(0deg); }
    to   { transform: rotate(360deg); }
  }

  /* ── Diagnostics panel ── */
  .diag-section {
    padding: 6px 8px 8px;
    border-top: 1px solid var(--border);
    font-size: 11px;
    overflow-y: auto;
    flex: 1;
  }

  .diag-title {
    font-weight: 600;
    font-size: 11px;
    margin-bottom: 6px;
    color: var(--text2);
  }

  .diag-drive {
    margin-bottom: 8px;
    background: var(--bg3);
    border-radius: 4px;
    padding: 5px 6px;
  }

  .diag-drive-head {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-bottom: 2px;
  }

  .diag-status {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 3px;
    font-weight: 600;
  }
  .diag-status.ok  { background: #1e4d2b; color: #6fcf97; }
  .diag-status.err { background: #4d1e1e; color: #eb5757; }

  .diag-model {
    font-size: 10px;
    color: var(--text);
    margin-bottom: 1px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .diag-meta {
    font-size: 10px;
    color: var(--text3);
    margin-bottom: 4px;
  }

  .diag-err { color: #eb5757; font-size: 10px; padding: 2px 0; }

  .diag-part {
    display: flex;
    gap: 4px;
    align-items: flex-start;
    margin-top: 4px;
    font-size: 10px;
    line-height: 1.4;
  }
  .diag-part.muted   { color: var(--text3); }
  .diag-part.dimmed  { opacity: 0.5; }

  .diag-icon { flex-shrink: 0; width: 14px; text-align: center; margin-top: 1px; }

  .diag-part-body  { flex: 1; min-width: 0; }
  .diag-part-head  { display: flex; justify-content: space-between; gap: 4px; }
  .diag-pname      { font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .diag-sz         { color: var(--text3); flex-shrink: 0; }
  .diag-part-sub   { color: var(--text3); font-size: 9px; margin-top: 1px; }
  .diag-ptype      { font-style: italic; }
  .diag-probe-line { color: var(--text); font-size: 10px; margin-top: 1px; word-break: break-word; }

  .diag-row { color: var(--text2); font-size: 11px; padding: 4px 0; }

  .diag-copy-btn {
    margin-top: 8px;
    width: 100%;
    padding: 4px;
    font-size: 10px;
    background: var(--bg4);
    border: 1px solid var(--border);
    color: var(--text2);
    cursor: pointer;
    border-radius: 3px;
  }
  .diag-copy-btn:hover { background: var(--bg3); color: var(--text); }

  /* ── Partition list ── */
  .partition-list {
    overflow-y: auto;
    padding: 4px 0;
  }

  .partition-item {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    cursor: pointer;
    border-radius: var(--radius);
    margin: 1px 4px;
    transition: background 0.1s;
  }
  .partition-item:hover:not(.disabled) { background: var(--bg3); }
  .partition-item.active { background: var(--sel); border: 1px solid var(--sel-border); }
  .partition-item.disabled { cursor: default; opacity: 0.55; }

  .p-icon { font-size: 18px; margin-top: 1px; }

  .p-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .p-top {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .p-label {
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex: 1;
    min-width: 0;
  }

  .p-badge {
    font-size: 9px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 1px 4px;
    border-radius: 3px;
    background: var(--accent);
    color: #fff;
    white-space: nowrap;
    flex-shrink: 0;
  }
  .p-badge.badge-dim { background: var(--bg4); color: var(--text2); }

  .p-meta  { font-size: 11px; color: var(--text2); }
  .p-hint  { font-size: 10px; color: var(--text3); font-style: italic; }

  .p-bar-wrap {
    height: 3px;
    background: var(--bg4);
    border-radius: 2px;
    margin-top: 3px;
    overflow: hidden;
  }
  .p-bar {
    height: 100%;
    background: var(--accent);
    border-radius: 2px;
    transition: width 0.3s;
  }

  .sidebar-footer {
    padding: 6px 10px;
    border-top: 1px solid var(--border);
    min-height: 26px;
  }
  .p-stats { font-size: 11px; color: var(--text2); display: flex; gap: 4px; }
</style>
