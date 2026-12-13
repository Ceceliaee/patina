//! One bounded request and response per local connection.
pub mod pipe;
pub mod profile;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{io, path::PathBuf};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const VERSION: u32 = 1;
pub const MAX_REQUEST: usize = 4 * 1024 * 1024;
pub const MAX_RESPONSE: usize = 16 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub protocol: u32,
    pub request: Request,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    Pause,
    Resume,
    Current,
    Categories,
    List {
        all: bool,
        kind: Option<Kind>,
        page: Page,
    },
    Preview {
        plan: Value,
    },
    Apply {
        plan: Value,
        preview: String,
    },
    Summary {
        range: Range,
        by: Dimension,
        daily: bool,
        page: Page,
    },
    Timeline {
        range: Range,
        app: Option<String>,
        web: bool,
        from: Option<String>,
        to: Option<String>,
        page: Page,
    },
    Titles {
        range: Range,
        app: Option<String>,
        query: Option<String>,
        title: Option<String>,
        page: Page,
    },
    Search {
        range: Range,
        query: String,
        by: Dimension,
        page: Page,
    },
    Export {
        range: Range,
        format: String,
        fields: Vec<String>,
        output: PathBuf,
    },
}

impl Request {
    pub fn writes(&self) -> bool {
        matches!(
            self,
            Self::Pause | Self::Resume | Self::Apply { .. } | Self::Export { .. }
        )
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    App,
    Website,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dimension {
    App,
    Website,
    Category,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub dates: String,
    pub period: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub offset: usize,
    pub limit: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    InvalidInput,
    Unavailable,
    Incompatible,
    Busy,
    Conflict,
    UnknownOutcome,
    Failed,
    TooLarge,
}

impl Error {
    pub fn exit_code(self) -> u8 {
        match self {
            Self::InvalidInput => 2,
            Self::Unavailable => 3,
            Self::Incompatible => 4,
            Self::Conflict => 5,
            Self::UnknownOutcome => 6,
            Self::Busy => 7,
            Self::Failed => 8,
            Self::TooLarge => 9,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    pub protocol: u32,
    pub error: Option<Error>,
    pub data: Value,
}

impl Reply {
    pub fn ok(data: Value) -> Self {
        Self {
            protocol: VERSION,
            error: None,
            data,
        }
    }
    pub fn fail(error: Error) -> Self {
        Self {
            protocol: VERSION,
            error: Some(error),
            data: Value::Null,
        }
    }
}

pub async fn read<T: DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<T> {
    let n = stream.read_u32_le().await? as usize;
    if n == 0 || n > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; n];
    stream.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

pub async fn write(stream: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    stream
        .write_u32_le(
            bytes
                .len()
                .try_into()
                .map_err(|_| io::ErrorKind::InvalidInput)?,
        )
        .await?;
    stream.write_all(bytes).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_requests_are_narrow_and_versioned() {
        let message: Message =
            serde_json::from_str(r#"{"protocol":1,"request":{"op":"status"}}"#).unwrap();
        assert!(matches!(message.request, Request::Status));
        for raw in [
            r#"{"op":"install_update"}"#,
            r#"{"op":"apply","plan":{}}"#,
            r#"{"op":"preview","plan":{},"track":true}"#,
        ] {
            assert!(serde_json::from_str::<Request>(raw).is_err());
        }
        let reply: Reply = serde_json::from_str(
            r#"{"protocol":1,"error":"conflict","data":{"items":[]},"future":true}"#,
        )
        .unwrap();
        assert_eq!(reply.error.unwrap().exit_code(), 5);
    }
}
