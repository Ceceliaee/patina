use super::*;
use hyper_util::rt::TokioIo;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{timeout, Duration},
};

const SITE: &str = "https://site.example.org/assets/icon.png";

async fn read_headers(io: &mut (impl tokio::io::AsyncRead + Unpin)) -> String {
    let mut buf = Vec::new();
    while !buf.ends_with(b"\r\n\r\n") {
        assert!(buf.len() < 1024);
        buf.push(io.read_u8().await.unwrap());
    }
    String::from_utf8(buf).unwrap()
}

#[tokio::test]
async fn original_host_and_only_the_icon_path_reach_the_origin() {
    let (client, mut server) = tokio::io::duplex(1024);
    let request = icon_request(&Url::parse(SITE).unwrap()).unwrap();
    let origin = async {
        let headers = read_headers(&mut server).await.to_ascii_lowercase();
        assert!(headers.starts_with("get /assets/icon.png http/1.1\r\n"));
        assert!(headers.contains("\r\nhost: site.example.org\r\n"));
        for forbidden in ["authorization", "cookie", "referer", "proxy-"] {
            assert!(!headers.contains(forbidden));
        }
        server.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n1\r\nd\r\n0\r\n\r\n").await.unwrap();
    };
    let (bytes, ()) = timeout(Duration::from_secs(2), async {
        tokio::join!(exchange(TokioIo::new(client), request), origin)
    })
    .await
    .unwrap();
    assert_eq!(bytes.unwrap(), b"abcd");
}

#[tokio::test]
async fn proxy_failure_never_opens_a_direct_socket() {
    // Inject loopback stand-ins below the public-address guard. Neither
    // listener forwards traffic and the website name must never be resolved.
    for socks in [false, true] {
        let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = origin.local_addr().unwrap();
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let uri = format!("http://{}/", proxy.local_addr().unwrap())
            .parse()
            .unwrap();
        let route = if socks {
            Route::Socks5(uri)
        } else {
            Route::Tunnel(uri)
        };
        let reject = async {
            let (mut stream, _) = proxy.accept().await.unwrap();
            if socks {
                let mut hello = [0; 3];
                stream.read_exact(&mut hello).await.unwrap();
                assert_eq!(hello, [5, 1, 0]);
                stream.write_all(&[5, 0]).await.unwrap();
                let mut connect = [0; 10];
                stream.read_exact(&mut connect).await.unwrap();
                assert_eq!(connect[..8], [5, 1, 0, 1, 127, 0, 0, 1]);
                assert_eq!(connect[8..], address.port().to_be_bytes());
                stream
                    .write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0])
                    .await
                    .unwrap();
            } else {
                let headers = read_headers(&mut stream).await;
                assert!(headers.starts_with(&format!("CONNECT {address} HTTP/1.1\r\n")));
                assert!(!headers.contains("site.example.org") && !headers.contains("assets"));
                assert!(!headers.to_ascii_lowercase().contains("authorization"));
                stream
                    .write_all(
                        b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n",
                    )
                    .await
                    .unwrap();
            }
        };
        let url = Url::parse(SITE).unwrap();
        let addresses = [address];
        timeout(Duration::from_secs(2), async {
            tokio::select! {
                _ = origin.accept() => panic!("proxy failure triggered a direct connection"),
                (result, ()) = async { tokio::join!(fetch(&url, &addresses, route), reject) } => assert!(result.is_none()),
            }
        }).await.unwrap();
    }
}
