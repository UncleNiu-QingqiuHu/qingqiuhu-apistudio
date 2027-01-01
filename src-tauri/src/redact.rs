//! 出口脱敏：MCP / Agent 工具返回值与历史 URL 的凭据掩码。

use serde_json::Value;

/// 统一掩码文本。
pub const MASK: &str = "******";

/// 认证配置里纳入加密范围的五个字段（脱敏按字段名匹配，与所在层级无关）。
pub const AUTH_SECRET_KEYS: [&str; 5] = ["bearer_token", "basic_username", "basic_password", "api_key_value", "oauth2_token"];

/// 查询串 / 键名里视为敏感的词根（与提交前扫描口径一致）。
pub const SENSITIVE_KEYWORDS: [&str; 7] = ["authorization", "token", "password", "secret", "api_key", "apikey", "cookie"];

pub fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SENSITIVE_KEYWORDS.iter().any(|w| lower.contains(w))
}

fn decode_key(raw: &str) -> String {
    urlencoding::decode(raw).map(|s| s.into_owned()).unwrap_or_else(|_| raw.to_string())
}

/// 把 URL 查询串中敏感键名对应的值替换为掩码，其余部分保持原样。
pub fn mask_url(url: &str) -> String {
    let Some(qpos) = url.find('?') else { return url.to_string() };
    let (head, rest) = url.split_at(qpos);
    let query = &rest[1..];
    let (query, fragment) = match query.find('#') {
        Some(i) => (&query[..i], &query[i..]),
        None => (query, ""),
    };
    if query.is_empty() {
        return url.to_string();
    }
    let masked: Vec<String> = query
        .split('&')
        .map(|pair| {
            if pair.is_empty() {
                return String::new();
            }
            match pair.split_once('=') {
                Some((key, _)) if is_sensitive_name(&decode_key(key)) => format!("{key}={MASK}"),
                _ => pair.to_string(),
            }
        })
        .collect();
    format!("{head}?{}{fragment}", masked.join("&"))
}

/// 递归脱敏：认证五字段、`secret=true` 的键值行的 `value`、URL 字段中的敏感查询参数。
pub fn scrub(value: &mut Value) {
    match value {
        Value::Object(map) => {
            // 键值行（{key, value, secret?, enabled?}）：显式 secret=true 或键名命中敏感词的同样掩码
            let kv_key = map.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let kv_shape = map.get("key").is_some() && map.get("value").is_some();
            let row_secret = map.get("secret").and_then(|v| v.as_bool()).unwrap_or(false) || (kv_shape && is_sensitive_name(&kv_key));
            if row_secret {
                if let Some(Value::String(s)) = map.get_mut("value") {
                    if !s.is_empty() {
                        *s = MASK.to_string();
                    }
                }
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                let is_auth = AUTH_SECRET_KEYS.iter().any(|k| k.eq_ignore_ascii_case(&key));
                let is_url = key == "url" || key == "base_url" || key.ends_with("_url");
                if let Some(slot) = map.get_mut(&key) {
                    match slot {
                        Value::String(s) => {
                            if is_auth {
                                if !s.is_empty() {
                                    *s = MASK.to_string();
                                }
                            } else if is_url {
                                *s = mask_url(s);
                            }
                        }
                        child => scrub(child),
                    }
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn masks_query_values_in_url() {
        let u = mask_url("https://api.example.com/v1/orders?token=abc123&page=2&api_key=k9#top");
        assert_eq!(u, "https://api.example.com/v1/orders?token=******&page=2&api_key=******#top");
        assert_eq!(mask_url("https://example.com/a?page=1"), "https://example.com/a?page=1");
        assert_eq!(mask_url("https://example.com/a"), "https://example.com/a");
    }

    #[test]
    fn scrubs_auth_fields_secret_rows_and_urls() {
        let mut v = json!({
            "api": {
                "spec": {
                    "url": "https://example.com/x?access_token=t0p&x=1",
                    "auth": {
                        "auth_type": "bearer",
                        "bearer_token": "real-token",
                        "basic_username": "u",
                        "basic_password": "p",
                        "api_key_value": "k",
                        "oauth2_token": ""
                    }
                }
            },
            "environments": [{
                "vars": [
                    { "key": "token", "value": "env-secret", "secret": true },
                    { "key": "baseUrl", "value": "https://example.com", "secret": false },
                    { "key": "password", "value": "plain-not-flagged", "secret": false }
                ]
            }]
        });
        scrub(&mut v);
        let text = serde_json::to_string(&v).unwrap();
        for leaked in ["real-token", "env-secret", "t0p"] {
            assert!(!text.contains(leaked), "明文不应出现在脱敏结果: {leaked} -> {text}");
        }
        assert_eq!(v["api"]["spec"]["auth"]["bearer_token"], MASK);
        assert_eq!(v["api"]["spec"]["auth"]["basic_username"], MASK);
        assert_eq!(v["environments"][0]["vars"][0]["value"], MASK);
        assert_eq!(v["environments"][0]["vars"][1]["value"], "https://example.com");
        // 未标记 secret 但键名命中敏感词的键值行，MCP 出口同样掩码（落盘口径仍按范围不加密）
        assert_eq!(v["environments"][0]["vars"][2]["value"], MASK);
        assert_eq!(v["api"]["spec"]["auth"]["oauth2_token"], "");
    }
}
