use std::sync::Mutex;
use tauri::{Emitter, State};
use crate::disk::{PartitionInfo, PartitionReader, scan_linux_partitions, diagnose_drives, DriveDiag};
use crate::ext4::Ext4;

// ── App state ─────────────────────────────────────────────────────────────────

pub struct AppState {
    pub partitions: Mutex<Vec<PartitionInfo>>,
}

impl AppState {
    pub fn new() -> Self {
        Self { partitions: Mutex::new(Vec::new()) }
    }
}

// ── Serialisable types ────────────────────────────────────────────────────────

#[derive(serde::Serialize)]
pub struct FileEntry {
    pub name:        String,
    pub kind:        String,
    pub size:        u64,
    pub modified:    u32,
    pub permissions: u16,
    pub inode:       u32,
    pub link_target: Option<String>,
    pub child_count: Option<u32>,
}

#[derive(Clone, serde::Serialize)]
struct CopyProgress {
    files_done:   u32,
    files_total:  u32,
    bytes_done:   u64,
    current_name: String,
    finished:     bool,
    error:        Option<String>,
}

// ── Commands ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_linux_partitions(state: State<AppState>) -> Result<Vec<PartitionInfo>, String> {
    let parts = scan_linux_partitions().map_err(|e| e.to_string())?;
    let mut guard = state.partitions.lock().unwrap();
    *guard = parts.clone();
    Ok(parts)
}

#[tauri::command]
pub fn list_directory(
    partition_id: u32,
    path: String,
    state: State<AppState>,
) -> Result<Vec<FileEntry>, String> {
    let info = get_partition(&state, partition_id)?;
    let mut fs = open_fs(&info)?;

    let ino = if path == "/" || path.is_empty() {
        2
    } else {
        fs.resolve_path(&path).map_err(|e| e.to_string())?
    };

    let raw_entries = fs.list_dir(ino).map_err(|e| e.to_string())?;
    let mut entries = Vec::with_capacity(raw_entries.len());

    for re in raw_entries {
        if re.name == "." || re.name == ".." { continue; }
        let inode_info = match fs.read_inode(re.inode) {
            Ok(i)  => i,
            Err(_) => continue,
        };

        let link_target = if inode_info.is_symlink() {
            fs.read_symlink_target(re.inode).ok()
        } else {
            None
        };

        let child_count = if inode_info.is_dir() {
            fs.list_dir(re.inode).ok().map(|es| {
                es.iter().filter(|e| e.name != "." && e.name != "..").count() as u32
            })
        } else {
            None
        };

        entries.push(FileEntry {
            name:        re.name,
            kind:        inode_info.file_kind_str().to_string(),
            size:        inode_info.size,
            modified:    inode_info.mtime,
            permissions: inode_info.perms(),
            inode:       re.inode,
            link_target,
            child_count,
        });
    }

    entries.sort_unstable_by(|a, b| {
        let ad = a.kind == "Directory";
        let bd = b.kind == "Directory";
        bd.cmp(&ad).then_with(|| a.name.cmp(&b.name))
    });

    Ok(entries)
}

/// Starts a background copy. Returns immediately; progress is delivered via
/// "copy-progress" events emitted to the frontend.
#[tauri::command]
pub fn copy_files(
    partition_id: u32,
    src_paths: Vec<String>,
    dst_dir: String,
    state: State<AppState>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let info = get_partition(&state, partition_id)?;
    std::thread::spawn(move || run_copy(info, src_paths, dst_dir, app));
    Ok(())
}

#[tauri::command]
pub fn read_file_chunk(
    partition_id: u32,
    path: String,
    offset: u64,
    size: usize,
    state: State<AppState>,
) -> Result<Vec<u8>, String> {
    let info = get_partition(&state, partition_id)?;
    let mut fs = open_fs(&info)?;
    let ino = fs.resolve_path(&path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; size];
    let n = fs.read_file_at(ino, offset, &mut buf).map_err(|e| e.to_string())?;
    buf.truncate(n);
    Ok(buf)
}

#[tauri::command]
pub fn diagnose() -> Vec<DriveDiag> {
    diagnose_drives()
}

#[tauri::command]
pub fn get_desktop_path() -> String {
    std::env::var("USERPROFILE")
        .map(|p| format!("{}\\Desktop", p))
        .unwrap_or_else(|_| "C:\\Users\\Public\\Desktop".to_string())
}

// ── Background copy ───────────────────────────────────────────────────────────

