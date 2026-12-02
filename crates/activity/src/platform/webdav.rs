use futures_util::{StreamExt, TryStreamExt};
use patina_activity_model::backup::MAX_ARCHIVE_BYTES;
use reqwest::{redirect::Policy, Body, Method, StatusCode, Url};
use std::net::IpAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

mod collection;

const MAX_TEXT_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const REQUEST_TIMEOUT_SECONDS: u64 = 90;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebDavConfig {
    pub url: String,
    pub username: String,
    pub remote_dir: String,
}

pub struct WebDavClient {
    client: reqwest::Client,
    base_url: Url,
    username: String,
    password: String,
    transfer_idle_timeout: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebDavObjectMetadata {
    pub size_bytes: Option<u64>,
    pub etag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebDavTextSnapshot {
    pub value: Option<String>,
    pub etag: Option<String>,
}

fn parse_base_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("WebDAV server address cannot be empty".to_string());
    }
    let raw_path = trimmed
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|start| &rest[start..]))
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    if trimmed.contains('\\')
        || trimmed.chars().any(char::is_control)
        || raw_path.split('/').any(|part| {
            let decoded = percent_encoding::percent_decode_str(part).decode_utf8_lossy();
            matches!(decoded.as_ref(), "." | "..")
                || decoded.contains(['/', '\\'])
                || decoded.chars().any(char::is_control)
        })
    {
        return Err("WebDAV server address contains unsupported path segments".into());
    }

    let mut url =
        Url::parse(trimmed).map_err(|error| format!("invalid WebDAV server address: {error}"))?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return Err("WebDAV server address must use http or https".to_string());
    }
    if url.scheme() == "http" {
        let is_literal_loopback = url
            .host_str()
            .and_then(|host| host.trim_matches(['[', ']']).parse::<IpAddr>().ok())
            .is_some_and(|address| address.is_loopback());
        if !is_literal_loopback {
            return Err(
                "WebDAV server address must use HTTPS; HTTP is allowed only for literal loopback addresses"
                    .to_string(),
            );
        }
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("WebDAV server address must not contain credentials".to_string());
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    Ok(parse_base_url(raw)?.to_string())
}

pub fn normalize_remote_dir(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let candidate = if trimmed.is_empty() {
        "/Patina"
    } else {
        trimmed
    };

    if candidate.contains('\\') || candidate.contains("..") {
        return Err("WebDAV remote directory contains unsupported path segments".to_string());
    }
    if candidate.chars().any(|char| char.is_control()) {
        return Err("WebDAV remote directory contains control characters".to_string());
    }

    let mut normalized = candidate.replace("//", "/");
    if !normalized.starts_with('/') {
        normalized = format!("/{normalized}");
    }
    while normalized.len() > 1 && normalized.ends_with('/') {
        normalized.pop();
    }
    Ok(normalized)
}

fn split_path(path: &str) -> impl Iterator<Item = &str> {
    path.trim_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
}

fn validate_remote_path(path: &str) -> Result<(), String> {
    if !path.starts_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || split_path(path).any(|segment| matches!(segment, "." | ".."))
    {
        return Err("WebDAV remote path contains unsupported path segments".to_string());
    }
    Ok(())
}

fn response_metadata(response: &reqwest::Response) -> WebDavObjectMetadata {
    let range_size = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit_once('/'))
        .and_then(|(_, total)| total.parse::<u64>().ok());
    let size_bytes = range_size.or_else(|| {
        response
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
    });
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    WebDavObjectMetadata { size_bytes, etag }
}

