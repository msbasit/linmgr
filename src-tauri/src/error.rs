use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Not a valid ext4 filesystem (bad magic)")]
    NotExt4,

    #[error("Inode {0} not found")]
    InodeNotFound(u32),

    #[error("Path not found: {0}")]
    PathNotFound(String),

    #[error("Not a directory")]
    NotDirectory,

    #[error("Unsupported feature: {0}")]
    UnsupportedFeature(String),

    #[error("Filesystem appears corrupt: {0}")]
    Corrupt(String),

    #[error("Symlink loop or too many levels of indirection")]
    SymlinkLoop,

    #[error("No Linux partition found on drive {0}")]
    NoPartition(u32),
}

impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
