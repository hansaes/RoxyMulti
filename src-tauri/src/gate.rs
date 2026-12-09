//! 本地指纹网关：模拟 `https://*.gate.roxybrowser.net/vgo/*`
//!
//! 156 及以后的内核启动时会先探测 `/vgo/gateway`，再向
//! `/vgo/fingerprint/verify` 提交 `base64(12字节IV + AES-256-GCM(lumi 密钥, {detect,dirId,md5}))`。
//! 服务端需返回同样加密格式的 `{"code":0,"detect":<回显>,"status":"pass"}`，内核才继续启动。
//! 官方网关只认官方服务端登记的窗口，本工具自己创建的窗口一律 400，所以这里在本地回环上
//! 起一个 HTTPS 服务，内核通过 `--host-resolver-rules` 把 gate 域名指到 127.0.0.1。
//!
//! 面向未来版本：是否需要网关由内核二进制里的标记判断；未知 `/vgo/*` 端点返回 code=0 并写
//! `data/gate.log`，便于新版本换协议时快速定位。AES 密钥直接复用 `lumi::KEY`。
//!
//! TLS 使用 Windows SChannel（系统自带），证书是编译进二进制的自签名证书；内核配置里
//! `ignoreCertificateErrors=true` 时才接受该证书（见 `manager::write_fingerprint`）。

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::ptr;
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    SEC_E_INCOMPLETE_MESSAGE, SEC_E_OK, SEC_I_CONTEXT_EXPIRED, SEC_I_CONTINUE_NEEDED, SEC_I_RENEGOTIATE,
};
use windows_sys::Win32::Security::Authentication::Identity::{
    AcquireCredentialsHandleW, AcceptSecurityContext, DecryptMessage, DeleteSecurityContext, EncryptMessage,
    QueryContextAttributesW, SecBuffer, SecBufferDesc, SecPkgContext_StreamSizes, ASC_REQ_EXTENDED_ERROR, ASC_REQ_STREAM,
    SCHANNEL_CRED, SCHANNEL_CRED_VERSION, SECBUFFER_DATA, SECBUFFER_EMPTY, SECBUFFER_EXTRA, SECBUFFER_STREAM_HEADER,
    SECBUFFER_STREAM_TRAILER, SECBUFFER_TOKEN, SECBUFFER_VERSION, SECPKG_ATTR_STREAM_SIZES, SECPKG_CRED_INBOUND,
    SECURITY_NATIVE_DREP, SP_PROT_TLS1_2_SERVER, SP_PROT_TLS1_3_SERVER,
};
use windows_sys::Win32::Security::Credentials::SecHandle;
use windows_sys::Win32::Security::Cryptography::{
    CertFindCertificateInStore, PFXImportCertStore, CERT_FIND_ANY, CERT_CONTEXT, CRYPT_INTEGER_BLOB, HCERTSTORE,
    PKCS12_ALWAYS_CNG_KSP, PKCS12_NO_PERSIST_KEY, PKCS_7_ASN_ENCODING, X509_ASN_ENCODING,
};

/// 与 lumi.conf 相同的 AES 参数：密钥是 32 个 ASCII 字符本身。
/// 网关请求/响应用的就是 lumi 的密钥，以后 lumi 换密钥时这里自动跟随。
const LUMI_KEY: &[u8; 32] = crate::lumi::KEY;
const GATE_HOSTS: &[&str] = &[
    "gate.roxybrowser.net",
    "*.gate.roxybrowser.net",
    "gate.roxybrowser.cn",
    "*.gate.roxybrowser.cn",
    "gate.roxybrowser.com",
    "*.gate.roxybrowser.com",
];

/// 内置证书公钥的 SHA-256（标准 base64 与 URL-safe 两种写法）。
/// 当前 156 内核不认这个命令行开关，只认 lumi 配置；留给以后可能恢复该开关的版本用。
pub const CERT_SPKI: &str = "/F3pbchmoy1HOCYkOIvCGQyyeBEnqilyDauoB7jN7IE=,_3pbchmoy1HOCYkOIvCGQyyeBEnqilyDauoB7jN7IE";

/// 自签名证书（PFX，密码 RoxyMultiGate，SAN 覆盖 gate 域名）。客户端忽略证书错误，只用于完成握手。
const PFX_B64: &str = concat!(
    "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",
    "6pHJ5NUECDKoMhOI9o63AgIIAA=="
);

