//! 协作变更记录：当前操作者名称。


// ---------------------------------------------------------------------------
// 变更记录（协作）
// ---------------------------------------------------------------------------

/// 当前操作者名称：优先 `APISTUDIO_ACTOR`，其次系统用户名 / 计算机名，最后回退「本机」。
pub fn actor_name() -> String {
    for key in ["APISTUDIO_ACTOR", "USERNAME", "USER", "COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(key) {
            let t = v.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    "本机".into()
}
