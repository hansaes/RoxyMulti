//! 登录会话（标签页 + Cookie + 页面存储）的导出与注入。
//!
//! 全程走内核自己的调试协议：导出时由内核把 Cookie 解密后交给工具，导入时再由
//! 目标机器上的内核重新加密落盘。这样不受 Windows DPAPI 与 Chrome 127+ 的
//! App-Bound 加密限制——直接复制 Cookies 数据库到另一台机器是解不开的。

use crate::manager;
use crate::util::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

type WsStream = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// 单页存储一次最多带多少字符，避免个别站点撑爆导出文件
const STORAGE_LIMIT: usize = 1_000_000;

// ---------- 极简 CDP 客户端 ----------

/// 一条调试 WebSocket 上连续发命令，按 id 匹配自己的响应
pub struct Cdp {
    sock: WsStream,
    id: i64,
}

impl Cdp {
    pub async fn connect(ws: &str) -> R<Self> {
        let (sock, _) = tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(ws))
            .await
            .map_err(|_| "调试通道连接超时".to_string())?
            .map_err(|e| format!("调试通道连接失败：{e}"))?;
        Ok(Self { sock, id: 0 })
    }

    pub async fn call(&mut self, method: &str, params: Value) -> R<Value> {
        self.id += 1;
        let id = self.id;
        let msg = json!({ "id": id, "method": method, "params": params }).to_string();
        let fut = async {
            self.sock
                .send(tokio_tungstenite::tungstenite::Message::text(msg))
                .await
                .map_err(|e| e.to_string())?;
            while let Some(frame) = self.sock.next().await {
                let frame = frame.map_err(|e| e.to_string())?;
                let Ok(text) = frame.to_text() else { continue };
                let Ok(Value::Object(m)) = serde_json::from_str::<Value>(text) else { continue };
                if m.get("id").and_then(|v| v.as_i64()) != Some(id) {
                    continue;
                }
                if let Some(err) = m.get("error") {
                    return Err(sv(err, "message"));
                }
                return Ok(m.get("result").cloned().unwrap_or(Value::Null));
            }
            Err(format!("调试通道在 {method} 期间关闭"))
        };
        tokio::time::timeout(Duration::from_secs(15), fut)
            .await
            .map_err(|_| format!("{method} 超时"))?
    }
}

async fn browser_ws(port: u16) -> R<String> {
    let body = manager::devtools_http(port, "GET", "/json/version").await?;
    let info: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let ws = sv(&info, "webSocketDebuggerUrl");
    if ws.is_empty() {
        return Err("调试接口没有提供 WebSocket 地址".into());
    }
    Ok(ws)
}

// ---------- 导出 ----------

/// 窗口没在运行就没有可导出的会话，返回 None
pub async fn collect(id: &str) -> R<Option<Value>> {
    let Some(port) = manager::debug_port(id) else { return Ok(None) };
    Ok(Some(collect_port(port).await?))
}

/// 读当前内核里的标签页、Cookie 与页面存储
pub async fn collect_port(port: u16) -> R<Value> {
    let body = manager::devtools_http(port, "GET", "/json/list").await?;
    let targets: Vec<Value> = serde_json::from_str(&body).map_err(|e| e.to_string())?;

    let mut warnings: Vec<String> = vec![];
    let mut tabs: Vec<Value> = vec![];
    for t in targets.iter().filter(|t| sv(t, "type") == "page") {
        let Some(url) = manager::sanitize_tab_url(&sv(t, "url")) else { continue };
        let mut tab = json!({ "url": url, "title": sv(t, "title") });
        if url != "about:blank" {
            if let Some(ws) = t.get("webSocketDebuggerUrl").and_then(|v| v.as_str()).filter(|w| !w.is_empty()) {
                match dump_storage(ws).await {
                    Ok(Some(storage)) => tab["storage"] = storage,
                    Ok(None) => warnings.push(format!("{url} 的页面存储过大，已跳过")),
                    Err(e) => warnings.push(format!("{url} 的页面存储读取失败：{e}")),
                }
            }
        }
        tabs.push(tab);
    }

    let cookies = match all_cookies(port).await {
        Ok(list) => list,
        Err(e) => {
            warnings.push(format!("Cookie 读取失败：{e}"));
            vec![]
        }
    };

    Ok(json!({
        "exportedAt": now_ms(),
        "tabs": tabs,
        "cookies": cookies,
        "warnings": warnings,
    }))
}