impl WebDavClient {
    pub fn new(config: &WebDavConfig, password: String) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECONDS))
            .redirect(Policy::none())
            .build()
            .map_err(|error| format!("failed to create WebDAV client: {error}"))?;

        let mut base_url = parse_base_url(&config.url)?;
        let path = format!(
            "/{}",
            split_path(base_url.path()).collect::<Vec<_>>().join("/")
        );
        base_url.set_path(&path);
        Ok(Self {
            client,
            base_url,
            username: config.username.trim().to_string(),
            password,
            transfer_idle_timeout: Duration::from_secs(REQUEST_TIMEOUT_SECONDS),
        })
    }

    fn remote_url(&self, remote_path: &str) -> Result<Url, String> {
        validate_remote_path(remote_path)?;
        let mut url = self.base_url.clone();
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| "WebDAV server address cannot be used as a base URL".to_string())?;
            segments.pop_if_empty();
            for segment in split_path(remote_path) {
                segments.push(segment);
            }
        }

        Ok(url)
    }

    async fn request(
        &self,
        method: Method,
        remote_path: &str,
    ) -> Result<reqwest::RequestBuilder, String> {
        let url = self.remote_url(remote_path)?;
        Ok(self
            .client
            .request(method, url)
            .basic_auth(&self.username, Some(&self.password)))
    }

    pub async fn ping(&self, remote_dir: &str) -> Result<(), String> {
        self.ensure_dir(remote_dir).await
    }

    pub async fn ensure_dir(&self, remote_dir: &str) -> Result<(), String> {
        tokio::time::timeout(
            Duration::from_secs(REQUEST_TIMEOUT_SECONDS),
            self.prepare_directory(remote_dir),
        )
        .await
        .map_err(|_| "webdav_directory_timeout".to_string())?
    }

    async fn is_collection(&self, url: &Url) -> Result<bool, String> {
        let response = self
            .client
            .request(
                Method::from_bytes(b"PROPFIND").map_err(|_| "webdav_directory_method")?,
                url.clone(),
            )
            .basic_auth(&self.username, Some(&self.password))
            .header("Depth", "0")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body("<d:propfind xmlns:d=\"DAV:\"><d:prop><d:resourcetype/></d:prop></d:propfind>")
            .send()
            .await
            .map_err(|_| "webdav_directory_network".to_string())?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        if response.status() != StatusCode::MULTI_STATUS {
            return Err(format!(
                "webdav_directory_http_{}",
                response.status().as_u16()
            ));
        }
        let mut bytes = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| "webdav_directory_network".to_string())?;
            if bytes.len() + chunk.len() > 64 * 1024 {
                return Err("webdav_directory_response_too_large".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let xml = std::str::from_utf8(&bytes).map_err(|_| "webdav_directory_invalid_response")?;
        if !collection::confirms_collection(xml, url)? {
            return Err("webdav_directory_not_collection".into());
        }
        Ok(true)
    }

    async fn prepare_directory(&self, remote_dir: &str) -> Result<(), String> {
        let normalized = normalize_remote_dir(remote_dir)?;
        let mut anchor = self.base_url.clone();
        if !anchor.path().ends_with('/') {
            anchor.set_path(&format!("{}/", anchor.path()));
        }
        let mut missing = Vec::new();
        while !self.is_collection(&anchor).await? {
            if anchor.path() == "/" || missing.len() >= 64 {
                return Err("webdav_directory_no_anchor".into());
            }
            missing.push(anchor.clone());
            anchor
                .path_segments_mut()
                .map_err(|_| "webdav_directory_invalid_url")?
                .pop_if_empty()
                .pop()
                .push("");
        }
        missing.reverse();
        let mut current = self.base_url.clone();
        for segment in split_path(&normalized) {
            current
                .path_segments_mut()
                .map_err(|_| "webdav_directory_invalid_url")?
                .pop_if_empty()
                .push(segment)
                .push("");
            missing.push(current.clone());
        }
        if missing.len() > 64 {
            return Err("webdav_directory_too_deep".into());
        }
        for url in missing {
            let response = self
                .client
                .request(
                    Method::from_bytes(b"MKCOL").map_err(|_| "webdav_directory_method")?,
                    url.clone(),
                )
                .basic_auth(&self.username, Some(&self.password))
                .send()
                .await
                .map_err(|_| "webdav_directory_network")?;
            match response.status() {
                StatusCode::CREATED => {}
                StatusCode::METHOD_NOT_ALLOWED | StatusCode::CONFLICT => {
                    if !self.is_collection(&url).await? {
                        return Err("webdav_directory_missing_parent".into());
                    }
                }
                status => return Err(format!("webdav_directory_http_{}", status.as_u16())),
            }
        }
        Ok(())
    }

    pub async fn read_text_snapshot(
        &self,
        remote_path: &str,
    ) -> Result<WebDavTextSnapshot, String> {
        let response = self
            .request(Method::GET, remote_path)
            .await?
            .send()
            .await
            .map_err(|error| format!("failed to read WebDAV file: {error}"))?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(WebDavTextSnapshot {
                value: None,
                etag: None,
            });
        }
        if !status.is_success() {
            return Err(format!("failed to read WebDAV file: HTTP {status}"));
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_TEXT_RESPONSE_BYTES as u64)
        {
            return Err("WebDAV text response exceeds the safe size limit".to_string());
        }
        let etag = response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let mut bytes = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk =
                chunk.map_err(|error| format!("failed to read WebDAV response: {error}"))?;
            if bytes.len().saturating_add(chunk.len()) > MAX_TEXT_RESPONSE_BYTES {
                return Err("WebDAV text response exceeds the safe size limit".to_string());
            }
            bytes.extend_from_slice(&chunk);
        }
        let value = String::from_utf8(bytes)
            .map_err(|_| "WebDAV text response is not valid UTF-8".to_string())?;
        Ok(WebDavTextSnapshot {
            value: Some(value),
            etag,
        })
    }

    pub async fn write_text_conditionally(
        &self,
        remote_path: &str,
        value: &str,
        expected_etag: Option<&str>,
        create_new: bool,
    ) -> Result<(), String> {
        if value.len() > MAX_TEXT_RESPONSE_BYTES {
            return Err("WebDAV index exceeds the safe size limit".to_string());
        }
        let mut request = self
            .request(Method::PUT, remote_path)
            .await?
            .header("Content-Type", "application/json; charset=utf-8");
        if let Some(etag) = expected_etag {
            request = request.header(reqwest::header::IF_MATCH, etag);
        } else if create_new {
            request = request.header(reqwest::header::IF_NONE_MATCH, "*");
        }
        let response = request
            .body(value.to_string())
            .send()
            .await
            .map_err(|error| format!("failed to write WebDAV file: {error}"))?;
        let status = response.status();
        if status == StatusCode::PRECONDITION_FAILED {
            Err("remote_index_conflict".to_string())
        } else if status.is_success() {
            Ok(())
        } else {
            Err(format!("failed to write WebDAV file: HTTP {status}"))
        }
    }

    pub async fn upload_file_create_new(
        &self,
        local_path: &Path,
        remote_path: &str,
    ) -> Result<(), crate::ActivityError> {
        let file = tokio::fs::File::open(local_path)
            .await
            .map_err(|error| format!("failed to read local backup before upload: {error}"))?;
        let size = file
            .metadata()
            .await
            .map_err(|error| format!("failed to read local backup metadata: {error}"))?
            .len();
        if size > MAX_ARCHIVE_BYTES {
            return Err("local backup exceeds the WebDAV transfer size limit".into());
        }
        let start = tokio::time::Instant::now();
        let last_progress_ms = Arc::new(AtomicU64::new(0));
        let progress = Arc::clone(&last_progress_ms);
        let chunks = ReaderStream::with_capacity(file, 64 * 1024).inspect_ok(move |_| {
            progress.store(start.elapsed().as_millis() as u64, Ordering::Relaxed);
        });
        let send = self
            .request(Method::PUT, remote_path)
            .await?
            .timeout(TRANSFER_TIMEOUT)
            .header(reqwest::header::IF_NONE_MATCH, "*")
            .header("Content-Type", "application/zip")
            .header("Content-Length", size)
            .body(Body::wrap_stream(chunks))
            .send();
        tokio::pin!(send);
        let response = loop {
            let elapsed = Duration::from_millis(last_progress_ms.load(Ordering::Relaxed));
            let deadline = start + elapsed + self.transfer_idle_timeout;
            if tokio::time::Instant::now() >= deadline {
                return Err("WebDAV backup upload stalled".into());
            }
            if let Ok(result) = tokio::time::timeout_at(deadline, &mut send).await {
                break result
                    .map_err(|error| format!("failed to upload WebDAV backup: {error}"))?;
            }
        };
        let status = response.status();
        if status == StatusCode::PRECONDITION_FAILED {
            Err(crate::ActivityError::Conflict(
                "remote_name_conflict".into(),
            ))
        } else if status == StatusCode::CREATED {
            Ok(())
        } else {
            Err(format!("failed to confirm new WebDAV backup: HTTP {status}").into())
        }
    }

    pub async fn object_metadata(
        &self,
        remote_path: &str,
    ) -> Result<Option<WebDavObjectMetadata>, String> {
        let mut response = self
            .request(Method::HEAD, remote_path)
            .await?
            .send()
            .await
            .map_err(|error| format!("failed to inspect WebDAV object: {error}"))?;
        if matches!(
            response.status(),
            StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED
        ) {
            response = self
                .request(Method::GET, remote_path)
                .await?
                .header(reqwest::header::RANGE, "bytes=0-0")
                .send()
                .await
                .map_err(|error| format!("failed to inspect WebDAV object: {error}"))?;
        }
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(format!("failed to inspect WebDAV object: HTTP {status}"));
        }
        Ok(Some(response_metadata(&response)))
    }

    pub async fn delete_file(
        &self,
        remote_path: &str,
        expected_etag: Option<&str>,
    ) -> Result<bool, String> {
        let mut request = self.request(Method::DELETE, remote_path).await?;
        if let Some(etag) = expected_etag {
            request = request.header(reqwest::header::IF_MATCH, etag);
        }
        let response = request
            .send()
            .await
            .map_err(|error| format!("failed to delete WebDAV object: {error}"))?;
        match response.status() {
            StatusCode::NOT_FOUND => Ok(false),
            StatusCode::PRECONDITION_FAILED => Err("remote_object_conflict".to_string()),
            status if status.is_success() => Ok(true),
            status => Err(format!("failed to delete WebDAV object: HTTP {status}")),
        }
    }

    pub async fn download_file(&self, remote_path: &str, local_path: &Path) -> Result<(), String> {
        if local_path.file_name().is_none() || local_path.is_dir() {
            return Err("WebDAV download target must name a file".into());
        }
        let request = self
            .request(Method::GET, remote_path)
            .await?
            .timeout(TRANSFER_TIMEOUT)
            .send();
        let response = tokio::time::timeout(self.transfer_idle_timeout, request)
            .await
            .map_err(|_| "WebDAV backup download stalled before its response")?
            .map_err(|error| format!("failed to download WebDAV backup: {error}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("failed to download WebDAV backup: HTTP {status}"));
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_ARCHIVE_BYTES)
        {
            return Err("remote backup exceeds the WebDAV transfer size limit".to_string());
        }
        let parent = local_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| format!("failed to create backup download dir: {error}"))?;
        let (file, partial) = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| format!("failed to create downloaded backup: {error}"))?
            .into_parts();
        let mut file = tokio::fs::File::from_std(file);
        let mut received = 0_u64;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = tokio::time::timeout(self.transfer_idle_timeout, stream.next())
            .await
            .map_err(|_| "WebDAV backup download stalled")?
        {
            let chunk =
                chunk.map_err(|error| format!("failed to read WebDAV backup response: {error}"))?;
            received = received.saturating_add(chunk.len() as u64);
            if received > MAX_ARCHIVE_BYTES {
                return Err("remote backup exceeds the WebDAV transfer size limit".to_string());
            }
            file.write_all(&chunk)
                .await
                .map_err(|error| format!("failed to write downloaded backup: {error}"))?;
        }
        if received == 0 {
            return Err("remote backup is empty".into());
        }
        file.flush()
            .await
            .map_err(|error| format!("failed to flush downloaded backup: {error}"))?;
        file.sync_all()
            .await
            .map_err(|error| format!("failed to sync downloaded backup: {error}"))?;
        drop(file);
        partial
            .persist(local_path)
            .map_err(|error| format!("failed to publish downloaded backup: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        normalize_remote_dir, parse_base_url, WebDavClient, WebDavConfig, MAX_TEXT_RESPONSE_BYTES,
    };
    use std::path::PathBuf;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;
    use uuid::Uuid;

    async fn spawn_canned_server(
        responses: Vec<String>,
    ) -> (String, oneshot::Receiver<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (sender, receiver) = oneshot::channel();
        tokio::spawn(async move {
            let mut requests = Vec::new();
            for response in responses {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                let mut buffer = [0_u8; 4096];
                let header_end = loop {
                    let read = stream.read(&mut buffer).await.unwrap();
                    if read == 0 {
                        panic!("mock WebDAV request ended before its headers");
                    }
                    bytes.extend_from_slice(&buffer[..read]);
                    if let Some(position) = bytes.windows(4).position(|value| value == b"\r\n\r\n")
                    {
                        break position + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&bytes[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or_default();
                while bytes.len() < header_end + content_length {
                    let read = stream.read(&mut buffer).await.unwrap();
                    if read == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&buffer[..read]);
                }
                requests.push(String::from_utf8_lossy(&bytes).into_owned());
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            }
            let _ = sender.send(requests);
        });
        (format!("http://{address}/dav"), receiver)
    }

    fn client(url: String) -> WebDavClient {
        WebDavClient::new(
            &WebDavConfig {
                url,
                username: "alice".to_string(),
                remote_dir: "/Patina".to_string(),
            },
            "secret".to_string(),
        )
        .unwrap()
    }

    fn temp_file(contents: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "patina-webdav-test-{}.zip",
            Uuid::new_v4().simple()
        ));
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[tokio::test]
    async fn stalled_transfers_release_the_request_and_preserve_the_download() {
        use std::time::Duration;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = client(format!("http://{}", listener.local_addr().unwrap()));
        client.transfer_idle_timeout = Duration::from_millis(200);
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut connections = tokio::task::JoinSet::new();
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                connections.spawn(async move {
                    let mut reader = BufReader::new(socket);
                    let mut request = String::new();
                    reader.read_line(&mut request).await?;
                    loop {
                        let mut header = String::new();
                        if reader.read_line(&mut header).await? == 0 || header == "\r\n" {
                            break;
                        }
                    }
                    if request.starts_with("GET /partial.zip ") {
                        reader
                            .get_mut()
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial")
                            .await?;
                    } else if request.starts_with("GET /steady.zip ") {
                        reader
                            .get_mut()
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n")
                            .await?;
                        for byte in b"ready" {
                            reader.get_mut().write_u8(*byte).await?;
                            tokio::time::sleep(Duration::from_millis(70)).await;
                        }
                    }
                    tokio::io::copy(&mut reader, &mut tokio::io::sink()).await
                });
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("backup.zip");
        std::fs::write(&local, b"previous").unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            assert!(client
                .upload_file_create_new(&local, "/backup.zip")
                .await
                .unwrap_err()
                .to_string()
                .contains("stalled"));
            assert!(client
                .download_file("/backup.zip", &local)
                .await
                .unwrap_err()
                .contains("before its response"));
            assert_eq!(
                client
                    .download_file("/partial.zip", &local)
                    .await
                    .unwrap_err(),
                "WebDAV backup download stalled"
            );
        })
        .await
        .expect("a stalled remote must release the storage request");
        assert_eq!(std::fs::read(&local).unwrap(), b"previous");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        client.download_file("/steady.zip", &local).await.unwrap();
        assert_eq!(std::fs::read(&local).unwrap(), b"ready");
        server.abort();
    }

    #[tokio::test]
    async fn incomplete_and_oversized_downloads_preserve_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("recover.zip");
        std::fs::write(&target, b"previous").unwrap();
        let (url, _) = spawn_canned_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\ntruncated".into(),
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                super::MAX_ARCHIVE_BYTES + 1
            ),
            "HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nverified".into(),
        ])
        .await;
        let client = client(url);
        assert_eq!(
            client
                .download_file("/backup.zip", dir.path())
                .await
                .unwrap_err(),
            "WebDAV download target must name a file"
        );
        for _ in 0..3 {
            assert!(client.download_file("/backup.zip", &target).await.is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"previous");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        client.download_file("/backup.zip", &target).await.unwrap();
        assert_eq!(std::fs::read(target).unwrap(), b"verified");
    }

    #[tokio::test]
    #[ignore = "streams more than 512 MiB in each direction"]
    async fn large_webdav_transfer_preserves_all_archive_bytes() {
        use tokio::io::{AsyncBufReadExt, AsyncSeekExt, BufReader};
        const SIZE: u64 = 512 * 1024 * 1024 + 1;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = client(format!("http://{}", listener.local_addr().unwrap()));
        let server = tokio::spawn(async move {
            for method in ["PUT", "GET"] {
                let (stream, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                assert!(line.starts_with(method));
                loop {
                    line.clear();
                    assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                if method == "PUT" {
                    let count =
                        tokio::io::copy(&mut (&mut reader).take(SIZE - 1), &mut tokio::io::sink())
                            .await
                            .unwrap();
                    assert_eq!(count, SIZE - 1);
                    assert_eq!(reader.read_u8().await.unwrap(), 77);
                    reader.get_mut().write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
                } else {
                    let socket = reader.get_mut();
                    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
                    tokio::io::copy(&mut tokio::io::repeat(0).take(SIZE - 1), socket)
                        .await
                        .unwrap();
                    socket.write_u8(77).await.unwrap();
                }
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.zip");
        let mut file = tokio::fs::File::create(&source).await.unwrap();
        file.seek(std::io::SeekFrom::Start(SIZE - 1)).await.unwrap();
        file.write_u8(77).await.unwrap();
        file.flush().await.unwrap();
        drop(file);
        client
            .upload_file_create_new(&source, "/backup.zip")
            .await
            .unwrap();
        let downloaded = dir.path().join("download.zip");
        client
            .download_file("/backup.zip", &downloaded)
            .await
            .unwrap();
        server.await.unwrap();
        let mut file = tokio::fs::File::open(downloaded).await.unwrap();
        assert_eq!(file.metadata().await.unwrap().len(), SIZE);
        file.seek(std::io::SeekFrom::Start(SIZE - 1)).await.unwrap();
        assert_eq!(file.read_u8().await.unwrap(), 77);
    }

    fn collection_response(path: &str) -> String {
        let body = format!("<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>{path}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>");
        format!(
            "HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn missing_base_directory_is_created_before_patina() {
        let (url, captured) = spawn_canned_server(vec![
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            collection_response("/dav/"),
            "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        ])
        .await;
        client(format!("{url}/tt"))
            .ensure_dir("/Patina")
            .await
            .unwrap();
        let requests = captured.await.unwrap();
        assert!(requests[0].starts_with("PROPFIND /dav/tt/ "));
        assert!(requests[1].starts_with("PROPFIND /dav/ "));
        assert!(requests[2].starts_with("MKCOL /dav/tt/ "));
        assert!(requests[3].starts_with("MKCOL /dav/tt/Patina/ "));
    }

    #[tokio::test]
    async fn directory_conflict_is_not_connection_success() {
        let (url, _) = spawn_canned_server(vec![
            "HTTP/1.1 409 Conflict\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        ])
        .await;
        assert!(client(url).ping("/Patina").await.is_err());
    }

    #[test]
    fn normalize_remote_dir_applies_default_and_slashes() {
        assert_eq!(normalize_remote_dir("").unwrap(), "/Patina");
        assert_eq!(
            normalize_remote_dir("Patina/backups/").unwrap(),
            "/Patina/backups"
        );
    }

    #[test]
    fn encoded_base_paths_are_preserved_and_unsafe_segments_are_rejected() {
        let client = client("https://example.test/dav/%E5%B7%A5%E4%BD%9C%20files/".into());
        assert_eq!(
            client.remote_url("/Patina/100%.zip").unwrap().as_str(),
            "https://example.test/dav/%E5%B7%A5%E4%BD%9C%20files/Patina/100%25.zip"
        );
        for path in ["../other", "%2e%2e/other", "a%2fb", "a%5Cb", "a%00b"] {
            assert!(
                parse_base_url(&format!("https://example.test/dav/{path}")).is_err(),
                "{path}"
            );
        }
    }

    #[test]
    fn repeated_and_trailing_slashes_keep_the_existing_target() {
        for base in [
            "https://example.test/dav/tt",
            "https://example.test/dav/tt/",
            "https://example.test//dav///tt//",
        ] {
            assert_eq!(
                client(base.into())
                    .remote_url("/Patina/backup.zip")
                    .unwrap()
                    .as_str(),
                "https://example.test/dav/tt/Patina/backup.zip"
            );
        }
    }

    #[tokio::test]
    async fn directory_probe_rejects_non_dav_and_file_responses() {
        for response in [
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            collection_response("/unrelated/"),
            collection_response("/dav/").replace("<d:collection/>", "                "),
        ] {
            let (url, captured) = spawn_canned_server(vec![response]).await;
            assert!(client(url).ensure_dir("/Patina").await.is_err());
            assert_eq!(captured.await.unwrap().len(), 1);
        }
    }

    #[tokio::test]
    async fn existing_nested_target_does_not_require_parent_access() {
        let (url, captured) = spawn_canned_server(vec![
            collection_response("/dav/user/files/"),
            "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .into(),
            collection_response("/dav/user/files/Patina/"),
        ])
        .await;
        client(format!("{url}/user/files"))
            .ensure_dir("/Patina")
            .await
            .unwrap();
        let requests = captured.await.unwrap();
        assert_eq!(requests.len(), 3);
        assert!(requests.iter().all(|request| request
            .lines()
            .next()
            .unwrap()
            .contains("/dav/user/files/")));
    }

    #[tokio::test]
    async fn missing_multiple_parents_are_created_in_order() {
        let not_found =
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string();
        let created =
            "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string();
        let (url, captured) = spawn_canned_server(vec![
            not_found.clone(),
            not_found,
            collection_response("/dav/"),
            created.clone(),
            created.clone(),
            created,
        ])
        .await;
        client(format!("{url}/a/b"))
            .ensure_dir("/Patina")
            .await
            .unwrap();
        let requests = captured.await.unwrap();
        assert!(requests[3].starts_with("MKCOL /dav/a/ "));
        assert!(requests[4].starts_with("MKCOL /dav/a/b/ "));
        assert!(requests[5].starts_with("MKCOL /dav/a/b/Patina/ "));
    }

    #[test]
    fn normalize_remote_dir_rejects_unsafe_segments() {
        assert!(normalize_remote_dir("../zotero").is_err());
        assert!(normalize_remote_dir("Patina\\backups").is_err());
        assert!(normalize_remote_dir("Patina/\n/backups").is_err());
    }

    #[test]
    fn base_url_rejects_embedded_credentials_and_non_http_schemes() {
        assert!(parse_base_url("https://user:secret@example.com/dav").is_err());
        assert!(parse_base_url("file:///tmp/dav").is_err());
        assert!(parse_base_url("https://example.com/dav").is_ok());
    }

    #[test]
    fn base_url_requires_https_except_for_literal_loopback_hosts() {
        assert!(parse_base_url("http://example.com/dav").is_err());
        assert!(parse_base_url("http://localhost/dav").is_err());
        assert!(parse_base_url("http://127.0.0.1:8080/dav").is_ok());
        assert!(parse_base_url("http://127.42.0.9:8080/dav").is_ok());
        assert!(parse_base_url("http://[::1]:8080/dav").is_ok());
    }

    #[test]
    fn remote_url_rejects_untrusted_path_segments_at_the_http_boundary() {
        let client = client("https://example.com/dav".to_string());
        assert!(client.remote_url("/Patina/../outside.zip").is_err());
        assert!(client.remote_url("/Patina\\outside.zip").is_err());
        assert!(client.remote_url("/Patina/unsafe\n.zip").is_err());
        assert!(client.remote_url("Patina/missing-root.zip").is_err());
    }

    #[tokio::test]
    async fn create_new_upload_uses_precondition_and_never_overwrites() {
        let (url, captured) = spawn_canned_server(vec![
            "HTTP/1.1 412 Precondition Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
        ])
        .await;
        let file = temp_file(b"complete backup");
        let error = client(url)
            .upload_file_create_new(&file, "/Patina/automatic.zip")
            .await
            .unwrap_err();
        let requests = captured.await.unwrap();
        let _ = std::fs::remove_file(file);

        assert!(matches!(error, crate::ActivityError::Conflict(_)));
        let request = requests[0].to_ascii_lowercase();
        assert!(request.starts_with("put /dav/patina/automatic.zip "));
        assert!(request.contains("\r\nif-none-match: *\r\n"));
    }

    #[tokio::test]
    async fn index_write_uses_the_observed_etag() {
        let (url, captured) = spawn_canned_server(vec![
            "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
        ])
        .await;
        client(url)
            .write_text_conditionally(
                "/Patina/backup-index.json",
                "{\"version\":1}",
                Some("\"index-v2\""),
                false,
            )
            .await
            .unwrap();
        let request = captured.await.unwrap().remove(0).to_ascii_lowercase();
        assert!(request.contains("\r\nif-match: \"index-v2\"\r\n"));
        assert!(!request.contains("\r\nif-none-match:"));
    }

    #[tokio::test]
    async fn text_reads_stop_at_the_limit_without_content_length() {
        let oversized = "x".repeat(MAX_TEXT_RESPONSE_BYTES + 1);
        let (url, captured) = spawn_canned_server(vec![format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{oversized}"
        )])
        .await;
        let error = client(url)
            .read_text_snapshot("/Patina/backup-index.json")
            .await
            .unwrap_err();
        assert_eq!(error, "WebDAV text response exceeds the safe size limit");
        assert_eq!(captured.await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn metadata_and_delete_are_scoped_to_the_exact_object() {
        let (url, captured) = spawn_canned_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 42\r\nETag: \"object-v1\"\r\nConnection: close\r\n\r\n"
                .to_string(),
            "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
        ])
        .await;
        let client = client(url);
        let metadata = client
            .object_metadata("/Patina/owned.zip")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(metadata.size_bytes, Some(42));
        assert_eq!(metadata.etag.as_deref(), Some("\"object-v1\""));
        assert!(client
            .delete_file("/Patina/owned.zip", metadata.etag.as_deref())
            .await
            .unwrap());

        let requests = captured.await.unwrap();
        assert!(requests[0]
            .to_ascii_lowercase()
            .starts_with("head /dav/patina/owned.zip "));
        let delete = requests[1].to_ascii_lowercase();
        assert!(delete.starts_with("delete /dav/patina/owned.zip "));
        assert!(delete.contains("\r\nif-match: \"object-v1\"\r\n"));
    }

    #[tokio::test]
    async fn metadata_falls_back_to_a_bounded_get_when_head_is_unsupported() {
        let (url, captured) = spawn_canned_server(vec![
            "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 1\r\nContent-Range: bytes 0-0/42\r\nETag: \"object-v1\"\r\nConnection: close\r\n\r\nx"
                .to_string(),
        ])
        .await;
        let metadata = client(url)
            .object_metadata("/Patina/owned.zip")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(metadata.size_bytes, Some(42));
        assert_eq!(metadata.etag.as_deref(), Some("\"object-v1\""));

        let requests = captured.await.unwrap();
        assert!(requests[0]
            .to_ascii_lowercase()
            .starts_with("head /dav/patina/owned.zip "));
        let fallback = requests[1].to_ascii_lowercase();
        assert!(fallback.starts_with("get /dav/patina/owned.zip "));
        assert!(fallback.contains("\r\nrange: bytes=0-0\r\n"));
    }

    #[tokio::test]
    async fn redirect_responses_are_not_followed() {
        let (url, captured) = spawn_canned_server(vec![
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/credential-sink\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
        ])
        .await;
        let error = client(url)
            .write_text_conditionally("/Patina/backup-index.json", "{}", None, true)
            .await
            .unwrap_err();
        assert!(error.contains("HTTP 302"));
        assert_eq!(captured.await.unwrap().len(), 1);
    }
}