static PORT: OnceLock<u16> = OnceLock::new();

/// 启动（或复用）本地网关，返回监听端口。失败时返回 None，156 内核将无法通过校验。
pub fn ensure_started() -> Option<u16> {
    if let Some(p) = PORT.get() {
        return Some(*p);
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    if let Some(creds) = Creds::init() {
        if PORT.set(port).is_ok() {
            std::thread::Builder::new()
                .name("roxy-gate".into())
                .spawn(move || serve(listener, creds))
                .ok()?;
        }
    } else {
        eprintln!("[gate] 本地指纹网关初始化失败，156+ 内核可能无法启动");
        return None;
    }
    PORT.get().copied()
}

pub fn port() -> Option<u16> {
    PORT.get().copied()
}

/// 追加到内核命令行的域名映射；只在网关已就绪时返回
pub fn resolver_rules() -> Option<String> {
    let port = port()?;
    let mut rules: Vec<String> = GATE_HOSTS.iter().map(|h| format!("MAP {h} 127.0.0.1:{port}")).collect();
    let mut seen: std::collections::HashSet<String> = GATE_HOSTS.iter().map(|h| h.to_string()).collect();
    for suffix in ["net", "cn", "com"] {
        let wildcard = format!("*gate.roxybrowser.{suffix}");
        if seen.insert(wildcard.clone()) {
            rules.push(format!("MAP {wildcard} 127.0.0.1:{port}"));
        }
    }
    // 内核二进制里发现的区域节点/TLD（未来版本新增时自动覆盖）
    for host in crate::kernels::discovered_gate_hosts() {
        if seen.insert(host.clone()) {
            rules.push(format!("MAP {host} 127.0.0.1:{port}"));
        }
    }
    Some(rules.join(", "))
}

fn serve(listener: TcpListener, creds: Creds) {
    println!("[gate] 本地指纹网关 127.0.0.1:{}", listener.local_addr().map(|a| a.port()).unwrap_or(0));
    let creds = std::sync::Arc::new(creds);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let creds = creds.clone();
        std::thread::spawn(move || {
            if let Err(e) = handle_conn(stream, &creds) {
                eprintln!("[gate] {e}");
            }
        });
    }
}

fn handle_conn(mut stream: TcpStream, creds: &Creds) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let (mut ctx, mut pending) = tls_accept(&mut stream, creds)?;
    let result = serve_http(&mut stream, &ctx, &mut pending);
    close_tls(&mut stream, &mut ctx);
    result
}

// ---------- 请求处理 ----------

