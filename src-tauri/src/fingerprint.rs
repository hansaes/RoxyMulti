//! 生成内部自洽的设备画像，字段结构与官方 lumi.conf 一致

use crate::util::{fixed, num, sv};
use rand::Rng;
use serde_json::{json, Value};

fn rnd(n: usize) -> usize {
    rand::thread_rng().gen_range(0..n)
}
fn pick<T: Copy>(a: &[T]) -> T {
    a[rnd(a.len())]
}
fn pick_weighted<T: Copy>(pairs: &[(T, u32)]) -> T {
    let total: u32 = pairs.iter().map(|p| p.1).sum();
    let mut r = rand::thread_rng().gen::<f64>() * total as f64;
    for (v, w) in pairs {
        r -= *w as f64;
        if r <= 0.0 {
            return *v;
        }
    }
    pairs[pairs.len() - 1].0
}
pub fn rand_hex(len: usize) -> String {
    (0..len).map(|_| format!("{:X}", rnd(16))).collect()
}
fn rand_int(min: i64, max: i64) -> i64 {
    rand::thread_rng().gen_range(min..=max)
}
fn rand_float(min: f64, max: f64) -> f64 {
    rand::thread_rng().gen::<f64>() * (max - min) + min
}

// ---------- 系统画像 ----------
#[derive(Clone, Copy)]
struct OsP {
    ua_token: &'static str,
    platform: &'static str,
    meta_platform: &'static str,
    platform_version: &'static str,
}

fn os_profile(name: &str) -> OsP {
    match name {
        "Windows 10" => OsP { ua_token: "Windows NT 10.0; Win64; x64", platform: "Win32", meta_platform: "Windows", platform_version: "10.0.0" },
        "macOS 14" => OsP { ua_token: "Macintosh; Intel Mac OS X 10_15_7", platform: "MacIntel", meta_platform: "macOS", platform_version: "14.0.0" },
        _ => OsP { ua_token: "Windows NT 10.0; Win64; x64", platform: "Win32", meta_platform: "Windows", platform_version: "15.0.0" },
    }
}

// 显卡池：vendor 与 renderer 必须成对，不能交叉
#[derive(Clone, Copy)]
struct Gpu {
    vendor: &'static str,
    angle: &'static str,
    renderers: &'static [&'static str],
}

const GPU_POOL: [Gpu; 3] = [
    Gpu {
        vendor: "Google Inc. (NVIDIA)",
        angle: "NVIDIA",
        renderers: &[
            "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (NVIDIA, NVIDIA GeForce RTX 2060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (NVIDIA, NVIDIA GeForce GTX 1660 SUPER Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (NVIDIA, NVIDIA GeForce GTX 1050 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)",
        ],
    },
    Gpu {
        vendor: "Google Inc. (AMD)",
        angle: "AMD",
        renderers: &[
            "ANGLE (AMD, AMD Radeon RX 580 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (AMD, AMD Radeon RX 6600 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (AMD, AMD Radeon(TM) Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (AMD, AMD Radeon Vega 8 Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)",
        ],
    },
    Gpu {
        vendor: "Google Inc. (Intel)",
        angle: "Intel",
        renderers: &[
            "ANGLE (Intel, Intel(R) UHD Graphics 620 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (Intel, Intel(R) UHD Graphics 630 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (Intel, Intel(R) Iris(R) Xe Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)",
            "ANGLE (Intel, Intel(R) HD Graphics 520 Direct3D11 vs_5_0 ps_5_0, D3D11)",
        ],
    },
];

// 时区与语言、地理坐标保持同源
#[derive(Clone, Copy)]
struct Locale {
    lang: &'static str,
    accept: &'static str,
    tz: &'static str,
    lat: f64,
    lon: f64,
    voices: &'static [&'static str],
}

const US_VOICES: &[&str] = &["Microsoft David - English (United States)", "Microsoft Mark - English (United States)", "Microsoft Zira - English (United States)"];

