//! 断言引擎与 JSONPath 取值（用于断言、脚本变量提取与测试集）。

use regex::Regex;
use serde_json::Value;

use crate::model::{Assertion, HttpResponsePayload, TestResult};

/// 数值相等判定的绝对容差：两侧均来自 JSON 解析后的字面量，1e-9 足以吸收 0.1+0.2 类浮点抖动，
/// 又不像 f64::EPSILON（相对机器精度）那样在大数值（1e9 量级）上等效于严格相等而误判。
const NUMERIC_EQ_TOLERANCE: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq)]
enum Segment {
    Key(String),
    Index(usize),
    Wildcard,
}

fn parse_path(path: &str) -> Result<Vec<Segment>, String> {
    let p = path.trim();
    let rest = p.strip_prefix('$').ok_or_else(|| format!("JSONPath 必须以 $ 开头: {path}"))?;
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    let mut segs = Vec::new();
    while i < chars.len() {
        match chars[i] {
            '.' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                    i += 1;
                }
                if start == i {
                    return Err(format!("JSONPath 语法错误（空字段）: {path}"));
                }
                segs.push(Segment::Key(chars[start..i].iter().collect()));
            }
            '[' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(format!("JSONPath 缺少 ]: {path}"));
                }
                let inner: String = chars[start..i].iter().collect();
                i += 1;
                let inner = inner.trim();
                if inner == "*" {
                    segs.push(Segment::Wildcard);
                } else if (inner.starts_with('\'') && inner.ends_with('\'') && inner.len() >= 2)
                    || (inner.starts_with('"') && inner.ends_with('"') && inner.len() >= 2)
                {
                    segs.push(Segment::Key(inner[1..inner.len() - 1].to_string()));
                } else {
                    let idx: usize = inner.parse().map_err(|_| format!("JSONPath 下标非法: [{inner}]"))?;
                    segs.push(Segment::Index(idx));
                }
            }
            other => return Err(format!("JSONPath 非法字符 `{other}`: {path}")),
        }
    }
    Ok(segs)
}

fn walk(cur: &Value, segs: &[Segment], out: &mut Vec<Value>) {
    let Some((head, tail)) = segs.split_first() else {
        out.push(cur.clone());
        return;
    };
    match head {
        Segment::Key(k) => {
            if let Some(next) = cur.get(k) {
                walk(next, tail, out);
            }
        }
        Segment::Index(idx) => {
            if let Some(next) = cur.get(*idx) {
                walk(next, tail, out);
            }
        }
        Segment::Wildcard => match cur {
            Value::Array(items) => {
                for item in items {
                    walk(item, tail, out);
                }
            }
            Value::Object(map) => {
                for (_, v) in map {
                    walk(v, tail, out);
                }
            }
            _ => {}
        },
    }
}

/// 取 JSONPath 的值：没有通配符时返回匹配到的单个值；有通配符时返回数组。
pub fn jsonpath_get(root: &Value, path: &str) -> Result<Value, String> {
    let segs = parse_path(path)?;
    let mut out = Vec::new();
    walk(root, &segs, &mut out);
    if out.is_empty() {
        return Err(format!("JSONPath 未匹配到任何值: {path}"));
    }
    if out.len() == 1 { Ok(out.remove(0)) } else { Ok(Value::Array(out)) }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max).collect();
        t.push('…');
        t
    }
}

fn actual_for(source: &str, target: &str, resp: &HttpResponsePayload) -> Result<String, String> {
    match source {
        "status_code" => Ok(resp.status.to_string()),
        "response_time" => Ok(resp.duration_ms.to_string()),
        "body" => Ok(resp.body.clone()),
        "jsonpath" => {
            if target.trim().is_empty() {
                return Err("jsonpath 断言缺少 target 表达式".into());
            }
            let root: Value = serde_json::from_str(&resp.body).map_err(|e| format!("响应体不是合法 JSON: {e}"))?;
            let v = jsonpath_get(&root, target)?;
            Ok(value_to_string(&v))
        }
        "header" => {
            let name = target.trim();
            if name.is_empty() {
                return Err("header 断言缺少响应头名称".into());
            }
            resp.headers
                .iter()
                .find(|h| h.enabled && h.key.eq_ignore_ascii_case(name))
                .map(|h| h.value.clone())
                .ok_or_else(|| format!("响应头不存在: {name}"))
        }
        other => Err(format!("未知的断言来源: {other}")),
    }
}

fn parse_num(s: &str) -> Option<f64> {
    let t = s.trim();
    let t = t.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(t);
    t.parse::<f64>().ok()
}

