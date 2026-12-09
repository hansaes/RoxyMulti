//! 链式代理本地中转：内核只认单个代理，这里在 127.0.0.1 上开一个 HTTP 代理，
//! 再依次穿过 前置代理 -> 目标代理 -> 网站。也负责出口 IP 检测。

use crate::util::{as_port, find_bytes, latin1, latin1_bytes, safe_decode, sv, truthy, R};
use crate::xray;
use serde_json::{json, Value};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone, Debug, Default)]
pub struct Hop {
    /// http | socks5 | xray
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub link: String,
    pub name: String,
}

impl Hop {
    fn plain(kind: &str, host: &str, port: u16, username: &str, password: &str) -> Hop {
        Hop { kind: kind.into(), host: host.into(), port, username: username.into(), password: password.into(), ..Default::default() }
    }
}

// ---------- 系统代理 ----------
/// 读取 Windows「Internet 选项」里的代理，形如 127.0.0.1:10808 或 http=..;https=..;socks=..
pub fn get_system_proxy() -> Option<Hop> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let k = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let enable: u32 = k.get_value("ProxyEnable").ok()?;
    if enable == 0 {
        return None;
    }
    let server: String = k.get_value("ProxyServer").ok()?;
    let raw = server.split_whitespace().next()?.to_string();
    if !raw.contains('=') {
        return parse_proxy_url(&raw, "http");
    }
    let mut parts = std::collections::HashMap::new();
    for seg in raw.split(';') {
        let mut it = seg.split('=');
        if let (Some(k), Some(v)) = (it.next(), it.next()) {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                parts.insert(k.trim().to_lowercase(), v.trim().to_string());
            }
        }
    }
    if let Some(v) = parts.get("https") {
        return parse_proxy_url(v, "http");
    }
    if let Some(v) = parts.get("http") {
        return parse_proxy_url(v, "http");
    }
    if let Some(v) = parts.get("socks") {
        return parse_proxy_url(v, "socks5");
    }
    None
}

/// 解析 http://user:pass@host:port / socks5://host:port / host:port / host:port:user:pass / vless:// 等
pub fn parse_proxy_url(input: &str, def_type: &str) -> Option<Hop> {
    let mut s = input.trim().to_string();
    if s.is_empty() {
        return None;
    }
    if xray::is_share_link(&s) {
        let l = xray::parse_link(&s).ok()?;
        return Some(Hop { kind: "xray".into(), link: s.clone(), name: l.name, host: l.host, port: l.port, ..Default::default() });
    }
    let mut kind = def_type.to_string();
    if let Some(i) = s.find("://") {
        let sc = &s[..i];
        if !sc.is_empty() && sc.bytes().all(|b| b.is_ascii_alphanumeric()) {
            kind = if sc.to_ascii_lowercase().starts_with("socks") { "socks5".into() } else { "http".into() };
            s = s[i + 3..].to_string();
        }
    }
    if let Some(i) = s.find('/') {
        s.truncate(i);
    }
    // 服务商常见格式 host:port:user:pass
    if !s.contains('@') && !s.contains('[') {
        let seg: Vec<&str> = s.split(':').collect();
        if seg.len() == 4 && !seg[1].is_empty() && seg[1].bytes().all(|b| b.is_ascii_digit()) {
            return Some(Hop::plain(&kind, seg[0], seg[1].parse().ok()?, seg[2], seg[3]));
        }
    }
    let (mut username, mut password) = (String::new(), String::new());
    if let Some(at) = s.rfind('@') {
        let cred = s[..at].to_string();
        s = s[at + 1..].to_string();
        match cred.find(':') {
            Some(c) => {
                username = safe_decode(&cred[..c]);
                password = safe_decode(&cred[c + 1..]);
            }
            None => username = safe_decode(&cred),
        }
    }
    let (h, p) = s.rsplit_once(':')?;
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let host = h.strip_prefix('[').unwrap_or(h);
    let host = host.strip_suffix(']').unwrap_or(host);
    if host.is_empty() || host.contains(']') {
        return None;
    }
    Some(Hop::plain(&kind, host, p.parse().ok()?, &username, &password))
}