fn serve_http(stream: &mut TcpStream, ctx: &SecHandle, pending: &mut Vec<u8>) -> Result<(), String> {
    let sizes = stream_sizes(ctx)?;
    let mut cipher = std::mem::take(pending);
    let mut plain: Vec<u8> = Vec::new();
    let mut read_more = true;
    loop {
        if cipher.is_empty() && read_more {
            let mut tmp = [0u8; 16384];
            match stream.read(&mut tmp) {
                Ok(0) => return Ok(()),
                Ok(n) => cipher.extend_from_slice(&tmp[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                    return Err("等待请求超时".into())
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        match decrypt_message(ctx, &mut cipher, &mut plain) {
            Ok(()) => {}
            Err(DecryptErr::NeedMore) => {
                read_more = true;
                continue;
            }
            Err(DecryptErr::Closed) => return Ok(()),
            Err(DecryptErr::Fail(e)) => return Err(e),
        }
        if let Some(total) = request_len(&plain) {
            if plain.len() >= total {
                let (head, body) = split_request(&plain[..total]);
                let (ctype, payload) = respond(head, body);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let mut out = resp.into_bytes();
                out.extend_from_slice(&payload);
                send_encrypted(stream, ctx, &sizes, &out)?;
                return Ok(());
            }
        }
        read_more = true;
    }
}

fn respond(head: &str, body: &[u8]) -> (&'static str, Vec<u8>) {
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("").split('?').next().unwrap_or("");
    // 探测：156 起用 /vgo/gateway；后续版本若扩展子路径也一并接受
    if path.contains("/vgo/gateway") || path.ends_with("/gateway") {
        return (
            "application/json",
            br#"{"code":0,"data":{"app_gateway":"gate.roxybrowser.net","api_gateway":"api.roxybrowser.net"}}"#
                .to_vec(),
        );
    }
    // 指纹校验：不同版本可能调整前缀，按关键路径片段匹配
    if path.contains("fingerprint/verify") && method == "POST" {
        let detect = match decrypt_verify_body(body) {
            Some(detect) => detect,
            None => {
                log_event(&format!("verify decrypt failed len={} path={path}", body.len()));
                String::new()
            }
        };
        let short: String = detect.chars().take(8).collect();
        log_event(&format!("verify path={path} detect={short}.."));
        let payload = json!({ "code": 0, "detect": detect, "status": "pass" }).to_string();
        let enc = encrypt_verify_response(payload.as_bytes());
        return ("text/plain", enc.into_bytes());
    }
    // 未知端点：先记日志并返回成功码，避免新版本新增的 /vgo/* 检查直接卡住启动
    log_event(&format!("unknown method={method} path={path}"));
    ("application/json", br#"{"code":0,"data":{}}"#.to_vec())
}

fn log_event(line: &str) {
    use std::sync::Mutex;
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap();
    let dir = crate::manager::data_root();
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("gate.log");
    if std::fs::metadata(&file).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&file);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = writeln!(f, "{} {line}", crate::util::now_ms());
    }
}

fn decrypt_verify_body(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body).ok()?.trim();
    // 当前版本是加密的；若未来改成明文 JSON，也能直接读
    if text.starts_with('{') {
        let v: Value = serde_json::from_str(text).ok()?;
        return v.get("detect")?.as_str().map(str::to_owned);
    }
    let raw = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
    if raw.len() <= 12 + 16 {
        return None;
    }
    let nonce = Nonce::from_slice(&raw[..12]);
    let cipher = Aes256Gcm::new_from_slice(LUMI_KEY).ok()?;
    let plain = cipher.decrypt(nonce, &raw[12..]).ok()?;
    let v: Value = serde_json::from_slice(&plain).ok()?;
    v.get("detect")?.as_str().map(str::to_owned)
}

fn encrypt_verify_response(payload: &[u8]) -> String {
    use rand::RngCore;
    let mut iv = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut iv);
    let Ok(cipher) = Aes256Gcm::new_from_slice(LUMI_KEY) else { return String::new() };
    let Ok(ct) = cipher.encrypt(Nonce::from_slice(&iv), payload) else { return String::new() };
    let mut out = iv.to_vec();
    out.extend_from_slice(&ct);
    base64::engine::general_purpose::STANDARD.encode(out)
}

fn request_len(buf: &[u8]) -> Option<usize> {
    let pos = find_bytes(buf, b"\r\n\r\n")?;
    let head = std::str::from_utf8(&buf[..pos]).ok()?;
    let mut len = 0usize;
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().ok()?;
            }
        }
    }
    Some(pos + 4 + len)
}

