//! 用 Xray 内核承载 vless/vmess/trojan/ss 分享链接：
//! 本地开一个 HTTP 入口给浏览器，链上每一跳是一个 outbound，用 sockopt.dialerProxy 串成链式代理。

use crate::proxychain::Hop;
use crate::util::{as_f64, as_string, hide_window, safe_decode, truthy, R};
use base64::engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig};
use base64::{alphabet, Engine};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SCHEMES: [&str; 4] = ["vless", "vmess", "trojan", "ss"];

fn scheme_of(s: &str) -> Option<String> {
    let i = s.find("://")?;
    let sc = &s[..i];
    if sc.is_empty() || !sc.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    Some(sc.to_ascii_lowercase())
}

pub fn is_share_link(s: &str) -> bool {
    scheme_of(s.trim()).map(|x| SCHEMES.contains(&x.as_str())).unwrap_or(false)
}

// ---------- 可执行文件 ----------
static CACHED_EXE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn find_xray() -> Option<PathBuf> {
    let mut cache = CACHED_EXE.lock().unwrap();
    if let Some(p) = cache.as_ref() {
        if p.exists() {
            return Some(p.clone());
        }
    }
    let mut candidates: Vec<PathBuf> = vec![];
    if let Some(p) = std::env::var_os("ROXY_XRAY") {
        candidates.push(PathBuf::from(p));
    }
    for root in crate::manager::resource_roots() {
        candidates.push(root.join("bin").join("xray").join("xray.exe"));
    }
    let found = candidates.into_iter().find(|p| p.exists()).or_else(|| {
        // 退而求其次：用正在运行的 xray（v2rayN 等客户端自带）
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-Command", "(Get-Process xray -ErrorAction SilentlyContinue | Select-Object -First 1).Path"]);
        hide_window(&mut cmd);
        let out = cmd.output().ok()?;
        let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        (!p.as_os_str().is_empty() && p.exists()).then_some(p)
    });
    *cache = found.clone();
    found
}

// ---------- 分享链接解析 ----------
fn b64decode(s: &str) -> R<String> {
    let t: String = s
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    let eng = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let bytes = eng.decode(t.trim_end_matches('=')).map_err(|e| format!("base64 解码失败：{e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub struct Link {
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub name: String,
    pub outbound: Value,
}

type Q = HashMap<String, String>;

/// 取非空参数（等价 JS 的 q.get(k) || ...）
fn qget(q: &Q, k: &str) -> Option<String> {
    q.get(k).filter(|v| !v.is_empty()).cloned()
}
fn qraw<'a>(q: &'a Q, k: &str) -> &'a str {
    q.get(k).map(|s| s.as_str()).unwrap_or("")
}

fn query_map(url: &url::Url) -> Q {
    let mut q = Q::new();
    for (k, v) in url.query_pairs() {
        q.entry(k.into_owned()).or_insert_with(|| v.into_owned());
    }
    q
}

// Shadowrocket exports base64(encryption:id@host:port) before the query string.
fn legacy_vless_authority(raw: &str) -> R<Option<(String, String)>> {
    let body = &raw["vless://".len()..];
    let (authority, suffix) = body.split_at(body.find(['?', '#']).unwrap_or(body.len()));
    if authority.contains('@') {
        return Ok(None);
    }
    let invalid = "VLESS 链接中的节点地址格式不正确";
    let decoded = b64decode(&safe_decode(authority)).map_err(|_| invalid)?;
    let (encryption, address) = decoded.split_once(':').ok_or(invalid)?;
    if encryption.is_empty() || !address.contains('@') || address.contains(['/', '?', '#']) {
        return Err(invalid.into());
    }
    Ok(Some((format!("vless://{address}{suffix}"), encryption.to_string())))
}

