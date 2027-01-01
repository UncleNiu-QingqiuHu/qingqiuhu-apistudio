//! 变量合并、{{变量}} 替换与动态变量。

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;

use crate::model::KeyValue;

static VAR_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\s*([^{}]+?)\s*\}\}").unwrap());

/// 合并变量：全局 < 环境 < 运行时，后者覆盖前者；未启用或 key 为空的条目忽略。
pub fn merge_vars(global: &[KeyValue], env: &[KeyValue], runtime: &[KeyValue]) -> Vec<KeyValue> {
    let mut map: HashMap<String, String> = HashMap::new();
    for list in [global, env, runtime] {
        for kv in list {
            if kv.enabled && !kv.key.trim().is_empty() {
                map.insert(kv.key.trim().to_string(), kv.value.clone());
            }
        }
    }
    let mut out: Vec<KeyValue> = map.into_iter().map(|(k, v)| KeyValue::new(k, v)).collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// 简单伪随机数（不引入额外 RNG 依赖，足够用于变量占位）。
fn pseudo_random(seed_offset: u64) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos.wrapping_add(seed_offset).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x
}

/// 动态变量：{{$timestamp}}、{{$isoTimestamp}}、{{$randomInt}}、{{$uuid}}、{{$randomString}}。
pub fn dynamic_value(name: &str) -> Option<String> {
    match name {
        "$timestamp" => Some(
            SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0).to_string(),
        ),
        "$isoTimestamp" => Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        "$randomInt" => Some((pseudo_random(1) % 1000).to_string()),
        "$uuid" => Some(uuid::Uuid::new_v4().to_string()),
        "$randomString" => {
            const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
            let mut x = pseudo_random(2);
            let mut s = String::with_capacity(10);
            for _ in 0..10 {
                s.push(CHARS[(x % CHARS.len() as u64) as usize] as char);
                x = x / CHARS.len() as u64 + 7;
            }
            Some(s)
        }
        _ => None,
    }
}

/// 一次构建、多次复用的变量映射：请求入口构建一次后传给各 `substitute_map` 调用，
/// 避免热路径（一次请求要对 URL/每个 query/每个 header/body/断言各替换一次）每字段重建 HashMap。
pub struct VarMap<'a>(HashMap<&'a str, &'a str>);

impl<'a> VarMap<'a> {
    pub fn build(vars: &'a [KeyValue]) -> Self {
        let mut map = HashMap::with_capacity(vars.len());
        for kv in vars {
            if kv.enabled && !kv.key.trim().is_empty() {
                map.insert(kv.key.trim(), kv.value.as_str());
            }
        }
        Self(map)
    }
}

/// 把 `{{key}}` 占位符替换成变量值；未知占位符原样保留。支持 `{{$timestamp}}` 等动态变量。
pub fn substitute(input: &str, vars: &[KeyValue]) -> String {
    substitute_map(input, &VarMap::build(vars))
}

/// 基于 [`VarMap`] 的替换，行为与 [`substitute`] 完全一致，但映射由调用方一次构建复用。
pub fn substitute_map(input: &str, map: &VarMap<'_>) -> String {
    if !input.contains("{{") {
        return input.to_string();
    }
    VAR_PATTERN
        .replace_all(input, |caps: &regex::Captures<'_>| {
            let name = caps[1].trim();
            if let Some(v) = map.0.get(name) {
                return (*v).to_string();
            }
            if let Some(v) = dynamic_value(name) {
                return v;
            }
            caps[0].to_string()
        })
        .into_owned()
}

/// 列表中的所有 key/value 都做变量替换。
pub fn substitute_rows(rows: &[KeyValue], vars: &[KeyValue]) -> Vec<KeyValue> {
    rows.iter()
        .map(|kv| KeyValue {
            key: substitute(&kv.key, vars),
            value: substitute(&kv.value, vars),
            enabled: kv.enabled,
            description: kv.description.clone(),
            value_type: kv.value_type.clone(),
            secret: kv.secret,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_enabled_vars_only() {
        let vars = vec![
            KeyValue::new("host", "example.com"),
            KeyValue { key: "off".into(), value: "nope".into(), enabled: false, description: String::new(), ..Default::default() },
        ];
        assert_eq!(substitute("https://{{host}}/{{ off }}/{{missing}}", &vars), "https://example.com/{{ off }}/{{missing}}");
    }

    #[test]
    fn substitutes_dynamic_vars() {
        let out = substitute("t={{$timestamp}}&id={{$uuid}}&n={{$randomInt}}", &[]);
        assert!(!out.contains("{{"), "动态变量未展开: {out}");
        assert!(out.contains("t=") && out.contains("&id=") && out.contains("&n="));
    }

    #[test]
    fn merge_respects_priority() {
        let global = vec![KeyValue::new("a", "g"), KeyValue::new("only_g", "1")];
        let env = vec![KeyValue::new("a", "e"), KeyValue::new("b", "e")];
        let runtime = vec![KeyValue::new("b", "r")];
        let merged = merge_vars(&global, &env, &runtime);
        let get = |k: &str| merged.iter().find(|x| x.key == k).map(|x| x.value.clone()).unwrap();
        assert_eq!(get("a"), "e");
        assert_eq!(get("b"), "r");
        assert_eq!(get("only_g"), "1");
    }

    #[test]
    fn var_map_matches_substitute_behavior() {
        let vars = vec![KeyValue::new("host", "example.com"), KeyValue::new("off", "nope")];
        let map = VarMap::build(&vars);
        let cases = ["https://{{host}}/x", "{{ off }}/{{missing}}", "no-placeholder", "t={{$timestamp}}"];
        for c in cases {
            assert_eq!(substitute_map(c, &map), substitute(c, &vars), "用例 {c} 行为不一致");
        }
    }
}
