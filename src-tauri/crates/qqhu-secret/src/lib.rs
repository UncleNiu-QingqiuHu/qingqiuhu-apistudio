//! 凭据保护：主密钥保管与 AEAD 加解密。
//!
//! 一个数据目录对应一把 32 字节随机主密钥（`<数据目录>/keystore/`），
//! 由 [`Keystore`] 生成与读取；业务密文统一由 [`MasterKey::seal`] /
//! [`MasterKey::open`] 以 XChaCha20-Poly1305 封装，格式为
//! `enc:v1:<base64url_no_pad(nonce(24) || ciphertext || tag(16))>`，
//! AAD 由调用方按“工作区 / 实体 / 字段”三元组拼装，把密文与位置绑定。
//!
//! 主密钥的落盘载体按平台取最强可用方案，由 [`Keystore::backend`] 原样暴露：
//! - Windows：DPAPI `CryptProtectData`（CurrentUser + 固定 entropy + 禁用 UI），
//!   包一层后写入 `<数据目录>/keystore/master.key.dpapi`；
//! - macOS：Keychain 通用密码条目，service `qingqiuhu-apistudio`、account
//!   `keystore:master-key:<数据目录路径哈希>`，值为 32 字节主密钥的 base64 字符串；
//! - 其他（Linux 等）：`<数据目录>/keystore/master.key` 原始 32 字节，
//!   目录 0700、文件 0600，仅做本地文件权限隔离，强度不等同系统凭据管理器。
//!
//! 失败语义三端一致：主密钥不存在返回 [`SecretError::KeystoreMissing`]，
//! 载体损坏或长度异常返回 [`SecretError::KeystoreCorrupt`]，
//! 密文 AEAD 校验失败、前缀或编码非法返回 [`SecretError::Decrypt`]；
//! 任何情况下都不会静默生成新主密钥覆盖旧密钥，也不会把密文当明文返回。

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use std::fmt;
use std::path::PathBuf;
use zeroize::{Zeroize, Zeroizing};

/// 密文前缀与格式版本位。
pub const CIPHERTEXT_PREFIX: &str = "enc:v1:";

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
/// 主密钥已存在时的统一错误文案，`load_or_create` 据此回退为读回已有密钥。
const ALREADY_EXISTS: &str = "主密钥已存在";

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("打开凭据存储失败：{0}")]
    Open(String),

    #[error("写入凭据存储失败：{0}")]
    Write(String),

    #[error("读取凭据存储失败：{0}")]
    Read(String),

    #[error("删除凭据失败：{0}")]
    Delete(String),

    #[error("主密钥不存在")]
    KeystoreMissing,

    #[error("主密钥已损坏：{0}")]
    KeystoreCorrupt(String),

    #[error("加密失败：{0}")]
    Encrypt(String),

    #[error("解密失败：{0}")]
    Decrypt(String),
}

/// 32 字节主密钥。Drop 时清零，Debug 只输出掩码，不泄漏任何字节。
pub struct MasterKey([u8; KEY_LEN]);

impl MasterKey {
    fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(bytes)
    }

    /// 用 XChaCha20-Poly1305 封装明文，返回 `enc:v1:<base64url_no_pad(nonce||ciphertext||tag)>`。
    ///
    /// `aad` 由调用方按“工作区 / 实体 / 字段（或环境变量键名）”拼装，
    /// 保证密文不能被跨行、跨字段或跨工作区搬移复用。
    pub fn seal(&self, aad: &str, plaintext: &str) -> Result<String, SecretError> {
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::getrandom(&mut nonce)
            .map_err(|e| SecretError::Encrypt(format!("生成随机 nonce 失败：{e}")))?;

        let cipher = XChaCha20Poly1305::new(Key::from_slice(&self.0));
        let mut ciphertext = Zeroizing::new(
            cipher
                .encrypt(
                    XNonce::from_slice(&nonce),
                    Payload {
                        msg: plaintext.as_bytes(),
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| SecretError::Encrypt("AEAD 加密失败".to_string()))?,
        );

        let mut raw = Zeroizing::new(Vec::with_capacity(NONCE_LEN + ciphertext.len()));
        raw.extend_from_slice(&nonce);
        raw.append(&mut ciphertext);

        let mut out = String::with_capacity(CIPHERTEXT_PREFIX.len() + raw.len() * 4 / 3 + 4);
        out.push_str(CIPHERTEXT_PREFIX);
        out.push_str(&URL_SAFE_NO_PAD.encode(&*raw));
        Ok(out)
    }

    /// 解开 [`MasterKey::seal`] 生成的密文并校验 AAD。
    ///
    /// 前缀不符、base64url 非法、长度不足、AEAD 校验失败或结果不是 UTF-8
    /// 一律返回 [`SecretError::Decrypt`]，绝不返回部分明文。
    pub fn open(&self, aad: &str, blob: &str) -> Result<String, SecretError> {
        let body = blob
            .strip_prefix(CIPHERTEXT_PREFIX)
            .ok_or_else(|| SecretError::Decrypt("密文前缀不是 enc:v1:".to_string()))?;
        if body.is_empty() {
            return Err(SecretError::Decrypt("密文内容为空".to_string()));
        }
        let raw = Zeroizing::new(
            URL_SAFE_NO_PAD
                .decode(body.as_bytes())
                .map_err(|_| SecretError::Decrypt("密文不是合法的 base64url".to_string()))?,
        );
        if raw.len() < NONCE_LEN + TAG_LEN {
            return Err(SecretError::Decrypt(format!(
                "密文长度不足（{} 字节，至少需要 {} 字节）",
                raw.len(),
                NONCE_LEN + TAG_LEN
            )));
        }
        let (nonce, ciphertext) = raw.split_at(NONCE_LEN);

        let cipher = XChaCha20Poly1305::new(Key::from_slice(&self.0));
        let plain = Zeroizing::new(
            cipher
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        msg: ciphertext,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| {
                    SecretError::Decrypt(
                        "AEAD 校验失败：密文被篡改、密钥不匹配或 AAD 不一致".to_string(),
                    )
                })?,
        );
        std::str::from_utf8(&plain)
            .map(str::to_owned)
            .map_err(|_| SecretError::Decrypt("解密结果不是合法的 UTF-8".to_string()))
    }
}

