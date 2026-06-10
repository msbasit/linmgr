# LinMgr — Linux File Browser for Windows

A Windows desktop app that lets you browse, navigate, and copy files from Linux partitions on **physically unmounted** drives — no WSL, no mounting, no admin-level formatting risks. Built with Tauri v2 + Svelte 4 and a custom Rust ext4 parser that reads raw NVMe/SATA block devices directly.

![LinMgr screenshot](docs/screenshot.png)

---

## Features

- **Read-only, zero-risk access** — opens the raw device with `FILE_SHARE_READ | FILE_SHARE_WRITE`; never writes to the Linux drive
- **No mounting required** — works with drives that Windows cannot or should not mount
- **Multi-filesystem detection** — ext2 / ext3 / ext4, btrfs, XFS, F2FS, swap
- **Full ext4 support** — extent trees, indirect block maps, 64-bit block addressing, inline symlinks, htree-transparent directory scans
- **Copy files & directories to Windows** — background copy with a real-time progress bar; recursive directory trees preserved
- **Drive diagnostics** — built-in scan report shows exactly which partitions were found, what filesystem was detected, and why anything was skipped
- **Partition metadata** — free / total space (accurate 64-bit superblock fields), volume label, UUID
- **Keyboard navigation** — arrow keys, Enter to open, Backspace to go up, Ctrl+A to select all
- **Sortable columns** — Name, Size, Modified, Kind

---

## Screenshots

> Add a screenshot to `docs/screenshot.png` to display it above.

---

## Requirements

| Requirement | Notes |
|---|---|
| Windows 10 / 11 | Raw device access requires `\\.\PhysicalDriveN` |
| **Run as Administrator** | Required for `CreateFile` on physical drives |
| Rust toolchain (`rustup`) | `stable-x86_64-pc-windows-msvc` target |
| Node.js ≥ 18 + npm | Svelte / Vite frontend tooling |
| MSVC linker | Provided by Visual Studio 2019 + or VS Build Tools |

---

## Building & Running

### 1. Install dependencies

```powershell
npm install
```

### 2. Set up the MSVC environment and start the dev server

```bat
# Run from an Administrator command prompt
dev.bat
```

`dev.bat` sets the `PATH`, `LIB`, and `INCLUDE` environment variables for the MSVC toolchain, then launches `npx tauri dev`. The app must be run as Administrator to open raw disk devices.

### 3. Build a release binary

```powershell
# In an Administrator terminal with MSVC env vars set:
npm run tauri build
```

The installer and standalone binary are placed in `src-tauri/target/release/bundle/`.

---

## Project Structure

```
linmgr/
├── src/                        # Svelte 4 frontend
│   ├── components/
│   │   ├── FileList.svelte     # File table, copy panel, progress bar
│   │   ├── Sidebar.svelte      # Partition list + drive diagnostics
│   │   ├── PathBar.svelte      # Breadcrumb navigation
│   │   ├── StatusBar.svelte    # Status messages
│   │   └── ContextMenu.svelte  # Right-click menu
│   ├── lib/
│   │   ├── api.js              # Tauri invoke wrappers + formatSize/Date/fileIcon
│   │   └── store.js            # Svelte writable stores
│   └── App.svelte
├── src-tauri/
│   └── src/
│       ├── disk.rs             # WMI drive enumeration, PartitionReader (sector-aligned I/O)
│       ├── ext4.rs             # Read-only ext4/ext2/ext3 parser (extents, indirect blocks)
│       ├── commands.rs         # Tauri commands: list, copy (background), diagnostics
│       ├── error.rs            # Error types
│       └── lib.rs              # Tauri builder + command registration
├── dev.bat                     # Dev launcher (sets MSVC env, runs tauri dev)
└── src-tauri/tauri.conf.json
```

---

## How It Works

### Drive enumeration
`Win32_DiskDrive` and `Win32_DiskPartition` are queried via WMI. Each partition's `StartingOffset` and `Size` are used to position reads within `\\.\PhysicalDriveN`. No GPT/MBR parsing — WMI handles the partition table entirely.

### Sector-aligned I/O
Windows physical drives require that `ReadFile` offsets and lengths be multiples of the physical sector size. `PartitionReader` transparently aligns every read to 4 096-byte boundaries, copies the relevant slice, and exposes a standard `Read + Seek` interface to the filesystem parsers above it.

### ext4 parser
A minimal, read-only parser written from scratch in safe Rust:
- Reads the superblock at partition offset 1 024 to detect magic (`0xEF53`) and feature flags
- Supports 64-bit block counts (`INCOMPAT_64BIT`) and variable block group descriptor sizes
- Inode resolution via block group descriptor table → inode table
- File data via **extent trees** (`EXT4_EXTENTS_FL`) or legacy **indirect block pointers**
- Directory entries iterated block-by-block (htree is transparent — all leaf blocks are read directly)
- Fast symlinks stored in `i_block` are returned inline without extra block reads

### Background copy
When the user triggers a copy, the Rust command:
1. Counts total files with a fast recursive walk (no file data reads)
2. Spawns a `std::thread` and returns immediately so the UI stays responsive
3. Emits `copy-progress` Tauri events (`files_done`, `files_total`, `bytes_done`, `current_name`, `finished`) as each file is written
4. The Svelte frontend subscribes with `listen("copy-progress", …)` and renders a live progress bar

---

## Contributing

Pull requests are welcome. Please open an issue first to discuss larger changes.

- The Rust code targets `stable` with no `unsafe` except the WMI COM initialisation (Tauri already initialises COM before any command handler runs)
- The frontend uses Svelte 4 with no additional UI libraries
- Keep the parser read-only — this app must never write to Linux partitions

---

## License

Copyright © 2026 LinMgr Contributors

This program is free software: you can redistribute it and/or modify it under the terms of the **GNU General Public License version 3** as published by the Free Software Foundation.

See [LICENSE](LICENSE) for the full license text.
