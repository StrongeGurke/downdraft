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
        }
    }

    /// Whether trying the same request again can reasonably succeed.
    pub fn is_transient(&self) -> bool {
        match self {
            Error::Network(_) | Error::Incomplete => true,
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
