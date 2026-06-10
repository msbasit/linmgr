//! Windows disk enumeration via WMI + raw filesystem probing.
//!
//! Drive/partition discovery uses WMI (Win32_DiskDrive + Win32_DiskPartition)
//! so Windows does all partition-table parsing.  We then probe each partition's
//! first bytes for ext2/3/4, btrfs, XFS, swap or F2FS magic.
//!
//! Raw read access uses \\.\PhysicalDriveN which works on unmounted drives.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use serde::Deserialize;
use wmi::{COMLibrary, WMIConnection};
use crate::error::{Error, Result};
use crate::ext4::Ext4;

// ── Windows share-mode constants ──────────────────────────────────────────────

#[cfg(target_os = "windows")]
use std::os::windows::fs::OpenOptionsExt;
#[cfg(target_os = "windows")]
const FILE_SHARE_READ:  u32 = 0x0000_0001;
#[cfg(target_os = "windows")]
const FILE_SHARE_WRITE: u32 = 0x0000_0002;

// ── WMI structs ───────────────────────────────────────────────────────────────

#[derive(Deserialize, Debug)]
#[serde(rename = "Win32_DiskDrive")]
struct WmiDiskDrive {
    #[serde(rename = "Index")]
    index: u32,
    #[serde(rename = "Model")]
    model: String,
    #[serde(rename = "Size")]
    size: Option<u64>,
}

#[derive(Deserialize, Debug)]
#[serde(rename = "Win32_DiskPartition")]
struct WmiPartition {
    #[serde(rename = "DiskIndex")]
    disk_index: u32,
    #[serde(rename = "StartingOffset")]
    starting_offset: u64,
    #[serde(rename = "Size")]
    size: u64,
    #[serde(rename = "Type")]
    part_type: Option<String>,
    #[serde(rename = "Name")]
    name: String,
}

fn wmi_connect() -> std::result::Result<WMIConnection, String> {
    // SAFETY: Tauri initialises COM before we run any command handler,
    // so COM is already in a valid state for this thread.
    let com = unsafe { COMLibrary::assume_initialized() };
    WMIConnection::new(com).map_err(|e| e.to_string())
}

// ── Public partition info ─────────────────────────────────────────────────────

/// What filesystem was detected on this partition.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum FsKind {
    Ext2, Ext3, Ext4,
    Btrfs, Xfs, Swap, F2fs,
}

impl FsKind {
    pub fn browseable(&self) -> bool {
        matches!(self, FsKind::Ext2 | FsKind::Ext3 | FsKind::Ext4)
    }
    pub fn label(&self) -> &'static str {
        match self {
            FsKind::Ext2  => "ext2",  FsKind::Ext3  => "ext3",
            FsKind::Ext4  => "ext4",  FsKind::Btrfs => "btrfs",
            FsKind::Xfs   => "xfs",   FsKind::Swap  => "swap",
            FsKind::F2fs  => "f2fs",
        }
    }
    pub fn browse_hint(&self) -> &'static str {
        match self {
            FsKind::Ext2 | FsKind::Ext3 | FsKind::Ext4 => "",
            FsKind::Btrfs => "btrfs browsing not yet implemented",
            FsKind::Xfs   => "XFS browsing not yet implemented",
            FsKind::Swap  => "swap partition has no files",
            FsKind::F2fs  => "F2FS browsing not yet implemented",
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PartitionInfo {
    pub id:          u32,
    pub drive:       u32,
    pub offset:      u64,
    pub size:        u64,
    pub label:       String,
    pub uuid_str:    String,
    pub free_bytes:  u64,
    pub total_bytes: u64,
    pub fs_type:     String,
    pub browseable:  bool,
    pub browse_hint: String,
}

// ── PartitionReader ───────────────────────────────────────────────────────────
//
// Windows physical drives require every ReadFile call to be sector-aligned:
// the file offset AND the byte count must both be multiples of the physical
// sector size (512 or 4096).  We use 4096 as the alignment unit — it satisfies
// both 512-byte and 4096-byte drives.
//
// The ext4 parser issues arbitrary seeks and small reads, so we absorb
// alignment here: on every read we round down to the nearest 4096-byte
// boundary, do one aligned read, then hand back the requested slice.

const ALIGN: u64 = 4096;

pub struct PartitionReader {
    inner: File,
    base:  u64,   // byte offset of partition start on the physical drive
    size:  u64,   // partition size in bytes
    pos:   u64,   // logical position within the partition
}

impl PartitionReader {
    pub fn open(drive: u32, offset: u64, size: u64) -> io::Result<Self> {
        let f = open_drive(drive)?;
        Ok(Self { inner: f, base: offset, size, pos: 0 })
    }

    fn aligned_read(&mut self, want: usize) -> io::Result<(Vec<u8>, usize)> {
        let abs     = self.base + self.pos;          // absolute byte on disk
        let aligned = abs & !(ALIGN - 1);             // round down to ALIGN boundary
        let skip    = (abs - aligned) as usize;       // bytes before our data

        // Round the read length up to the next ALIGN multiple
        let raw_len = ((skip + want) as u64 + ALIGN - 1) & !(ALIGN - 1);
        let raw_len = raw_len as usize;

        let mut tmp = vec![0u8; raw_len];
        self.inner.seek(SeekFrom::Start(aligned))?;

        // Read until full or EOF/error
        let mut total = 0;
        while total < raw_len {
            match self.inner.read(&mut tmp[total..]) {
                Ok(0)  => break,
                Ok(n)  => total += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }

        Ok((tmp, skip))
    }
}

impl Read for PartitionReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let rem = self.size.saturating_sub(self.pos) as usize;
        if rem == 0 { return Ok(0); }
        let want = buf.len().min(rem);

        let (tmp, skip) = self.aligned_read(want)?;

        let available = tmp.len().saturating_sub(skip).min(want);
        if available == 0 { return Ok(0); }
        buf[..available].copy_from_slice(&tmp[skip..skip + available]);
        self.pos += available as u64;
        Ok(available)
    }
}

