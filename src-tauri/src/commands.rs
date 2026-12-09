//! 前端调用的命令，对应旧版 Electron 的 IPC 处理

use crate::fingerprint;
use crate::kernels;
use crate::lumi;
use crate::manager as store;
use crate::proxychain;
use crate::session;
use crate::util::*;
use futures_util::{stream, StreamExt, TryStreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

// ---------- 数据 ----------
fn empty_proxy() -> Value {
    json!({ "enabled": false, "type": "http", "host": "", "port": "", "username": "", "password": "", "bypass": "",
            "upstream": { "mode": "none", "url": "" }, "autoAlign": true })
}

fn default_upstream() -> Value {
    json!({ "mode": "none", "url": "" })
}

/// { ...base, ...over }
fn merge(mut base: Value, over: Option<&Value>) -> Value {
    if let Some(Value::Object(o)) = over {
        let m = obj(&mut base);
        for (k, v) in o {
            m.insert(k.clone(), v.clone());
        }
    }
    base
}

/// 代理串转窗口代理配置
fn proxy_from_string(s: &str, upstream: &Value) -> Option<Value> {
    let hop = proxychain::parse_proxy_url(s, "http")?;
    let mut p = empty_proxy();
    p["enabled"] = Value::Bool(true);
    p["type"] = Value::from(hop.kind);
    p["link"] = Value::from(hop.link);
    p["linkName"] = Value::from(hop.name);
    p["host"] = Value::from(hop.host);
    p["port"] = Value::from(hop.port.to_string());
    p["username"] = Value::from(hop.username);
    p["password"] = Value::from(hop.password);
    p["upstream"] = if truthy(Some(upstream)) { upstream.clone() } else { default_upstream() };
    Some(p)
}

/// 读取全部窗口，并给旧数据补上编号（调用方需持有 PROFILES_LOCK）
fn load_all() -> Vec<Value> {
    let mut list = store::load_profiles();
    let mut seq = list.iter().filter_map(|p| p.get("seq").and_then(|v| v.as_i64())).max().unwrap_or(0);
    let mut dirty = false;
    for p in list.iter_mut() {
        if !truthy(p.get("seq")) {
            seq += 1;
            p["seq"] = Value::from(seq);
            dirty = true;
        }
    }
    if dirty {
        let _ = store::save_profiles(&list);
    }
    list
}

fn next_seq(list: &[Value]) -> i64 {
    list.iter().filter_map(|p| p.get("seq").and_then(|v| v.as_i64())).max().unwrap_or(0) + 1
}

fn find<'a>(list: &'a mut [Value], id: &str) -> R<&'a mut Value> {
    list.iter_mut().find(|p| sv(p, "id") == id).ok_or_else(|| "窗口不存在".to_string())
}

/// 加锁读改写 profiles.json
fn with_profiles<T>(f: impl FnOnce(&mut Vec<Value>) -> R<T>) -> R<T> {
    let _g = store::PROFILES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = load_all();
    let r = f(&mut list)?;
    store::save_profiles(&list)?;
    Ok(r)
}

fn read_profiles() -> Vec<Value> {
    let _g = store::PROFILES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_all()
}

fn profile_view(p: &Value, runs: &[Value]) -> Value {
    let id = sv(p, "id");
    let run = runs.iter().find(|r| sv(r, "id") == id);
    let mut v = p.clone();
    let m = obj(&mut v);
    m.insert("proxy".into(), merge(empty_proxy(), p.get("proxy")));
    if !truthy(p.get("tags")) {
        m.insert("tags".into(), json!([]));
    }
    if !truthy(p.get("project")) {
        m.insert("project".into(), Value::from("默认项目"));
    }
    m.insert("running".into(), Value::Bool(run.is_some()));
    m.insert("pid".into(), run.map(|r| r["pid"].clone()).unwrap_or(Value::Null));
    m.insert("port".into(), run.map(|r| r["port"].clone()).unwrap_or(Value::Null));
    m.insert("startedAt".into(), run.map(|r| r["startedAt"].clone()).unwrap_or(Value::Null));
    let summary = p.get("fingerprint").filter(|f| truthy(Some(f))).map(fingerprint::summarize).unwrap_or(Value::Null);
    m.insert("summary".into(), summary);
    m.shift_remove("fingerprint");
    v
}

