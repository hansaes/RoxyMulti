//! 窗口数据存取与内核进程管理

use crate::fingerprint;
use crate::gate;
use crate::kernels;
use crate::lumi;
use crate::proxychain::{self, Relay};
use crate::util::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// 打包后的资源目录（检测页、Xray）
pub static RES_DIR: OnceLock<PathBuf> = OnceLock::new();

/// 资源可能在的位置：打包资源目录 → exe 所在目录 → 开发时的项目根目录
pub fn resource_roots() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(d) = RES_DIR.get() {
        v.push(d.clone());
    }
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        v.push(plain_path(d));
    }
    v.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."));
    v
}

fn check_page() -> Option<PathBuf> {
    resource_roots()
        .into_iter()
        .map(|r| r.join("assets").join("check").join("index.html"))
        .find(|p| p.exists())
        .map(|p| plain_path(fs::canonicalize(&p).unwrap_or(p)))
}

// ---------- 路径 ----------
pub fn data_root() -> PathBuf {
    home().join("RoxyMulti").join("data")
}
fn profiles_dir() -> PathBuf {
    data_root().join("profiles")
}
fn profiles_file() -> PathBuf {
    data_root().join("profiles.json")
}
fn runtime_file() -> PathBuf {
    data_root().join("runtime.json")
}
fn kernel_exit_log() -> PathBuf {
    data_root().join("kernel-exits.jsonl")
}
pub fn templates_file() -> PathBuf {
    data_root().join("templates.json")
}
pub fn profile_dir(id: &str) -> PathBuf {
    profiles_dir().join(id)
}

fn ensure_dirs() {
    let _ = fs::create_dir_all(profiles_dir());
}

// ---------- 窗口清单 ----------
/// profiles.json 的读改写要串行，避免并发操作互相覆盖
pub static PROFILES_LOCK: Mutex<()> = Mutex::new(());

pub fn load_profiles() -> Vec<Value> {
    ensure_dirs();
    let Ok(text) = fs::read_to_string(profiles_file()) else { return vec![] };
    match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Array(a)) => a,
        Ok(_) => vec![],
        Err(e) => {
            eprintln!("[store] profiles.json 解析失败，按空列表处理 {e}");
            vec![]
        }
    }
}

pub fn write_json_atomic(file: &PathBuf, v: &Value) -> R<()> {
    ensure_dirs();
    let tmp = file.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    fs::write(&tmp, text).map_err(|e| format!("写入 {} 失败：{e}", tmp.display()))?;
    fs::rename(&tmp, file).map_err(|e| format!("写入 {} 失败：{e}", file.display()))
}

pub fn save_profiles(list: &[Value]) -> R<()> {
    write_json_atomic(&profiles_file(), &Value::Array(list.to_vec()))
}

pub fn remove_profile_data(id: &str) {
    let dir = profile_dir(id);
    if dir.exists() {
        let _ = fs::remove_dir_all(dir);
    }
}

// ---------- 运行中的进程 ----------
pub struct RunRec {
    pub pid: u32,
    pub port: u16,
    pub started_at: i64,
    pub kernel: String,
    pub relay: Option<Relay>,
    pub relay_port: Option<u16>,
    pub relay_pid: Option<u32>,
    /// 本次由工具拉起的进程有退出监听；重启后接管的进程要靠轮询判断存活
    pub owned: bool,
    ready: bool,
}

static RUNNING: LazyLock<Mutex<HashMap<String, RunRec>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static STARTING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// 已分配但进程尚未登记的调试端口，防止批量启动时撞端口
static PENDING_PORTS: LazyLock<Mutex<HashSet<u16>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

struct LaunchReservation(String);

impl Drop for LaunchReservation {
    fn drop(&mut self) {
        STARTING.lock().unwrap().remove(&self.0);
    }
}

fn save_runtime_locked(map: &HashMap<String, RunRec>) {
    let mut snap = Map::new();
    for (id, r) in map {
        snap.insert(
            id.clone(),
            json!({ "pid": r.pid, "port": r.port, "startedAt": r.started_at, "kernel": r.kernel, "relayPort": r.relay_port, "relayPid": r.relay_pid }),
        );
    }
    if let Err(e) = write_json_atomic(&runtime_file(), &Value::Object(snap)) {
        eprintln!("[store] 写入 runtime.json 失败 {e}");
    }
}