/// 由窗口代理配置算出代理链（前置代理在前，目标代理在后）
pub fn resolve_hops(proxy: Option<&Value>) -> R<Vec<Hop>> {
    let Some(p) = proxy else { return Ok(vec![]) };
    if !truthy(p.get("enabled")) || !truthy(p.get("host")) || !truthy(p.get("port")) {
        return Ok(vec![]);
    }
    let port = as_port(p.get("port")).ok_or("代理端口不正确")?;
    let mut hops = upstream_hops(p.get("upstream"))?;
    if sv(p, "type") == "xray" {
        let link = sv(p, "link");
        if link.is_empty() {
            return Err("缺少分享链接".into());
        }
        hops.push(Hop { kind: "xray".into(), link, host: sv(p, "host"), port, ..Default::default() });
    } else {
        let kind = if sv(p, "type") == "socks5" { "socks5" } else { "http" };
        hops.push(Hop::plain(kind, sv(p, "host").trim(), port, &sv(p, "username"), &sv(p, "password")));
    }
    Ok(hops)
}

pub fn upstream_hops(up: Option<&Value>) -> R<Vec<Hop>> {
    let empty = json!({});
    let up = up.filter(|v| v.is_object()).unwrap_or(&empty);
    match sv(up, "mode").as_str() {
        "system" => Ok(vec![get_system_proxy().ok_or("前置代理设为「系统代理」，但系统代理未开启")?]),
        "custom" => Ok(vec![parse_proxy_url(&sv(up, "url"), "http")
            .ok_or("前置代理地址格式不正确，应为 http://host:port 或 socks5://host:port")?]),
        _ => Ok(vec![]),
    }
}

/// 窗口实际出网路径：未配代理时走系统代理
pub fn effective_hops(proxy: Option<&Value>) -> R<Vec<Hop>> {
    if let Some(p) = proxy {
        if truthy(p.get("enabled")) && truthy(p.get("host")) && truthy(p.get("port")) {
            return resolve_hops(proxy);
        }
    }
    Ok(get_system_proxy().into_iter().collect())
}

fn hop_name(h: &Hop) -> String {
    format!("{}://{}:{}", h.kind, h.host, h.port)
}

fn hop_label(h: &Hop) -> String {
    if h.kind != "xray" {
        return hop_name(h);
    }
    match xray::parse_link(&h.link) {
        Ok(l) => format!("{}://{}:{}", l.protocol, l.host, l.port),
        Err(_) => "xray".into(),
    }
}

pub fn describe_hops(hops: &[Hop]) -> String {
    if hops.is_empty() {
        "直连".into()
    } else {
        hops.iter().map(hop_label).collect::<Vec<_>>().join(" -> ")
    }
}

/// 内核原生支持单个带鉴权的 http/socks5 代理；链式代理或分享链接需要本地中转
pub fn needs_relay(proxy: Option<&Value>) -> bool {
    let Some(p) = proxy else { return false };
    if !truthy(p.get("enabled")) {
        return false;
    }
    let mode = p.get("upstream").map(|u| sv(u, "mode")).filter(|m| !m.is_empty()).unwrap_or_else(|| "none".into());
    mode != "none" || sv(p, "type") == "xray"
}

// ---------- 本地中转 ----------
pub enum Relay {
    Native { port: u16, task: tokio::task::JoinHandle<()> },
    Xray(xray::XrayProc),
}