const LOCALES: [Locale; 10] = [
    Locale { lang: "en-US", accept: "en-US,en;q=0.9", tz: "America/New_York", lat: 40.7128, lon: -74.0060, voices: US_VOICES },
    Locale { lang: "en-US", accept: "en-US,en;q=0.9", tz: "America/Los_Angeles", lat: 34.0522, lon: -118.2437, voices: US_VOICES },
    Locale { lang: "en-US", accept: "en-US,en;q=0.9", tz: "America/Chicago", lat: 41.8781, lon: -87.6298, voices: US_VOICES },
    Locale { lang: "en-GB", accept: "en-GB,en;q=0.9", tz: "Europe/London", lat: 51.5074, lon: -0.1278, voices: &["Microsoft George - English (United Kingdom)", "Microsoft Hazel - English (United Kingdom)", "Microsoft Susan - English (United Kingdom)"] },
    Locale { lang: "de-DE", accept: "de-DE,de;q=0.9,en;q=0.8", tz: "Europe/Berlin", lat: 52.5200, lon: 13.4050, voices: &["Microsoft Hedda - German (Germany)", "Microsoft Katja - German (Germany)", "Microsoft Stefan - German (Germany)"] },
    Locale { lang: "fr-FR", accept: "fr-FR,fr;q=0.9,en;q=0.8", tz: "Europe/Paris", lat: 48.8566, lon: 2.3522, voices: &["Microsoft Hortense - French (France)", "Microsoft Julie - French (France)", "Microsoft Paul - French (France)"] },
    Locale { lang: "ja-JP", accept: "ja-JP,ja;q=0.9,en;q=0.8", tz: "Asia/Tokyo", lat: 35.6762, lon: 139.6503, voices: &["Microsoft Haruka - Japanese (Japan)", "Microsoft Ichiro - Japanese (Japan)", "Microsoft Ayumi - Japanese (Japan)"] },
    Locale { lang: "zh-CN", accept: "zh-CN,zh;q=0.9,en;q=0.8", tz: "Asia/Shanghai", lat: 31.2304, lon: 121.4737, voices: &["Microsoft Huihui - Chinese (Simplified PRC)", "Microsoft Yaoyao - Chinese (Simplified PRC)", "Microsoft Kangkang - Chinese (Simplified PRC)"] },
    Locale { lang: "pt-BR", accept: "pt-BR,pt;q=0.9,en;q=0.8", tz: "America/Sao_Paulo", lat: -23.5505, lon: -46.6333, voices: &["Microsoft Daniel - Portuguese (Brazil)", "Microsoft Maria - Portuguese (Brazil)"] },
    Locale { lang: "es-ES", accept: "es-ES,es;q=0.9,en;q=0.8", tz: "Europe/Madrid", lat: 40.4168, lon: -3.7038, voices: &["Microsoft Helena - Spanish (Spain)", "Microsoft Laura - Spanish (Spain)", "Microsoft Pablo - Spanish (Spain)"] },
];

// 常见分辨率池：宽高必须与 availWidth/availHeight 自洽
const SCREENS: [(u32, u32, f64); 7] = [
    (1920, 1080, 1.0),
    (2560, 1440, 1.0),
    (1680, 1050, 1.0),
    (1440, 900, 1.0),
    (1366, 768, 1.0),
    (1536, 864, 1.25),
    (1920, 1200, 1.0),
];

const HARDWARE_CONCURRENCY: [(u32, u32); 6] = [(4, 12), (8, 34), (12, 26), (16, 18), (6, 6), (10, 4)];
const DEVICE_MEMORY: [(u32, u32); 4] = [(8, 48), (16, 26), (4, 16), (32, 10)];
const COMPUTER_PREFIX: [&str; 4] = ["DESKTOP", "WIN", "PC", "WORK"];
const MAC_OUI: [&str; 6] = ["001A2B", "3C5282", "A4BB6D", "D89EF3", "8C1645", "F48E38"];

fn windows_taskbar_color() -> String {
    // 蓝紫/青/橙，与实际 Windows 强调色接近（保持旧版的生成方式）
    let base = pick(&["FF6000d7", "FF0078d4", "FF0099bc", "FFca5010", "FF8764b8", "FF038387"]);
    format!("FF{}{}", rand_hex(2), &base[2..])
}