mod win {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };

    const STILL_ACTIVE: u32 = 259;

    pub fn exists(pid: u32) -> bool {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            ok != 0 && code == STILL_ACTIVE
        }
    }

    pub fn image_name(pid: u32) -> Option<String> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    pub fn terminate(pid: u32) {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                TerminateProcess(h, 1);
                CloseHandle(h);
            }
        }
    }
}

/// pid 仍是活着的 RoxyChrome 进程（防止 pid 号被系统复用造成误判）
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 || !win::exists(pid) {
        return false;
    }
    match win::image_name(pid) {
        Some(n) => n.to_lowercase().ends_with("roxychrome.exe"),
        None => true,
    }
}

/// 启动时把快照里仍存活的进程重新纳管
pub fn restore_running() {
    let snap = match fs::read_to_string(runtime_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let mut relays = vec![];
    let mut restored = 0;
    {
        let mut map = RUNNING.lock().unwrap();
        for (id, rec) in &snap {
            let pid = rec.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            if !is_pid_alive(pid) {
                continue;
            }
            let relay_port = as_port(rec.get("relayPort")).filter(|p| *p > 0);
            let relay_pid = rec.get("relayPid").and_then(|v| v.as_u64()).map(|v| v as u32);
            map.insert(
                id.clone(),
                RunRec {
                    pid,
                    port: as_port(rec.get("port")).unwrap_or(0),
                    started_at: rec.get("startedAt").and_then(|v| v.as_i64()).unwrap_or(0),
                    kernel: sv(rec, "kernel"),
                    relay: None,
                    relay_port,
                    relay_pid,
                    owned: false,
                    ready: true,
                },
            );
            restored += 1;
            // 内核仍指向原来的本地中转端口，要在同一端口把中转拉起来；上次遗留的 Xray 先结束
            if let Some(rp) = relay_port {
                if let Some(rpid) = relay_pid.filter(|p| *p != pid) {
                    win::terminate(rpid);
                }
                relays.push((id.clone(), rp, pid));
            }
        }
        if restored != snap.len() {
            save_runtime_locked(&map);
        }
    }
    if restored > 0 {
        println!("[store] 已重新接管 {restored} 个运行中的窗口");
    }
    if relays.is_empty() {
        return;
    }
    let profiles = load_profiles();
    for (id, rp, pid) in relays {
        let Some(profile) = profiles.iter().find(|p| sv(p, "id") == id).cloned() else { continue };
        tauri::async_runtime::spawn(async move {
            // 刚结束的 Xray 可能还占着端口，稍等再拉起
            tokio::time::sleep(Duration::from_millis(300)).await;
            match start_relay_for(&profile, rp).await {
                Ok(relay) => {
                    let mut map = RUNNING.lock().unwrap();
                    match map.get_mut(&id) {
                        Some(e) if e.pid == pid => {
                            e.relay_pid = relay.pid();
                            e.relay = Some(relay);
                            save_runtime_locked(&map);
                        }
                        _ => drop(relay),
                    }
                }
                Err(e) => eprintln!("[relay] {} 中转恢复失败 {e}", sv(&profile, "name")),
            }
        });
    }
}

async fn start_relay_for(profile: &Value, port: u16) -> R<Relay> {
    let hops = proxychain::resolve_hops(profile.get("proxy"))?;
    println!("[relay] {} {}", sv(profile, "name"), proxychain::describe_hops(&hops));
    proxychain::start_local(hops, port).await
}

/// 给内核分配 remote-debugging 端口
fn find_free_port() -> u16 {
    let used: HashSet<u16> = RUNNING.lock().unwrap().values().map(|r| r.port).collect();
    let mut pending = PENDING_PORTS.lock().unwrap();
    for p in 9300..=9900u16 {
        if used.contains(&p) || pending.contains(&p) {
            continue;
        }
        if std::net::TcpListener::bind(("127.0.0.1", p)).is_ok() {
            pending.insert(p);
            return p;
        }
    }
    9300 + (rand::random::<u16>() % 500)
}

/// 内核启动参数。RoxyChrome 忽略 --proxy-server 和系统代理，代理只能通过 lumi.conf 的 fproxy 下发
fn build_args(profile: &Value, port: u16, restoring: bool, blank: bool) -> Vec<String> {
    let id = sv(profile, "id");
    let mut args = vec![
        format!("--user-data-dir={}", profile_dir(&id).display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--no-sandbox".into(),
        "--disable-setuid-sandbox".into(),
        "--disable-backgrounding-occluded-windows".into(),
        "--disable-background-mode".into(),
        "--disable-popup-blocking".into(),
        format!("--remote-debugging-port={port}"),
    ];
    if truthy(profile.get("startMaximized")) {
        args.push("--start-maximized".into());
    } else {
        let w = if truthy(profile.get("windowWidth")) { sv(profile, "windowWidth") } else { "1280".into() };
        let h = if truthy(profile.get("windowHeight")) { sv(profile, "windowHeight") } else { "800".into() };
        args.push(format!("--window-size={w},{h}"));
        let (x, y) = (profile.get("windowX"), profile.get("windowY"));
        if x.is_some_and(|v| !v.is_null()) && y.is_some_and(|v| !v.is_null()) {
            args.push(format!("--window-position={},{}", sv(profile, "windowX"), sv(profile, "windowY")));
        }
    }
    // 语言与指纹 appLocale 对齐，避免 JS 层与内核层语言不一致
    if let Some(fp) = profile.get("fingerprint") {
        let lang = sv(fp, "appLocale");
        if !lang.is_empty() {
            args.push(format!("--lang={lang}"));
        }
    }
    if truthy(profile.get("disableGpu")) {
        args.push("--disable-gpu".into());
    }
    if truthy(profile.get("ignoreCertErrors")) {
        args.push("--ignore-certificate-errors".into());
    }
    let mut user_resolver_rules: Option<String> = None;
    for extra in sv(profile, "startupParam").split(';') {
        let t = extra.trim();
        if t.is_empty() {
            continue;
        }
        // 不允许覆盖 user-data-dir 与调试端口，否则会破坏隔离
        let key = t.split('=').next().unwrap_or("");
        if key == "--user-data-dir" || key == "--remote-debugging-port" {
            continue;
        }
        if let Some(rules) = t.strip_prefix("--host-resolver-rules=") {
            user_resolver_rules = Some(rules.to_string());
            continue;
        }
        args.push(t.to_string());
    }
    // 156+ 内核的指纹网关校验走本地回环；把 gate 域名指到本地网关端口
    let mut rules = gate::resolver_rules();
    if let Some(user) = user_resolver_rules {
        rules = Some(match rules {
            Some(local) if !local.is_empty() => format!("{user}, {local}"),
            _ => user,
        });
    }
    if let Some(rules) = rules.filter(|r| !r.is_empty()) {
        args.push(format!("--host-resolver-rules={rules}"));
    }
    // 当前 156 的指纹网络上下文不认这两个开关，真正生效的是 lumi.conf；
    // 但未来版本若改回读命令行，这里能直接兼容。
    if kernels::needs_gate_build(&sv(profile, "build")) {
        args.push(format!("--ignore-certificate-errors-spki-list={}", gate::CERT_SPKI));
    }
    if restoring {
        args.push("--restore-last-session".into());
    } else if blank {
        // 带会话包启动：先开空白页，等 Cookie 与标签页由调试协议写进去
        args.push("about:blank".into());
    } else {
        let urls = str_list(profile.get("startupUrls"));
        if urls.is_empty() {
            args.push("about:blank".into());
        } else {
            args.extend(urls);
        }
    }
    args
}

/// 内核读取的代理：链式走本地中转；单个代理直接下发；未设代理时显式下发系统代理
fn build_fproxy(profile: &Value, relay_port: Option<u16>) -> Option<Value> {
    let empty = json!({});
    let p = profile.get("proxy").filter(|v| v.is_object()).unwrap_or(&empty);
    if let Some(port) = relay_port {
        return Some(json!({ "type": "http", "host": "127.0.0.1", "port": port, "username": "", "password": "", "proxyByPassList": sv(p, "bypass") }));
    }
    if truthy(p.get("enabled")) && truthy(p.get("host")) && truthy(p.get("port")) {
        return Some(json!({
            "type": if sv(p, "type") == "socks5" { "socks5" } else { "http" },
            "host": sv(p, "host").trim(),
            "port": as_port(p.get("port")).unwrap_or(0),
            "username": sv(p, "username"),
            "password": sv(p, "password"),
            "proxyByPassList": sv(p, "bypass"),
        }));
    }
    proxychain::get_system_proxy().map(|s| {
        json!({ "type": s.kind, "host": s.host, "port": s.port, "username": s.username, "password": s.password, "proxyByPassList": "" })
    })
}

// ---------- 会话恢复 ----------
fn has_session(id: &str) -> bool {
    let dir = profile_dir(id).join("Default").join("Sessions");
    let Ok(rd) = fs::read_dir(dir) else { return false };
    rd.flatten().any(|e| {
        e.file_name().to_string_lossy().starts_with("Session_") && e.metadata().map(|m| m.len() > 0).unwrap_or(false)
    })
}

/// 把上次退出状态标成正常，避免强杀后弹「恢复页面」提示
fn prepare_session_prefs(id: &str) {
    let file = profile_dir(id).join("Default").join("Preferences");
    let Ok(text) = fs::read_to_string(&file) else { return };
    let Ok(mut prefs) = serde_json::from_str::<Value>(&text) else { return };
    let profile = obj(&mut prefs).entry("profile").or_insert_with(|| json!({}));
    let m = obj(profile);
    m.insert("exit_type".into(), Value::from("Normal"));
    m.insert("exited_cleanly".into(), Value::Bool(true));
    let _ = fs::write(&file, serde_json::to_string(&prefs).unwrap_or_default());
}

/// 每次启动前重写 lumi.conf，保证指纹与配置一致
pub fn write_fingerprint(profile: &Value, fproxy: Option<Value>) -> R<()> {
    let id = sv(profile, "id");
    let dir = profile_dir(&id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let cfg = profile.get("fingerprint").filter(|v| v.is_object()).ok_or("窗口缺少指纹配置")?;
    let mut patch = cfg.clone();
    patch["windowName"] = profile.get("name").cloned().unwrap_or(Value::Null);
    let build = if truthy(profile.get("build")) { sv(profile, "build") } else { sv(cfg, "chromeVersion") };
    if !build.is_empty() {
        patch["chromeVersion"] = Value::from(build.clone());
        fingerprint::align_ua_major(&mut patch, &build);
        // 本地指纹网关用自签名证书。内核的指纹网络上下文不认命令行开关，
        // 只认 lumi.conf 里的 ignoreCertificateErrors 才放行 gate 请求。
        // 是否带网关校验按内核二进制判断，后续新版本无需改代码。
        if kernels::needs_gate_build(&build) {
            patch["ignoreCertificateErrors"] = Value::Bool(true);
        }
    }
    let m = obj(&mut patch);
    match fproxy {
        Some(f) => {
            m.insert("fproxy".into(), f);
        }
        None => {
            m.shift_remove("fproxy");
        }
    }
    fs::write(dir.join("lumi.conf"), lumi::encrypt(&patch)).map_err(|e| format!("写入 lumi.conf 失败：{e}"))
}

pub async fn launch(profile: &mut Value) -> R<Value> {
    let id = sv(profile, "id");
    if !STARTING.lock().unwrap().insert(id.clone()) {
        return Err("窗口正在启动".into());
    }
    let _reservation = LaunchReservation(id.clone());
    if let Some(r) = launch_status(&id)? {
        return Ok(r);
    }
    let kernel = kernels::resolve(&sv(profile, "kernelVersion")).ok_or("未找到可用内核，请先在原程序中下载任意版本内核")?;
    if kernels::gate_capable(&kernel) && gate::ensure_started().is_none() {
        return Err("该内核启动前需要指纹网关校验，但本地网关初始化失败".into());
    }
    profile["build"] = Value::from(kernel.version.clone());
    if let Some(fp) = profile.get_mut("fingerprint") {
        fingerprint::align_ua_major(fp, &kernel.version);
    }

    let relay = if proxychain::needs_relay(profile.get("proxy")) { Some(start_relay_for(profile, 0).await?) } else { None };
    let fproxy = build_fproxy(profile, relay.as_ref().map(|r| r.port()));
    write_fingerprint(profile, fproxy.clone())?;

    let restoring = has_session(&id);
    prepare_session_prefs(&id);

    // 导入时带来的登录会话只注入一次：Cookie、标签页、页面存储都走调试协议
    let pending = crate::session::read_pending(&id);

    let port = find_free_port();
    let args = build_args(profile, port, restoring, pending.is_some());
    let name = sv(profile, "name");
    let proxy_desc = fproxy.as_ref().map(|f| format!("{}://{}:{}", sv(f, "type"), sv(f, "host"), sv(f, "port"))).unwrap_or_else(|| "direct".into());
    println!("[launch] {name} kernel={} port={port} proxy={proxy_desc} restore={restoring}", kernel.version);

    // 分离进程组，工具退出时窗口继续存活
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let spawned = Command::new(&kernel.exe)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            PENDING_PORTS.lock().unwrap().remove(&port);
            return Err(format!("内核启动失败：{e}"));
        }
    };
    let pid = child.id();
    let started_at = now_ms();
    {
        let mut map = RUNNING.lock().unwrap();
        map.insert(
            id.clone(),
            RunRec {
                pid,
                port,
                started_at,
                kernel: kernel.version.clone(),
                relay_port: relay.as_ref().map(|r| r.port()),
                relay_pid: relay.as_ref().and_then(|r| r.pid()),
                relay,
                owned: true,
                ready: false,
            },
        );
        save_runtime_locked(&map);
    }
    PENDING_PORTS.lock().unwrap().remove(&port);

    let watch_id = id.clone();
    let kernel_version = kernel.version.clone();
    let (notify_exit, mut exited) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let status = child.wait();
        let ended_at = now_ms();
        let exit_code = status.as_ref().ok().and_then(|s| s.code()).map(|code| format!("0x{:08X}", code as u32));
        let mut map = RUNNING.lock().unwrap();
        let run = map.get(&watch_id).filter(|r| r.pid == pid);
        let record = json!({
            "profileId": watch_id, "pid": pid, "kernel": kernel.version,
            "endedAt": ended_at, "elapsedMs": ended_at - started_at, "exitCode": exit_code,
            "waitError": status.err().map(|err| err.to_string()),
            "startupConfirmed": run.map(|r| r.ready),
        });
        let log = OpenOptions::new().create(true).append(true).open(kernel_exit_log());
        if let Err(e) = log.and_then(|mut f| writeln!(f, "{record}")) {
            eprintln!("[store] 写入内核退出日志失败 {e}");
        }
        if run.is_some() {
            map.remove(&watch_id);
            save_runtime_locked(&map);
        }
        let _ = notify_exit.send(exit_code);
    });

    let prepare = async {
        if !wait_for_devtools(port, Duration::from_secs(15)).await {
            return Err("浏览器内核的调试接口未在 15 秒内就绪".to_string());
        }
        // DevTools can respond before the browser finishes startup and exits.
        tokio::time::sleep(Duration::from_secs(3)).await;
        // 导入时带来的登录会话：先把 Cookie 与标签页注进去，再打开检测页
        let mut report = Value::Null;
        if let Some(sess) = &pending {
            match crate::session::apply(port, sess).await {
                Ok(r) => {
                    crate::session::clear_pending(&id);
                    report = r;
                }
                Err(e) => {
                    // 注入失败就留着会话包，下次启动再试
                    eprintln!("[session] {name} 登录会话注入失败 {e}");
                    report = json!({ "ok": false, "error": e });
                }
            }
        }
        if profile.get("checkPage") != Some(&Value::Bool(false)) {
            if let Some(page) = check_page() {
                open_check_tab(port, &name, &page).await;
            }
        }
        Ok::<Value, String>(report)
    };
    let exit_code = tokio::select! {
        biased;
        code = &mut exited => code.ok().flatten(),
        result = prepare => {
            let session_report = match result {
                Ok(v) => v,
                Err(error) => {
                    close(&id).await;
                    return Err(error);
                }
            };
            {
                let mut map = RUNNING.lock().unwrap();
                if let Some(run) = map.get_mut(&id).filter(|r| r.pid == pid && win::exists(pid)) {
                    run.ready = true;
                    return Ok(json!({ "id": id, "pid": pid, "port": port, "ready": true, "restoring": restoring, "session": session_report }));
                }
            }
            tokio::time::timeout(Duration::from_secs(2), &mut exited).await.ok()
                .and_then(Result::ok).flatten()
        },
    };
    let code = exit_code.as_deref().unwrap_or("未知");
    let mut error = format!("内核 {kernel_version} 在启动期间退出（退出码 {code}），详见 kernel-exits.jsonl");
    if kernels::needs_gate_build(&kernel_version) {
        if gate::port().is_some() {
            error.push_str("。指纹网关校验未通过，请检查本地网关是否被安全软件拦截");
        } else {
            error.push_str("。本地指纹网关未启动，156+ 内核无法通过启动校验");
        }
    }
    Err(error)
}

