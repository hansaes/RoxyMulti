//! 测试：UA 对齐单测；network_live / e2e_commands 需真实网络与内核，手动运行：
//! cargo test -- --ignored --nocapture
use crate::{fingerprint, proxychain, xray};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

#[tokio::test]
async fn shadowrocket_vless_reality_matches_standard_link() {
    let id = "00000000-0000-4000-8000-000000000001";
    let authority = STANDARD.encode(format!("none:{id}@proxy.example:8443"));
    let legacy = format!("vless://{authority}?remarks=Test%20node&tls=1&peer=sni.example&udp=1&xtls=2&pbk=test-key&sid=00112233&fingerprint=firefox");
    let standard = format!("vless://{id}@proxy.example:8443?security=reality&flow=xtls-rprx-vision&sni=sni.example&pbk=test-key&sid=00112233&fp=firefox#Test%20node");

    let parsed = crate::commands::proxy_parse(legacy.clone()).await.unwrap();
    let imported = xray::parse_link(&legacy).unwrap();
    let expected = xray::parse_link(&standard).unwrap();
    assert_eq!(parsed["host"], "proxy.example");
    assert_eq!(parsed["port"], "8443");
    assert_eq!(parsed["linkName"], "Test node");
    assert_eq!(imported.outbound, expected.outbound);
    assert!(xray::parse_link("vless://invalid").is_err());
}

