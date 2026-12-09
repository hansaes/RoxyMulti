//! 内核发现：官方程序下载到 %APPDATA%\RoxyBrowser\chrome-bin 的各版本

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// 从该版本起，内核启动时要求通过 gate.roxybrowser.net 的指纹校验（仅作扫描失败时的兜底）
pub const GATE_BUILD: &str = "156.0.8078.48";

/// 指纹网关校验在 chrome.dll 里留下的标记字符串；以后版本改了路径或域名也能识别
const GATE_MARKERS: &[&[u8]] = &[b"/vgo/fingerprint/verify", b"/vgo/gateway", b"gate.roxybrowser.net"];

static GATE_CACHE: LazyLock<Mutex<HashMap<String, Option<bool>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// 从内核二进制里发现的 gate 域名（含未来新增的区域/TLD），供本地网关做域名映射
static DISCOVERED_GATE_HOSTS: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(|| Mutex::new(std::collections::HashSet::new()));

pub fn discovered_gate_hosts() -> Vec<String> {
    let mut hosts: Vec<String> = DISCOVERED_GATE_HOSTS.lock().unwrap().iter().cloned().collect();
    hosts.sort();
    hosts
}

#[derive(Clone, Debug)]
pub struct Kernel {
    pub exe: PathBuf,
    pub version: String,
}

pub fn kernel_root() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::util::home().join("AppData").join("Roaming"));
    base.join("RoxyBrowser").join("chrome-bin")
}

fn is_build(s: &str) -> bool {
    let p: Vec<&str> = s.split('.').collect();
    p.len() == 4 && p.iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
}

// 外层目录名是启动器版本，真正的 chromium 版本取自内层形如 153.0.8010.27 的目录名
fn probe(dir: &Path) -> Option<Kernel> {
    let exe = dir.join("RoxyChrome.exe");
    if !exe.exists() {
        return None;
    }
    let mut version = dir.file_name()?.to_string_lossy().into_owned();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let n = e.file_name().to_string_lossy().into_owned();
                if is_build(&n) {
                    version = n;
                    break;
                }
            }
        }
    }
    Some(Kernel { exe, version })
}

fn lead_int(s: &str) -> i64 {
    let d: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    d.parse().unwrap_or(0)
}

pub fn compare_version(a: &str, b: &str) -> Ordering {
    let pa: Vec<i64> = a.split('.').map(lead_int).collect();
    let pb: Vec<i64> = b.split('.').map(lead_int).collect();
    for i in 0..pa.len().max(pb.len()) {
        let d = pa.get(i).copied().unwrap_or(0).cmp(&pb.get(i).copied().unwrap_or(0));
        if d != Ordering::Equal {
            return d;
        }
    }
    Ordering::Equal
}

/// 所有可用内核，按版本号倒序
pub fn list() -> Vec<Kernel> {
    let root = kernel_root();
    let mut found: Vec<Kernel> = match fs::read_dir(&root) {
        Ok(rd) => rd
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter_map(|e| probe(&e.path()))
            .collect(),
        Err(_) => vec![],
    };
    found.sort_by(|a, b| compare_version(&b.version, &a.version));
    found
}

pub fn preferred(installed: &[Kernel]) -> Option<&Kernel> {
    installed.first()
}

/// 版本兜底：>= GATE_BUILD 视为需要指纹网关
pub fn needs_gate(version: &str) -> bool {
    !version.is_empty() && compare_version(version, GATE_BUILD) != Ordering::Less
}

/// 按已安装的内核文件判断是否需要指纹网关；找不到对应内核时退回版本判断
pub fn needs_gate_build(build: &str) -> bool {
    if build.is_empty() {
        return false;
    }
    let installed = list();
    match installed.iter().find(|k| k.version == build) {
        Some(kernel) => gate_capable(kernel),
        None => needs_gate(build),
    }
}

/// 内核二进制里是否带指纹网关校验。旧内核（145~154）没有这些标记，156+ 才有。
pub fn gate_capable(kernel: &Kernel) -> bool {
    detect_gate(kernel).unwrap_or_else(|| needs_gate(&kernel.version))
}

