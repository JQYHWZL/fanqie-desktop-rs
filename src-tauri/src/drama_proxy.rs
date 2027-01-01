//! 短剧本地解密代理。
//!
//! 在 127.0.0.1 的随机端口起一个极简 HTTP/1.1 服务，按 Range 请求分段回源并完成
//! CENC 解密，输出标准 MP4 字节流。Windows 原生 Media Foundation 播放器直接读取
//! `http://127.0.0.1:<port>/<videoId>/<definition>`，全程不经过 WebView2。

use std::sync::OnceLock;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static PORT: OnceLock<u16> = OnceLock::new();

pub fn port() -> u16 {
    *PORT.get().unwrap_or(&0)
}

pub fn base_url() -> String {
    format!("http://127.0.0.1:{}", port())
}

/// 启动本地代理（仅监听回环地址），返回端口号
pub fn start() -> Result<u16, String> {
    let _guard = crate::runtime().enter();
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("绑定短剧播放代理失败：{e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let _ = PORT.set(port);
    let listener = TcpListener::from_std(listener).map_err(|e| e.to_string())?;

    crate::spawn_bg(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                continue;
            };
            crate::spawn_bg(async move {
                let _ = handle(socket).await;
            });
        }
    });
    Ok(port)
}

async fn handle(mut socket: TcpStream) -> Result<(), String> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 16 * 1024 {
            return Ok(());
        }
        let n = socket.read(&mut tmp).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let range = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("range").then(|| v.trim().to_string())
        });

    let res = crate::hongguo::serve(crate::hongguo::ProxyRequest { method, path, range }).await;

    let mut out = format!(
        "HTTP/1.1 {} {}\r\n",
        res.status,
        crate::hongguo::status_reason(res.status)
    );
    for (k, v) in &res.headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("Connection: close\r\n\r\n");
    socket.write_all(out.as_bytes()).await.map_err(|e| e.to_string())?;
    socket.write_all(&res.body).await.map_err(|e| e.to_string())?;
    let _ = socket.shutdown().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 地址格式() {
        assert!(base_url().starts_with("http://127.0.0.1:"));
    }
}