fn voices_for(l: &Locale, lang: &str) -> Value {
    let mut v: Vec<Value> = l.voices.iter().map(|n| json!({"isLocalService": true, "lang": l.lang, "name": n})).collect();
    v.push(json!({"isLocalService": false, "lang": lang, "name": format!("Google {lang}")}));
    v.push(json!({"isLocalService": false, "lang": "en-US", "name": "Google US English"}));
    Value::Array(v)
}

pub fn major_of(build: &str) -> Option<&str> {
    let m = build.split('.').next()?;
    (!m.is_empty() && m.bytes().all(|b| b.is_ascii_digit())).then_some(m)
}

/// 生成一份指纹；build 为内核 build 号，如 153.0.8010.27
pub fn generate(build: &str, window_name: &str) -> Value {
    let build = if build.is_empty() { "153.0.8010.27" } else { build };
    let major = major_of(build).unwrap_or("153");

    let os_name = pick_weighted(&[("Windows 11", 62), ("Windows 10", 34), ("macOS 14", 4)]);
    let os = os_profile(os_name);
    let locale = pick(&LOCALES);
    let gpu = pick(&GPU_POOL);
    let renderer = pick(gpu.renderers);
    let (sw, sh, dpr) = pick(&SCREENS);

    // UA 主版本与内核主版本严格对齐
    let ua = format!("Mozilla/5.0 ({}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36", os.ua_token);
    let hc = pick_weighted(&HARDWARE_CONCURRENCY);
    let dm = pick_weighted(&DEVICE_MEMORY);
    // 任务栏高度导致 availHeight 小于 height
    let avail_height = sh - pick(&[40u32, 48, 48, 60]);
    let name = if window_name.is_empty() { format!("窗口-{}", rand_hex(4)) } else { window_name.to_string() };

    json!({
        "computerName": format!("{}-{}", pick(&COMPUTER_PREFIX), rand_hex(8)),
        "macAddress": format!("{}{}", pick(&MAC_OUI), rand_hex(6)),
        "searchEngine": { "name": pick(&["Google", "Bing", "Google", "Google"]) },
        "windowName": name,
        "appLocale": locale.lang,
        "acceptLang": locale.accept,
        "timeZone": locale.tz,
        "chromeVersion": build,
        "chromeType": "Google Chrome",
        "userAgent": ua,
        "audioBuffer": {
            "version": "2",
            "enableAudioBufferNoise": true,
            "audioBufferNoiseValue": fixed(rand_float(0.1, 0.99), 16),
            "audioBufferNoiseInterval": 100
        },
        "canvasContext": {
            "enableCanvasContextNoise": true,
            "canvasContextNoiseValue": rand_hex(32),
            "canvasContextNoiseValueV2": rand_int(1000, 999999)
        },
        "clientRects": {
            "enable": true,
            "clientRectsNoiseFactorX": fixed(rand_float(-0.9, 0.9), 17),
            "clientRectsNoiseFactorY": fixed(rand_float(-0.9, 0.9), 17)
        },
        "WebGL": {
            "webglRenderer": renderer,
            "webglVendor": gpu.vendor,
            "enableWebGLRendererNoise": true,
            "webGLRendererNoiseInterval": 1,
            "webGLRendererNoiseValue": rand_hex(16)
        },
        "WebGPU": { "mode": "webgl", "vendor": gpu.angle },
        "doNotTrack": pick(&[true, true, false]),
        "geoLocation": {
            "mode": pick_weighted(&[("allow", 70), ("prompt", 30)]),
            "enableFakeLocationData": true,
            "locationLatitude": fixed(locale.lat + rand_float(-0.35, 0.35), 6),
            "locationLongitude": fixed(locale.lon + rand_float(-0.35, 0.35), 6),
            "locationAccuracy": null,
            "locationAltitude": null
        },
        "blockImages": false,
        "ignoreCertificateErrors": false,
        "disablePlayVideo": false,
        "disablePlaySound": false,
        "disablePasswordSaveTips": false,
        "navigator": {
            "platform": os.platform,
            "hardwareConcurrency": hc,
            "maxTouchPoints": 0,
            "deviceMemory": dm,
            "plugins": []
        },
        "userAgentMetadata": {
            "platform": os.meta_platform,
            "mobile": false,
            "platformVersion": os.platform_version
        },
        "portScan": { "enablePortScanWhiteList": true, "portScanWhiteList": "" },
        "screen": {
            "pixelDepth": 24,
            "colorDepth": 24,
            "width": sw,
            "height": sh,
            "availWidth": sw,
            "availHeight": avail_height,
            "devicePixelRatio": num(dpr)
        },
        "speechSynthesis": { "enable": true, "voices": voices_for(&locale, locale.lang) },
        "webRtcMode": "disableOk",
        "ssl": { "cipherSuiteBlacklist": "" },
        "autofillWebSiteMult": [],
        "browserIconPath": "",
        "taskBarIcon": { "color": windows_taskbar_color(), "text": rand_int(10000, 99999).to_string() },
        "blockDomainList": [],
        "blockDomainPageFile": "",
        "simulation": { "delay": 100, "enable": true, "shortcutKey": "Ctrl Shift E", "delayRange": [50, 150] },
        "googleApi": { "apiKey": "", "clientId": "", "clientSecret": "", "enable": false },
        "SessionStorageSyncConfig": { "enable": false, "list": [] },
        "virtualCameraInfo": { "enable": false, "uploadToolTipText": "上传视频", "selectFileDialogTitle": "选择视频" },
        "battery": {
            "enable": pick(&[true, false]),
            "charging": pick(&[true, false]),
            "chargingTime": "",
            "dischargingTime": "",
            "level": ""
        },
        "network": {
            "enable": false, "nettype": "", "effectiveType": "", "downlink": "", "downlinkMax": "", "rtt": 0, "saveData": false
        },
        "bluetooth": { "enable": false, "bluetoothAdapter": false }
    })
}