impl Seek for PartitionReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let new = match pos {
            SeekFrom::Start(n)   => n,
            SeekFrom::Current(n) => iadd(self.pos, n)?,
            SeekFrom::End(n)     => iadd(self.size, n)?,
        };
        // Don't seek the inner file here — we do a fresh seek on every read.
        self.pos = new;
        Ok(new)
    }
}

fn iadd(base: u64, delta: i64) -> io::Result<u64> {
    let v = base as i64 + delta;
    if v < 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start")); }
    Ok(v as u64)
}

// ── Drive opening ─────────────────────────────────────────────────────────────

pub fn open_drive(n: u32) -> io::Result<File> {
    let path = format!(r"\\.\PhysicalDrive{}", n);
    #[cfg(target_os = "windows")]
    {
        OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&path)
    }
    #[cfg(not(target_os = "windows"))]
    { OpenOptions::new().read(true).open(&path) }
}

// ── Top-level scan (WMI-based) ────────────────────────────────────────────────

pub fn scan_linux_partitions() -> Result<Vec<PartitionInfo>> {
    let wmi = wmi_connect().map_err(|e| Error::Corrupt(e))?;

    let drives: Vec<WmiDiskDrive> = wmi.query()
        .map_err(|e| Error::Corrupt(e.to_string()))?;
    let all_parts: Vec<WmiPartition> = wmi.query()
        .map_err(|e| Error::Corrupt(e.to_string()))?;

    let mut result = Vec::new();
    let mut id     = 0u32;

    for drive in &drives {
        let parts: Vec<&WmiPartition> = all_parts.iter()
            .filter(|p| p.disk_index == drive.index)
            .collect();

        for part in parts {
            let offset = part.starting_offset;
            let size   = part.size;
            if size < 32 * 1024 * 1024 { continue; }

            match probe_linux_fs(drive.index, offset, size, id) {
                Ok(info) => { result.push(info); id += 1; }
                Err(_)   => {}
            }
        }
    }

    Ok(result)
}

// ── Diagnostic report (WMI-based) ─────────────────────────────────────────────

#[derive(Debug, serde::Serialize)]
pub struct PartitionDiag {
    pub name:      String,   // "Disk #1, Partition #2"
    pub part_type: String,   // WMI Type field e.g. "GPT: Basic Data"
    pub offset_mb: u64,
    pub size_gb:   f64,
    pub skipped:   Option<String>,
    pub probe:     String,
}

#[derive(Debug, serde::Serialize)]
pub struct DriveDiag {
    pub drive:    u32,
    pub model:    String,
    pub size_gb:  f64,
    pub status:   String,
    pub partitions: Vec<PartitionDiag>,
}