fn profiles_view(list: &[Value]) -> Value {
    let runs = store::status();
    Value::Array(list.iter().map(|p| profile_view(p, &runs)).collect())
}

fn current_view() -> Value {
    profiles_view(&read_profiles())
}

// ---------- 模板 ----------
fn load_templates() -> Vec<Value> {
    std::fs::read_to_string(store::templates_file())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn save_templates(list: &[Value]) -> R<()> {
    store::write_json_atomic(&store::templates_file(), &Value::Array(list.to_vec()))
}

// ---------- IP 检测 ----------
async fn check_profile_ip(p: &mut Value) -> R<Value> {
    let proxy = p.get("proxy").cloned();
    let hops = proxychain::effective_hops(proxy.as_ref())?;
    let via = if proxy.as_ref().is_some_and(|x| truthy(x.get("enabled"))) {
        "proxy"
    } else if !hops.is_empty() {
        "system"
    } else {
        "direct"
    };
    let info = match proxychain::test_chain(&hops).await {
        Ok(info) => merge(json!({ "ok": true, "via": via }), Some(&info)),
        Err(e) => json!({ "ok": false, "via": via, "error": e }),
    };
    let mut info = info;
    info["checkedAt"] = Value::from(now_ms());
    p["ipInfo"] = info.clone();
    Ok(info)
}

fn ip_ok(p: &Value) -> bool {
    p.get("ipInfo").is_some_and(|i| truthy(i.get("ok")))
}

/// 把 src 中这些字段写回同 id 的窗口（期间别处的修改不会被覆盖）
fn write_back(id: &str, src: &Value, keys: &[&str]) -> R<()> {
    with_profiles(|list| {
        if let Ok(p) = find(list, id) {
            for k in keys {
                if let Some(v) = src.get(*k) {
                    p[*k] = v.clone();
                }
            }
        }
        Ok(())
    })
}

// ---------- 启动 ----------
async fn launch_one(id: &str) -> R<Value> {
    let mut p = {
        let mut list = read_profiles();
        find(&mut list, id)?.clone()
    };
    if truthy(p.get("deletedAt")) {
        return Err("窗口在回收站中".into());
    }
    if let Some(r) = store::launch_status(id)? {
        return Ok(r);
    }
    // 有代理且开启自动校准：先测出口，失败就不启动，避免带着错误环境上网
    let proxy = p.get("proxy").cloned().unwrap_or(Value::Null);
    if truthy(proxy.get("enabled")) && proxy.get("autoAlign") != Some(&Value::Bool(false)) {
        let info = check_profile_ip(&mut p).await?;
        if !truthy(info.get("ok")) {
            write_back(id, &p, &["ipInfo"])?;
            return Err(format!("代理不可用：{}", sv(&info, "error")));
        }
        let fp = p.get("fingerprint").cloned().unwrap_or(Value::Null);
        p["fingerprint"] = fingerprint::align_to_ip(&fp, &info);
    }
    let r = store::launch(&mut p).await?;
    p["lastOpenedAt"] = Value::from(now_ms());
    write_back(id, &p, &["ipInfo", "fingerprint", "build", "lastOpenedAt"])?;
    Ok(r)
}

// ---------- 命令 ----------
#[tauri::command]
pub async fn state() -> R<Value> {
    let sys = proxychain::get_system_proxy();
    let installed = kernels::list();
    Ok(json!({
        "profiles": current_view(),
        "kernels": installed.iter().map(|k| json!({ "version": k.version, "build": k.version, "exe": k.exe.display().to_string() })).collect::<Vec<_>>(),
        "defaultKernelVersion": kernels::preferred(&installed).map(|k| k.version.as_str()),
        "dataRoot": store::data_root().display().to_string(),
        "systemProxy": sys.map(|s| format!("{}://{}:{}", s.kind, s.host, s.port)).unwrap_or_default(),
        "templates": load_templates(),
    }))
}

#[tauri::command]
pub async fn profile_create(opts: Value) -> R<Value> {
    let count = as_f64(opts.get("count")).filter(|n| *n != 0.0 && !n.is_nan()).unwrap_or(1.0).clamp(1.0, 500.0) as usize;
    let kl = kernels::list();
    let kernel = kernels::resolve_installed(&kl, &sv(&opts, "kernelVersion")).ok_or("未找到可用内核")?;
    let proxy_lines = str_list(opts.get("proxies"));
    let upstream = opts.get("upstream").filter(|u| truthy(Some(u))).cloned().unwrap_or_else(default_upstream);
    let base_name = sv(&opts, "name").trim().to_string();

    with_profiles(|list| {
        let mut created = vec![];
        let mut seq = next_seq(list);
        for i in 0..count {
            let name = if base_name.is_empty() {
                format!("窗口-{seq:03}")
            } else if count > 1 {
                format!("{base_name}-{}", i + 1)
            } else {
                base_name.clone()
            };
            let proxy = if proxy_lines.is_empty() {
                empty_proxy()
            } else {
                let line = &proxy_lines[i % proxy_lines.len()];
                proxy_from_string(line, &upstream).ok_or_else(|| format!("代理格式无法识别：{line}"))?
            };
            let id = new_id();
            list.push(json!({
                "id": id,
                "seq": seq,
                "name": name,
                "kernelVersion": kernel.version,
                "build": kernel.version,
                "createdAt": now_ms(),
                "startupUrls": str_list(opts.get("startUrls")),
                "checkPage": opts.get("checkPage") != Some(&Value::Bool(false)),
                "startupParam": "",
                "startupUrlsEnabled": true,
                "windowWidth": if truthy(opts.get("windowWidth")) { opts["windowWidth"].clone() } else { json!(1280) },
                "windowHeight": if truthy(opts.get("windowHeight")) { opts["windowHeight"].clone() } else { json!(800) },
                "windowX": null,
                "windowY": null,
                "startMaximized": false,
                "disableGpu": false,
                "ignoreCertErrors": false,
                "proxy": proxy,
                "remark": sv(&opts, "remark"),
                "tags": opts.get("tags").filter(|t| t.is_array()).cloned().unwrap_or_else(|| json!([])),
                "project": if truthy(opts.get("project")) { opts["project"].clone() } else { json!("默认项目") },
                "favorite": false,
                "fingerprint": fingerprint::generate(&kernel.version, &name),
            }));
            created.push(id);
            seq += 1;
        }
        Ok(json!({ "created": created, "profiles": profiles_view(list) }))
    })
}

#[tauri::command]
pub async fn profile_update(ids: Value, patch: Value) -> R<Value> {
    // 只接受可编辑字段，避免把视图里的运行态/摘要写回配置
    const ALLOWED: [&str; 15] = [
        "name", "remark", "tags", "project", "favorite", "windowWidth", "windowHeight", "startupUrls",
        "kernelVersion", "startupParam", "proxy", "startMaximized", "disableGpu", "ignoreCertErrors", "checkPage",
    ];
    with_profiles(|list| {
        for id in ids_arg(&ids) {
            let p = find(list, &id)?;
            for k in ALLOWED {
                if let Some(v) = patch.get(k) {
                    p[k] = v.clone();
                }
            }
            if let Some(px) = patch.get("proxy") {
                p["proxy"] = merge(empty_proxy(), Some(px));
            }
            if patch.get("kernelVersion").is_some() {
                if let Some(k) = kernels::resolve(&sv(p, "kernelVersion")) {
                    if let Some(fp) = p.get_mut("fingerprint") {
                        fingerprint::align_ua_major(fp, &k.version);
                    }
                }
            }
        }
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn profile_fingerprint(id: String) -> R<Value> {
    let mut list = read_profiles();
    Ok(find(&mut list, &id)?.get("fingerprint").cloned().unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn profile_regenerate(id: String) -> R<Value> {
    with_profiles(|list| {
        let p = find(list, &id)?;
        let build = if truthy(p.get("build")) { sv(p, "build") } else { sv(p, "kernelVersion") };
        let mut fp = fingerprint::generate(&build, &sv(p, "name"));
        // 已有出口信息就顺带对齐，避免重掷后时区与代理不符
        if ip_ok(p) {
            fp = fingerprint::align_to_ip(&fp, &p["ipInfo"]);
        }
        p["fingerprint"] = fp;
        store::write_fingerprint(p, None)?;
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn profile_align(id: String) -> R<Value> {
    with_profiles(|list| {
        let p = find(list, &id)?;
        if !ip_ok(p) {
            return Err("请先检测出口 IP".into());
        }
        let fp = p.get("fingerprint").cloned().unwrap_or(Value::Null);
        p["fingerprint"] = fingerprint::align_to_ip(&fp, &p["ipInfo"]);
        if let Err(e) = store::write_fingerprint(p, None) {
            eprintln!("{e}");
        }
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn profile_trash(ids: Value) -> R<Value> {
    let arr = ids_arg(&ids);
    for id in &arr {
        if store::is_running(id) {
            store::close(id).await;
        }
    }
    with_profiles(|list| {
        for p in list.iter_mut() {
            if arr.contains(&sv(p, "id")) {
                p["deletedAt"] = Value::from(now_ms());
            }
        }
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn profile_restore(ids: Value) -> R<Value> {
    let arr = ids_arg(&ids);
    with_profiles(|list| {
        for p in list.iter_mut() {
            if arr.contains(&sv(p, "id")) {
                obj(p).shift_remove("deletedAt");
            }
        }
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn profile_delete(ids: Value) -> R<Value> {
    let arr = ids_arg(&ids);
    for id in &arr {
        if store::is_running(id) {
            store::close(id).await;
        }
        store::remove_profile_data(id);
    }
    with_profiles(|list| {
        list.retain(|p| !arr.contains(&sv(p, "id")));
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn profile_duplicate(id: String, count: Option<Value>) -> R<Value> {
    let n = as_f64(count.as_ref()).filter(|n| *n != 0.0 && !n.is_nan()).unwrap_or(1.0).clamp(1.0, 200.0) as usize;
    with_profiles(|list| {
        let src = find(list, &id)?.clone();
        let mut seq = next_seq(list);
        for i in 0..n {
            let name = format!("{}-副本{}", sv(&src, "name"), i + 1);
            let mut clone = src.clone();
            clone["id"] = Value::from(new_id());
            clone["seq"] = Value::from(seq);
            clone["name"] = Value::from(name.clone());
            clone["createdAt"] = Value::from(now_ms());
            obj(&mut clone).shift_remove("lastOpenedAt");
            obj(&mut clone).shift_remove("deletedAt");
            // 副本重掷指纹，保证实例之间不共享设备画像
            let mut fp = fingerprint::generate(&sv(&clone, "build"), &name);
            if ip_ok(&clone) {
                fp = fingerprint::align_to_ip(&fp, &clone["ipInfo"]);
            }
            clone["fingerprint"] = fp;
            list.push(clone);
            seq += 1;
        }
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn profile_launch(id: String) -> R<Value> {
    let r = launch_one(&id).await?;
    Ok(merge(r, Some(&json!({ "profiles": current_view() }))))
}

#[tauri::command]
pub async fn profile_launch_batch(ids: Value) -> R<Value> {
    let arr = ids_arg(&ids);
    let mut results = vec![];
    // 分批并发，避免瞬间拉满 CPU 与磁盘
    const BATCH: usize = 5;
    for (ci, chunk) in arr.chunks(BATCH).enumerate() {
        let settled = futures_util::future::join_all(chunk.iter().map(|id| launch_one(id))).await;
        for (id, r) in chunk.iter().zip(settled) {
            results.push(match r {
                Ok(_) => json!({ "id": id, "ok": true, "error": null }),
                Err(e) => json!({ "id": id, "ok": false, "error": e }),
            });
        }
        if (ci + 1) * BATCH < arr.len() {
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
    }
    Ok(json!({ "results": results, "profiles": current_view() }))
}

#[tauri::command]
pub async fn profile_close(ids: Value) -> R<Value> {
    for id in ids_arg(&ids) {
        store::close(&id).await;
    }
    Ok(current_view())
}

#[tauri::command]
pub async fn profile_close_all() -> R<Value> {
    for id in store::running_ids() {
        store::close(&id).await;
    }
    Ok(current_view())
}

/// 批量设置代理：代理串按顺序轮流分配给选中的窗口
#[tauri::command]
pub async fn profile_assign_proxies(ids: Value, lines: Value, upstream: Option<Value>, auto_align: Option<bool>) -> R<Value> {
    let proxies = str_list(Some(&lines));
    if proxies.is_empty() {
        return Err("请至少填写一条代理".into());
    }
    let upstream = upstream.unwrap_or(Value::Null);
    let parsed = proxies
        .iter()
        .map(|s| {
            let mut p = proxy_from_string(s, &upstream).ok_or_else(|| format!("代理格式无法识别：{s}"))?;
            p["autoAlign"] = Value::Bool(auto_align.unwrap_or(true));
            Ok(p)
        })
        .collect::<R<Vec<Value>>>()?;
    with_profiles(|list| {
        for (i, id) in ids_arg(&ids).iter().enumerate() {
            find(list, id)?["proxy"] = parsed[i % parsed.len()].clone();
        }
        Ok(profiles_view(list))
    })
}

#[tauri::command]
pub async fn template_save(tpl: Value) -> R<Value> {
    let name = sv(&tpl, "name").trim().to_string();
    if name.is_empty() {
        return Err("请填写模板名称".into());
    }
    let mut list = load_templates();
    let item = json!({
        "id": if truthy(tpl.get("id")) { sv(&tpl, "id") } else { new_id() },
        "name": name,
        "urls": str_list(tpl.get("urls")),
        "project": if truthy(tpl.get("project")) { tpl["project"].clone() } else { json!("默认项目") },
        "tags": tpl.get("tags").filter(|t| t.is_array()).cloned().unwrap_or_else(|| json!([])),
        "checkPage": tpl.get("checkPage") != Some(&Value::Bool(false)),
        "isDefault": truthy(tpl.get("isDefault")),
    });
    // 默认模板只能有一个
    if truthy(item.get("isDefault")) {
        for t in list.iter_mut() {
            t["isDefault"] = Value::Bool(false);
        }
    }
    match list.iter().position(|t| sv(t, "id") == sv(&item, "id")) {
        Some(i) => list[i] = item,
        None => list.push(item),
    }
    save_templates(&list)?;
    Ok(Value::Array(list))
}

#[tauri::command]
pub async fn template_delete(id: String) -> R<Value> {
    let list: Vec<Value> = load_templates().into_iter().filter(|t| sv(t, "id") != id).collect();
    save_templates(&list)?;
    Ok(Value::Array(list))
}

#[tauri::command]
pub async fn proxy_check_profiles(ids: Value) -> R<Value> {
    let arr = ids_arg(&ids);
    let targets: Vec<Value> = read_profiles().into_iter().filter(|p| arr.contains(&sv(p, "id"))).collect();
    // 最多 4 个并发
    let sem = Arc::new(tokio::sync::Semaphore::new(4));
    let jobs = targets.into_iter().map(|mut p| {
        let sem = sem.clone();
        async move {
            let _permit = sem.acquire().await;
            let r = check_profile_ip(&mut p).await;
            (p, r)
        }
    });
    let done = futures_util::future::join_all(jobs).await;
    let mut first_err = None;
    with_profiles(|list| {
        for (p, r) in &done {
            if let Err(e) = r {
                first_err.get_or_insert(e.clone());
                continue;
            }
            if let Ok(t) = find(list, &sv(p, "id")) {
                t["ipInfo"] = p["ipInfo"].clone();
            }
        }
        Ok(())
    })?;
    if let Some(e) = first_err {
        return Err(e);
    }
    Ok(current_view())
}

/// IP 探查：任意代理串 / 当前编辑中的代理 / 系统代理 / 直连
#[tauri::command]
pub async fn proxy_probe(req: Value) -> R<Value> {
    let hops = match sv(&req, "mode").as_str() {
        "direct" => vec![],
        "system" => vec![proxychain::get_system_proxy().ok_or("系统代理未开启")?],
        "string" => {
            let target = proxychain::parse_proxy_url(&sv(&req, "value"), "http").ok_or("代理格式无法识别")?;
            let mut h = proxychain::upstream_hops(req.get("upstream"))?;
            h.push(target);
            h
        }
        _ => {
            let mut px = req.get("proxy").cloned().unwrap_or_else(|| json!({}));
            px["enabled"] = Value::Bool(true);
            let h = proxychain::resolve_hops(Some(&px))?;
            if h.is_empty() {
                return Err("请先填写代理主机和端口".into());
            }
            h
        }
    };
    let mut info = proxychain::test_chain(&hops).await?;
    info["route"] = Value::from(proxychain::describe_hops(&hops));
    Ok(info)
}

#[tauri::command]
pub async fn proxy_parse(value: String) -> R<Value> {
    Ok(match proxychain::parse_proxy_url(&value, "http") {
        None => Value::Null,
        Some(h) => json!({
            "type": h.kind, "host": h.host, "port": h.port.to_string(), "username": h.username, "password": h.password,
            "link": h.link, "linkName": h.name,
        }),
    })
}

#[tauri::command]
pub async fn open_data_dir(app: AppHandle) -> R<()> {
    let dir = store::data_root();
    let _ = std::fs::create_dir_all(&dir);
    app.opener().open_path(dir.display().to_string(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_external(app: AppHandle, url: String) -> R<()> {
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

pub(crate) async fn export_profiles_data(ids: Value) -> R<Value> {
    let wanted = ids_arg(&ids);
    let profiles = read_profiles()
        .into_iter()
        .filter(|p| !truthy(p.get("deletedAt")))
        .filter(|p| wanted.is_empty() || wanted.contains(&sv(p, "id")));
    // 窗口在运行就顺带导出 Cookie、标签页与页面存储，导入方打开即还原登录状态
    let collected: Vec<(Value, bool, Vec<String>)> = stream::iter(profiles)
        .map(|mut p| async move {
            let id = sv(&p, "id");
            let mut has_session = false;
            let mut warnings: Vec<String> = vec![];
            match session::collect(&id).await {
                Ok(Some(sess)) => {
                    let urls: Vec<String> = sess
                        .get("tabs")
                        .and_then(|t| t.as_array())
                        .map(|a| a.iter().map(|t| sv(t, "url")).filter(|u| !u.is_empty()).collect())
                        .unwrap_or_default();
                    if !urls.is_empty() {
                        p["startupUrls"] = json!(urls);
                    }
                    warnings.extend(str_list(sess.get("warnings")));
                    let non_empty = |key: &str| {
                        sess.get(key).and_then(|v| v.as_array()).map_or(false, |a| !a.is_empty())
                    };
                    has_session = non_empty("cookies") || non_empty("tabs");
                    p["session"] = Value::from(lumi::encrypt(&sess));
                }
                Ok(None) => warnings.push("窗口未打开，只导出了配置（Cookie 与标签页需在窗口运行时导出）".into()),
                Err(e) => warnings.push(format!("登录会话读取失败：{e}")),
            }
            if !has_session {
                obj(&mut p).shift_remove("session");
            }
            p["fingerprint"] = p.get("fingerprint").filter(|f| truthy(Some(f)))
                .map(|f| Value::from(lumi::encrypt(f))).unwrap_or(Value::Null);
            Ok::<_, String>((p, has_session, warnings))
        })
        .buffered(8)
        .try_collect()
        .await?;

    let mut payload = Vec::with_capacity(collected.len());
    let mut warnings: Vec<String> = vec![];
    let mut sessions = 0;
    for (p, has_session, w) in collected {
        if has_session {
            sessions += 1;
        }
        let name = sv(&p, "name");
        warnings.extend(w.into_iter().map(|w| format!("「{name}」{w}")));
        payload.push(p);
    }
    Ok(json!({ "version": 2, "exportedAt": now_ms(), "profiles": payload, "sessions": sessions, "warnings": warnings }))
}

#[tauri::command]
pub async fn export_profiles(app: AppHandle, ids: Value) -> R<Value> {
    let mut dialog = app
        .dialog()
        .file()
        .set_title("导出窗口配置")
        .set_file_name(format!("roxymulti-{}.json", now_ms()))
        .add_filter("JSON", &["json"]);
    if let Ok(desk) = app.path().desktop_dir() {
        dialog = dialog.set_directory(desk);
    }
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    let picked = tokio::task::spawn_blocking(move || dialog.blocking_save_file()).await.map_err(|e| e.to_string())?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else { return Ok(json!({ "saved": false })) };
    let payload = export_profiles_data(ids).await?;
    let count = payload["profiles"].as_array().map_or(0, Vec::len);
    let sessions = payload["sessions"].as_u64().unwrap_or(0);
    let warnings = payload.get("warnings").cloned().unwrap_or_else(|| json!([]));
    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("写入失败：{e}"))?;
    Ok(json!({ "saved": true, "path": path.display().to_string(), "count": count, "sessions": sessions, "warnings": warnings }))
}

#[tauri::command]
pub async fn import_profiles(app: AppHandle) -> R<Value> {
    let mut dialog = app.dialog().file().set_title("导入窗口配置").add_filter("JSON", &["json"]);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    let picked = tokio::task::spawn_blocking(move || dialog.blocking_pick_file()).await.map_err(|e| e.to_string())?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else { return Ok(json!({ "imported": 0 })) };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("读取失败：{e}"))?;
    import_profiles_data(&text)
}

pub(crate) fn import_profiles_data(text: &str) -> R<Value> {
    let raw: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("文件格式不正确：{e}"))?;
    let incoming = match &raw {
        Value::Array(a) => a.clone(),
        v => v.get("profiles").and_then(|p| p.as_array()).cloned().ok_or("文件格式不正确")?,
    };
    let mut warnings: Vec<String> = vec![];
    let mut sessions = 0usize;
    let mut out = with_profiles(|list| {
        let mut seq = next_seq(list);
        for item in &incoming {
            let name = if truthy(item.get("name")) { sv(item, "name") } else { "导入窗口".into() };
            let fp = item
                .get("fingerprint")
                .and_then(|f| f.as_str())
                .and_then(|s| lumi::decrypt(s).ok())
                .unwrap_or_else(|| {
                    let build = if truthy(item.get("build")) { sv(item, "build") } else { "153.0.8010.27".into() };
                    fingerprint::generate(&build, &name)
                });
            let mut p = item.clone();
            let id = new_id();
            p["id"] = Value::from(id.clone());
            p["seq"] = Value::from(seq);
            p["createdAt"] = Value::from(now_ms());
            p["fingerprint"] = fp;
            p["proxy"] = merge(empty_proxy(), item.get("proxy"));
            obj(&mut p).shift_remove("deletedAt");
            obj(&mut p).shift_remove("lastOpenedAt");
            // 登录会话：解密后暂存进新窗口的数据目录，首次启动时由内核写入 Cookie 并复原标签页
            if let Some(b64) = item.get("session").and_then(|s| s.as_str()).filter(|s| !s.trim().is_empty()) {
                match lumi::decrypt(b64) {
                    Ok(sess) => match crate::session::write_pending(&id, &sess) {
                        Ok(()) => sessions += 1,
                        Err(e) => warnings.push(format!("「{name}」登录会话保存失败：{e}")),
                    },
                    Err(e) => warnings.push(format!("「{name}」登录会话无法解密：{e}")),
                }
            }
            obj(&mut p).shift_remove("session");
            list.push(p);
            seq += 1;
        }
        Ok(json!({ "imported": incoming.len(), "sessions": sessions, "profiles": profiles_view(list) }))
    })?;
    out["warnings"] = json!(warnings);
    Ok(out)
}