pub fn launch_status(id: &str) -> R<Option<Value>> {
    match RUNNING.lock().unwrap().get(id) {
        Some(r) if r.ready => Ok(Some(json!({ "id": id, "pid": r.pid, "already": true }))),
        Some(_) => Err("窗口正在启动".into()),
        None => Ok(None),
    }
}

async fn wait_for_devtools(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(Ok(body)) = tokio::time::timeout_at(deadline.into(), devtools_http(port, "GET", "/json/version")).await {
            if serde_json::from_str::<Value>(&body).is_ok_and(|v| !sv(&v, "webSocketDebuggerUrl").is_empty()) {
                return true;
            }
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    false
}

/// 访问内核调试接口（/json/...），返回响应体
pub(crate) async fn devtools_http(port: u16, method: &str, path: &str) -> R<String> {
    let fut = async {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| e.to_string())?;
        let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        s.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
        let mut buf = vec![];
        let mut tmp = [0u8; 8192];
        loop {
            if let Some(sep) = find_bytes(&buf, b"\r\n\r\n") {
                let head = latin1(&buf[..sep]).to_ascii_lowercase();
                let len = head.lines().find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()));
                if let Some(len) = len {
                    if buf.len() - sep - 4 >= len {
                        break;
                    }
                }
            }
            match s.read(&mut tmp).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
        }
        let sep = find_bytes(&buf, b"\r\n\r\n").ok_or("调试接口无响应")?;
        Ok::<String, String>(String::from_utf8_lossy(&buf[sep + 4..]).into_owned())
    };
    tokio::time::timeout(Duration::from_secs(3), fut).await.map_err(|_| "调试接口超时".to_string())?
}