async fn all_cookies(port: u16) -> R<Vec<Value>> {
    let ws = browser_ws(port).await?;
    let mut cdp = Cdp::connect(&ws).await?;
    let r = cdp.call("Storage.getCookies", json!({})).await?;
    Ok(r.get("cookies").and_then(|c| c.as_array()).cloned().unwrap_or_default())
}

/// 页面里的 localStorage / sessionStorage，键值都转成字符串
const DUMP_JS: &str = "(() => {
  const dump = (s) => {
    const o = {};
    try { for (let i = 0; i < s.length; i++) { const k = s.key(i); if (k !== null) o[k] = s.getItem(k) ?? ''; } } catch (e) {}
    return o;
  };
  try { return JSON.stringify({ local: dump(localStorage), session: dump(sessionStorage) }); } catch (e) { return '{}'; }
})()";

async fn dump_storage(ws: &str) -> R<Option<Value>> {
    let mut cdp = Cdp::connect(ws).await?;
    let r = cdp.call(
        "Runtime.evaluate",
        json!({ "expression": DUMP_JS, "returnByValue": true, "awaitPromise": true, "silent": true }),
    )
    .await?;
    let text = sv(&r["result"], "value");
    if text.len() > STORAGE_LIMIT {
        return Ok(None);
    }
    // 页面还没加载完或拿不到存储时按空处理
    Ok(Some(serde_json::from_str(&text).unwrap_or_else(|_| json!({ "local": {}, "session": {} }))))
}

// ---------- 导入 ----------

fn pending_file(id: &str) -> PathBuf {
    manager::profile_dir(id).join("session.json")
}

/// 导入时把会话包暂存到新窗口的数据目录，首次启动由内核写入 Cookie 并复原标签页
pub fn write_pending(id: &str, sess: &Value) -> R<()> {
    let dir = manager::profile_dir(id);
    std::fs::create_dir_all(&dir).map_err(|e| format!("准备窗口目录失败：{e}"))?;
    manager::write_json_atomic(&pending_file(id), sess)
}

pub fn read_pending(id: &str) -> Option<Value> {
    std::fs::read_to_string(pending_file(id))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
}

pub fn clear_pending(id: &str) {
    let _ = std::fs::remove_file(pending_file(id));
}

/// 把会话写进已启动的内核：先落地 Cookie，再按顺序重建标签页并预置页面存储
pub async fn apply(port: u16, sess: &Value) -> R<Value> {
    let mut warnings: Vec<String> = vec![];

    let cookies = sess.get("cookies").and_then(|c| c.as_array()).cloned().unwrap_or_default();
    let mut cookie_failed = 0usize;
    if !cookies.is_empty() {
        let ws = browser_ws(port).await?;
        let mut cdp = Cdp::connect(&ws).await?;
        for chunk in cookies.chunks(40) {
            let batch: Vec<Value> = chunk.iter().map(cookie_param).collect();
            if cdp.call("Storage.setCookies", json!({ "cookies": batch })).await.is_err() {
                // 整批被拒时逐个再试，个别坏 Cookie 不至于挡住其余登录态
                for one in &batch {
                    if cdp.call("Storage.setCookies", json!({ "cookies": [one] })).await.is_err() {
                        cookie_failed += 1;
                    }
                }
            }
        }
    }

    // 启动时开的是空白页，先记下这些 target，稍后关掉（新建标签页 id 不同，不会被误关）
    let stale = blank_targets(port).await.unwrap_or_default();

    let tabs = sess.get("tabs").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let mut opened = 0usize;
    for tab in &tabs {
        let url = sv(tab, "url");
        if url.is_empty() || url == "about:blank" {
            continue;
        }
        match open_tab(port, &url, tab.get("storage")).await {
            Ok(()) => opened += 1,
            Err(e) => warnings.push(format!("打开 {url} 失败：{e}")),
        }
    }

    if opened > 0 {
        for id in stale {
            let _ = manager::devtools_http(port, "GET", &format!("/json/close/{id}")).await;
        }
    }

    Ok(json!({
        "ok": true,
        "tabs": opened,
        "cookies": cookies.len().saturating_sub(cookie_failed),
        "cookiesFailed": cookie_failed,
        "warnings": warnings,
    }))
}