/// 把 UA 里的 Chrome 主版本改成实际内核的主版本（编辑窗口换内核后保持一致）
pub fn align_ua_major(cfg: &mut Value, build: &str) {
    let Some(major) = major_of(build) else { return };
    let ua = sv(cfg, "userAgent");
    let Some(i) = ua.find("Chrome/") else { return };
    let start = i + "Chrome/".len();
    let end = start + ua[start..].bytes().take_while(|b| b.is_ascii_digit()).count();
    if end == start || &ua[start..end] == major {
        return;
    }
    cfg["userAgent"] = Value::from(format!("{}{}{}", &ua[..start], major, &ua[end..]));
}

// 出口 IP 国家 -> 浏览器语言
fn country_lang(cc: &str) -> &'static str {
    match cc {
        "US" => "en-US", "GB" => "en-GB", "CA" => "en-CA", "AU" => "en-AU", "NZ" => "en-NZ", "IE" => "en-IE",
        "SG" => "en-SG", "IN" => "en-IN", "PH" => "en-PH", "DE" => "de-DE", "AT" => "de-AT", "CH" => "de-CH",
        "FR" => "fr-FR", "BE" => "fr-BE", "JP" => "ja-JP", "KR" => "ko-KR", "CN" => "zh-CN", "TW" => "zh-TW",
        "HK" | "MO" => "zh-HK", "BR" => "pt-BR", "PT" => "pt-PT", "ES" => "es-ES", "MX" => "es-MX",
        "AR" => "es-AR", "CO" => "es-CO", "CL" => "es-CL", "IT" => "it-IT", "NL" => "nl-NL", "RU" => "ru-RU",
        "UA" => "uk-UA", "PL" => "pl-PL", "TR" => "tr-TR", "VN" => "vi-VN", "TH" => "th-TH", "ID" => "id-ID",
        "MY" => "ms-MY", "SE" => "sv-SE", "NO" => "nb-NO", "DK" => "da-DK", "FI" => "fi-FI", "GR" => "el-GR",
        "CZ" => "cs-CZ", "RO" => "ro-RO", "HU" => "hu-HU", "IL" => "he-IL", "SA" => "ar-SA", "AE" => "ar-AE",
        "EG" => "ar-EG",
        _ => "en-US",
    }
}

