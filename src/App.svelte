<script>
  import "./app.css";
  import Sidebar from "./components/Sidebar.svelte";
  import PathBar from "./components/PathBar.svelte";
  import FileList from "./components/FileList.svelte";
  import StatusBar from "./components/StatusBar.svelte";
  import { selectedPartition } from "./lib/store.js";
</script>

<div class="app-shell">
  <header class="titlebar">
    <div class="app-name">🐧 LinMgr</div>
    {#if $selectedPartition}
      <div class="vol-name muted">{$selectedPartition.label || "Linux Partition"}</div>
    {/if}
  </header>

  <div class="main-area">
    <Sidebar />

    <div class="content">
      {#if $selectedPartition}
        <PathBar />
      {/if}
      <FileList />
    </div>
  </div>

  <StatusBar />
</div>

<style>
  .app-shell {
    height: 100vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .titlebar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 14px;
    height: 36px;
    background: var(--bg2);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
    user-select: none;
  }

  .app-name {
    font-weight: 700;
    font-size: 14px;
    letter-spacing: 0.02em;
  }

  .vol-name {
    font-size: 12px;
    border-left: 1px solid var(--border);
    padding-left: 12px;
  }

  .main-area {
    flex: 1;
    display: flex;
    overflow: hidden;
  }

  .content {
    flex: 1;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg);
  }
</style>