pub fn parse_link(raw: &str) -> R<Link> {
    let raw = raw.trim();
    let scheme = scheme_of(raw).ok_or("链接格式不正确")?;
    if scheme == "vmess" {
        return parse_vmess(raw);
    }
    if scheme == "ss" {
        return parse_ss(raw);
    }
    let legacy = if scheme == "vless" { legacy_vless_authority(raw)? } else { None };
    let url = url::Url::parse(legacy.as_ref().map_or(raw, |(url, _)| url.as_str()))
        .map_err(|e| format!("链接格式不正确：{e}"))?;
    let mut q = query_map(&url);
    if let Some((_, encryption)) = legacy.as_ref() {
        q.entry("encryption".into()).or_insert_with(|| encryption.clone());
        let security = if qget(&q, "pbk").is_some() {
            "reality"
        } else if qraw(&q, "tls") == "1" {
            "tls"
        } else {
            "none"
        };
        q.entry("security".into()).or_insert_with(|| security.into());
        if qraw(&q, "xtls") == "2" {
            q.entry("flow".into()).or_insert_with(|| "xtls-rprx-vision".into());
        }
        if let Some(fp) = qget(&q, "fingerprint") {
            q.entry("fp".into()).or_insert(fp);
        }
    }
    let host = url.host_str().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_string();
    let port = url.port().unwrap_or(443);
    let name = url.fragment().filter(|s| !s.is_empty()).map(safe_decode)
        .or_else(|| legacy.as_ref().and_then(|_| qget(&q, "remarks")))
        .unwrap_or_else(|| format!("{host}:{port}"));
    let secret = safe_decode(url.username());
    if scheme == "vless" && (secret.is_empty() || host.is_empty()) {
        return Err("VLESS 链接缺少用户 ID 或服务器地址".into());
    }
    let mut stream = stream_from_params(&q, &host);
    let outbound = match scheme.as_str() {
        "vless" => json!({
            "protocol": "vless",
            "settings": { "vnext": [{ "address": host, "port": port, "users": [{
                "id": secret,
                "encryption": qget(&q, "encryption").unwrap_or_else(|| "none".into()),
                "flow": qget(&q, "flow").unwrap_or_default()
            }] }] },
            "streamSettings": stream
        }),
        "trojan" => {
            if qget(&q, "security").is_none() {
                stream["security"] = Value::from("tls");
            }
            if stream["security"] == "tls" && stream.get("tlsSettings").is_none() {
                stream["tlsSettings"] = json!({ "serverName": qget(&q, "sni").unwrap_or_else(|| host.clone()) });
            }
            json!({
                "protocol": "trojan",
                "settings": { "servers": [{ "address": host, "port": port, "password": secret }] },
                "streamSettings": stream
            })
        }
        _ => return Err(format!("不支持的协议 {scheme}")),
    };
    Ok(Link { protocol: scheme, host, port, name, outbound })
}

fn stream_from_params(q: &Q, host: &str) -> Value {
    let network = qget(q, "type").unwrap_or_else(|| "tcp".into());
    let security = qget(q, "security").unwrap_or_else(|| "none".into());
    let mut s = Map::new();
    s.insert("network".into(), Value::from(network.clone()));
    s.insert("security".into(), Value::from(security.clone()));
    let sni = qget(q, "sni").or_else(|| qget(q, "peer")).unwrap_or_default();
    let fp = qget(q, "fp").unwrap_or_default();
    if security == "tls" {
        let mut t = Map::new();
        t.insert("serverName".into(), Value::from(if sni.is_empty() { host.to_string() } else { sni.clone() }));
        if !fp.is_empty() {
            t.insert("fingerprint".into(), Value::from(fp.clone()));
        }
        if let Some(a) = qget(q, "alpn") {
            t.insert("alpn".into(), Value::from(a.split(',').map(String::from).collect::<Vec<_>>()));
        }
        t.insert("allowInsecure".into(), Value::from(qraw(q, "allowInsecure") == "1" || qraw(q, "insecure") == "1"));
        s.insert("tlsSettings".into(), Value::Object(t));
    } else if security == "reality" {
        s.insert(
            "realitySettings".into(),
            json!({
                "serverName": sni,
                "fingerprint": if fp.is_empty() { "chrome".to_string() } else { fp.clone() },
                "publicKey": qget(q, "pbk").unwrap_or_default(),
                "shortId": qget(q, "sid").unwrap_or_default(),
                "spiderX": qget(q, "spx").unwrap_or_default()
            }),
        );
    }
    let p = qget(q, "path").unwrap_or_else(|| "/".into());
    let h = qget(q, "host").unwrap_or_default();
    match network.as_str() {
        "ws" => {
            s.insert("wsSettings".into(), json!({ "path": p, "host": h }));
        }
        "grpc" => {
            s.insert(
                "grpcSettings".into(),
                json!({
                    "serviceName": qget(q, "serviceName").unwrap_or_default(),
                    "multiMode": qraw(q, "mode") == "multi",
                    "authority": qget(q, "authority").unwrap_or_default()
                }),
            );
        }
        "httpupgrade" => {
            s.insert("httpupgradeSettings".into(), json!({ "path": p, "host": h }));
        }
        "xhttp" | "splithttp" => {
            s.insert("network".into(), Value::from("xhttp"));
            s.insert("xhttpSettings".into(), json!({ "path": p, "host": h, "mode": qget(q, "mode").unwrap_or_else(|| "auto".into()) }));
        }
        "kcp" => {
            s.insert(
                "kcpSettings".into(),
                json!({ "header": { "type": qget(q, "headerType").unwrap_or_else(|| "none".into()) }, "seed": qget(q, "seed").unwrap_or_default() }),
            );
        }
        "tcp" if qraw(q, "headerType") == "http" => {
            let headers = if h.is_empty() { json!({}) } else { json!({ "Host": [h] }) };
            s.insert("tcpSettings".into(), json!({ "header": { "type": "http", "request": { "path": [p], "headers": headers } } }));
        }
        _ => {}
    }
    Value::Object(s)
}