impl Drop for MasterKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterKey(***)")
    }
}

/// 判断字符串是否是本模块产出的密文（按前缀判断，不校验内容）。
pub fn is_sealed(s: &str) -> bool {
    s.starts_with(CIPHERTEXT_PREFIX)
}

/// 主密钥保管入口。`root` 为数据目录，主密钥载体固定落在 `<root>/keystore/`
/// （macOS 为按数据目录路径隔离的 Keychain 条目）。
///
/// 同一数据目录只应有一把主密钥；`load` 绝不创建、`create` 绝不覆盖，
/// 需要“有则读、无则建”时用 [`Keystore::load_or_create`]。
pub struct Keystore {
    root: PathBuf,
}

impl Keystore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 当前平台主密钥载体的中文名，供界面原样展示。
    pub fn backend(&self) -> &'static str {
        imp::BACKEND
    }

    /// 主密钥载体是否存在（不创建、不校验内容）。
    pub fn exists(&self) -> bool {
        imp::exists(&self.root)
    }

    /// 读取主密钥。不存在返回 [`SecretError::KeystoreMissing`]，
    /// 载体损坏、长度异常或解包失败返回 [`SecretError::KeystoreCorrupt`]。
    pub fn load(&self) -> Result<MasterKey, SecretError> {
        match imp::load(&self.root)? {
            Some(key) => Ok(key),
            None => Err(SecretError::KeystoreMissing),
        }
    }

    /// 生成并保存新主密钥；载体已存在时返回 [`SecretError::Write`]，绝不覆盖。
    pub fn create(&self) -> Result<MasterKey, SecretError> {
        imp::create(&self.root)
    }

    /// 把已有主密钥写入当前数据目录（数据目录迁移用）；目标已存在时返回写入错误，绝不覆盖。
    pub fn save(&self, key: &MasterKey) -> Result<(), SecretError> {
        imp::save(&self.root, key)
    }

    /// 已存在则读取（损坏时如实报错、不重建），不存在才生成；
    /// 并发创建撞车（另一进程抢先写入）时读回已有密钥。
    pub fn load_or_create(&self) -> Result<MasterKey, SecretError> {
        match imp::load(&self.root)? {
            Some(key) => Ok(key),
            None => match imp::create(&self.root) {
                Ok(key) => Ok(key),
                Err(SecretError::Write(msg)) if msg == ALREADY_EXISTS => self.load(),
                Err(e) => Err(e),
            },
        }
    }

    /// 删除主密钥载体（本地密钥文件或钥匙串条目），不存在视为成功。
    ///
    /// 仅用于测试与界面上的“重建主密钥”动作，调用方需自行确认没有现存密文。
    pub fn delete(&self) -> Result<(), SecretError> {
        imp::delete(&self.root)
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{MasterKey, SecretError, ALREADY_EXISTS, KEY_LEN};
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::Zeroize;

    pub const BACKEND: &str = "Windows DPAPI（当前用户）";
    const FILE_NAME: &str = "master.key.dpapi";
    /// 附加固定 entropy，避免同用户下其他程序直接解包本应用的主密钥文件。
    const ENTROPY: &[u8] = b"qingqiuhu-apistudio/keystore/v1";

    fn keystore_dir(root: &Path) -> PathBuf {
        root.join("keystore")
    }

    fn key_file(root: &Path) -> PathBuf {
        keystore_dir(root).join(FILE_NAME)
    }

    fn temp_path(dir: &Path) -> PathBuf {
        let mut r = [0u8; 8];
        let _ = getrandom::getrandom(&mut r);
        let mut hex = String::with_capacity(16);
        for b in r {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        dir.join(format!("{FILE_NAME}.tmp.{}.{hex}", std::process::id()))
    }

    pub fn exists(root: &Path) -> bool {
        key_file(root).is_file()
    }

    /// 调 DPAPI 包装（`protect=true`）或解包（`protect=false`）。
    fn dpapi(protect: bool, input: &[u8]) -> Result<Vec<u8>, String> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let entropy = CRYPT_INTEGER_BLOB {
            cbData: ENTROPY.len() as u32,
            pbData: ENTROPY.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &in_blob,
                    std::ptr::null(),
                    &entropy,
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &in_blob,
                    std::ptr::null_mut(),
                    &entropy,
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            }
        };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            return Err(format!("DPAPI 调用失败（Win32 错误 {code}）"));
        }
        let data = if out.pbData.is_null() {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() }
        };
        if !out.pbData.is_null() {
            unsafe {
                LocalFree(out.pbData as *mut core::ffi::c_void);
            }
        }
        Ok(data)
    }

    pub fn load(root: &Path) -> Result<Option<MasterKey>, SecretError> {
        let path = key_file(root);
        let wrapped = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(SecretError::Read(format!("读取主密钥文件失败：{e}")));
            }
        };
        if wrapped.is_empty() {
            return Err(SecretError::KeystoreCorrupt("主密钥文件为空".to_string()));
        }
        let mut raw = dpapi(false, &wrapped)
            .map_err(|e| SecretError::KeystoreCorrupt(format!("主密钥解包失败：{e}")))?;
        if raw.len() != KEY_LEN {
            let len = raw.len();
            raw.zeroize();
            return Err(SecretError::KeystoreCorrupt(format!(
                "主密钥长度异常（{len} 字节，应为 {KEY_LEN} 字节）"
            )));
        }
        let mut bytes = [0u8; KEY_LEN];
        bytes.copy_from_slice(&raw);
        raw.zeroize();
        Ok(Some(MasterKey::from_bytes(bytes)))
    }

    pub fn create(root: &Path) -> Result<MasterKey, SecretError> {
        let dir = keystore_dir(root);
        let path = key_file(root);
        if path.exists() {
            return Err(SecretError::Write(ALREADY_EXISTS.to_string()));
        }
        let mut bytes = [0u8; KEY_LEN];
        getrandom::getrandom(&mut bytes)
            .map_err(|e| SecretError::Write(format!("生成主密钥失败：{e}")))?;
        let wrapped = match dpapi(true, &bytes) {
            Ok(w) => w,
            Err(e) => {
                bytes.zeroize();
                return Err(SecretError::Write(format!("主密钥加密失败：{e}")));
            }
        };
        let key = MasterKey::from_bytes(bytes);
        bytes.zeroize();
        write_new_atomic(&dir, &path, &wrapped)?;
        Ok(key)
    }

    pub fn save(root: &Path, key: &MasterKey) -> Result<(), SecretError> {
        let dir = keystore_dir(root);
        let path = key_file(root);
        if path.exists() {
            return Err(SecretError::Write(ALREADY_EXISTS.to_string()));
        }
        let wrapped = dpapi(true, &key.0)
            .map_err(|e| SecretError::Write(format!("主密钥加密失败：{e}")))?;
        write_new_atomic(&dir, &path, &wrapped)
    }

    pub fn delete(root: &Path) -> Result<(), SecretError> {
        match fs::remove_file(key_file(root)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(SecretError::Delete(format!("删除主密钥文件失败：{e}"))),
        }
    }

    /// 临时文件写盘后 `hard_link(tmp, final)` 原子创建：
    /// 目标已存在时由文件系统保证失败，不会覆盖；`Unsupported` 时退回 `create_new`。
    fn write_new_atomic(dir: &Path, path: &Path, data: &[u8]) -> Result<(), SecretError> {
        fs::create_dir_all(dir)
            .map_err(|e| SecretError::Write(format!("创建主密钥目录失败：{e}")))?;
        let tmp = temp_path(dir);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| SecretError::Write(format!("创建主密钥临时文件失败：{e}")))?;
        if let Err(e) = file.write_all(data).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&tmp);
            return Err(SecretError::Write(format!("写入主密钥临时文件失败：{e}")));
        }
        drop(file);
        match fs::hard_link(&tmp, path) {
            Ok(()) => {
                let _ = fs::remove_file(&tmp);
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&tmp);
                Err(SecretError::Write(ALREADY_EXISTS.to_string()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                let _ = fs::remove_file(&tmp);
                create_new_direct(path, data)
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(SecretError::Write(format!("写入主密钥文件失败：{e}")))
            }
        }
    }

    fn create_new_direct(path: &Path, data: &[u8]) -> Result<(), SecretError> {
        let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(SecretError::Write(ALREADY_EXISTS.to_string()));
            }
            Err(e) => return Err(SecretError::Write(format!("创建主密钥文件失败：{e}"))),
        };
        if let Err(e) = file.write_all(data).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(SecretError::Write(format!("写入主密钥文件失败：{e}")));
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{MasterKey, SecretError, ALREADY_EXISTS, KEY_LEN};
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;
    use keyring::Entry;
    use std::path::Path;
    use zeroize::Zeroize;

    pub const BACKEND: &str = "macOS 钥匙串";
    const SERVICE: &str = "qingqiuhu-apistudio";

    /// FNV-1a 64 位哈希。
    fn fnv1a64(bytes: &[u8]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in bytes {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    /// 按数据目录路径隔离钥匙串条目：canonicalize（失败退化为原路径）→ 小写 → 分隔符统一为 `/`。
    fn account_for(root: &Path) -> String {
        let resolved = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let mut text = resolved.to_string_lossy().replace('\\', "/").to_lowercase();
        if let Some(stripped) = text.strip_prefix("//?/") {
            text = stripped.to_string();
        }
        format!("keystore:master-key:{:016x}", fnv1a64(text.as_bytes()))
    }

    fn entry(root: &Path) -> Result<Entry, SecretError> {
        Entry::new(SERVICE, &account_for(root))
            .map_err(|e| SecretError::Open(format!("打开 macOS 钥匙串失败：{e}")))
    }

    pub fn exists(root: &Path) -> bool {
        match entry(root) {
            Ok(e) => e.get_password().is_ok(),
            Err(_) => false,
        }
    }

    pub fn load(root: &Path) -> Result<Option<MasterKey>, SecretError> {
        let entry = entry(root)?;
        let text = match entry.get_password() {
            Ok(v) => v,
            Err(keyring::Error::NoEntry) => return Ok(None),
            Err(e) => {
                return Err(SecretError::Read(format!("读取 macOS 钥匙串失败：{e}")));
            }
        };
        let mut raw = STANDARD.decode(text.as_bytes()).map_err(|_| {
            SecretError::KeystoreCorrupt("钥匙串条目中的主密钥不是合法的 base64".to_string())
        })?;
        if raw.len() != KEY_LEN {
            let len = raw.len();
            raw.zeroize();
            return Err(SecretError::KeystoreCorrupt(format!(
                "主密钥长度异常（{len} 字节，应为 {KEY_LEN} 字节）"
            )));
        }
        let mut bytes = [0u8; KEY_LEN];
        bytes.copy_from_slice(&raw);
        raw.zeroize();
        Ok(Some(MasterKey::from_bytes(bytes)))
    }

    pub fn create(root: &Path) -> Result<MasterKey, SecretError> {
        let entry = entry(root)?;
        match entry.get_password() {
            Ok(_) => return Err(SecretError::Write(ALREADY_EXISTS.to_string())),
            Err(keyring::Error::NoEntry) => {}
            Err(e) => {
                return Err(SecretError::Read(format!("读取 macOS 钥匙串失败：{e}")));
            }
        }
        let mut bytes = [0u8; KEY_LEN];
        getrandom::getrandom(&mut bytes)
            .map_err(|e| SecretError::Write(format!("生成主密钥失败：{e}")))?;
        let key = MasterKey::from_bytes(bytes);
        bytes.zeroize();
        let encoded = STANDARD.encode(key.0);
        entry
            .set_password(&encoded)
            .map_err(|e| SecretError::Write(format!("写入 macOS 钥匙串失败：{e}")))?;
        Ok(key)
    }

    pub fn save(root: &Path, key: &MasterKey) -> Result<(), SecretError> {
        let entry = entry(root)?;
        match entry.get_password() {
            Ok(_) => return Err(SecretError::Write(ALREADY_EXISTS.to_string())),
            Err(keyring::Error::NoEntry) => {}
            Err(e) => {
                return Err(SecretError::Read(format!("读取 macOS 钥匙串失败：{e}")));
            }
        }
        let encoded = STANDARD.encode(key.0);
        entry
            .set_password(&encoded)
            .map_err(|e| SecretError::Write(format!("写入 macOS 钥匙串失败：{e}")))?;
        Ok(())
    }

    pub fn delete(root: &Path) -> Result<(), SecretError> {
        let entry = entry(root)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Delete(format!("删除 macOS 钥匙串条目失败：{e}"))),
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod imp {
    use super::{MasterKey, SecretError, ALREADY_EXISTS, KEY_LEN};
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use zeroize::Zeroize;

    pub const BACKEND: &str = "本地文件（0600）";
    const FILE_NAME: &str = "master.key";

    fn keystore_dir(root: &Path) -> PathBuf {
        root.join("keystore")
    }

    fn key_file(root: &Path) -> PathBuf {
        keystore_dir(root).join(FILE_NAME)
    }

    fn temp_path(dir: &Path) -> PathBuf {
        let mut r = [0u8; 8];
        let _ = getrandom::getrandom(&mut r);
        let mut hex = String::with_capacity(16);
        for b in r {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        dir.join(format!("{FILE_NAME}.tmp.{}.{hex}", std::process::id()))
    }

    pub fn exists(root: &Path) -> bool {
        key_file(root).is_file()
    }

    pub fn load(root: &Path) -> Result<Option<MasterKey>, SecretError> {
        let path = key_file(root);
        let mut raw = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(SecretError::Read(format!("读取主密钥文件失败：{e}")));
            }
        };
        if raw.len() != KEY_LEN {
            let len = raw.len();
            raw.zeroize();
            return Err(SecretError::KeystoreCorrupt(format!(
                "主密钥长度异常（{len} 字节，应为 {KEY_LEN} 字节）"
            )));
        }
        let mut bytes = [0u8; KEY_LEN];
        bytes.copy_from_slice(&raw);
        raw.zeroize();
        Ok(Some(MasterKey::from_bytes(bytes)))
    }

    pub fn create(root: &Path) -> Result<MasterKey, SecretError> {
        let dir = keystore_dir(root);
        let path = key_file(root);
        if path.exists() {
            return Err(SecretError::Write(ALREADY_EXISTS.to_string()));
        }
        fs::create_dir_all(&dir)
            .map_err(|e| SecretError::Write(format!("创建主密钥目录失败：{e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| SecretError::Write(format!("设置主密钥目录权限失败：{e}")))?;
        }
        let mut bytes = [0u8; KEY_LEN];
        getrandom::getrandom(&mut bytes)
            .map_err(|e| SecretError::Write(format!("生成主密钥失败：{e}")))?;
        let key = MasterKey::from_bytes(bytes);
        bytes.zeroize();
        write_new_atomic(&dir, &path, &key.0)?;
        Ok(key)
    }

    pub fn save(root: &Path, key: &MasterKey) -> Result<(), SecretError> {
        let dir = keystore_dir(root);
        let path = key_file(root);
        if path.exists() {
            return Err(SecretError::Write(ALREADY_EXISTS.to_string()));
        }
        write_new_atomic(&dir, &path, &key.0)
    }

    pub fn delete(root: &Path) -> Result<(), SecretError> {
        match fs::remove_file(key_file(root)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(SecretError::Delete(format!("删除主密钥文件失败：{e}"))),
        }
    }

    /// 临时文件（0600）写盘后 `hard_link(tmp, final)` 原子创建：
    /// 目标已存在时由文件系统保证失败，不会覆盖；`Unsupported` 时退回 `create_new`。
    fn write_new_atomic(dir: &Path, path: &Path, data: &[u8]) -> Result<(), SecretError> {
        let tmp = temp_path(dir);
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp)
            .map_err(|e| SecretError::Write(format!("创建主密钥临时文件失败：{e}")))?;
        if let Err(e) = file.write_all(data).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&tmp);
            return Err(SecretError::Write(format!("写入主密钥临时文件失败：{e}")));
        }
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        match fs::hard_link(&tmp, path) {
            Ok(()) => {
                let _ = fs::remove_file(&tmp);
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&tmp);
                Err(SecretError::Write(ALREADY_EXISTS.to_string()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                let _ = fs::remove_file(&tmp);
                create_new_direct(path, data)
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(SecretError::Write(format!("写入主密钥文件失败：{e}")))
            }
        }
    }

    fn create_new_direct(path: &Path, data: &[u8]) -> Result<(), SecretError> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = match opts.open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(SecretError::Write(ALREADY_EXISTS.to_string()));
            }
            Err(e) => return Err(SecretError::Write(format!("创建主密钥文件失败：{e}"))),
        };
        if let Err(e) = file.write_all(data).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(SecretError::Write(format!("写入主密钥文件失败：{e}")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// macOS 钥匙串在部分 CI 环境可能无权限，仅该平台允许跳过；Windows/Linux 必须真跑。
    fn backend_available() -> bool {
        !cfg!(target_os = "macos")
    }

    /// 在独立临时目录准备一把主密钥；macOS 钥匙串不可用时按原测试做法跳过（返回 None）。
    fn key_for(tag: &str) -> Option<(TempDir, MasterKey)> {
        let dir = tempfile::Builder::new()
            .prefix(&format!("qqhu-secret-{tag}-"))
            .tempdir()
            .expect("创建临时目录失败");
        let ks = Keystore::new(dir.path());
        match ks.load_or_create() {
            Ok(k) => Some((dir, k)),
            Err(e) => {
                assert!(!backend_available(), "平台密钥后端不可用（{tag}）：{e}");
                eprintln!("[secret] 跳过（{}）：{e}", ks.backend());
                None
            }
        }
    }

    #[test]
    fn seal_open_round_trip() {
        let Some((_dir, key)) = key_for("roundtrip") else {
            return;
        };
        let aad = "enc:v1|ws-1|api-9|bearer_token";
        let long = "长文本-密钥-".repeat(5000);
        for plain in ["", "s3cret", "中文凭据：密钥🔐", long.as_str()] {
            let sealed = key.seal(aad, plain).unwrap();
            assert!(is_sealed(&sealed));
            assert!(sealed.starts_with("enc:v1:"));
            if !plain.is_empty() {
                assert!(!sealed.contains(plain));
            }
            assert_eq!(key.open(aad, &sealed).unwrap(), plain);
        }
    }

    #[test]
    fn seal_uses_fresh_nonce() {
        let Some((_dir, key)) = key_for("nonce") else {
            return;
        };
        let a = key.seal("aad", "same").unwrap();
        let b = key.seal("aad", "same").unwrap();
        assert_ne!(a, b, "两次加密应使用不同随机 nonce");
        assert_eq!(key.open("aad", &a).unwrap(), "same");
        assert_eq!(key.open("aad", &b).unwrap(), "same");
    }

    #[test]
    fn open_rejects_wrong_aad_and_wrong_key() {
        let Some((_dir, key)) = key_for("aad") else {
            return;
        };
        let sealed = key
            .seal("enc:v1|ws-1|api-1|bearer_token", "token-value")
            .unwrap();
        // 跨工作区 / 跨实体 / 跨字段（含环境变量键名）/ 边界空白
        for aad in [
            "enc:v1|ws-2|api-1|bearer_token",
            "enc:v1|ws-1|api-2|bearer_token",
            "enc:v1|ws-1|api-1|basic_password",
            "enc:v1|ws-1|api-1|bearer_token ",
            "",
        ] {
            let err = key.open(aad, &sealed).unwrap_err();
            assert!(
                matches!(err, SecretError::Decrypt(_)),
                "AAD {aad:?} 应返回 Decrypt，实际 {err:?}"
            );
        }

        // 另一数据目录的另一把主密钥同样解不开
        let Some((_dir2, other)) = key_for("aad-other") else {
            return;
        };
        assert_ne!(other.0, key.0, "不同数据目录应生成不同主密钥");
        let err = other
            .open("enc:v1|ws-1|api-1|bearer_token", &sealed)
            .unwrap_err();
        assert!(matches!(err, SecretError::Decrypt(_)));
    }

    #[test]
    fn open_rejects_tampered_ciphertext() {
        let Some((_dir, key)) = key_for("tamper") else {
            return;
        };
        let aad = "enc:v1|ws-1|api-1|api_key_value";
        let sealed = key.seal(aad, "sk-sentinel-9f3").unwrap();
        let body = sealed.strip_prefix(CIPHERTEXT_PREFIX).unwrap();
        let raw = URL_SAFE_NO_PAD.decode(body.as_bytes()).unwrap();
        assert!(raw.len() > NONCE_LEN + TAG_LEN);

        // 篡改 nonce 首字节、密文体首字节、中段、tag 首字节、tag 末字节
        for idx in [
            0,
            NONCE_LEN,
            raw.len() / 2,
            raw.len() - TAG_LEN,
            raw.len() - 1,
        ] {
            let mut changed = raw.clone();
            changed[idx] ^= 0x01;
            let blob = format!("{CIPHERTEXT_PREFIX}{}", URL_SAFE_NO_PAD.encode(&changed));
            let err = key.open(aad, &blob).unwrap_err();
            assert!(
                matches!(err, SecretError::Decrypt(_)),
                "篡改第 {idx} 字节应返回 Decrypt，实际 {err:?}"
            );
        }

        // 直接改 base64 文本中的一个字符（避开可能等价变化的末字符）
        let mut chars: Vec<char> = sealed.chars().collect();
        let pos = CIPHERTEXT_PREFIX.len() + body.len() / 2;
        chars[pos] = if chars[pos] == 'A' { 'B' } else { 'A' };
        let mutated: String = chars.into_iter().collect();
        assert_ne!(mutated, sealed);
        assert!(matches!(
            key.open(aad, &mutated).unwrap_err(),
            SecretError::Decrypt(_)
        ));
    }

    #[test]
    fn open_rejects_bad_format() {
        let Some((_dir, key)) = key_for("format") else {
            return;
        };
        let short = format!("{CIPHERTEXT_PREFIX}{}", URL_SAFE_NO_PAD.encode([0u8; 39]));
        let forged_empty = format!("{CIPHERTEXT_PREFIX}{}", URL_SAFE_NO_PAD.encode([0u8; 40]));
        for bad in [
            "plain-text".to_string(),
            "enc:v2:AAAA".to_string(),
            "enc:v1:".to_string(),
            "enc:v1:!!!not-base64url!!!".to_string(),
            format!("enc:v1:{}", URL_SAFE_NO_PAD.encode([1u8; 10])),
            short,
            forged_empty,
        ] {
            let err = key.open("aad", &bad).unwrap_err();
            assert!(
                matches!(err, SecretError::Decrypt(_)),
                "{bad:?} 应返回 Decrypt，实际 {err:?}"
            );
        }
        assert!(is_sealed("enc:v1:abc"));
        assert!(!is_sealed("enc:v2:abc"));
        assert!(!is_sealed("abc"));
        assert!(!is_sealed(""));
    }

    #[test]
    fn master_key_debug_is_redacted() {
        let Some((_dir, key)) = key_for("debug") else {
            return;
        };
        assert_eq!(format!("{key:?}"), "MasterKey(***)");
    }

    #[test]
    fn backend_name_is_platform_accurate() {
        let dir = tempfile::tempdir().unwrap();
        let ks = Keystore::new(dir.path());
        #[cfg(target_os = "windows")]
        assert_eq!(ks.backend(), "Windows DPAPI（当前用户）");
        #[cfg(target_os = "macos")]
        assert_eq!(ks.backend(), "macOS 钥匙串");
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        assert_eq!(ks.backend(), "本地文件（0600）");
    }

    #[test]
    fn keystore_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let ks = Keystore::new(dir.path());

        assert!(!ks.exists(), "全新数据目录不应存在主密钥");
        assert!(matches!(ks.load().unwrap_err(), SecretError::KeystoreMissing));

        let created = match ks.load_or_create() {
            Ok(k) => k,
            Err(e) => {
                assert!(!backend_available(), "全新目录 load_or_create 失败：{e}");
                eprintln!("[secret] 跳过 keystore_lifecycle（{}）：{e}", ks.backend());
                return;
            }
        };
        assert!(ks.exists());

        let loaded_a = ks.load().unwrap();
        let loaded_b = ks.load().unwrap();
        assert_eq!(loaded_a.0, created.0, "两次 load 应得到同一把主密钥");
        assert_eq!(loaded_b.0, created.0);
        let sealed = created.seal("enc:v1|ws|api|field", "v").unwrap();
        assert_eq!(loaded_a.open("enc:v1|ws|api|field", &sealed).unwrap(), "v");

        // 已存在时 create 必须报错且不覆盖
        let err = ks.create().unwrap_err();
        assert!(
            matches!(&err, SecretError::Write(msg) if msg.contains("已存在")),
            "已存在时 create 应返回 Write(主密钥已存在)，实际 {err:?}"
        );
        assert_eq!(
            ks.load().unwrap().0,
            created.0,
            "create 不得覆盖已有主密钥"
        );

        // load_or_create 读回同一把
        assert_eq!(ks.load_or_create().unwrap().0, created.0);

        // delete 后回到缺失状态，且可幂等重复删除
        ks.delete().unwrap();
        assert!(!ks.exists());
        assert!(matches!(ks.load().unwrap_err(), SecretError::KeystoreMissing));
        ks.delete().unwrap();

        // 删除后可重新创建出一把新密钥
        let recreated = ks.load_or_create().unwrap();
        assert_ne!(recreated.0, created.0);
        ks.delete().unwrap();
    }

    #[test]
    fn truncated_keystore_is_corrupt() {
        #[cfg(target_os = "macos")]
        {
            // macOS 钥匙串条目没有可直接截断的本地文件，损坏分支改由 load 解码逻辑覆盖。
            let dir = tempfile::tempdir().unwrap();
            let _ = Keystore::new(dir.path());
            eprintln!("[secret] 跳过 truncated_keystore_is_corrupt（macOS 钥匙串无本地文件可截断）");
        }
        #[cfg(not(target_os = "macos"))]
        {
            let dir = tempfile::tempdir().unwrap();
            let ks = Keystore::new(dir.path());
            let _original = ks.load_or_create().unwrap();

            #[cfg(target_os = "windows")]
            let file = dir.path().join("keystore").join("master.key.dpapi");
            #[cfg(not(target_os = "windows"))]
            let file = dir.path().join("keystore").join("master.key");

            let bytes = std::fs::read(&file).unwrap();
            assert!(!bytes.is_empty());
            std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();

            assert!(ks.exists(), "截断后载体仍应存在");
            assert!(
                matches!(ks.load().unwrap_err(), SecretError::KeystoreCorrupt(_)),
                "截断后 load 应返回 KeystoreCorrupt"
            );
            assert!(
                matches!(
                    ks.load_or_create().unwrap_err(),
                    SecretError::KeystoreCorrupt(_)
                ),
                "截断后 load_or_create 不得重建，应返回 KeystoreCorrupt"
            );
            assert!(matches!(ks.create().unwrap_err(), SecretError::Write(_)));

            // 乱码文件同样视为损坏且不被覆盖
            std::fs::write(&file, b"not a key file at all").unwrap();
            assert!(matches!(
                ks.load().unwrap_err(),
                SecretError::KeystoreCorrupt(_)
            ));
            assert_eq!(std::fs::read(&file).unwrap(), b"not a key file at all");

            // 空文件同样视为损坏
            std::fs::write(&file, b"").unwrap();
            assert!(matches!(
                ks.load().unwrap_err(),
                SecretError::KeystoreCorrupt(_)
            ));
        }
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn unix_file_permissions_are_tight() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ks = Keystore::new(dir.path());
        let _key = ks.load_or_create().unwrap();
        let kdir = dir.path().join("keystore");
        let file = kdir.join("master.key");
        let dir_mode = std::fs::metadata(&kdir).unwrap().permissions().mode() & 0o777;
        let file_mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "keystore 目录权限应为 0700");
        assert_eq!(file_mode, 0o600, "主密钥文件权限应为 0600");
    }
}

