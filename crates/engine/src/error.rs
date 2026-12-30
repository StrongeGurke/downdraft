use serde::Serialize;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cancelled")]
    Cancelled,
    #[error("the server answered with HTTP {0}")]
    Status(u16),
    #[error("network error: {0}")]
    Network(String),
    #[error("the connection was closed before the transfer was complete")]
    Incomplete,
    #[error("the file on the server has changed, the download has to be restarted")]
    Changed,
    #[error("not enough free disk space")]
    DiskFull,
    #[error("file error: {0}")]
    Io(std::io::Error),
    #[error("checksum mismatch, the file is corrupt")]
    Checksum,
    #[error("invalid address")]
    InvalidUrl,
    #[error("unsupported stream: {0}")]
    Unsupported(&'static str),
    #[error("download not found")]
    NotFound,
    #[error("{0}")]
    Invalid(&'static str),
    /// The chosen VPN is not connected.
    #[error("the VPN is not connected, so nothing is transferred")]
    Unprotected,
    /// An optional component has to be installed first.
    #[error("component not installed: {0}")]
    Missing(&'static str),
    #[error("the virus scanner found a threat, {0}")]
    Threat(Remains),
    #[error("{0}")]
    Provider(String),
    #[error("the terms for torrents and Usenet have not been accepted")]
    Consent,
    #[error("only encrypted connections are allowed")]
    Insecure,
    #[error("the service does not have it in its cache, so nothing was started")]
    Uncached,
    #[error("the service cannot say whether it has it in its cache, so nothing was started")]
    CacheUnknown,
    #[error("the archive was not unpacked: {0}")]
    Archive(&'static str),
}

/// What is left of something a virus scanner has objected to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remains {
    /// The download was deleted here.
    Deleted,
    /// It was gone already, the scanner had taken it.
    Removed,
    /// The download could not be deleted.
    Left,
    /// The unpacked files were deleted, their archive is still there.
    Archive,
    /// The unpacked files could not be deleted.
    Unpacked,
}

impl std::fmt::Display for Remains {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Remains::Deleted => "the download was deleted",
            Remains::Removed => "it has removed the file",
            Remains::Left => "the partial data could not be deleted",
            Remains::Archive => "the unpacked files were deleted and the archive is still there",
            Remains::Unpacked => "the unpacked files could not be deleted",
        })
    }
}

impl Error {
    /// Stable identifier the UI uses to show a translated message.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Cancelled => "cancelled",
            Error::Status(401 | 407) => "auth",
            Error::Status(403 | 404 | 410) => "expired",
            Error::Status(_) => "status",
            Error::Network(_) => "network",
            Error::Incomplete => "incomplete",
            Error::Changed => "changed",
            Error::DiskFull => "diskFull",
            Error::Io(_) => "io",
            Error::Checksum => "checksum",
            Error::InvalidUrl => "invalidUrl",
            Error::Unsupported(_) => "unsupported",
            Error::NotFound => "notFound",
            Error::Invalid(_) => "invalid",
            Error::Unprotected => "unprotected",
            Error::Missing(_) => "missing",
            Error::Threat(Remains::Deleted) => "threatDeleted",
            Error::Threat(Remains::Removed) => "threatRemoved",
            Error::Threat(Remains::Left) => "threatLeft",
            Error::Threat(Remains::Archive) => "threatUnpacked",
            Error::Threat(Remains::Unpacked) => "threatUnpackedLeft",
            Error::Provider(_) => "provider",
            Error::Consent => "consent",
            Error::Insecure => "insecure",
            Error::Uncached => "uncached",
            Error::CacheUnknown => "cacheUnknown",
            Error::Archive(_) => "archive",
        }
    }

    /// Whether trying the same request again can reasonably succeed.
    pub fn is_transient(&self) -> bool {
        match self {
            Error::Network(_) | Error::Incomplete | Error::Unprotected => true,
            Error::Status(code) => matches!(code, 408 | 425 | 429 | 500..=599),
            _ => false,
        }
    }

    /// The server is refusing additional parallel connections.
    pub fn is_throttle(&self) -> bool {
        matches!(self, Error::Status(429 | 503))
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // Strip the URL: it may contain access tokens.
        let e = e.without_url();
        let mut msg = e.to_string();
        let mut source = std::error::Error::source(&e);
        while let Some(s) = source {
            msg = s.to_string();
            source = s.source();
        }
        Error::Network(msg)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull {
            Error::DiskFull
        } else {
            Error::Io(e)
        }
    }
}

impl Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("Error", 2)?;
        st.serialize_field("code", self.code())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}