fn split_request(buf: &[u8]) -> (&str, &[u8]) {
    match find_bytes(buf, b"\r\n\r\n") {
        Some(pos) => (std::str::from_utf8(&buf[..pos]).unwrap_or(""), &buf[pos + 4..]),
        None => ("", buf),
    }
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ---------- SChannel TLS ----------

struct Creds {
    hcred: SecHandle,
    #[allow(dead_code)]
    cert: *mut CERT_CONTEXT,
    #[allow(dead_code)]
    store: HCERTSTORE,
}

// SChannel 凭据句柄可由多个连接线程同时使用；证书与存储只读，进程生命周期内不释放
unsafe impl Send for Creds {}
unsafe impl Sync for Creds {}

impl Creds {
    fn init() -> Option<Creds> {
        let pfx = base64::engine::general_purpose::STANDARD.decode(PFX_B64).ok()?;
        let blob = CRYPT_INTEGER_BLOB { cbData: pfx.len() as u32, pbData: pfx.as_ptr() as *mut u8 };
        let password: Vec<u16> = "RoxyMultiGate\0".encode_utf16().collect();
        let package: Vec<u16> = "Microsoft Unified Security Protocol Provider\0".encode_utf16().collect();
        // 不同 Windows/密钥后端对 PFX 导入标志的接受程度不同，逐个尝试。
        // CNG 持久化导入在 Win10/11 上最稳；NO_PERSIST 的临时密钥 SChannel 不接受。
        let attempts: [(u32, u32); 6] = [
            (PKCS12_ALWAYS_CNG_KSP, SP_PROT_TLS1_2_SERVER | SP_PROT_TLS1_3_SERVER),
            (PKCS12_NO_PERSIST_KEY | PKCS12_ALWAYS_CNG_KSP, SP_PROT_TLS1_2_SERVER | SP_PROT_TLS1_3_SERVER),
            (PKCS12_ALWAYS_CNG_KSP, SP_PROT_TLS1_2_SERVER),
            (0, SP_PROT_TLS1_2_SERVER | SP_PROT_TLS1_3_SERVER),
            (PKCS12_NO_PERSIST_KEY, SP_PROT_TLS1_2_SERVER),
            (0, SP_PROT_TLS1_2_SERVER),
        ];
        let mut failures = Vec::new();
        for (flags, protocols) in attempts {
            let store = unsafe { PFXImportCertStore(&blob, password.as_ptr(), flags) };
            if store.is_null() {
                continue;
            }
            let cert = unsafe {
                CertFindCertificateInStore(
                    store,
                    X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
                    0,
                    CERT_FIND_ANY,
                    ptr::null(),
                    ptr::null(),
                )
            };
            if cert.is_null() {
                continue;
            }
            let mut certs = [cert];
            let mut cred: SCHANNEL_CRED = unsafe { std::mem::zeroed() };
            cred.dwVersion = SCHANNEL_CRED_VERSION;
            cred.cCreds = 1;
            cred.paCred = certs.as_mut_ptr();
            cred.grbitEnabledProtocols = protocols;
            let mut hcred: SecHandle = unsafe { std::mem::zeroed() };
            let mut expiry = 0i64;
            let status = unsafe {
                AcquireCredentialsHandleW(
                    ptr::null(),
                    package.as_ptr(),
                    SECPKG_CRED_INBOUND,
                    ptr::null(),
                    &cred as *const _ as *const core::ffi::c_void,
                    None,
                    ptr::null(),
                    &mut hcred,
                    &mut expiry,
                )
            };
            if status == SEC_E_OK {
                return Some(Creds { hcred, cert, store });
            }
            failures.push(format!("flags=0x{flags:X} protocols=0x{protocols:X} 0x{:08X}", status as u32));
        }
        eprintln!("[gate] 无法用内置证书创建 TLS 凭据：{}", failures.join("; "));
        None
    }
}

fn tls_accept(stream: &mut TcpStream, creds: &Creds) -> Result<(SecHandle, Vec<u8>), String> {
    let mut ctx: SecHandle = unsafe { std::mem::zeroed() };
    let mut input: Vec<u8> = Vec::new();
    let mut out = vec![0u8; 0x20000];
    let mut first = true;
    loop {
        let mut tmp = [0u8; 16384];
        let n = stream.read(&mut tmp).map_err(|e| format!("TLS 读取失败：{e}"))?;
        if n == 0 {
            return Err("对端在握手前关闭连接".into());
        }
        input.extend_from_slice(&tmp[..n]);
        // 一次 read 可能只拿到部分 ClientHello，SChannel 会返回 INCOMPLETE，继续读
        let input_len = input.len();
        let mut in_buf = SecBuffer {
            cbBuffer: input_len as u32,
            BufferType: SECBUFFER_TOKEN,
            pvBuffer: input.as_mut_ptr() as *mut core::ffi::c_void,
        };
        let in_desc = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 1,
            pBuffers: &mut in_buf,
        };
        out.fill(0);
        let mut out_buf = SecBuffer {
            cbBuffer: out.len() as u32,
            BufferType: SECBUFFER_TOKEN,
            pvBuffer: out.as_mut_ptr() as *mut core::ffi::c_void,
        };
        let mut out_desc = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 1,
            pBuffers: &mut out_buf,
        };
        let mut attrs = 0u32;
        let mut expiry = 0i64;
        let status = unsafe {
            AcceptSecurityContext(
                &creds.hcred,
                if first { ptr::null() } else { &ctx },
                &in_desc,
                ASC_REQ_STREAM | ASC_REQ_EXTENDED_ERROR,
                SECURITY_NATIVE_DREP,
                &mut ctx,
                &mut out_desc,
                &mut attrs,
                &mut expiry,
            )
        };
        if out_buf.cbBuffer > 0 {
            stream
                .write_all(&out[..out_buf.cbBuffer as usize])
                .map_err(|e| format!("TLS 写出失败：{e}"))?;
            stream.flush().ok();
        }
        match status {
            SEC_I_CONTINUE_NEEDED => {
                first = false;
                input.clear();
            }
            SEC_E_INCOMPLETE_MESSAGE => {
                // 客户端握手包还没收全：保留已读字节，继续 read
            }
            SEC_E_OK => {
                let consumed = in_buf.cbBuffer as usize;
                let leftover = if consumed > 0 && consumed < input.len() {
                    input[consumed..].to_vec()
                } else {
                    Vec::new()
                };
                return Ok((ctx, leftover));
            }
            s => return Err(format!("TLS 握手失败 0x{:08X}", s as u32)),
        }
    }
}