fn parse_vmess(raw: &str) -> R<Link> {
    let body = raw["vmess://".len()..].split('#').next().unwrap_or("");
    let j: Value = serde_json::from_str(&b64decode(body)?).map_err(|e| format!("vmess 链接格式不正确：{e}"))?;
    let js = |k: &str| -> Option<String> { truthy(j.get(k)).then(|| as_string(j.get(k))).filter(|s| !s.is_empty()) };
    let mut q = Q::new();
    q.insert("type".into(), js("net").unwrap_or_else(|| "tcp".into()));
    for (src, dst) in [("tls", "security"), ("sni", "sni"), ("fp", "fp"), ("alpn", "alpn"), ("path", "path"), ("host", "host"), ("type", "headerType")] {
        if let Some(v) = js(src) {
            q.insert(dst.into(), v);
        }
    }
    if js("net").as_deref() == Some("grpc") {
        if let Some(p) = js("path") {
            q.insert("serviceName".into(), p);
        }
    }
    let add = as_string(j.get("add"));
    let port = as_f64(j.get("port")).unwrap_or(0.0) as u16;
    let aid = if truthy(j.get("aid")) { as_f64(j.get("aid")).unwrap_or(0.0) as i64 } else { 0 };
    Ok(Link {
        protocol: "vmess".into(),
        host: add.clone(),
        port,
        name: js("ps").unwrap_or_else(|| format!("{add}:{port}")),
        outbound: json!({
            "protocol": "vmess",
            "settings": { "vnext": [{ "address": add, "port": port, "users": [{
                "id": as_string(j.get("id")),
                "alterId": aid,
                "security": js("scy").unwrap_or_else(|| "auto".into())
            }] }] },
            "streamSettings": stream_from_params(&q, &add)
        }),
    })
}

fn split_host_port(hp: &str) -> Option<(String, u16)> {
    let (h, p) = hp.rsplit_once(':')?;
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let host = h.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(']') {
        return None;
    }
    Some((host.to_string(), p.parse().ok()?))
}

fn parse_ss(raw: &str) -> R<Link> {
    // ss://base64(method:pass)@host:port#name 或 ss://base64(method:pass@host:port)#name
    let mut body = raw["ss://".len()..].to_string();
    let mut name = String::new();
    if let Some(i) = body.find('#') {
        name = safe_decode(&body[i + 1..]);
        body.truncate(i);
    }
    let body = body.split('?').next().unwrap_or("").trim_end_matches('/').to_string();
    let (userinfo, hostport) = if let Some(at) = body.rfind('@') {
        let mut ui = safe_decode(&body[..at]);
        if !ui.contains(':') {
            ui = b64decode(&ui)?;
        }
        (ui, body[at + 1..].to_string())
    } else {
        let dec = b64decode(&body)?;
        let at = dec.rfind('@').ok_or("ss 链接格式不正确")?;
        (dec[..at].to_string(), dec[at + 1..].to_string())
    };
    let c = userinfo.find(':').ok_or("ss 链接格式不正确")?;
    let (host, port) = split_host_port(&hostport).ok_or("ss 链接格式不正确")?;
    Ok(Link {
        protocol: "ss".into(),
        host: host.clone(),
        port,
        name: if name.is_empty() { format!("{host}:{port}") } else { name },
        outbound: json!({
            "protocol": "shadowsocks",
            "settings": { "servers": [{ "address": host, "port": port, "method": &userinfo[..c], "password": &userinfo[c + 1..] }] }
        }),
    })
}

// ---------- 配置与进程 ----------
fn hop_outbound(hop: &Hop) -> R<Value> {
    if hop.kind == "xray" {
        return Ok(parse_link(&hop.link)?.outbound);
    }
    let mut server = json!({ "address": hop.host, "port": hop.port });
    if !hop.username.is_empty() || !hop.password.is_empty() {
        server["users"] = json!([{ "user": hop.username, "pass": hop.password }]);
    }
    Ok(json!({
        "protocol": if hop.kind == "socks5" { "socks" } else { "http" },
        "settings": { "servers": [server] }
    }))
}

