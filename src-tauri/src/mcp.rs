//! 对外 MCP（Model Context Protocol）服务。
//!
//! 两种模式：
//! - `--mcp`：stdio 模式，供 Claude Desktop / WorkBuddy 等客户端直接拉起；
//! - 设置页开启后：本地 HTTP Streamable（JSON-RPC 2.0）服务 `http://127.0.0.1:<port>/mcp`。
//!
//! 工具执行直接复用 `agent::call_tool`，与内置 Agent 共享同一套能力。

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

fn mcp_tools() -> Value {
    let list = crate::agent::tools();
    let arr = list.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    Value::Array(
        arr.iter()
            .map(|t| {
                let f = &t["function"];
                json!({
                    "name": f["name"],
                    "description": f["description"],
                    "inputSchema": f["parameters"],
                })
            })
            .collect(),
    )
}

/// 处理一条 JSON-RPC 请求，返回响应 JSON（通知类请求返回 None）
pub async fn handle_rpc(req: &Value) -> Option<Value> {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = crate::util::str_of(&req["method"]);
    let params = &req["params"];

    let result: Option<Value> = match method.as_str() {
        "initialize" => Some(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "fanqie-desktop", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Some(json!({})),
        "tools/list" => Some(json!({ "tools": mcp_tools() })),
        "tools/call" => {
            let name = crate::util::str_of(&params["name"]);
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let api = crate::api();
            let out = crate::agent::call_tool(api, &name, &args).await;
            let text = serde_json::to_string(&out).unwrap_or_else(|_| out.to_string());
            Some(json!({ "content": [{ "type": "text", "text": text }], "isError": false }))
        }
        "notifications/initialized" | "notifications/cancelled" => None,
        _ => Some(json!({ "error": { "code": -32601, "message": format!("未知方法：{method}") } })),
    };

    result.map(|r| json!({ "jsonrpc": "2.0", "id": id, "result": r }))
}

/// stdio 模式：每行一条 JSON-RPC 请求
pub fn run_stdio() {
    crate::startup();
    crate::applog!("MCP stdio 服务已启动");
    let rt = crate::runtime();
    rt.block_on(async {
        let stdin = tokio::io::stdin();
        let mut lines = BufReader::new(stdin).lines();
        let mut stdout = tokio::io::stdout();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim();
            if line.is_empty() { continue; }
            if let Ok(req) = serde_json::from_str::<Value>(line) {
                if let Some(resp) = handle_rpc(&req).await {
                    let s = serde_json::to_string(&resp).unwrap_or_default();
                    let _ = stdout.write_all(format!("{s}\n").as_bytes()).await;
                    let _ = stdout.flush().await;
                }
            }
        }
    });
}

/// 按设置页配置启动本地 HTTP MCP 服务（仅监听 127.0.0.1）
pub fn start_http_if_enabled() {
    let cfg = crate::settings::get();
    if !cfg["mcpEnabled"].as_bool().unwrap_or(false) {
        return;
    }
    let port = crate::util::str_of(&cfg["mcpPort"]).parse::<u16>().unwrap_or(3333);
    let _guard = crate::runtime().enter();
    let listener = match std::net::TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            crate::applog!("MCP HTTP 服务启动失败（端口 {port}）：{e}");
            return;
        }
    };
    listener.set_nonblocking(true).ok();
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            crate::applog!("MCP HTTP 运行时创建失败：{e}");
            return;
        }
    };
    crate::applog!("MCP HTTP 服务已启动：http://127.0.0.1:{port}/mcp");
    crate::spawn_bg(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            };
            crate::spawn_bg(async move {
                let _ = serve_http(&mut socket).await;
            });
        }
    });
}

async fn serve_http(socket: &mut tokio::net::TcpStream) -> Result<(), String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 1024 * 1024 {
            return Ok(());
        }
        let n = socket.read(&mut tmp).await.map_err(|e| e.to_string())?;
        if n == 0 { return Ok(()); }
        buf.extend_from_slice(&tmp[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let content_len = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten()
        })
        .unwrap_or(0);

    let mut body = buf[head_end..].to_vec();
    while body.len() < content_len {
        let n = socket.read(&mut tmp).await.map_err(|e| e.to_string())?;
        if n == 0 { break; }
        body.extend_from_slice(&tmp[..n]);
    }

    let (status, reason, resp_body) = if method == "POST" && path.starts_with("/mcp") {
        match serde_json::from_slice::<Value>(&body) {
            Ok(req) => {
                if let Some(resp) = handle_rpc(&req).await {
                    ("200 OK", "application/json", serde_json::to_vec(&resp).unwrap_or_default())
                } else {
                    ("202 Accepted", "application/json", b"{}".to_vec())
                }
            }
            Err(e) => (
                "400 Bad Request",
                "application/json",
                serde_json::to_vec(&json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } }))
                    .unwrap_or_default(),
            ),
        }
    } else if method == "GET" && path.starts_with("/mcp") {
        (
            "200 OK",
            "application/json",
            serde_json::to_vec(&json!({
                "name": "fanqie-desktop-mcp", "version": env!("CARGO_PKG_VERSION"),
                "endpoint": "/mcp", "transport": "streamable-http"
            }))
            .unwrap_or_default(),
        )
    } else {
        ("404 Not Found", "text/plain; charset=utf-8", b"not found".to_vec())
    };

    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {reason}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        resp_body.len()
    );
    socket.write_all(header.as_bytes()).await.map_err(|e| e.to_string())?;
    socket.write_all(&resp_body).await.map_err(|e| e.to_string())?;
    let _ = socket.shutdown().await;
    Ok(())
}