pub fn diagnose_drives() -> Vec<DriveDiag> {
    let wmi = match wmi_connect() {
        Ok(w) => w,
        Err(e) => return vec![DriveDiag {
            drive: 0, model: String::new(), size_gb: 0.0,
            status: format!("WMI connect failed: {}", e),
            partitions: vec![],
        }],
    };

    let drives: Vec<WmiDiskDrive> = match wmi.query() {
        Ok(v) => v,
        Err(e) => return vec![DriveDiag {
            drive: 0, model: String::new(), size_gb: 0.0,
            status: format!("Win32_DiskDrive query failed: {}", e),
            partitions: vec![],
        }],
    };

    let all_parts: Vec<WmiPartition> = wmi.query().unwrap_or_default();

    let mut out     = Vec::new();
    let mut next_id = 0u32;

    for drive in &drives {
        let size_gb = drive.size.unwrap_or(0) as f64 / 1_073_741_824.0;

        let parts: Vec<&WmiPartition> = all_parts.iter()
            .filter(|p| p.disk_index == drive.index)
            .collect();

        let mut pdiags = Vec::new();

        for part in &parts {
            let offset    = part.starting_offset;
            let size      = part.size;
            let size_gb_p = size as f64 / 1_073_741_824.0;

            if size < 32 * 1024 * 1024 {
                pdiags.push(PartitionDiag {
                    name:      part.name.clone(),
                    part_type: part.part_type.clone().unwrap_or_default(),
                    offset_mb: offset / (1024 * 1024),
                    size_gb:   size_gb_p,
                    skipped:   Some(format!("too small ({:.0} MB)", size as f64 / 1_048_576.0)),
                    probe:     String::new(),
                });
                continue;
            }

            let probe = match probe_linux_fs(drive.index, offset, size, next_id) {
                Ok(info) => {
                    next_id += 1;
                    format!("{} ✓  label={:?}", info.fs_type, info.label)
                }
                Err(e) => format!("{}", e),
            };

            pdiags.push(PartitionDiag {
                name:      part.name.clone(),
                part_type: part.part_type.clone().unwrap_or_default(),
                offset_mb: offset / (1024 * 1024),
                size_gb:   size_gb_p,
                skipped:   None,
                probe,
            });
        }

        out.push(DriveDiag {
            drive:   drive.index,
            model:   drive.model.clone(),
            size_gb,
            status:  "ok".into(),
            partitions: pdiags,
        });
    }

    out
}

// ── Multi-filesystem probe ────────────────────────────────────────────────────