fn display_name(a: &Assertion) -> String {
    if !a.name.trim().is_empty() {
        return a.name.trim().to_string();
    }
    let target = if a.target.trim().is_empty() { String::new() } else { format!("({})", a.target.trim()) };
    if matches!(a.operator.as_str(), "exists" | "not_exists" | "is_json") {
        format!("{}{} {}", a.source, target, a.operator)
    } else {
        format!("{}{} {} {}", a.source, target, a.operator, a.value)
    }
}

fn evaluate_one(a: &Assertion, resp: &HttpResponsePayload) -> TestResult {
    let name = display_name(a);
    let mut result = TestResult { name, passed: false, message: String::new(), expected: Some(a.value.clone()), actual: None };

    match a.operator.as_str() {
        "exists" | "not_exists" => {
            let actual = actual_for(&a.source, &a.target, resp);
            result.passed = match a.operator.as_str() {
                "exists" => actual.is_ok(),
                _ => actual.is_err(),
            };
            result.message = match (&actual, result.passed) {
                (Ok(v), true) => format!("存在，值: {}", truncate(v, 200)),
                (Err(e), true) => format!("不存在（{}）", e),
                (Ok(v), false) => format!("存在，值: {}", truncate(v, 200)),
                (Err(e), false) => format!("不存在（{}）", e),
            };
            result.actual = actual.ok().map(|v| truncate(&v, 300));
            return result;
        }
        "is_json" => {
            let ok = serde_json::from_str::<Value>(&resp.body).is_ok();
            result.passed = ok;
            result.message = if ok { "响应体是合法 JSON".into() } else { "响应体不是合法 JSON".into() };
            result.expected = Some("合法 JSON".into());
            result.actual = Some(truncate(&resp.body, 120));
            return result;
        }
        _ => {}
    }

    let actual = match actual_for(&a.source, &a.target, resp) {
        Ok(v) => v,
        Err(e) => {
            result.message = e;
            return result;
        }
    };

    let passed = match a.operator.as_str() {
        "eq" | "neq" => {
            let equal = if let (Some(x), Some(y)) = (parse_num(&actual), parse_num(&a.value)) {
                (x - y).abs() < NUMERIC_EQ_TOLERANCE
            } else {
                actual.trim() == a.value.trim()
            };
            if a.operator == "eq" { equal } else { !equal }
        }
        "contains" => actual.contains(a.value.as_str()),
        "not_contains" => !actual.contains(a.value.as_str()),
        "regex" => match Regex::new(&a.value) {
            Ok(re) => re.is_match(&actual),
            Err(e) => {
                result.message = format!("正则表达式非法: {e}");
                result.actual = Some(truncate(&actual, 300));
                return result;
            }
        },
        "gt" | "lt" | "gte" | "lte" => match (parse_num(&actual), parse_num(&a.value)) {
            (Some(x), Some(y)) => match a.operator.as_str() {
                "gt" => x > y,
                "lt" => x < y,
                "gte" => x >= y,
                _ => x <= y,
            },
            _ => {
                result.message = format!("无法按数值比较: actual={} expected={}", truncate(&actual, 60), a.value);
                result.actual = Some(truncate(&actual, 300));
                return result;
            }
        },
        other => {
            result.message = format!("未知断言操作符: {other}");
            return result;
        }
    };

    result.passed = passed;
    result.actual = Some(truncate(&actual, 300));
    result.message = if passed {
        "通过".into()
    } else {
        format!("实际值 {} 不满足 {} {}", truncate(&actual, 120), a.operator, a.value)
    };
    result
}

/// 评估全部启用的断言。
pub fn evaluate_assertions(assertions: &[Assertion], resp: &HttpResponsePayload) -> Vec<TestResult> {
    assertions.iter().filter(|a| a.enabled).map(|a| evaluate_one(a, resp)).collect()
}