/// 运行中窗口的调试端口
pub fn debug_port(id: &str) -> Option<u16> {
    RUNNING.lock().unwrap().get(id).map(|r| r.port).filter(|p| *p > 0)
}

/// 可以写进配置的标签页地址：只保留 http/https 与 about:blank，
/// 剔除带账号密码或明显凭据参数的地址
pub(crate) fn sanitize_tab_url(address: &str) -> Option<String> {
    if address == "about:blank" {
        return Some(address.to_owned());
    }
    let url = url::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let credential_param = |key: &str| {
        let key = key.to_ascii_lowercase();
        key.contains("token") || matches!(key.as_str(),
            "auth" | "authorization" | "code" | "credential" | "key" | "api_key" |
            "password" | "secret" | "session" | "sessionid" | "session_id" | "sid" |
            "ticket" | "sig" | "signature" | "x-amz-signature" | "x-goog-signature")
    };
    let fragment = url.fragment().unwrap_or("");
    let fragment_params = fragment.split_once('?').map_or(fragment, |(_, query)| query);
    if url.query_pairs().any(|(key, _)| credential_param(&key))
        || url::form_urlencoded::parse(fragment_params.as_bytes()).any(|(key, _)| credential_param(&key))
    {
        return None;
    }
    Some(address.to_owned())
}