pub fn build_config(hops: &[Hop], port: u16) -> R<Value> {
    let mut outs = Vec::new();
    for (i, hop) in hops.iter().enumerate() {
        let mut ob = hop_outbound(hop)?;
        ob["tag"] = Value::from(format!("hop{i}"));
        // 后一跳经由前一跳拨号，形成 前置 -> ... -> 目标 的链
        if i > 0 {
            let mut ss = ob.get("streamSettings").cloned().unwrap_or_else(|| json!({}));
            ss["sockopt"] = json!({ "dialerProxy": format!("hop{}", i - 1) });
            ob["streamSettings"] = ss;
        }
        outs.push(ob);
    }
    let last = format!("hop{}", hops.len().saturating_sub(1));
    outs.reverse();
    outs.push(json!({ "tag": "direct", "protocol": "freedom" }));
    Ok(json!({
        "log": { "loglevel": "warning" },
        "inbounds": [{ "tag": "in", "listen": "127.0.0.1", "port": port, "protocol": "http", "settings": {} }],
        "outbounds": outs,
        "routing": { "rules": [{ "type": "field", "inboundTag": ["in"], "outboundTag": last }] }
    }))
}

pub fn free_port() -> R<u16> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port())
}

pub struct XrayProc {
    pub port: u16,
    pub pid: u32,
    child: Mutex<Option<Child>>,
    log: Arc<Mutex<String>>,
}

impl XrayProc {
    pub fn close(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn exited(&self) -> bool {
        match self.child.lock().unwrap().as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(Some(_))),
            None => true,
        }
    }

    /// 把 Xray 日志里的典型错误翻译成可操作的提示
    pub fn diagnose(&self) -> String {
        let log = self.log.lock().unwrap().clone();
        if log.contains("REALITY: received real certificate") {
            return "REALITY 握手被改道：前置代理开启了流量嗅探（如 v2rayN 的 sniffing），把连接按伪装域名转给了真实网站。请在前置代理里关闭嗅探，或该节点不使用前置代理".into();
        }
        if log.contains("REALITY: processed invalid connection") {
            return "REALITY 认证失败：请检查 pbk / sid / sni 是否与服务端一致".into();
        }
        let lower = log.to_lowercase();
        if lower.contains("invalid user") || lower.contains("not a valid uuid") {
            return "节点拒绝了该用户 ID，请检查链接是否过期".into();
        }
        for line in log.lines() {
            if let Some(i) = line.find("[Error]") {
                if let Some(j) = line[i..].find("> ") {
                    return line[i + j + 2..].to_string();
                }
            }
        }
        String::new()
    }

    fn startup_error(&self) -> String {
        let log = self.log.lock().unwrap().clone();
        let lower = log.to_ascii_lowercase();
        let hit = ["failed", "error", "invalid"].iter().filter_map(|k| lower.find(k)).min();
        if let Some(i) = hit {
            return log[i..].lines().next().unwrap_or("").to_string();
        }
        log.trim().lines().last().filter(|s| !s.is_empty()).unwrap_or("未知错误").to_string()
    }
}

impl Drop for XrayProc {
    fn drop(&mut self) {
        self.close();
    }
}

fn keep_tail(s: &mut String, max: usize) {
    if s.len() > max {
        let mut cut = s.len() - max;
        while !s.is_char_boundary(cut) {
            cut += 1;
        }
        s.drain(..cut);
    }
}

fn collect<Rd: Read + Send + 'static>(mut r: Rd, log: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut l = log.lock().unwrap();
            l.push_str(&String::from_utf8_lossy(&buf[..n]));
            keep_tail(&mut l, 4000);
        }
    });
}

/// 为代理链启动一个 Xray 实例；port 为 0 自动分配（工具重启后恢复原端口时传固定值）
pub async fn start(hops: &[Hop], port: u16) -> R<XrayProc> {
    let exe = find_xray().ok_or("未找到 Xray 内核：请把 xray.exe 放到 RoxyMulti\\bin\\xray\\ 目录，或保持 v2rayN 运行")?;
    let listen = if port > 0 { port } else { free_port()? };
    let config = build_config(hops, listen)?;
    let mut cmd = Command::new(exe);
    cmd.args(["run", "-config", "stdin:"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("Xray 启动失败：{e}"))?;
    // Xray 的日志写在 stdout，启动错误写在 stderr，统一收集最近一段
    let log = Arc::new(Mutex::new(String::new()));
    if let Some(o) = child.stdout.take() {
        collect(o, log.clone());
    }
    if let Some(e) = child.stderr.take() {
        collect(e, log.clone());
    }
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.to_string().as_bytes());
    }
    let x = XrayProc { port: listen, pid: child.id(), child: Mutex::new(Some(child)), log };
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if x.exited() {
            break;
        }
        if tokio::net::TcpStream::connect(("127.0.0.1", listen)).await.is_ok() {
            return Ok(x);
        }
        if Instant::now() > deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    // 给日志线程一点时间把错误输出读完
    tokio::time::sleep(Duration::from_millis(100)).await;
    x.close();
    Err(format!("Xray 启动失败：{}", x.startup_error()))
}
