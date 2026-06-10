import { invoke } from "@tauri-apps/api/core";

export async function listLinuxPartitions() {
  return invoke("list_linux_partitions");
}

export async function listDirectory(partitionId, path) {
  return invoke("list_directory", { partitionId, path });
}

export async function copyFiles(partitionId, srcPaths, dstDir) {
  return invoke("copy_files", { partitionId, srcPaths, dstDir });
}

export async function readFileChunk(partitionId, path, offset, size) {
  return invoke("read_file_chunk", { partitionId, path, offset, size });
}

export async function diagnoseDrives() {
  return invoke("diagnose");
}

export function formatSize(bytes) {
  if (!bytes || bytes === 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
  const i = Math.min(Math.floor(Math.log2(bytes) / 10), units.length - 1);
  const val = bytes / Math.pow(1024, i);
  return `${val < 10 ? val.toFixed(1) : Math.round(val)} ${units[i]}`;
}

export function formatDate(unix) {
  if (!unix) return "—";
  return new Date(unix * 1000).toLocaleDateString(undefined, {
    year: "numeric", month: "short", day: "numeric",
    hour: "2-digit", minute: "2-digit",
  });
}

export function fileIcon(entry) {
  if (entry.kind === "Directory") return "📁";
  if (entry.kind === "Symlink") return "🔗";
  if (entry.kind === "CharDevice" || entry.kind === "BlockDevice") return "⚙";
  if (entry.kind === "Pipe" || entry.kind === "Socket") return "🔌";
  const name = entry.name.toLowerCase();
  if (/\.(jpg|jpeg|png|gif|svg|bmp|webp|ico)$/.test(name)) return "🖼";
  if (/\.(mp3|ogg|flac|wav|aac|opus)$/.test(name)) return "🎵";
  if (/\.(mp4|mkv|avi|mov|webm)$/.test(name)) return "🎬";
  if (/\.(zip|tar|gz|bz2|xz|zst|7z|rar)$/.test(name)) return "📦";
  if (/\.(rs|c|cpp|h|py|js|ts|go|java|sh|bash|zsh)$/.test(name)) return "📝";
  if (/\.(txt|md|log|conf|cfg|toml|yaml|yml|json|xml)$/.test(name)) return "📄";
  if (/\.(pdf|doc|docx|odt)$/.test(name)) return "📋";
  return "📄";
}