/// 复用已恢复的检测页，必要时先打开新页再关闭过期的页面。
async fn open_check_tab(port: u16, name: &str, page: &PathBuf) {
    let Ok(file_url) = url::Url::from_file_path(page) else { return };
    let target = format!("{file_url}#{}", encode_uri_component(name));
    let r: R<()> = async {
        let list: Value = serde_json::from_str(&devtools_http(port, "GET", "/json/list").await?).map_err(|e| e.to_string())?;
        let tabs = list.as_array().into_iter().flatten();
        let existing = tabs.clone().find(|t| sv(t, "type") == "page" && sv(t, "url") == target);
        let cid = if let Some(tab) = existing {
            sv(tab, "id")
        } else {
            let created: Value = serde_json::from_str(&devtools_http(port, "PUT", &format!("/json/new?{}", encode_uri(&target))).await?)
                .map_err(|e| e.to_string())?;
            sv(&created, "id")
        };
        if cid.is_empty() {
            return Err("新建检测页失败".into());
        }
        let _ = devtools_http(port, "GET", &format!("/json/activate/{cid}")).await;
        for t in tabs {
            let old_id = sv(t, "id");
            if !old_id.is_empty() && old_id != cid && sv(t, "type") == "page" && sv(t, "url").contains("/assets/check/index.html") {
                let _ = devtools_http(port, "GET", &format!("/json/close/{old_id}")).await;
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = r {
        eprintln!("[check] {name} 打开检测页失败 {e}");
    }
}

/// 通过调试协议让浏览器正常退出，会话（标签页）才会完整写盘
async fn graceful_close(pid: u32, port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let sent: R<()> = async {
        let info: Value = serde_json::from_str(&devtools_http(port, "GET", "/json/version").await?).map_err(|e| e.to_string())?;
        let ws = sv(&info, "webSocketDebuggerUrl");
        let fut = async {
            let (mut sock, _) = tokio_tungstenite::connect_async(ws.as_str()).await.map_err(|e| e.to_string())?;
            sock.send(tokio_tungstenite::tungstenite::Message::text(r#"{"id":1,"method":"Browser.close"}"#))
                .await
                .map_err(|e| e.to_string())?;
            while let Some(Ok(_)) = sock.next().await {}
            Ok::<(), String>(())
        };
        let _ = tokio::time::timeout(Duration::from_secs(2), fut).await;
        Ok(())
    }
    .await;
    if sent.is_err() {
        return false;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !win::exists(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    false
}

async fn kill_tree(pid: u32) {
    let _ = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
        hide_window(&mut cmd);
        let _ = cmd.status();
    })
    .await;
}

pub async fn close(id: &str) {
    let Some((pid, port)) = RUNNING.lock().unwrap().get(id).map(|r| (r.pid, r.port)) else { return };
    if !graceful_close(pid, port).await {
        kill_tree(pid).await;
    }
    let mut map = RUNNING.lock().unwrap();
    if map.get(id).is_some_and(|r| r.pid == pid) {
        map.remove(id);
        save_runtime_locked(&map);
    }
}

/// 同步一次存活状态：接管来的进程自己退出后也要及时从列表移除
pub fn status() -> Vec<Value> {
    let mut map = RUNNING.lock().unwrap();
    let dead: Vec<String> = map.iter().filter(|(_, r)| !r.owned && !is_pid_alive(r.pid)).map(|(id, _)| id.clone()).collect();
    if !dead.is_empty() {
        for id in &dead {
            map.remove(id);
        }
        save_runtime_locked(&map);
    }
    map.iter()
        .filter(|(_, r)| r.ready)
        .map(|(id, r)| json!({ "id": id, "pid": r.pid, "port": r.port, "startedAt": r.started_at, "kernel": r.kernel }))
        .collect()
}

pub fn running_ids() -> Vec<String> {
    RUNNING.lock().unwrap().keys().cloned().collect()
}

pub fn is_running(id: &str) -> bool {
    RUNNING.lock().unwrap().contains_key(id)
}

/// 工具退出时结束所有中转（含 Xray 子进程），下次启动按 runtime.json 在原端口恢复
pub fn stop_all_relays() {
    for r in RUNNING.lock().unwrap().values_mut() {
        r.relay.take();
    }
}