fn probe_linux_fs(drive: u32, offset: u64, size: u64, id: u32) -> Result<PartitionInfo> {
    let mut f = open_drive(drive).map_err(Error::Io)?;

    // chunk 1: first 4 KB — covers ext2/3/4, XFS, swap (4086..4096), F2FS
    let mut head = [0u8; 4096];
    read_at(&mut f, offset, &mut head).map_err(Error::Io)?;

    // XFS: magic "XFSB" at byte 0
    if &head[0..4] == b"XFSB" {
        return Ok(PartitionInfo {
            id, drive, offset, size,
            label:       cstr(&head[108..124]),
            uuid_str:    fmt_uuid_raw(&head[32..48]),
            free_bytes:  0, total_bytes: size,
            fs_type: "xfs".into(), browseable: false,
            browse_hint: "XFS browsing not yet implemented".into(),
        });
    }

    // ext2/ext3/ext4: magic 0xEF53 at superblock offset 56 (absolute 1024+56=1080)
    if head.len() >= 1082 && u16le2(head[1080], head[1081]) == 0xEF53 {
        let kind       = classify_ext(&head[1024..]);
        let browseable = kind.browseable();
        let fs_type    = kind.label().to_string();
        let reader     = PartitionReader::open(drive, offset, size).map_err(Error::Io)?;
        let fs         = Ext4::open(reader)?;
        let bsz        = fs.block_size;
        return Ok(PartitionInfo {
            id, drive, offset, size,
            label:       fs.volume_name.clone(),
            uuid_str:    format_uuid(&fs.uuid),
            free_bytes:  fs.free_blocks.saturating_mul(bsz),
            total_bytes: fs.total_blocks.saturating_mul(bsz),
            fs_type, browseable,
            browse_hint: String::new(),
        });
    }

    // swap: "SWAPSPACE2" at the last 10 bytes of the first 4096-byte page
    if &head[4086..4096] == b"SWAPSPACE2" {
        return Ok(PartitionInfo {
            id, drive, offset, size,
            label: String::new(), uuid_str: String::new(),
            free_bytes: 0, total_bytes: size,
            fs_type: "swap".into(), browseable: false,
            browse_hint: "swap partition has no files".into(),
        });
    }

    // F2FS: magic 0xF2F52010 at offset 1024
    if head.len() >= 1028 {
        let magic = u32::from_le_bytes([head[1024], head[1025], head[1026], head[1027]]);
        if magic == 0xF2F5_2010 {
            return Ok(PartitionInfo {
                id, drive, offset, size,
                label: String::new(), uuid_str: String::new(),
                free_bytes: 0, total_bytes: size,
                fs_type: "f2fs".into(), browseable: false,
                browse_hint: "F2FS browsing not yet implemented".into(),
            });
        }
    }

    // btrfs: magic "_BHRfS_M" at 64 KiB + 64 bytes
    let mut btrfs_magic = [0u8; 8];
    let btrfs_sb_off = offset.saturating_add(0x10000);
    if read_at(&mut f, btrfs_sb_off.saturating_add(0x40), &mut btrfs_magic).is_ok()
        && &btrfs_magic == b"_BHRfS_M"
    {
        let mut sb = [0u8; 512];
        let label  = if read_at(&mut f, btrfs_sb_off, &mut sb).is_ok() {
            cstr(&sb[299..315])
        } else { String::new() };
        let mut ub = [0u8; 16];
        let uuid   = if read_at(&mut f, btrfs_sb_off.saturating_add(0x20), &mut ub).is_ok() {
            fmt_uuid_raw(&ub)
        } else { String::new() };
        return Ok(PartitionInfo {
            id, drive, offset, size,
            label, uuid_str: uuid,
            free_bytes: 0, total_bytes: size,
            fs_type: "btrfs".into(), browseable: false,
            browse_hint: "btrfs browsing not yet implemented".into(),
        });
    }

    Err(Error::NotExt4)
}

// ── ext classification ────────────────────────────────────────────────────────

fn classify_ext(sb: &[u8]) -> FsKind {
    // sb starts at the 1024-byte superblock boundary
    // s_feature_compat   = offset 92
    // s_feature_incompat = offset 96
    if sb.len() < 100 { return FsKind::Ext4; }
    let compat   = u32_le(sb, 92);
    let incompat = u32_le(sb, 96);
    const EXT4_INCOMPAT: u32 = 0x0040 | 0x0080 | 0x0200; // EXTENTS | 64BIT | FLEX_BG
    const EXT3_COMPAT:   u32 = 0x0004;                    // HAS_JOURNAL
    if incompat & EXT4_INCOMPAT != 0 { FsKind::Ext4 }
    else if compat & EXT3_COMPAT != 0 { FsKind::Ext3 }
    else { FsKind::Ext2 }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Sector-aligned read from a raw File at an arbitrary byte offset.
/// Rounds down to the nearest ALIGN boundary, reads, copies the slice.
fn read_at(f: &mut File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    let aligned = offset & !(ALIGN - 1);
    let skip    = (offset - aligned) as usize;
    let raw_len = (((skip + buf.len()) as u64 + ALIGN - 1) & !(ALIGN - 1)) as usize;

    let mut tmp = vec![0u8; raw_len];
    f.seek(SeekFrom::Start(aligned))?;

    let mut total = 0;
    while total < raw_len {
        match f.read(&mut tmp[total..]) {
            Ok(0)  => break,
            Ok(n)  => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }

    let available = total.saturating_sub(skip).min(buf.len());
    buf[..available].copy_from_slice(&tmp[skip..skip + available]);
    Ok(available)
}

fn format_uuid(u: &[u8; 16]) -> String {
    fmt_uuid_raw(u)
}

fn fmt_uuid_raw(b: &[u8]) -> String {
    if b.len() < 16 { return String::new(); }
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-\
         {:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],b[1],b[2],b[3], b[4],b[5], b[6],b[7],
        b[8],b[9], b[10],b[11],b[12],b[13],b[14],b[15]
    )
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&x| x == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

#[inline] fn u16le2(lo: u8, hi: u8) -> u16 { u16::from_le_bytes([lo, hi]) }

fn u32_le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o+1], b[o+2], b[o+3]])
}