impl Relay {
    pub fn port(&self) -> u16 {
        match self {
            Relay::Native { port, .. } => *port,
            Relay::Xray(x) => x.port,
        }
    }
    pub fn pid(&self) -> Option<u32> {
        match self {
            Relay::Native { .. } => None,
            Relay::Xray(x) => Some(x.pid),
        }
    }
    pub fn close(&self) {
        match self {
            Relay::Native { task, .. } => task.abort(),
            Relay::Xray(x) => x.close(),
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.close();
    }
}

/// 链上含分享链接时整条链交给 Xray
pub async fn start_local(hops: Vec<Hop>, port: u16) -> R<Relay> {
    if hops.iter().any(|h| h.kind == "xray") {
        return Ok(Relay::Xray(xray::start(&hops, port).await?));
    }
    start_relay(hops, port).await
}

pub async fn start_relay(hops: Vec<Hop>, port: u16) -> R<Relay> {
    if hops.is_empty() {
        return Err("代理链为空".into());
    }
    let listener = TcpListener::bind(("127.0.0.1", port)).await.map_err(|e| format!("本地中转监听失败：{e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let task = tokio::spawn(async move {
        loop {
            let Ok((client, _)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let _ = client.set_nodelay(true);
            let hops = hops.clone();
            tokio::spawn(handle_client(client, hops));
        }
    });
    Ok(Relay::Native { port, task })
}

/// 带读缓冲的连接：握手时多读到的数据留在 buf，打通后先转发出去
pub struct Conn {
    pub s: TcpStream,
    pub buf: Vec<u8>,
}

impl Conn {
    async fn fill(&mut self) -> R<()> {
        let mut tmp = [0u8; 4096];
        let n = self.s.read(&mut tmp).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("代理提前断开连接".into());
        }
        self.buf.extend_from_slice(&tmp[..n]);
        Ok(())
    }
    async fn bytes(&mut self, n: usize) -> R<Vec<u8>> {
        while self.buf.len() < n {
            self.fill().await?;
        }
        Ok(self.buf.drain(..n).collect())
    }
    async fn until(&mut self, delim: &[u8], max: usize) -> R<Vec<u8>> {
        loop {
            if let Some(i) = find_bytes(&self.buf, delim) {
                return Ok(self.buf.drain(..i + delim.len()).collect());
            }
            if self.buf.len() > max {
                return Err("代理响应头过长".into());
            }
            self.fill().await?;
        }
    }
    async fn write(&mut self, data: &[u8]) -> R<()> {
        self.s.write_all(data).await.map_err(|e| e.to_string())
    }
}

async fn http_connect(c: &mut Conn, hop: &Hop, host: &str, port: u16) -> R<()> {
    let target = if host.parse::<Ipv6Addr>().is_ok() { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Connection: keep-alive\r\n");
    if !hop.username.is_empty() || !hop.password.is_empty() {
        use base64::Engine;
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", hop.username, hop.password));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    c.write(req.as_bytes()).await?;
    let head = latin1(&c.until(b"\r\n\r\n", 65536).await?);
    let line = head.split("\r\n").next().unwrap_or("").to_string();
    let status = if line.starts_with("HTTP/") { line.split(' ').nth(1).unwrap_or("") } else { "" };
    if status != "200" {
        let hint = if status == "407" { "（账号密码错误）" } else { "" };
        return Err(format!("{} 拒绝连接 {target}：{line}{hint}", hop_name(hop)));
    }
    Ok(())
}

async fn socks5_connect(c: &mut Conn, hop: &Hop, host: &str, port: u16) -> R<()> {
    let auth = !hop.username.is_empty() || !hop.password.is_empty();
    c.write(if auth { &[5, 2, 0, 2] } else { &[5, 1, 0] }).await?;
    let r = c.bytes(2).await?;
    if r[0] != 5 {
        return Err(format!("{} 不是 SOCKS5 代理", hop_name(hop)));
    }
    if r[1] == 2 {
        let u = hop.username.as_bytes();
        let p = hop.password.as_bytes();
        let mut msg = vec![1, u.len() as u8];
        msg.extend_from_slice(u);
        msg.push(p.len() as u8);
        msg.extend_from_slice(p);
        c.write(&msg).await?;
        if c.bytes(2).await?[1] != 0 {
            return Err(format!("{} SOCKS5 账号密码错误", hop_name(hop)));
        }
    } else if r[1] != 0 {
        return Err(format!("{} 不接受的认证方式{}", hop_name(hop), if auth { "" } else { "（可能需要账号密码）" }));
    }
    let mut req = vec![5, 1, 0];
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        req.push(1);
        req.extend_from_slice(&ip.octets());
    } else if let Ok(ip) = host.parse::<Ipv6Addr>() {
        req.push(4);
        req.extend_from_slice(&ip.octets());
    } else {
        req.push(3);
        req.push(host.len() as u8);
        req.extend_from_slice(host.as_bytes());
    }
    req.extend_from_slice(&port.to_be_bytes());
    c.write(&req).await?;
    let rep = c.bytes(4).await?;
    if rep[1] != 0 {
        let reason = match rep[1] {
            1 => "一般失败".to_string(),
            2 => "规则不允许".into(),
            3 => "网络不可达".into(),
            4 => "主机不可达".into(),
            5 => "连接被拒绝".into(),
            6 => "TTL 过期".into(),
            7 => "命令不支持".into(),
            8 => "地址类型不支持".into(),
            n => format!("错误码 {n}"),
        };
        return Err(format!("{} 无法连接 {host}:{port}：{reason}", hop_name(hop)));
    }
    match rep[3] {
        1 => {
            c.bytes(6).await?;
        }
        4 => {
            c.bytes(18).await?;
        }
        3 => {
            let len = c.bytes(1).await?[0] as usize;
            c.bytes(len + 2).await?;
        }
        _ => {}
    }
    Ok(())
}

/// 穿过整条代理链连到 host:port，返回已打通的连接
pub async fn connect_chain(hops: &[Hop], host: &str, port: u16, timeout: Duration) -> R<Conn> {
    let fut = async {
        if hops.is_empty() {
            let s = TcpStream::connect((host, port)).await.map_err(|e| format!("直连失败：{e}"))?;
            return Ok(Conn { s, buf: vec![] });
        }
        let first = &hops[0];
        let s = TcpStream::connect((first.host.as_str(), first.port))
            .await
            .map_err(|e| format!("连接 {} 失败：{e}", hop_name(first)))?;
        let _ = s.set_nodelay(true);
        let mut c = Conn { s, buf: vec![] };
        for i in 0..hops.len() {
            let (nh, np) = if i + 1 < hops.len() { (hops[i + 1].host.as_str(), hops[i + 1].port) } else { (host, port) };
            if hops[i].kind == "socks5" {
                socks5_connect(&mut c, &hops[i], nh, np).await?;
            } else {
                http_connect(&mut c, &hops[i], nh, np).await?;
            }
        }
        Ok(c)
    };
    match tokio::time::timeout(timeout, fut).await {
        Ok(r) => r,
        Err(_) if hops.is_empty() => Err(format!("直连 {host}:{port} 超时")),
        Err(_) => Err(format!("连接代理链超时（{}）", hops.iter().map(hop_name).collect::<Vec<_>>().join(" -> "))),
    }
}

fn split_target(s: &str, def_port: u16) -> Option<(String, u16)> {
    if let Some(rest) = s.strip_prefix('[') {
        let (h, tail) = rest.split_once(']')?;
        let port = match tail.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None if tail.is_empty() => def_port,
            None => return None,
        };
        return Some((h.to_string(), port));
    }
    match s.split_once(':') {
        Some((h, p)) if !h.is_empty() && !p.contains(':') => Some((h.to_string(), p.parse().ok()?)),
        None if !s.is_empty() => Some((s.to_string(), def_port)),
        _ => None,
    }
}

async fn pipe(mut a: Conn, mut b: Conn) {
    if !a.buf.is_empty() && b.s.write_all(&a.buf).await.is_err() {
        return;
    }
    if !b.buf.is_empty() && a.s.write_all(&b.buf).await.is_err() {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut a.s, &mut b.s).await;
}

async fn open_upstream(client: &mut Conn, hops: &[Hop]) -> R<Conn> {
    let head = latin1(&client.until(b"\r\n\r\n", 65536).await?);
    let lines: Vec<&str> = head.split("\r\n").collect();
    let mut first = lines[0].split(' ');
    let method = first.next().unwrap_or("");
    let target = first.next().unwrap_or("");
    let version = first.next().unwrap_or("HTTP/1.1");

    if method == "CONNECT" {
        let (host, port) = split_target(target, 443).ok_or_else(|| format!("无效的 CONNECT 目标 {target}"))?;
        let up = connect_chain(hops, &host, port, Duration::from_secs(20)).await?;
        client.write(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
        return Ok(up);
    }

    // 普通 HTTP：GET http://host/path，转成 origin-form 后走隧道
    let url = url::Url::parse(target).map_err(|_| format!("无效的请求地址 {target}"))?;
    let host = url.host_str().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_string();
    let port = url.port().unwrap_or(80);
    let mut up = connect_chain(hops, &host, port, Duration::from_secs(20)).await?;
    let skip = ["proxy-connection:", "proxy-authorization:", "connection:", "keep-alive:"];
    let mut out = vec![format!("{method} {} {version}", &url[url::Position::BeforePath..url::Position::AfterQuery])];
    for l in &lines[1..] {
        let low = l.to_ascii_lowercase();
        if !l.is_empty() && !skip.iter().any(|p| low.starts_with(p)) {
            out.push(l.to_string());
        }
    }
    out.push("Connection: close".into());
    out.push(String::new());
    out.push(String::new());
    up.write(&latin1_bytes(&out.join("\r\n"))).await?;
    Ok(up)
}

async fn handle_client(client: TcpStream, hops: Vec<Hop>) {
    let mut c = Conn { s: client, buf: vec![] };
    match open_upstream(&mut c, &hops).await {
        Ok(up) => pipe(c, up).await,
        Err(e) => {
            eprintln!("[relay] {e}");
            let msg = e.into_bytes();
            let mut resp = format!(
                "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                msg.len()
            )
            .into_bytes();
            resp.extend_from_slice(&msg);
            let _ = c.s.write_all(&resp).await;
            let _ = c.s.shutdown().await;
        }
    }
}

// ---------- 检测 ----------
fn content_length(head: &[u8]) -> Option<usize> {
    latin1(head).split("\r\n").find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok()).flatten()
    })
}

