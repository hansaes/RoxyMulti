//! 官方内核读取 lumi.conf 的加解密（AES-256-GCM，固定 IV，密文尾部附 16 字节 authTag）

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde_json::Value;

pub(crate) const KEY: &[u8; 32] = b"402ead7d23b43b6d1e0528d4f99c59bd";
const IV: &[u8; 12] = b"3a105229aa31";
const TAG_LEN: usize = 16;

pub fn encrypt(v: &Value) -> String {
    let cipher = Aes256Gcm::new_from_slice(KEY).expect("key");
    let body = serde_json::to_vec(v).unwrap_or_default();
    let ct = cipher.encrypt(Nonce::from_slice(IV), body.as_ref()).expect("encrypt");
    base64::engine::general_purpose::STANDARD.encode(ct)
}

pub fn decrypt(b64: &str) -> Result<Value, String> {
    let buf = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| e.to_string())?;
    if buf.len() <= TAG_LEN {
        return Err("lumi.conf 内容不完整".into());
    }
    let cipher = Aes256Gcm::new_from_slice(KEY).expect("key");
    let plain = cipher
        .decrypt(Nonce::from_slice(IV), buf.as_ref())
        .map_err(|_| "lumi.conf 解密失败".to_string())?;
    serde_json::from_slice(&plain).map_err(|e| e.to_string())
}