/// 流程测试的变量提取：source 取 jsonpath | header | body | status。
pub fn extract_value(source: &str, expression: &str, resp: &HttpResponsePayload) -> Result<String, String> {
    match source {
        "status" | "status_code" => Ok(resp.status.to_string()),
        "body" => Ok(resp.body.clone()),
        "jsonpath" => {
            let root: Value = serde_json::from_str(&resp.body).map_err(|e| format!("响应体不是合法 JSON: {e}"))?;
            jsonpath_get(&root, expression).map(|v| value_to_string(&v))
        }
        "header" => resp
            .headers
            .iter()
            .find(|h| h.key.eq_ignore_ascii_case(expression.trim()))
            .map(|h| h.value.clone())
            .ok_or_else(|| format!("响应头不存在: {expression}")),
        other => Err(format!("未知的提取来源: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::KeyValue;

    fn sample_response() -> HttpResponsePayload {
        HttpResponsePayload {
            status: 200,
            status_text: "OK".into(),
            headers: vec![KeyValue::new("content-type", "application/json")],
            body: r#"{"code":0,"data":{"id":42,"items":[{"name":"a"},{"name":"b"}]}}"#.into(),
            duration_ms: 120,
            size_bytes: 60,
            truncated: false,
            content_kind: "json".into(),
            http_version: "HTTP/1.1".into(),
        }
    }

    #[test]
    fn jsonpath_reads_nested_fields() {
        let root: Value = serde_json::from_str(sample_response().body.as_str()).unwrap();
        assert_eq!(jsonpath_get(&root, "$.data.id").unwrap(), Value::from(42));
        assert_eq!(jsonpath_get(&root, "$.data.items[1].name").unwrap(), Value::from("b"));
        assert_eq!(jsonpath_get(&root, "$.data.items[*].name").unwrap(), serde_json::json!(["a", "b"]));
        assert!(jsonpath_get(&root, "$.data.missing").is_err());
    }

    #[test]
    fn assertions_pass_and_fail_as_expected() {
        let resp = sample_response();
        let list = vec![
            Assertion { name: "状态码 200".into(), source: "status_code".into(), target: String::new(), operator: "eq".into(), value: "200".into(), enabled: true },
            Assertion { name: "业务 code 为 0".into(), source: "jsonpath".into(), target: "$.code".into(), operator: "eq".into(), value: "0".into(), enabled: true },
            Assertion { name: "耗时可接受".into(), source: "response_time".into(), target: String::new(), operator: "lt".into(), value: "500".into(), enabled: true },
            Assertion { name: "响应头存在".into(), source: "header".into(), target: "Content-Type".into(), operator: "contains".into(), value: "json".into(), enabled: true },
            Assertion { name: "预期失败".into(), source: "jsonpath".into(), target: "$.data.id".into(), operator: "eq".into(), value: "7".into(), enabled: true },
            Assertion { name: "未启用".into(), source: "status_code".into(), target: String::new(), operator: "eq".into(), value: "500".into(), enabled: false },
        ];
        let results = evaluate_assertions(&list, &resp);
        assert_eq!(results.len(), 5);
        assert!(results[0].passed && results[1].passed && results[2].passed && results[3].passed);
        assert!(!results[4].passed, "id 应为 42 而不是 7");
        assert_eq!(results[4].actual.as_deref(), Some("42"));
    }

    #[test]
    fn extract_value_works_for_flow() {
        let resp = sample_response();
        assert_eq!(extract_value("jsonpath", "$.data.items[0].name", &resp).unwrap(), "a");
        assert_eq!(extract_value("status", "", &resp).unwrap(), "200");
        assert_eq!(extract_value("header", "Content-Type", &resp).unwrap(), "application/json");
    }

    #[test]
    fn numeric_eq_uses_absolute_tolerance_not_machine_epsilon() {
        // Q3：0.1+0.2 类浮点抖动（差值约 5.5e-17）在绝对容差 1e-9 下应判相等，
        // 而 f64::EPSILON 只在小数值上偶然成立，大数值上等效严格相等
        let body = r#"{"small":0.30000000000000004,"big":1000000000.0000001}"#;
        let resp = HttpResponsePayload { body: body.into(), ..sample_response() };
        let list = vec![
            Assertion { name: "小数抖动判等".into(), source: "jsonpath".into(), target: "$.small".into(), operator: "eq".into(), value: "0.3".into(), enabled: true },
            Assertion { name: "大数微差应判不等".into(), source: "jsonpath".into(), target: "$.big".into(), operator: "eq".into(), value: "1000000000.001".into(), enabled: true },
        ];
        let results = evaluate_assertions(&list, &resp);
        assert!(results[0].passed, "0.30000000000000004 与 0.3 应在绝对容差内判等");
        assert!(!results[1].passed, "1e9 与 1e9+0.001 差值 0.001 超出容差，应判不等");
    }

    #[test]
    fn extract_accepts_status_alias() {
        // status 与 status_code 是同一取值源的别名
        let resp = sample_response();
        assert_eq!(extract_value("status", "", &resp).unwrap(), extract_value("status_code", "", &resp).unwrap());
    }
}