/// 按出口 IP 校准语言、时区、地理位置与语音
pub fn align_to_ip(cfg: &Value, info: &Value) -> Value {
    let lang = country_lang(&sv(info, "countryCode"));
    let base = lang.split('-').next().unwrap_or("en");
    let accept = if base == "en" {
        format!("{lang},en;q=0.9")
    } else {
        format!("{lang},{base};q=0.9,en-US;q=0.8,en;q=0.7")
    };
    let known = LOCALES
        .iter()
        .find(|l| l.lang == lang)
        .or_else(|| LOCALES.iter().find(|l| l.lang.split('-').next() == Some(base)))
        .copied()
        .unwrap_or(LOCALES[0]);
    let mut geo = cfg.get("geoLocation").cloned().filter(|v| v.is_object()).unwrap_or_else(|| json!({}));
    if let (Some(lat), Some(lon)) = (info.get("lat").and_then(|v| v.as_f64()), info.get("lon").and_then(|v| v.as_f64())) {
        geo["enableFakeLocationData"] = Value::Bool(true);
        geo["locationLatitude"] = Value::from(fixed(lat + rand_float(-0.02, 0.02), 6));
        geo["locationLongitude"] = Value::from(fixed(lon + rand_float(-0.02, 0.02), 6));
    }
    let mut speech = cfg.get("speechSynthesis").cloned().filter(|v| v.is_object()).unwrap_or_else(|| json!({"enable": true}));
    speech["voices"] = voices_for(&known, lang);

    let mut out = cfg.clone();
    out["appLocale"] = Value::from(lang);
    out["acceptLang"] = Value::from(accept);
    let tz = sv(info, "timezone");
    if !tz.is_empty() {
        out["timeZone"] = Value::from(tz);
    }
    out["geoLocation"] = geo;
    out["speechSynthesis"] = speech;
    out
}

/// 列表展示用的简短摘要
pub fn summarize(cfg: &Value) -> Value {
    let g = |a: &str, b: &str| cfg.get(a).and_then(|o| o.get(b)).cloned().unwrap_or(Value::Null);
    let gs = |a: &str, b: &str| cfg.get(a).and_then(|o| o.get(b)).map(|v| crate::util::as_string(Some(v))).unwrap_or_default();
    let screen = match cfg.get("screen") {
        Some(s) if s.is_object() => format!("{}x{}", sv(s, "width"), sv(s, "height")),
        _ => String::new(),
    };
    let geo = match cfg.get("geoLocation") {
        Some(s) if s.is_object() => format!("{}, {}", js_num(s.get("locationLatitude")), js_num(s.get("locationLongitude"))),
        _ => String::new(),
    };
    json!({
        "computerName": cfg.get("computerName").cloned().unwrap_or(Value::Null),
        "macAddress": cfg.get("macAddress").cloned().unwrap_or(Value::Null),
        "timeZone": cfg.get("timeZone").cloned().unwrap_or(Value::Null),
        "language": cfg.get("appLocale").cloned().unwrap_or(Value::Null),
        "userAgent": cfg.get("userAgent").cloned().unwrap_or(Value::Null),
        "screen": screen,
        "cores": g("navigator", "hardwareConcurrency"),
        "memory": g("navigator", "deviceMemory"),
        "webgl": gs("WebGL", "webglRenderer"),
        "webglVendor": gs("WebGL", "webglVendor"),
        "platform": gs("navigator", "platform"),
        "os": gs("userAgentMetadata", "platform"),
        "osVersion": gs("userAgentMetadata", "platformVersion"),
        "geo": geo,
    })
}

fn js_num(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(x) => crate::util::as_string(Some(x)),
    }
}
