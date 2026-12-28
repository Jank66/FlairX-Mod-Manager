use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Image(#[from] image::ImageError),
    #[error("{0}")]
    Http(String),
    /// No answer from the host, and why.
    #[error("{0}: {1}")]
    Unreachable(String, String),
    /// The host says there is no such thing, or not for everyone.
    #[error("{0}: not found")]
    Gone(String),
    /// The host does not talk to programs right now, as with a bot check.
    #[error("{0} refuses the connection for now")]
    Refused(String),
    #[error("{0}")]
    Archive(String),
    /// The archive needs a password, or another one than was given.
    #[error("{0}: protected by a password")]
    Password(String),
    /// The folder is open in another program; the caller may offer a retry.
    #[error("\"{0}\" is locked by another process")]
    Locked(String),
    /// Nothing can be written to the folder of the program.
    #[error("nothing can be written to \"{0}\"")]
    NoAccess(PathBuf),
    /// Another mod or category has that name.
    #[error("\"{0}\" already exists")]
    Exists(String),
    /// Activation would leave two active mods in one category.
    #[error("{category}: {}", active.join(", "))]
    Conflict { category: String, active: Vec<String> },
    /// Another copy of the program runs, but does not do anything.
    #[error("FlairX is already running, but does not answer. End it in the task manager.")]
    NoAnswer,
    /// The game runs as administrator, and this program does not.
    #[error("Windows kept the keys from the game, which runs as administrator")]
    Shielded,
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl Error {
    /// Why something could not be written to the folder `dir`.
    pub fn writing(dir: impl Into<PathBuf>, source: std::io::Error) -> Self {
        use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
        let path = dir.into();
        match source.kind() {
            PermissionDenied | ReadOnlyFilesystem => Error::NoAccess(path),
            _ => Error::Io { path, source },
        }
    }

    pub fn msg(text: impl Into<String>) -> Self {
        Error::Other(text.into())
    }
}

/// Attaches the path to an IO error.
pub trait IoContext<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T> {
        self.map_err(|source| Error::Io { path: path.into(), source })
    }
}