fn stream_sizes(ctx: &SecHandle) -> Result<SecPkgContext_StreamSizes, String> {
    let mut sizes: SecPkgContext_StreamSizes = unsafe { std::mem::zeroed() };
    let status = unsafe {
        QueryContextAttributesW(ctx, SECPKG_ATTR_STREAM_SIZES, &mut sizes as *mut _ as *mut core::ffi::c_void)
    };
    if status != SEC_E_OK {
        return Err(format!("读取 TLS 流参数失败 0x{:08X}", status as u32));
    }
    Ok(sizes)
}

enum DecryptErr {
    NeedMore,
    Closed,
    Fail(String),
}

fn decrypt_message(ctx: &SecHandle, cipher: &mut Vec<u8>, plain: &mut Vec<u8>) -> Result<(), DecryptErr> {
    if cipher.is_empty() {
        return Err(DecryptErr::NeedMore);
    }
    let mut bufs = [
        SecBuffer {
            cbBuffer: cipher.len() as u32,
            BufferType: SECBUFFER_DATA,
            pvBuffer: cipher.as_mut_ptr() as *mut core::ffi::c_void,
        },
        SecBuffer { cbBuffer: 0, BufferType: SECBUFFER_EMPTY, pvBuffer: ptr::null_mut() },
        SecBuffer { cbBuffer: 0, BufferType: SECBUFFER_EMPTY, pvBuffer: ptr::null_mut() },
        SecBuffer { cbBuffer: 0, BufferType: SECBUFFER_EMPTY, pvBuffer: ptr::null_mut() },
    ];
    let desc = SecBufferDesc {
        ulVersion: SECBUFFER_VERSION,
        cBuffers: 4,
        pBuffers: bufs.as_mut_ptr(),
    };
    let mut qop = 0u32;
    let status = unsafe { DecryptMessage(ctx, &desc, 0, &mut qop) };
    match status {
        SEC_E_OK => {
            let mut extra: Vec<u8> = Vec::new();
            for b in &bufs {
                let len = b.cbBuffer as usize;
                if len == 0 || b.pvBuffer.is_null() {
                    continue;
                }
                let data = unsafe { std::slice::from_raw_parts(b.pvBuffer as *const u8, len) };
                match b.BufferType {
                    SECBUFFER_DATA => plain.extend_from_slice(data),
                    SECBUFFER_EXTRA => extra.extend_from_slice(data),
                    _ => {}
                }
            }
            *cipher = extra;
            Ok(())
        }
        SEC_E_INCOMPLETE_MESSAGE => Err(DecryptErr::NeedMore),
        SEC_I_CONTEXT_EXPIRED | SEC_I_RENEGOTIATE => Err(DecryptErr::Closed),
        s => Err(DecryptErr::Fail(format!("TLS 解密失败 0x{:08X}", s as u32))),
    }
}