/// 经代理链发一个明文 HTTP GET，返回 JSON
async fn http_get_json(hops: &[Hop], host: &str, path: &str, timeout: Duration) -> R<Value> {
    let mut c = connect_chain(hops, host, 80, timeout).await?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: curl/8.0\r\nAccept: application/json\r\nConnection: close\r\n\r\n");
    let read = async {
        c.write(req.as_bytes()).await?;
        let mut buf = std::mem::take(&mut c.buf);
        let mut tmp = [0u8; 8192];
        loop {
            // 按 Content-Length 判断收完，不等服务器断开
            if let Some(sep) = find_bytes(&buf, b"\r\n\r\n") {
                if let Some(len) = content_length(&buf[..sep]) {
                    if buf.len() - sep - 4 >= len {
                        break;
                    }
                }
            }
            match c.s.read(&mut tmp).await {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                Err(e) if buf.is_empty() => return Err(e.to_string()),
                Err(_) => break,
            }
        }
        Ok::<Vec<u8>, String>(buf)
    };
    let buf = tokio::time::timeout(timeout, read).await.map_err(|_| format!("{host} 响应超时"))??;
    let text = String::from_utf8_lossy(&buf).into_owned();
    let status = text.split("\r\n").next().unwrap_or("").to_string();
    let ok = status.starts_with("HTTP/") && status.split(' ').nth(1) == Some("200");
    if !ok {
        return Err(format!("{host}：{}", if status.is_empty() { "空响应" } else { &status }));
    }
    let body = text.find("\r\n\r\n").map(|i| &text[i + 4..]).unwrap_or("");
    let (Some(a), Some(b)) = (body.find('{'), body.rfind('}')) else {
        return Err(format!("{host}：响应不是 JSON"));
    };
    if b < a {
        return Err(format!("{host}：响应不是 JSON"));
    }
    serde_json::from_str(&body[a..=b]).map_err(|e| format!("{host}：{e}"))
}

