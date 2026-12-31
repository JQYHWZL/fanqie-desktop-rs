//! 短剧本地播放代理。
//!
//! 原版用 WebView 自定义协议 `drama://` 给 <video> 喂解密后的 MP4，
//! Windows WebView2 对该协议的 Range / CORS 支持不稳定，表现就是弹幕在跑、画面永远不出来。
//! 这里改为在 127.0.0.1 的随机端口起一个标准 HTTP/1.1 服务：
//! <video> 拿到 `http://127.0.0.1:<port>/<videoId>/<definition>`，
//! 通过 Range 请求分段取流，Rust 侧复用 hongguo::serve 完成 CENC 密钥解密与分片输出。

use std::sync::OnceLock;

use tauri::http::Request;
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
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("绑定短剧播放代理失败：{e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let _ = PORT.set(port);
    let listener = TcpListener::from_std(listener).map_err(|e| e.to_string())?;

    tauri::async_runtime::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                continue;
            };
            tauri::async_runtime::spawn(async move {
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
        })
        .unwrap_or_default();

    let mut builder = Request::builder().method(method.as_str()).uri(path.as_str());
    if !range.is_empty() {
        builder = builder.header("range", range);
    }
    let req = builder.body(Vec::new()).map_err(|e| e.to_string())?;
    let res = crate::hongguo::serve(req).await;

    let status = res.status();
    let reason = status.canonical_reason().unwrap_or("OK");
    let mut out = format!("HTTP/1.1 {} {}\r\n", status.as_u16(), reason);
    for (k, v) in res.headers() {
        if let Ok(val) = v.to_str() {
            out.push_str(&format!("{}: {}\r\n", k.as_str(), val));
        }
    }
    if !out.to_lowercase().contains("access-control-allow-origin") {
        out.push_str("Access-Control-Allow-Origin: *\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    socket.write_all(out.as_bytes()).await.map_err(|e| e.to_string())?;
    if method != "HEAD" {
        socket.write_all(res.body()).await.map_err(|e| e.to_string())?;
    }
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