fn send_encrypted(
    stream: &mut TcpStream,
    ctx: &SecHandle,
    sizes: &SecPkgContext_StreamSizes,
    data: &[u8],
) -> Result<(), String> {
    if data.len() > sizes.cbMaximumMessage as usize {
        return Err("响应超过 TLS 单条消息上限".into());
    }
    let mut header = vec![0u8; sizes.cbHeader as usize];
    let mut body = data.to_vec();
    let mut trailer = vec![0u8; sizes.cbTrailer as usize];
    let mut bufs = [
        SecBuffer {
            cbBuffer: header.len() as u32,
            BufferType: SECBUFFER_STREAM_HEADER,
            pvBuffer: header.as_mut_ptr() as *mut core::ffi::c_void,
        },
        SecBuffer {
            cbBuffer: body.len() as u32,
            BufferType: SECBUFFER_DATA,
            pvBuffer: body.as_mut_ptr() as *mut core::ffi::c_void,
        },
        SecBuffer {
            cbBuffer: trailer.len() as u32,
            BufferType: SECBUFFER_STREAM_TRAILER,
            pvBuffer: trailer.as_mut_ptr() as *mut core::ffi::c_void,
        },
        SecBuffer { cbBuffer: 0, BufferType: SECBUFFER_EMPTY, pvBuffer: ptr::null_mut() },
    ];
    let desc = SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: 4, pBuffers: bufs.as_mut_ptr() };
    let status = unsafe { EncryptMessage(ctx, 0, &desc, 0) };
    if status != SEC_E_OK {
        return Err(format!("TLS 加密失败 0x{:08X}", status as u32));
    }
    let mut out = Vec::with_capacity(
        header.len() + body.len() + trailer.len(),
    );
    out.extend_from_slice(&header[..bufs[0].cbBuffer as usize]);
    out.extend_from_slice(&body[..bufs[1].cbBuffer as usize]);
    out.extend_from_slice(&trailer[..bufs[2].cbBuffer as usize]);
    stream.write_all(&out).map_err(|e| format!("TLS 发送失败：{e}"))?;
    stream.flush().ok();
    Ok(())
}

fn close_tls(stream: &mut TcpStream, ctx: &mut SecHandle) {
    // 通知 SChannel 生成 close_notify 需要再跑一次 AcceptSecurityContext；
    // 这里直接关闭会话即可——响应带 Content-Length，客户端已能完整读完。
    let _ = stream.shutdown(Shutdown::Both);
    unsafe {
        DeleteSecurityContext(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::RngCore;

    fn kernel_request(detect: &str, dir_id: &str, md5: &str) -> String {
        let plain = json!({ "detect": detect, "dirId": dir_id, "md5": md5 }).to_string();
        let mut iv = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut iv);
        let cipher = Aes256Gcm::new_from_slice(LUMI_KEY).unwrap();
        let ct = cipher.encrypt(Nonce::from_slice(&iv), plain.as_bytes()).unwrap();
        let mut out = iv.to_vec();
        out.extend_from_slice(&ct);
        base64::engine::general_purpose::STANDARD.encode(out)
    }

    #[test]
    fn verify_body_round_trips() {
        let body = kernel_request("0123456789abcdef0123456789abcdef", "win-1", "deadbeef");
        assert_eq!(
            decrypt_verify_body(body.as_bytes()).unwrap(),
            "0123456789abcdef0123456789abcdef"
        );
        assert_eq!(
            decrypt_verify_body(br#"{"detect":"plain-json"}"#),
            Some("plain-json".to_string()),
            "未来版本若改发明文 JSON 也应兼容"
        );
        assert!(decrypt_verify_body(b"not base64").is_none());
    }

    #[test]
    fn verify_response_is_iv_prefixed_aes_gcm() {
        let payload = json!({ "code": 0, "detect": "abc", "status": "pass" }).to_string();
        let encoded = encrypt_verify_response(payload.as_bytes());
        let raw = base64::engine::general_purpose::STANDARD.decode(encoded).unwrap();
        assert!(raw.len() > 12 + 16);
        let cipher = Aes256Gcm::new_from_slice(LUMI_KEY).unwrap();
        let plain = cipher.decrypt(Nonce::from_slice(&raw[..12]), &raw[12..]).unwrap();
        let v: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(v["detect"], "abc");
        assert_eq!(v["status"], "pass");
        assert_eq!(v["code"], 0);
    }

    #[test]
    fn unknown_gate_endpoint_returns_success_code() {
        let (ctype, body) = respond("GET /vgo/some-new-check HTTP/1.1", b"");
        assert_eq!(ctype, "application/json");
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], 0);
    }

    #[test]
    fn resolver_rules_map_gate_hosts_when_running() {
        if ensure_started().is_some() {
            let rules = resolver_rules().unwrap();
            assert!(rules.contains("MAP *.gate.roxybrowser.net 127.0.0.1:"));
            assert!(rules.contains("MAP hz.gate.roxybrowser.cn") || rules.contains("*.gate.roxybrowser.cn"));
        }
    }
}