fn map_ip_api(j: &Value) -> R<Value> {
    if sv(j, "status") != "success" {
        let m = sv(j, "message");
        return Err(if m.is_empty() { "fail".into() } else { m });
    }
    let org = if truthy(j.get("isp")) { j["isp"].clone() } else { j.get("org").cloned().unwrap_or(Value::Null) };
    Ok(json!({
        "ip": j.get("query"), "country": j.get("country"), "countryCode": j.get("countryCode"),
        "region": j.get("regionName"), "city": j.get("city"), "org": org,
        "timezone": j.get("timezone"), "lat": j.get("lat"), "lon": j.get("lon")
    }))
}

fn map_ipwho(j: &Value) -> R<Value> {
    if j.get("success") == Some(&Value::Bool(false)) {
        let m = sv(j, "message");
        return Err(if m.is_empty() { "fail".into() } else { m });
    }
    let conn = j.get("connection").cloned().unwrap_or(Value::Null);
    let org = if truthy(conn.get("isp")) { sv(&conn, "isp") } else { sv(&conn, "org") };
    Ok(json!({
        "ip": j.get("ip"), "country": j.get("country"), "countryCode": j.get("country_code"),
        "region": j.get("region"), "city": j.get("city"), "org": org,
        "timezone": j.get("timezone").and_then(|t| t.get("id")), "lat": j.get("latitude"), "lon": j.get("longitude")
    }))
}

