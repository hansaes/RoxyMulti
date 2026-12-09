//! 通用工具：路径、时间、JSON 取值（按 JS 语义）、子进程窗口隐藏

use rand::Rng;
use serde_json::{Map, Value};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub type R<T> = Result<T, String>;

/// 子进程不弹黑框
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

const B36: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// 与旧版一致：'w' + 毫秒时间戳的 36 进制 + 4 位随机
pub fn new_id() -> String {
    let mut n = now_ms() as u64;
    let mut t = Vec::new();
    while n > 0 {
        t.push(B36[(n % 36) as usize]);
        n /= 36;
    }
    t.reverse();
    let mut rng = rand::thread_rng();
    let tail: String = (0..4).map(|_| B36[rng.gen_range(0..36)] as char).collect();
    format!("w{}{}", String::from_utf8(t).unwrap_or_default(), tail)
}

/// JS 真值判断
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// 取字段转字符串（数字也转），缺失为空串
pub fn sv(v: &Value, k: &str) -> String {
    as_string(v.get(k))
}

pub fn as_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// Number(x)：数字或数字字符串
pub fn as_f64(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn as_port(v: Option<&Value>) -> Option<u16> {
    as_f64(v).filter(|f| *f >= 0.0 && *f <= 65535.0 && f.fract() == 0.0).map(|f| f as u16)
}

/// 整数值输出成整数，避免 1 变成 1.0
pub fn num(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        Value::from(x as i64)
    } else {
        Value::from(x)
    }
}

/// 保留 n 位小数（等价 Number(x.toFixed(n))）
pub fn fixed(x: f64, n: usize) -> f64 {
    format!("{:.*}", n, x).parse().unwrap_or(x)
}

pub fn obj(v: &mut Value) -> &mut Map<String, Value> {
    if !v.is_object() {
        *v = Value::Object(Map::new());
    }
    v.as_object_mut().unwrap()
}

/// 单个 id 或 id 数组
pub fn ids_arg(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().map(|x| as_string(Some(x))).filter(|s| !s.is_empty()).collect(),
        Value::Null => vec![],
        x => vec![as_string(Some(x))],
    }
}

/// 字符串数组：去空白、去空行
pub fn str_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().map(|x| as_string(Some(x)).trim().to_string()).filter(|s| !s.is_empty()).collect(),
        _ => vec![],
    }
}

pub fn hide_window(cmd: &mut std::process::Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

/// 去掉 \\?\ 前缀，否则 file:// 地址和部分程序认不出
pub fn plain_path(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        if rest.as_bytes().get(1) == Some(&b':') {
            return PathBuf::from(rest);
        }
    }
    p
}

pub fn safe_decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| s.to_string())
}

const URI_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~')
    .remove(b'*').remove(b'\'').remove(b'(').remove(b')');

const URI: &percent_encoding::AsciiSet = &URI_COMPONENT
    .remove(b';').remove(b',').remove(b'/').remove(b'?').remove(b':').remove(b'@')
    .remove(b'&').remove(b'=').remove(b'+').remove(b'$').remove(b'#');

pub fn encode_uri_component(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, URI_COMPONENT).to_string()
}

pub fn encode_uri(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, URI).to_string()
}

pub fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// 字节按 latin1 转字符串（每个字节一个字符），用于 HTTP 头
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

pub fn latin1_bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}