fn run_copy(info: PartitionInfo, src_paths: Vec<String>, dst_dir: String, app: tauri::AppHandle) {
    use std::path::PathBuf;

    let emit = |p: CopyProgress| { app.emit("copy-progress", p).ok(); };

    // Phase 1: count total files across all sources (fast — no file data read)
    let mut files_total = 0u32;
    for src in &src_paths {
        if let Ok(mut fs) = open_fs(&info) {
            if let Ok(ino) = fs.resolve_path(src) {
                files_total += count_files_recursive(&mut fs, ino);
            }
        }
    }

    emit(CopyProgress {
        files_done: 0, files_total, bytes_done: 0,
        current_name: String::new(), finished: false, error: None,
    });

    if let Err(e) = std::fs::create_dir_all(&dst_dir) {
        emit(CopyProgress {
            files_done: 0, files_total, bytes_done: 0,
            current_name: String::new(), finished: true, error: Some(e.to_string()),
        });
        return;
    }

    let dst_root = PathBuf::from(&dst_dir);
    let mut files_done = 0u32;
    let mut bytes_done = 0u64;

    for src in &src_paths {
        let mut fs = match open_fs(&info) {
            Ok(fs) => fs,
            Err(e) => {
                emit(CopyProgress {
                    files_done, files_total, bytes_done,
                    current_name: String::new(), finished: true, error: Some(e),
                });
                return;
            }
        };

        let ino = match fs.resolve_path(src) {
            Ok(ino) => ino,
            Err(e) => {
                emit(CopyProgress {
                    files_done, files_total, bytes_done,
                    current_name: src.clone(), finished: true, error: Some(e.to_string()),
                });
                return;
            }
        };

        let leaf = std::path::Path::new(src)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item");
        let dst_path = dst_root.join(leaf);

        if let Err(e) = copy_entry_progress(
            &mut fs, ino, &dst_path,
            &mut files_done, files_total, &mut bytes_done, &app,
        ) {
            emit(CopyProgress {
                files_done, files_total, bytes_done,
                current_name: String::new(), finished: true, error: Some(e),
            });
            return;
        }
    }

    emit(CopyProgress {
        files_done, files_total, bytes_done,
        current_name: String::new(), finished: true, error: None,
    });
}

fn count_files_recursive(fs: &mut Ext4<PartitionReader>, ino: u32) -> u32 {
    let inode = match fs.read_inode(ino) {
        Ok(i)  => i,
        Err(_) => return 0,
    };
    if inode.is_file() { return 1; }
    if inode.is_dir() {
        let children: Vec<_> = match fs.list_dir(ino) {
            Ok(es) => es.into_iter().filter(|e| e.name != "." && e.name != "..").collect(),
            Err(_) => return 0,
        };
        return children.iter().map(|e| count_files_recursive(fs, e.inode)).sum();
    }
    0
}

fn copy_entry_progress(
    fs: &mut Ext4<PartitionReader>,
    ino: u32,
    dst: &std::path::Path,
    files_done: &mut u32,
    files_total: u32,
    bytes_done: &mut u64,
    app: &tauri::AppHandle,
) -> Result<(), String> {
    let inode = fs.read_inode(ino).map_err(|e| e.to_string())?;

    if inode.is_dir() {
        std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        let children: Vec<_> = fs.list_dir(ino).map_err(|e| e.to_string())?
            .into_iter()
            .filter(|e| e.name != "." && e.name != "..")
            .collect();
        for entry in children {
            let child_dst = dst.join(&entry.name);
            copy_entry_progress(fs, entry.inode, &child_dst, files_done, files_total, bytes_done, app)?;
        }
    } else if inode.is_file() {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }

        let fname = dst.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        app.emit("copy-progress", CopyProgress {
            files_done: *files_done,
            files_total,
            bytes_done: *bytes_done,
            current_name: fname,
            finished: false,
            error: None,
        }).ok();

        let size = inode.size as usize;
        let mut buf = vec![0u8; size];
        fs.read_file_at(ino, 0, &mut buf).map_err(|e| e.to_string())?;
        std::fs::write(dst, &buf).map_err(|e| e.to_string())?;

        *files_done += 1;
        *bytes_done += size as u64;
    }

    Ok(())
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn get_partition(state: &State<AppState>, id: u32) -> Result<PartitionInfo, String> {
    let guard = state.partitions.lock().unwrap();
    guard.iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| format!("Partition {} not found — rescan first", id))
}

fn open_fs(info: &PartitionInfo) -> Result<Ext4<PartitionReader>, String> {
    let reader = PartitionReader::open(info.drive, info.offset, info.size)
        .map_err(|e| e.to_string())?;
    Ext4::open(reader).map_err(|e| e.to_string())
}
