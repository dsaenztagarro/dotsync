//! The failures a run reports by kind, each with the fix its message offers.

use std::fmt;
use std::io;

/// A write that failed. The kind decides the advice printed under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    Permission(String),
    DiskFull(String),
    Symlink(String),
    TypeConflict(String),
    Other(String),
}

impl TransferError {
    pub fn from_io(error: &io::Error) -> TransferError {
        match error.kind() {
            io::ErrorKind::PermissionDenied => {
                TransferError::Permission(format!("Permission denied: {error}"))
            }
            io::ErrorKind::StorageFull => TransferError::DiskFull(format!("Disk full: {error}")),
            _ => TransferError::Other(format!("Transfer failed: {error}")),
        }
    }

    pub fn from_symlink_io(error: &io::Error) -> TransferError {
        match error.kind() {
            io::ErrorKind::PermissionDenied => {
                TransferError::Permission(format!("Permission denied creating symlink: {error}"))
            }
            _ => TransferError::Symlink(format!("Failed to create symlink: {error}")),
        }
    }

    pub fn message(&self) -> &str {
        match self {
            TransferError::Permission(m)
            | TransferError::DiskFull(m)
            | TransferError::Symlink(m)
            | TransferError::TypeConflict(m)
            | TransferError::Other(m) => m,
        }
    }

    /// The headline the run prints, and the advice under it when there is any.
    pub fn report(&self) -> (String, Option<&'static str>) {
        match self {
            TransferError::Permission(m) => (
                format!("Permission denied: {m}"),
                Some("Try: chmod +w <path> or check file permissions"),
            ),
            TransferError::DiskFull(m) => (
                format!("Disk full: {m}"),
                Some("Free up disk space and try again"),
            ),
            TransferError::Symlink(m) => (
                format!("Symlink error: {m}"),
                Some("Check that symlink target exists and is accessible"),
            ),
            TransferError::TypeConflict(m) => (
                format!("Type conflict: {m}"),
                Some("Cannot overwrite directory with file or vice versa"),
            ),
            TransferError::Other(m) => (format!("File transfer failed: {m}"), None),
        }
    }
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for TransferError {}

/// A configuration that cannot be used. `chain` names every file read on the
/// way to the one that failed, the pointer first, so a person editing the
/// named file knows which file brought it in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub message: String,
    pub chain: Vec<String>,
    pub kind: ConfigErrorKind,
}

/// What the person has to do about it, which is how the errors are grouped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigErrorKind {
    /// No configuration exists yet: setup is the way forward.
    Missing,
    /// A path the configuration names does not resolve.
    Path,
    /// A key or value is wrong.
    Key,
    /// Setup refused or could not write.
    Setup,
}

impl ConfigError {
    pub fn new(kind: ConfigErrorKind, message: impl Into<String>) -> ConfigError {
        ConfigError {
            message: message.into(),
            chain: Vec::new(),
            kind,
        }
    }

    pub fn key(message: impl fmt::Display) -> ConfigError {
        ConfigError::new(ConfigErrorKind::Key, format!("Config Error: {message}"))
    }

    pub fn path(message: impl fmt::Display) -> ConfigError {
        ConfigError::new(ConfigErrorKind::Path, format!("Config Error: {message}"))
    }

    pub fn through(mut self, chain: &[String]) -> ConfigError {
        self.chain = chain.to_vec();
        self
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

/// Anything that ends a command before it finishes.
#[derive(Debug)]
pub enum Error {
    Config(ConfigError),
    Io(io::Error),
    Message(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Config(error) => error.fmt(f),
            Error::Io(error) => error.fmt(f),
            Error::Message(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

impl From<ConfigError> for Error {
    fn from(error: ConfigError) -> Error {
        Error::Config(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Io(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