// ---------------------------------------------------------------------------
// 条目式凭据存取：优先系统凭据管理器，取不到才退回 0600 文件（qqhu-codesign 用于保存 PFX 口令）
// ---------------------------------------------------------------------------

/// 按条目键直接存取凭据的简单封装；服务名统一为应用名，条目名由调用方决定。
pub struct SecretStore {
    service: String,
    fallback_dir: PathBuf,
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    _file_only: (),
}

impl SecretStore {
    pub fn new(service: impl Into<String>, fallback_dir: impl Into<PathBuf>) -> Self {
        Self {
            service: service.into(),
            fallback_dir: fallback_dir.into(),
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            _file_only: (),
        }
    }

    /// 当前后端的中文名，供界面展示，避免用户误以为一定进了系统凭据库。
    pub fn backend(&self) -> &'static str {
        legacy_imp::BACKEND
    }

    pub fn fallback_dir(&self) -> &std::path::Path {
        &self.fallback_dir
    }

    pub fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        legacy_imp::save(&self.service, &self.fallback_dir, key, secret)
    }

    /// 读取；不存在时返回 `Ok(None)`。
    pub fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        legacy_imp::load(&self.service, &self.fallback_dir, key)
    }

    pub fn delete(&self, key: &str) -> Result<(), SecretError> {
        legacy_imp::delete(&self.service, &self.fallback_dir, key)
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod legacy_imp {
    use super::SecretError;
    use keyring::Entry;
    use std::path::Path;

    pub const BACKEND: &str = "系统凭据管理器";

    fn entry(service: &str, key: &str) -> Result<Entry, SecretError> {
        Entry::new(service, key).map_err(|e| SecretError::Open(e.to_string()))
    }

    pub fn save(service: &str, _dir: &Path, key: &str, secret: &str) -> Result<(), SecretError> {
        entry(service, key)?.set_password(secret).map_err(|e| SecretError::Write(e.to_string()))
    }

    pub fn load(service: &str, _dir: &Path, key: &str) -> Result<Option<String>, SecretError> {
        match entry(service, key)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(SecretError::Read(e.to_string())),
        }
    }

    pub fn delete(service: &str, _dir: &Path, key: &str) -> Result<(), SecretError> {
        match entry(service, key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Delete(e.to_string())),
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod legacy_imp {
    use super::SecretError;
    use std::path::{Path, PathBuf};

    pub const BACKEND: &str = "本地文件（0600）";

    fn path(dir: &Path, key: &str) -> PathBuf {
        // 条目名里可能有冒号，换成下划线更安全
        dir.join(format!("{}.txt", key.replace(':', "_")))
    }

    pub fn save(_service: &str, dir: &Path, key: &str, secret: &str) -> Result<(), SecretError> {
        std::fs::create_dir_all(dir).map_err(|e| SecretError::Write(e.to_string()))?;
        let file = path(dir, key);
        std::fs::write(&file, secret).map_err(|e| SecretError::Write(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn load(_service: &str, dir: &Path, key: &str) -> Result<Option<String>, SecretError> {
        match std::fs::read_to_string(path(dir, key)) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SecretError::Read(e.to_string())),
        }
    }

    pub fn delete(_service: &str, dir: &Path, key: &str) -> Result<(), SecretError> {
        match std::fs::remove_file(path(dir, key)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(SecretError::Delete(e.to_string())),
        }
    }
}