async fn blank_targets(port: u16) -> R<Vec<String>> {
    let body = manager::devtools_http(port, "GET", "/json/list").await?;
    let targets: Vec<Value> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(targets
        .iter()
        .filter(|t| sv(t, "type") == "page" && sv(t, "url") == "about:blank")
        .map(|t| sv(t, "id"))
        .filter(|id| !id.is_empty())
        .collect())
}

/// 新建空白标签 → 挂上「文档开始前写入存储」的脚本 → 导航到目标地址，
/// 这样页面自身的脚本运行时 localStorage 已经是导出时的内容
async fn open_tab(port: u16, url: &str, storage: Option<&Value>) -> R<()> {
    let created: Value =
        serde_json::from_str(&manager::devtools_http(port, "PUT", "/json/new?about:blank").await?)
            .map_err(|e| e.to_string())?;
    let ws = sv(&created, "webSocketDebuggerUrl");
    if ws.is_empty() {
        return Err("新建标签页失败".into());
    }
    let mut cdp = Cdp::connect(&ws).await?;
    if let Some(source) = seed_script(storage) {
        // 内核在未 enable Page 域时，新文档脚本会注册成功但不执行
        cdp.call("Page.enable", json!({})).await?;
        cdp.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": source })).await?;
    }
    cdp.call("Page.navigate", json!({ "url": url })).await?;
    Ok(())
}

fn seed_script(storage: Option<&Value>) -> Option<String> {
    let st = storage?;
    let local = st.get("local").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
    let session = st.get("session").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
    let empty = |v: &Value| v.as_object().map_or(true, |o| o.is_empty());
    if empty(&local) && empty(&session) {
        return None;
    }
    let data = serde_json::to_string(&json!({ "local": local, "session": session })).ok()?;
    Some(format!(
        "(() => {{\n  const d = {data};\n  try {{ for (const [k, v] of Object.entries(d.local || {{}})) localStorage.setItem(k, v); }} catch (e) {{}}\n  try {{ for (const [k, v] of Object.entries(d.session || {{}})) sessionStorage.setItem(k, v); }} catch (e) {{}}\n}})();"
    ))
}

/// 只挑内核能稳定接受的字段，其余（size/session/priority/partitionKey 等）丢弃
fn cookie_param(c: &Value) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("name".into(), Value::from(sv(c, "name")));
    m.insert("value".into(), Value::from(sv(c, "value")));
    let domain = sv(c, "domain");
    if !domain.is_empty() {
        m.insert("domain".into(), Value::from(domain));
    }
    let path = sv(c, "path");
    m.insert("path".into(), Value::from(if path.is_empty() { "/".to_string() } else { path }));
    m.insert("secure".into(), Value::Bool(truthy(c.get("secure"))));
    m.insert("httpOnly".into(), Value::Bool(truthy(c.get("httpOnly"))));
    let same_site = sv(c, "sameSite");
    if !same_site.is_empty() {
        m.insert("sameSite".into(), Value::from(same_site));
    }
    // -1 表示会话 Cookie，不写有效期
    if let Some(exp) = c.get("expires").and_then(|v| v.as_f64()).filter(|e| *e > 0.0) {
        m.insert("expires".into(), Value::from(exp));
    }
    Value::Object(m)
}