#[test]
fn ua_major_follows_kernel() {
    let mut fp = fingerprint::generate("153.0.8010.27", "x");
    fingerprint::align_ua_major(&mut fp, "154.0.1.2");
    assert!(fp["userAgent"].as_str().unwrap().contains("Chrome/154.0.0.0"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn network_live() {
    let sys = proxychain::get_system_proxy();
    println!("system proxy: {:?}", sys.as_ref().map(|h| format!("{}://{}:{}", h.kind, h.host, h.port)));
    match proxychain::test_chain(&[]).await {
        Ok(v) => println!("direct: {} {} {}ms", v["ip"], v["countryCode"], v["ms"]),
        Err(e) => println!("direct failed: {e}"),
    }
    let sys = sys.expect("需要系统代理");
    let v = proxychain::test_chain(&[sys.clone()]).await.expect("via system proxy");
    println!("via system: {} {} {}ms", v["ip"], v["countryCode"], v["ms"]);

    // 本地中转：再经中转查询一次（链：中转 -> 系统代理）
    let relay = proxychain::start_relay(vec![sys.clone()], 0).await.unwrap();
    let local = proxychain::parse_proxy_url(&format!("127.0.0.1:{}", relay.port()), "http").unwrap();
    let v = proxychain::test_chain(&[local]).await.expect("via relay");
    println!("via native relay port {}: {} {}", relay.port(), v["ip"], v["countryCode"]);
    std::fs::write("D:/code/roxy-compat/relay_port.txt", relay.port().to_string()).unwrap();
    // 留时间给外部 curl 走 HTTPS(CONNECT) 与普通 HTTP
    tokio::time::sleep(std::time::Duration::from_secs(12)).await;
    drop(relay);

    // Xray：用系统代理作为唯一一跳，验证进程拉起/就绪/关闭
    let x = xray::start(&[sys], 0).await.expect("xray start");
    let local = proxychain::parse_proxy_url(&format!("127.0.0.1:{}", x.port), "http").unwrap();
    let v = proxychain::test_chain(&[local]).await.expect("via xray");
    println!("via xray pid {}: {} {}", x.pid, v["ip"], v["countryCode"]);
    let pid = x.pid;
    x.close();
    println!("xray exited after close: {}", std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}")]).output().map(|o| !String::from_utf8_lossy(&o.stdout).contains("xray")).unwrap_or(false));
}

/// 端到端：在临时数据目录里走一遍 新建 → 启动 → 状态 → 关闭 → 复制 → 重掷 → 删除
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_commands() {
    use crate::commands as c;
    let tmp = std::env::temp_dir().join(format!("roxy-e2e-{}", crate::util::now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::env::set_var("USERPROFILE", &tmp);
    println!("data root: {}", crate::manager::data_root().display());

    let st = c::state().await.unwrap();
    println!("kernels: {}", st["kernels"].as_array().unwrap().iter().map(|k| k["version"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(", "));
    let created = c::profile_create(json!({ "name": "e2e", "count": 2, "kernelVersion": "", "startUrls": ["about:blank"], "checkPage": true })).await.unwrap();
    let ids: Vec<String> = created["created"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    println!("created {:?}, names {:?}", ids, created["profiles"].as_array().unwrap().iter().map(|p| p["name"].clone()).collect::<Vec<_>>());

    // 编辑：改内核版本到最老的一个，启动后 UA 应跟随
    let oldest = st["kernels"].as_array().unwrap().last().unwrap()["version"].as_str().unwrap().to_string();
    c::profile_update(json!([ids[0].clone()]), json!({ "kernelVersion": oldest, "running": true })).await.unwrap();

    let r = c::profile_launch(ids[0].clone()).await.unwrap();
    println!("launch: pid={} port={} ready={}", r["pid"], r["port"], r["ready"]);
    let port = r["port"].as_u64().unwrap();
    let view = r["profiles"].as_array().unwrap().iter().find(|p| p["id"] == ids[0]).unwrap().clone();
    println!("running={} build={} ua={}", view["running"], view["build"], view["summary"]["userAgent"]);
    let lumi_txt = std::fs::read_to_string(crate::manager::profile_dir(&ids[0]).join("lumi.conf")).unwrap();
    let lumi = crate::lumi::decrypt(&lumi_txt).unwrap();
    println!("lumi.conf chromeVersion={} ua={} fproxy={}", lumi["chromeVersion"], lumi["userAgent"], lumi["fproxy"]);

    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let tabs = browser_tabs(port).await;
    for tab in tabs.iter().filter(|tab| tab["type"] == "page" && !is_check_tab(tab)) {
        let id = tab["id"].as_str().unwrap();
        browser_get(port, &format!("/json/close/{id}")).await;
    }
    let tabs = browser_tabs(port).await;
    assert_eq!(tabs.iter().filter(|tab| tab["type"] == "page").count(), 1);
    let old_check = tabs.iter().find(|tab| is_check_tab(tab)).unwrap();

    let again = c::profile_launch(ids[0].clone()).await.unwrap();
    println!("second launch already={}", again["already"]);

    let t0 = std::time::Instant::now();
    let after = c::profile_close(json!([ids[0].clone()])).await.unwrap();
    let still = after.as_array().unwrap().iter().find(|p| p["id"] == ids[0]).unwrap()["running"].clone();
    println!("closed in {:?}, running={still}, pid alive={}", t0.elapsed(), crate::manager::is_pid_alive(r["pid"].as_u64().unwrap() as u32));
    let sess = crate::manager::profile_dir(&ids[0]).join("Default").join("Sessions");
    println!("session files after graceful close: {}", std::fs::read_dir(&sess).map(|d| d.count()).unwrap_or(0));

    let log_path = crate::manager::data_root().join("kernel-exits.jsonl");
    let log = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if let Ok(log) = std::fs::read_to_string(&log_path) {
                if log.ends_with('\n') {
                    return log;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }).await.expect("内核退出日志未写入");
    let exit: Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
    assert_eq!(exit["pid"], r["pid"]);
    assert_eq!(exit["kernel"], oldest);
    assert!(exit["exitCode"].as_str().unwrap().starts_with("0x"));

    let restored = c::profile_launch(ids[0].clone()).await.unwrap();
    assert_eq!(restored["restoring"], true);
    let restored_port = restored["port"].as_u64().unwrap();
    let mut last_tabs = Vec::new();
    let tabs = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            last_tabs = browser_tabs(restored_port).await;
            if last_tabs.iter().filter(|t| is_check_tab(t)).count() == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }).await;
    c::profile_close(json!([ids[0].clone()])).await.unwrap();
    assert!(tabs.is_ok(), "会话恢复后未收敛到一个检测页: {last_tabs:?}");
    let checks: Vec<_> = last_tabs.iter().filter(|tab| is_check_tab(tab)).collect();
    assert_eq!(checks.len(), 1);
    assert_ne!(checks[0]["id"], old_check["id"]);

    let dup = c::profile_duplicate(ids[1].clone(), Some(json!(2))).await.unwrap();
    println!("after duplicate: {} profiles, seqs {:?}", dup.as_array().unwrap().len(), dup.as_array().unwrap().iter().map(|p| p["seq"].clone()).collect::<Vec<_>>());
    let before = c::profile_fingerprint(ids[1].clone()).await.unwrap()["macAddress"].clone();
    c::profile_regenerate(ids[1].clone()).await.unwrap();
    let after_fp = c::profile_fingerprint(ids[1].clone()).await.unwrap()["macAddress"].clone();
    println!("regenerate mac {before} -> {after_fp}");
    let parsed = c::proxy_parse("socks5://u:p@1.2.3.4:1080".into()).await.unwrap();
    println!("parse: {parsed}");
    c::profile_trash(json!([ids[1].clone()])).await.unwrap();
    let all = c::profile_delete(json!(ids.clone())).await.unwrap();
    println!("after delete: {} profiles, dir0 exists={}", all.as_array().unwrap().len(), crate::manager::profile_dir(&ids[0]).exists());
    let tpl = c::template_save(json!({ "name": "t1", "urls": ["https://a.com", " "], "isDefault": true })).await.unwrap();
    println!("templates: {tpl}");
    let _ = std::fs::remove_dir_all(&tmp);
}

fn is_check_tab(tab: &Value) -> bool {
    tab["type"] == "page" && tab["url"].as_str().is_some_and(|url| url.contains("/assets/check/index.html"))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn gate_kernel_launches_through_local_gateway() {
    use crate::{commands as c, kernels, manager};
    let installed = kernels::list();
    assert!(installed.iter().any(|k| k.version == kernels::GATE_BUILD));
    let tmp = std::env::temp_dir().join(format!("roxy-gate-launch-{}", crate::util::now_ms()));
    std::env::set_var("USERPROFILE", &tmp);

    let created = c::profile_create(json!({
        "name": "gate launch", "kernelVersion": kernels::GATE_BUILD, "checkPage": false,
    })).await.unwrap();
    let id = created["created"][0].as_str().unwrap();
    let launched = c::profile_launch(id.into()).await.expect("156 内核应能通过本地指纹网关启动");
    println!("gate kernel launched: pid={} port={}", launched["pid"], launched["port"]);
    let lumi = crate::lumi::decrypt(
        &std::fs::read_to_string(manager::profile_dir(id).join("lumi.conf")).unwrap(),
    )
    .unwrap();
    assert_eq!(lumi["ignoreCertificateErrors"], true, "156 内核需要信任本地网关证书");
    manager::close(id).await;
    let _ = std::fs::remove_dir_all(&tmp);
}

/// 并发拉起多个 156 内核，验证共享的本地网关与 SChannel 凭据可同时握手
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn gate_kernel_concurrent_launch() {
    use crate::{commands as c, kernels, manager};
    let tmp = std::env::temp_dir().join(format!("roxy-gate-multi-{}", crate::util::now_ms()));
    std::env::set_var("USERPROFILE", &tmp);
    let created = c::profile_create(json!({
        "name": "gate multi", "count": 3, "kernelVersion": kernels::GATE_BUILD, "checkPage": false,
    })).await.unwrap();
    let ids: Vec<String> = created["created"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let (a, b, d) = tokio::join!(
        c::profile_launch(ids[0].clone()),
        c::profile_launch(ids[1].clone()),
        c::profile_launch(ids[2].clone()),
    );
    for r in [a, b, d] {
        let launched = r.expect("并发启动的 156 内核都应通过本地网关");
        println!("launched pid={} port={}", launched["pid"], launched["port"]);
    }
    c::profile_close(json!(&ids)).await.unwrap();
    for id in &ids {
        assert!(!manager::is_running(id));
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn preferred_picks_newest_kernel() {
    use crate::kernels::{self, Kernel};
    let make = |version: &str| Kernel { exe: Default::default(), version: version.into() };
    let gate = make(kernels::GATE_BUILD);
    let old = make("154.0.8037.44");
    assert_eq!(kernels::preferred(&[gate.clone(), old.clone()]).unwrap().version, gate.version);
    assert_eq!(kernels::preferred(&[make("157.0.1.2"), gate, old]).unwrap().version, "157.0.1.2");
    assert!(kernels::needs_gate(kernels::GATE_BUILD));
    assert!(!kernels::needs_gate("154.0.8037.44"));
}

/// 网关需求按内核二进制识别：装了的机器上验证 156 需要、154 不需要
#[test]
fn gate_capability_follows_kernel_binary() {
    use crate::kernels;
    let installed = kernels::list();
    if let Some(kernel) = installed.iter().find(|k| k.version == kernels::GATE_BUILD) {
        assert!(kernels::gate_capable(kernel), "156 内核应识别为需要指纹网关");
        let hosts = kernels::discovered_gate_hosts();
        assert!(!hosts.is_empty(), "应从内核二进制里提取到 gate 域名：{hosts:?}");
        assert!(hosts.iter().all(|h| h.contains("gate.roxybrowser.")), "{hosts:?}");
        println!("discovered gate hosts: {hosts:?}");
    }
    if let Some(kernel) = installed.iter().find(|k| k.version.starts_with("154.")) {
        assert!(!kernels::gate_capable(kernel), "154 内核不应被强制走指纹网关");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn export_live_tabs_round_trip() {
    use crate::commands as c;
    use tokio::io::AsyncWriteExt;
    let tmp = std::env::temp_dir().join(format!("roxy-tab-export-{}", crate::util::now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::env::set_var("USERPROFILE", &tmp);

    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = server.accept().await {
            tokio::spawn(async move {
                let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK").await;
            });
        }
    });
    let urls = [format!("{origin}/first?view=list#top"), format!("{origin}/second")];
    let kernel = std::env::var("ROXY_TEST_KERNEL").unwrap_or_default();
    let created = c::profile_create(json!({ "name": "tab export", "kernelVersion": kernel, "checkPage": false })).await.unwrap();
    let id = created["created"][0].as_str().unwrap();
    let launch = c::profile_launch(id.into()).await.unwrap();
    let port = launch["port"].as_u64().unwrap();
    for address in urls.iter().cloned().chain([format!("{origin}/auth?access_token=test-fixture")]) {
        let path = format!("/json/new?{}", crate::util::encode_uri_component(&address));
        browser_request(port, "PUT", &path).await;
    }
    let exported = c::export_profiles_data(json!([id])).await;
    c::profile_close(json!([id])).await.unwrap();
    let exported = exported.unwrap();
    let startup = exported["profiles"][0]["startupUrls"].as_array().unwrap();
    assert!(urls.iter().all(|address| startup.contains(&json!(address))));
    assert!(startup.iter().all(|address| !address.as_str().unwrap().contains("access_token")));

    let imported = c::import_profiles_data(&exported.to_string()).unwrap();
    assert_eq!(imported["imported"], 1);
    let imported_id = imported["profiles"].as_array().unwrap().iter()
        .filter_map(|profile| profile["id"].as_str()).find(|new_id| *new_id != id).unwrap();
    let restored = c::profile_launch(imported_id.into()).await.unwrap();
    let port = restored["port"].as_u64().unwrap();
    let tabs = browser_tabs(port).await;
    c::profile_close(json!([imported_id])).await.unwrap();
    assert!(urls.iter().all(|address| tabs.iter().any(|tab| tab["url"] == address.as_str())));
    println!("kernel {} restored both exported pages", restored["profiles"].as_array().unwrap().iter()
        .find(|profile| profile["id"] == imported_id).unwrap()["build"]);
}

async fn browser_tabs(port: u64) -> Vec<Value> {
    serde_json::from_str(&browser_get(port, "/json/list").await).unwrap()
}

async fn browser_get(port: u64, path: &str) -> String {
    browser_request(port, "GET", path).await
}

async fn browser_request(port: u64, method: &str, path: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port as u16)).await.unwrap();
    let request = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    s.write_all(request.as_bytes()).await.unwrap();
    let mut buf = vec![];
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), s.read_to_end(&mut buf)).await;
    let text = String::from_utf8_lossy(&buf).to_string();
    text[text.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0)..].to_string()
}

/// 会话往返：A 窗口写 Cookie + localStorage/sessionStorage → 导出 → B 窗口导入，
/// 打开后页面应一比一还原。手动运行：cargo test -- --ignored --nocapture e2e_session_roundtrip
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_session_roundtrip() {
    use crate::commands as c;
    let tmp = std::env::temp_dir().join(format!("roxy-sess-{}", crate::util::now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::env::set_var("USERPROFILE", &tmp);

    let site_port = serve_local();
    let page = format!("http://127.0.0.1:{site_port}/index.html");

    // A 窗口：访问本地站点并写入登录态
    let created = c::profile_create(json!({ "name": "sess-a", "count": 1, "startUrls": [], "checkPage": false })).await.unwrap();
    let id = created["created"][0].as_str().unwrap().to_string();
    let launched = c::profile_launch(id.clone()).await.unwrap();
    let port = launched["port"].as_u64().unwrap();

    let tab: Value = serde_json::from_str(&browser_request(port, "PUT", &format!("/json/new?{page}")).await).unwrap();
    let ws = tab["webSocketDebuggerUrl"].as_str().unwrap().to_string();
    for _ in 0..50 {
        if eval_in(&ws, "document.readyState").await == "complete" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    eval_in(&ws, "localStorage.setItem('k','v1'); sessionStorage.setItem('s','v2'); 'ok'").await;

    let version: Value = serde_json::from_str(&browser_get(port, "/json/version").await).unwrap();
    let browser_ws = version["webSocketDebuggerUrl"].as_str().unwrap().to_string();
    {
        let mut cdp = crate::session::Cdp::connect(&browser_ws).await.unwrap();
        cdp.call(
            "Storage.setCookies",
            json!({ "cookies": [{ "name": "roxy", "value": "sess", "url": format!("http://127.0.0.1:{site_port}/"), "path": "/" }] }),
        )
        .await
        .unwrap();
    }

    let exported = c::export_profiles_data(json!([id])).await.unwrap();
    assert_eq!(exported["version"], 2);
    let profile = &exported["profiles"][0];
    let enc = profile["session"].as_str().expect("导出应包含会话包");
    let sess = crate::lumi::decrypt(enc).unwrap();
    let cookies = sess["cookies"].as_array().unwrap();
    assert!(cookies.iter().any(|c| c["name"] == "roxy" && c["value"] == "sess"), "Cookie 未导出：{cookies:?}");
    let tabs = sess["tabs"].as_array().unwrap();
    assert!(tabs.iter().any(|t| t["url"] == page.as_str()), "标签页未导出：{tabs:?}");
    assert!(tabs.iter().any(|t| t["storage"]["local"]["k"] == "v1"), "localStorage 未导出：{tabs:?}");

    // 导入到新窗口，首次启动注入
    let imported = c::import_profiles_data(&exported.to_string()).unwrap();
    assert_eq!(imported["imported"], 1);
    let new_id = imported["profiles"].as_array().unwrap().iter()
        .filter_map(|p| p["id"].as_str()).find(|x| *x != id).unwrap().to_string();
    assert!(crate::manager::profile_dir(&new_id).join("session.json").exists(), "会话包应随导入落地");
    assert!(imported["warnings"].as_array().map_or(true, |w| w.is_empty()), "导入告警：{:?}", imported["warnings"]);

    c::profile_close(json!([id])).await.unwrap();
    let restored = c::profile_launch(new_id.clone()).await.unwrap();
    println!("session report: {}", restored["session"]);
    let port2 = restored["port"].as_u64().unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;

    let tabs2 = browser_tabs(port2).await;
    let target = tabs2.iter()
        .find(|t| t["type"] == "page" && t["url"] == page.as_str())
        .unwrap_or_else(|| panic!("导入后应打开导出的标签页：{tabs2:?}"));
    let ws2 = target["webSocketDebuggerUrl"].as_str().unwrap();
    let state = eval_in(ws2, "JSON.stringify({c: document.cookie, k: localStorage.getItem('k'), s: sessionStorage.getItem('s')})").await;
    println!("restored page state: {state}");
    let state: Value = serde_json::from_str(&state).unwrap();
    assert!(state["c"].as_str().unwrap_or("").contains("roxy=sess"), "Cookie 未还原：{state}");
    assert_eq!(state["k"], "v1", "localStorage 未还原：{state}");
    assert_eq!(state["s"], "v2", "sessionStorage 未还原：{state}");
    assert!(!crate::manager::profile_dir(&new_id).join("session.json").exists(), "注入成功后应清掉一次性会话包");

    c::profile_close(json!([new_id])).await.unwrap();
    println!("session roundtrip ok");
}

/// 本地静态页，给会话测试的 Cookie / localStorage 一个真实 http 源
fn serve_local() -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let body = "<!doctype html><html><head><meta charset=\"utf-8\"><title>probe</title></head><body>probe</body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });
    port
}

/// 在调试通道上执行一段 JS，取回 ByValue 结果的字符串形式
async fn eval_in(ws: &str, js: &str) -> String {
    let mut cdp = crate::session::Cdp::connect(ws).await.unwrap();
    let r = cdp.call("Runtime.evaluate", json!({ "expression": js, "returnByValue": true })).await.unwrap();
    r["result"]["value"].as_str().unwrap_or("").to_string()
}