// 出口查询源：共享节点常被某个接口限流（429），依次尝试
type Mapper = fn(&Value) -> R<Value>;
const IP_SOURCES: [(&str, &str, Mapper); 2] = [
    ("ip-api.com", "/json?fields=status,message,country,countryCode,regionName,city,lat,lon,timezone,isp,org,query", map_ip_api),
    ("ipwho.is", "/", map_ipwho),
];

async fn test_plain(hops: &[Hop], timeout: Duration) -> R<Value> {
    let started = Instant::now();
    let mut errors = vec![];
    for (host, path, map) in IP_SOURCES {
        match http_get_json(hops, host, path, timeout).await.and_then(|j| map(&j)) {
            Ok(mut info) => {
                info["ms"] = Value::from(started.elapsed().as_millis() as u64);
                return Ok(info);
            }
            Err(e) => {
                // 连代理本身都连不上时没必要再换源
                let fatal = ["连接", "代理", "SOCKS", "拒绝", "超时"].iter().any(|k| e.contains(k)) && !e.contains("响应超时");
                if fatal {
                    return Err(e);
                }
                errors.push(e);
            }
        }
    }
    Err(format!("出口查询失败：{}", errors.join("；")))
}

/// 通过代理链访问 IP 查询接口，返回出口信息
pub async fn test_chain(hops: &[Hop]) -> R<Value> {
    let timeout = Duration::from_secs(20);
    if hops.iter().any(|h| h.kind == "xray") {
        let x = xray::start(hops, 0).await?;
        let local = Hop::plain("http", "127.0.0.1", x.port, "", "");
        let r = test_plain(&[local], timeout).await;
        let out = r.map_err(|e| {
            let hint = x.diagnose();
            if hint.is_empty() { e } else { hint }
        });
        x.close();
        return out;
    }
    test_plain(hops, timeout).await
}