/// 扫描结果缓存；None 表示没找到可扫描的 chrome.dll，交给版本兜底
fn detect_gate(kernel: &Kernel) -> Option<bool> {
    // 156 之前没有任何版本带网关校验；跳过几百 MB 的扫描（后续版本号只会更高）
    if compare_version(&kernel.version, GATE_BUILD) == Ordering::Less {
        return Some(false);
    }
    let key = format!("{}|{}", kernel.exe.display(), kernel.version);
    if let Some(hit) = GATE_CACHE.lock().unwrap().get(&key) {
        return *hit;
    }
    let result = scan_kernel_dll(kernel);
    GATE_CACHE.lock().unwrap().insert(key, result);
    result
}

fn scan_kernel_dll(kernel: &Kernel) -> Option<bool> {
    let dir = kernel.exe.parent()?;
    let mut files = vec![dir.join("chrome.dll"), dir.join(&kernel.version).join("chrome.dll")];
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let dll = e.path().join("chrome.dll");
                if !files.contains(&dll) {
                    files.push(dll);
                }
            }
        }
    }
    let mut scanned = false;
    for file in files {
        if !file.exists() {
            continue;
        }
        let Some(hit) = file_contains_any(&file, GATE_MARKERS) else { continue };
        scanned = true;
        if hit {
            return Some(true);
        }
    }
    scanned.then_some(false)
}

/// 流式搜索大文件，避免把几百 MB 的 chrome.dll 整个读进内存。
/// 同时收集二进制里出现的 gate 域名，未来版本换 TLD/区域节点时无需改代码。
fn file_contains_any(path: &Path, needles: &[&[u8]]) -> Option<bool> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let keep = needles
        .iter()
        .map(|n| n.len())
        .max()
        .unwrap_or(1)
        .max(128)
        .saturating_sub(1);
    let mut carry: Vec<u8> = Vec::new();
    let mut found = false;
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            return Some(found);
        }
        let mut window = Vec::with_capacity(carry.len() + n);
        window.extend_from_slice(&carry);
        window.extend_from_slice(&buf[..n]);
        if !found && needles.iter().any(|needle| memchr::memmem::find(&window, needle).is_some()) {
            found = true;
        }
        collect_gate_hosts(&window);
        let start = window.len().saturating_sub(keep);
        carry.clear();
        carry.extend_from_slice(&window[start..]);
    }
}

/// 从任意内存块中提取形如 `xx.gate.roxybrowser.tld` 的域名
fn collect_gate_hosts(window: &[u8]) {
    const PREFIX: &[u8] = b"gate.roxybrowser.";
    let mut from = 0;
    while let Some(pos) = memchr::memmem::find(&window[from..], PREFIX) {
        let at = from + pos;
        let mut lo = at;
        while lo > 0 && is_host_byte(window[lo - 1]) {
            lo -= 1;
        }
        let mut hi = at + PREFIX.len();
        while hi < window.len() && is_host_byte(window[hi]) {
            hi += 1;
        }
        if hi - lo <= 100 {
            if let Ok(host) = std::str::from_utf8(&window[lo..hi]) {
                if host.contains("gate.roxybrowser.") && host.split('.').all(|label| !label.is_empty()) {
                    let mut hosts = DISCOVERED_GATE_HOSTS.lock().unwrap();
                    if hosts.len() < 64 {
                        hosts.insert(host.to_ascii_lowercase());
                    }
                }
            }
        }
        from = at + 1;
    }
}

fn is_host_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'.' || b == b'-'
}

pub fn resolve_installed<'a>(installed: &'a [Kernel], version: &str) -> Option<&'a Kernel> {
    let prefix = format!("{version}.");
    installed.iter()
        .find(|k| k.version == version || k.version.starts_with(&prefix))
        .or_else(|| preferred(installed))
}

/// 优先使用窗口指定的已安装内核。
pub fn resolve(version: &str) -> Option<Kernel> {
    resolve_installed(&list(), version).cloned()
}
