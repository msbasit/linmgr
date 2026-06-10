//! Minimal read-only ext4 filesystem parser.
//!
//! Handles:
//!   - Extent trees (modern ext4, EXT4_EXTENTS_FL)
//!   - Legacy indirect block pointers (ext2/3 mode)
//!   - Fast symlinks (target stored in i_block)
//!   - Directory scanning with htree-transparent block iteration
//!   - 64-bit block group descriptors (INCOMPAT_64BIT)

use std::io::{Read, Seek, SeekFrom};
use crate::error::{Error, Result};

// ── Constants ────────────────────────────────────────────────────────────────

const EXT4_MAGIC: u16 = 0xEF53;
const EXT4_ROOT_INO: u32 = 2;

const INCOMPAT_64BIT: u32 = 0x0080;

const EXT4_EXTENTS_FL: u32 = 0x00080000;
const EXT4_INLINE_DATA_FL: u32 = 0x10000000;

const EXT4_EXT_MAGIC: u16 = 0xF30A;

// i_mode type bits
const S_IFMT: u16 = 0xF000;
const S_IFIFO: u16 = 0x1000;
const S_IFCHR: u16 = 0x2000;
const S_IFDIR: u16 = 0x4000;
const S_IFBLK: u16 = 0x6000;
const S_IFREG: u16 = 0x8000;
const S_IFLNK: u16 = 0xA000;
const S_IFSOCK: u16 = 0xC000;

// ── Little-endian helpers ────────────────────────────────────────────────────

#[inline] fn u16le(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o+1]]) }
#[inline] fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o+1], b[o+2], b[o+3]]) }
#[allow(dead_code)]
#[inline] fn u64le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([b[o],b[o+1],b[o+2],b[o+3],b[o+4],b[o+5],b[o+6],b[o+7]])
}

// ── Public types ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InodeInfo {
    pub ino: u32,
    pub mode: u16,
    pub size: u64,
    pub mtime: u32,  // unix seconds
    pub flags: u32,
    pub uid: u32,
    pub gid: u32,
    pub links_count: u16,
}

impl InodeInfo {
    pub fn is_dir(&self)     -> bool { self.mode & S_IFMT == S_IFDIR }
    pub fn is_file(&self)    -> bool { self.mode & S_IFMT == S_IFREG }
    pub fn is_symlink(&self) -> bool { self.mode & S_IFMT == S_IFLNK }
    pub fn file_kind_str(&self) -> &'static str {
        match self.mode & S_IFMT {
            S_IFREG  => "File",
            S_IFDIR  => "Directory",
            S_IFLNK  => "Symlink",
            S_IFCHR  => "CharDevice",
            S_IFBLK  => "BlockDevice",
            S_IFIFO  => "Pipe",
            S_IFSOCK => "Socket",
            _ => "Unknown",
        }
    }
    pub fn perms(&self) -> u16 { self.mode & 0x1FF }
}

#[derive(Debug, Clone)]
pub struct RawDirEntry {
    pub name: String,
    pub inode: u32,
    pub file_type: u8,  // DT_* hint (may be 0 = unknown)
}

// ── Filesystem struct ─────────────────────────────────────────────────────────

pub struct Ext4<R: Read + Seek> {
    reader: R,
    pub block_size: u64,
    inodes_per_group: u32,
    inode_size: u32,
    desc_size: u32,
    bgd_start: u64,   // byte offset of first block group descriptor
    has_64bit: bool,
    pub volume_name: String,
    pub uuid: [u8; 16],
    pub free_blocks: u64,
    pub total_blocks: u64,
}

impl<R: Read + Seek> Ext4<R> {
    // ── Open ─────────────────────────────────────────────────────────────────

    pub fn open(mut reader: R) -> Result<Self> {
        let mut sb = vec![0u8; 1024];
        reader.seek(SeekFrom::Start(1024))?;
        reader.read_exact(&mut sb)?;

        if u16le(&sb, 56) != EXT4_MAGIC {
            return Err(Error::NotExt4);
        }

        let log_block_size    = u32le(&sb, 24);
        let block_size        = 1024u64 << log_block_size;
        let inodes_per_group  = u32le(&sb, 40);
        let blocks_per_group  = u32le(&sb, 32); // kept for reference
        let _ = blocks_per_group;
        let first_data_block  = u32le(&sb, 20);
        let feature_incompat  = u32le(&sb, 96);
        let rev_level         = u32le(&sb, 76);
        let has_64bit         = (feature_incompat & INCOMPAT_64BIT) != 0;

        // Inode size: old rev = fixed 128, dynamic rev = from superblock
        let inode_size = if rev_level == 0 { 128u32 } else { u16le(&sb, 88) as u32 };
        if inode_size < 128 {
            return Err(Error::Corrupt("inode_size < 128".into()));
        }

        // Block group descriptor size
        let desc_size = if has_64bit {
            let ds = u16le(&sb, 254) as u32;
            ds.max(32)
        } else {
            32
        };

        // BGD table starts at the block immediately after s_first_data_block
        let bgd_start = (first_data_block as u64 + 1) * block_size;

        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&sb[104..120]);

        let mut vn = [0u8; 16];
        vn.copy_from_slice(&sb[120..136]);
        let volume_name = String::from_utf8_lossy(&vn)
            .trim_end_matches('\0')
            .to_string();

        let free_blocks_lo = u32le(&sb, 12) as u64;
        // s_free_blocks_count_hi is at superblock offset 0x158 = 344
        let free_blocks_hi = if has_64bit { u32le(&sb, 344) as u64 } else { 0 };
        let free_blocks = free_blocks_lo | (free_blocks_hi << 32);

        let total_blocks_lo = u32le(&sb, 4) as u64;
        // s_blocks_count_hi is at superblock offset 0x150 = 336
        let total_blocks_hi = if has_64bit { u32le(&sb, 336) as u64 } else { 0 };
        let total_blocks = total_blocks_lo | (total_blocks_hi << 32);

        Ok(Self {
            reader,
            block_size,
            inodes_per_group,
            inode_size,
            desc_size,
            bgd_start,
            has_64bit,
            volume_name,
            uuid,
            free_blocks,
            total_blocks,
        })
    }

    // ── Block I/O ─────────────────────────────────────────────────────────────

    fn read_block(&mut self, block: u64) -> Result<Vec<u8>> {
        let mut data = vec![0u8; self.block_size as usize];
        self.reader.seek(SeekFrom::Start(block * self.block_size))?;
        self.reader.read_exact(&mut data)?;
        Ok(data)
    }

    fn read_bytes_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; len];
        self.reader.seek(SeekFrom::Start(offset))?;
        self.reader.read_exact(&mut buf)?;
        Ok(buf)
    }

    // ── Inode ─────────────────────────────────────────────────────────────────

    fn inode_offset(&mut self, ino: u32) -> Result<u64> {
        if ino == 0 { return Err(Error::InodeNotFound(0)); }
        let group = (ino - 1) / self.inodes_per_group;
        let local = (ino - 1) % self.inodes_per_group;

        let bgd_off = self.bgd_start + (group as u64) * (self.desc_size as u64);
        let bgd = self.read_bytes_at(bgd_off, self.desc_size as usize)?;

        let table_lo = u32le(&bgd, 8) as u64;
        let table_hi = if self.has_64bit && self.desc_size >= 40 {
            u32le(&bgd, 40) as u64
        } else { 0 };
        let table_block = table_lo | (table_hi << 32);

        Ok(table_block * self.block_size + (local as u64) * (self.inode_size as u64))
    }

    fn read_inode_bytes(&mut self, ino: u32) -> Result<Vec<u8>> {
        let off = self.inode_offset(ino)?;
        self.read_bytes_at(off, self.inode_size as usize)
    }

    pub fn read_inode(&mut self, ino: u32) -> Result<InodeInfo> {
        let b = self.read_inode_bytes(ino)?;
        let mode       = u16le(&b,  0);
        let uid_lo     = u16le(&b,  2) as u32;
        let size_lo    = u32le(&b,  4) as u64;
        let mtime      = u32le(&b, 16);
        let gid_lo     = u16le(&b, 24) as u32;
        let links_count= u16le(&b, 26);
        let flags      = u32le(&b, 32);
        let size_hi    = u32le(&b,108) as u64;  // i_dir_acl / i_size_high
        // uid/gid high 16 bits live in the osd2 linux2 area
        let uid_hi = if self.inode_size >= 160 { u16le(&b,132) as u32 } else { 0 };
        let gid_hi = if self.inode_size >= 160 { u16le(&b,134) as u32 } else { 0 };

        Ok(InodeInfo {
            ino,
            mode,
            size: size_lo | (size_hi << 32),
            mtime,
            flags,
            uid: uid_lo | (uid_hi << 16),
            gid: gid_lo | (gid_hi << 16),
            links_count,
        })
    }

    // ── Block map (extent tree or legacy indirect) ────────────────────────────

    /// Returns an ordered list of physical block numbers for an inode's data.
    pub fn data_blocks(&mut self, ino: u32) -> Result<Vec<u64>> {
        let b = self.read_inode_bytes(ino)?;
        let flags = u32le(&b, 32);

        if flags & EXT4_INLINE_DATA_FL != 0 {
            return Err(Error::UnsupportedFeature("inline_data".into()));
        }
        if flags & EXT4_EXTENTS_FL != 0 {
            self.extent_blocks(&b)
        } else {
            self.indirect_blocks(&b)
        }
    }

    // ── Extent tree ───────────────────────────────────────────────────────────

    fn extent_blocks(&mut self, inode_bytes: &[u8]) -> Result<Vec<u64>> {
        let tree = &inode_bytes[40..100];
        let mut out = Vec::new();
        self.walk_extent_node(tree, &mut out, 0)?;
        Ok(out)
    }

    fn walk_extent_node(&mut self, data: &[u8], out: &mut Vec<u64>, depth: u8) -> Result<()> {
        if depth > 5 { return Err(Error::Corrupt("extent tree depth > 5".into())); }

        if data.len() < 12 { return Ok(()); }
        let magic   = u16le(data, 0);
        if magic != EXT4_EXT_MAGIC {
            return Err(Error::Corrupt(format!("extent magic 0x{:04x}", magic)));
        }
        let entries = u16le(data, 2) as usize;
        let node_depth = u16le(data, 6);

        if node_depth == 0 {
            // Leaf: each entry is 12 bytes
            //   ee_block(4) + ee_len(2) + ee_start_hi(2) + ee_start_lo(4)
            for i in 0..entries {
                let o = 12 + i * 12;
                if o + 12 > data.len() { break; }
                let ee_len      = u16le(data, o + 4);
                let ee_start_hi = u16le(data, o + 6) as u64;
                let ee_start_lo = u32le(data, o + 8) as u64;
                let phys = ee_start_lo | (ee_start_hi << 32);
                let count = (ee_len & 0x7FFF) as u64;  // bit 15 = uninitialized
                for j in 0..count { out.push(phys + j); }
            }
        } else {
            // Index: each entry is 12 bytes
            //   ei_block(4) + ei_leaf_lo(4) + ei_leaf_hi(2) + ei_unused(2)
            for i in 0..entries {
                let o = 12 + i * 12;
                if o + 12 > data.len() { break; }
                let leaf_lo = u32le(data, o + 4) as u64;
                let leaf_hi = u16le(data, o + 8) as u64;
                let leaf_block = leaf_lo | (leaf_hi << 32);
                let block_data = self.read_block(leaf_block)?;
                let slice = &block_data[..block_data.len().min(self.block_size as usize)];
                self.walk_extent_node(slice, out, depth + 1)?;
            }
        }
        Ok(())
    }

    // ── Legacy indirect blocks ────────────────────────────────────────────────

    fn indirect_blocks(&mut self, b: &[u8]) -> Result<Vec<u64>> {
        let ptrs_per_block = (self.block_size / 4) as usize;
        let mut out = Vec::new();

        // 12 direct blocks at i_block[0..11]
        for i in 0..12usize {
            let blk = u32le(b, 40 + i * 4) as u64;
            if blk != 0 { out.push(blk); }
        }

        // Single indirect
        let si = u32le(b, 40 + 12 * 4) as u64;
        if si != 0 {
            let si_data = self.read_block(si)?;
            for i in 0..ptrs_per_block {
                let blk = u32le(&si_data, i * 4) as u64;
                if blk != 0 { out.push(blk); }
            }
        }

        // Double indirect
        let di = u32le(b, 40 + 13 * 4) as u64;
        if di != 0 {
            let di_data = self.read_block(di)?;
            for i in 0..ptrs_per_block {
                let si2 = u32le(&di_data, i * 4) as u64;
                if si2 == 0 { continue; }
                let si2_data = self.read_block(si2)?;
                for j in 0..ptrs_per_block {
                    let blk = u32le(&si2_data, j * 4) as u64;
                    if blk != 0 { out.push(blk); }
                }
            }
        }

        // Triple indirect (files > ~2 GB on 1k block fs): omitted for simplicity
        // Real-world usage is rare; extent trees handle large files on modern ext4.

        Ok(out)
    }

    // ── Directory listing ─────────────────────────────────────────────────────
    //
    // Works for both plain directories and htree (hashed tree) directories:
    // - htree internal blocks start with a fake entry (inode=0, rec_len=block_size),
    //   which is skipped by the inode==0 filter → zero false entries.
    // - htree root block has real "." and ".." entries before the tree header.
    // - All leaf blocks are real directory blocks.

    pub fn list_dir(&mut self, ino: u32) -> Result<Vec<RawDirEntry>> {
        let inode_bytes = self.read_inode_bytes(ino)?;
        if u16le(&inode_bytes, 0) & S_IFMT != S_IFDIR {
            return Err(Error::NotDirectory);
        }

        let blocks = self.data_blocks(ino)?;
        let bsz = self.block_size as usize;
        let mut entries = Vec::new();

        for blk in blocks {
            let data = self.read_block(blk)?;
            let mut off = 0usize;

            while off + 8 <= bsz {
                let inode   = u32le(&data, off);
                let rec_len = u16le(&data, off + 4) as usize;
                let name_len= data[off + 6] as usize;
                let ftype   = data[off + 7];

                if rec_len < 8 || off + rec_len > bsz { break; }

                if inode != 0 && name_len > 0 && off + 8 + name_len <= bsz {
                    if let Ok(name) = std::str::from_utf8(&data[off+8..off+8+name_len]) {
                        entries.push(RawDirEntry {
                            name: name.to_string(),
                            inode,
                            file_type: ftype,
                        });
                    }
                }

                off += rec_len;
            }
        }

        Ok(entries)
    }

    // ── Path resolution ───────────────────────────────────────────────────────

    pub fn resolve_path(&mut self, path: &str) -> Result<u32> {
        self.resolve_from(EXT4_ROOT_INO, path, 0)
    }

    fn resolve_from(&mut self, mut ino: u32, path: &str, depth: u8) -> Result<u32> {
        if depth > 16 { return Err(Error::SymlinkLoop); }

        for component in path.split('/').filter(|c| !c.is_empty()) {
            let entries = self.list_dir(ino)?;
            let entry = entries.iter().find(|e| e.name == component)
                .ok_or_else(|| Error::PathNotFound(path.to_string()))?;
            let next_ino = entry.inode;

            let info = self.read_inode(next_ino)?;
            if info.is_symlink() {
                let target = self.read_symlink(next_ino, &info)?;
                ino = if target.starts_with('/') {
                    self.resolve_from(EXT4_ROOT_INO, &target, depth + 1)?
                } else {
                    self.resolve_from(ino, &target, depth + 1)?
                };
            } else {
                ino = next_ino;
            }
        }
        Ok(ino)
    }

    // ── Symlink ───────────────────────────────────────────────────────────────

    pub fn read_symlink_target(&mut self, ino: u32) -> Result<String> {
        let info = self.read_inode(ino)?;
        self.read_symlink(ino, &info)
    }

    fn read_symlink(&mut self, ino: u32, info: &InodeInfo) -> Result<String> {
        if info.size <= 60 {
            // Fast symlink: target stored in i_block
            let b = self.read_inode_bytes(ino)?;
            let len = info.size as usize;
            Ok(String::from_utf8_lossy(&b[40..40+len]).into_owned())
        } else {
            let mut buf = vec![0u8; info.size as usize];
            self.read_file_at(ino, 0, &mut buf)?;
            Ok(String::from_utf8_lossy(&buf).into_owned())
        }
    }

    // ── File I/O ──────────────────────────────────────────────────────────────

    /// Read up to `buf.len()` bytes from file `ino` starting at `offset`.
    /// Returns the number of bytes actually read.
    pub fn read_file_at(&mut self, ino: u32, offset: u64, buf: &mut [u8]) -> Result<usize> {
        let blocks = self.data_blocks(ino)?;
        let bsz = self.block_size;

        let first_blk = (offset / bsz) as usize;
        let in_first  = (offset % bsz) as usize;

        let mut written = 0usize;

        for (idx, &phys) in blocks.iter().enumerate().skip(first_blk) {
            if written >= buf.len() { break; }

            let data = self.read_block(phys)?;
            let src_start = if idx == first_blk { in_first } else { 0 };
            let src_end   = bsz as usize;
            let src_len   = src_end - src_start;
            let dst_len   = (buf.len() - written).min(src_len);

            buf[written..written + dst_len]
                .copy_from_slice(&data[src_start..src_start + dst_len]);
            written += dst_len;
        }

        Ok(written)
    }
}
