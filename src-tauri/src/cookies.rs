//! 按项目（scope）隔离的 Cookie 罐。
//!
//! - 响应中的 `Set-Cookie` 通过 [`CookieJar::store_response`] 自动保存；
//! - 后续同作用域、同域（host-only 或 domain 后缀）的请求通过
//!   [`CookieJar::header_for`] 自动生成 `Cookie` 请求头值；
//! - 所有状态保存在进程内存中，按项目 id（scope）隔离。

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCookie {
    pub name: String,
    pub value: String,
    /// 域名（小写，不含前导点）
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// Unix 秒时间戳；None 表示会话 Cookie
    pub expires_at: Option<i64>,
}

#[derive(Default)]
pub struct CookieJar {
    // scope（项目 id） -> cookies
    inner: Mutex<HashMap<i64, Vec<StoredCookie>>>,
}

fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}

/// 域匹配：完全相等，或 host 以 `.domain` 结尾（保证是标签边界，而非部分单词后缀）。
fn domain_matches(host: &str, domain: &str) -> bool {
    if host.is_empty() || domain.is_empty() {
        return false;
    }
    if host == domain {
        return true;
    }
    let hb = host.as_bytes();
    let db = domain.as_bytes();
    if hb.len() <= db.len() {
        return false;
    }
    host.ends_with(domain) && hb[hb.len() - db.len() - 1] == b'.'
}

/// RFC 6265 路径匹配：完全相等；或 cookie path 以 `/` 结尾且为前缀；或请求路径下一字符为 `/`。
fn path_matches(req_path: &str, cookie_path: &str) -> bool {
    if cookie_path.is_empty() {
        return false;
    }
    if req_path == cookie_path {
        return true;
    }
    if !req_path.starts_with(cookie_path) {
        return false;
    }
    if cookie_path.ends_with('/') {
        return true;
    }
    req_path.as_bytes().get(cookie_path.len()) == Some(&b'/')
}

/// 未显式指定 `Path` 时的默认路径：请求 URL 路径的目录部分（`/a/b/c` → `/a/b`，根目录回落 `/`）。
fn default_path_for(url: &Url) -> String {
    let path = url.path();
    if !path.starts_with('/') {
        return "/".to_string();
    }
    match path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => path[..idx].to_string(),
    }
}

enum CookieAction {
    Store(StoredCookie),
    Delete {
        name: String,
        domain: String,
        path: String,
    },
}

/// 解析单条 Set-Cookie。返回 `None` 表示行非法或 Domain 不匹配应忽略。
fn parse_set_cookie(raw: &str, host: &str, default_path: &str, now: i64) -> Option<CookieAction> {
    let mut parts = raw.split(';');
    let pair = parts.next()?.trim();
    let (name, value) = pair.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let value = value.trim().to_string();

    let mut path: Option<String> = None;
    let mut domain: Option<String> = None;
    let mut max_age: Option<i64> = None;
    let mut expires_at: Option<i64> = None;
    let mut secure = false;
    let mut http_only = false;

    for seg in parts {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        let (key, val) = match seg.split_once('=') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (seg, ""),
        };
        match key.to_ascii_lowercase().as_str() {
            "path" if val.starts_with('/') => {
                path = Some(val.to_string());
            }
            "domain" => {
                let d = val.trim_start_matches('.').to_ascii_lowercase();
                if !d.is_empty() {
                    domain = Some(d);
                }
            }
            "max-age" => {
                if let Ok(v) = val.parse::<i64>() {
                    max_age = Some(v);
                }
            }
            "expires" => {
                if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(val) {
                    expires_at = Some(dt.timestamp());
                }
            }
            "secure" => secure = true,
            "httponly" => http_only = true,
            _ => {}
        }
    }

    // Domain：未指定时 host-only（domain 设为 URL 主机名）；指定时必须是 URL 主机的域后缀
    let cookie_domain = match domain {
        Some(d) => {
            if !domain_matches(host, &d) {
                return None;
            }
            d
        }
        None => host.to_string(),
    };

    let cookie_path = path.unwrap_or_else(|| default_path.to_string());

    // 过期：Max-Age 优先于 Expires；Max-Age <= 0 或过期时间 <= now 视为删除
    let expiry = match max_age {
        Some(ma) => {
            if ma <= 0 {
                Some(now)
            } else {
                Some(now.saturating_add(ma))
            }
        }
        None => expires_at,
    };

    if let Some(exp) = expiry {
        if exp <= now {
            return Some(CookieAction::Delete {
                name: name.to_string(),
                domain: cookie_domain,
                path: cookie_path,
            });
        }
    }

    Some(CookieAction::Store(StoredCookie {
        name: name.to_string(),
        value,
        domain: cookie_domain,
        path: cookie_path,
        secure,
        http_only,
        expires_at: expiry,
    }))
}

impl CookieJar {
    pub fn new() -> Self {
        Self::default()
    }

    /// 解析一组 Set-Cookie 头并写入对应 scope 的罐子；同名同域同 path 覆盖，过期或 Max-Age<=0 视为删除
    pub fn store_response(&self, scope: i64, url: &Url, set_cookies: &[String]) {
        let Some(host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
            return;
        };
        let default_path = default_path_for(url);
        let now = now_ts();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for raw in set_cookies {
            let action = match parse_set_cookie(raw, &host, &default_path, now) {
                Some(a) => a,
                None => continue,
            };
            let entry = guard.entry(scope).or_default();
            match action {
                CookieAction::Delete { name, domain, path } => {
                    entry.retain(|c| !(c.name == name && c.domain == domain && c.path == path));
                }
                CookieAction::Store(cookie) => {
                    if let Some(existing) = entry.iter_mut().find(|c| {
                        c.name == cookie.name && c.domain == cookie.domain && c.path == cookie.path
                    }) {
                        *existing = cookie;
                    } else {
                        entry.push(cookie);
                    }
                }
            }
        }
    }

    /// 返回该 URL 应自动携带的 Cookie 头值（`a=1; b=2`），没有则 None；按 path 长度倒序做前缀匹配、过滤过期与 secure、按域匹配（host-only 或 domain 后缀）
    pub fn header_for(&self, scope: i64, url: &Url) -> Option<String> {
        let host = url.host_str()?.to_ascii_lowercase();
        let is_https = url.scheme().eq_ignore_ascii_case("https");
        let req_path = {
            let p = url.path();
            if p.is_empty() { "/" } else { p }
        };
        let now = now_ts();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let cookies = guard.get(&scope)?;
        let mut matched: Vec<&StoredCookie> = cookies
            .iter()
            .filter(|c| {
                if let Some(exp) = c.expires_at {
                    if exp <= now {
                        return false;
                    }
                }
                if c.secure && !is_https {
                    return false;
                }
                if !domain_matches(&host, &c.domain) {
                    return false;
                }
                path_matches(req_path, &c.path)
            })
            .collect();
        if matched.is_empty() {
            return None;
        }
        matched.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        Some(
            matched
                .iter()
                .map(|c| format!("{}={}", c.name, c.value))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }

    /// 列出某 scope 当前未过期的 Cookie，按 domain/path/name 排序
    pub fn list(&self, scope: i64) -> Vec<StoredCookie> {
        let now = now_ts();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<StoredCookie> = guard
            .get(&scope)
            .map(|v| {
                v.iter()
                    .filter(|c| c.expires_at.is_none_or(|e| e > now))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| {
            (a.domain.as_str(), a.path.as_str(), a.name.as_str()).cmp(&(
                b.domain.as_str(),
                b.path.as_str(),
                b.name.as_str(),
            ))
        });
        out
    }

    /// 清除某 scope 的全部 Cookie
    pub fn clear(&self, scope: i64) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&scope);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn basic_store_and_header() {
        let jar = CookieJar::new();
        let url = u("https://example.com/api/login");
        jar.store_response(
            1,
            &url,
            &[
                "sid=abc123; Path=/; HttpOnly".to_string(),
                "token=a=b=c; Path=/api".to_string(),
                "broken_no_equals".to_string(),
                "=empty_name".to_string(),
            ],
        );
        let list = jar.list(1);
        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|c| c.name == "sid"
            && c.value == "abc123"
            && c.http_only
            && !c.secure
            && c.path == "/"
            && c.domain == "example.com"));
        assert!(list.iter().any(|c| c.name == "token" && c.value == "a=b=c" && c.path == "/api"));

        // path 长度倒序：/api 在前，/ 在后
        assert_eq!(
            jar.header_for(1, &url).as_deref(),
            Some("token=a=b=c; sid=abc123")
        );
        // 请求路径不匹配 /api 时只剩 /
        assert_eq!(
            jar.header_for(1, &u("https://example.com/other"))
                .as_deref(),
            Some("sid=abc123")
        );
    }

    #[test]
    fn overwrite_same_name_domain_path() {
        let jar = CookieJar::new();
        let url = u("https://example.com/");
        jar.store_response(1, &url, &["sid=one; Path=/".to_string()]);
        jar.store_response(1, &url, &["sid=two; Path=/".to_string()]);
        let list = jar.list(1);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].value, "two");

        // 不同 path 不覆盖
        jar.store_response(1, &url, &["sid=three; Path=/admin".to_string()]);
        assert_eq!(jar.list(1).len(), 2);
        assert_eq!(
            jar.header_for(1, &u("https://example.com/admin/x"))
                .as_deref(),
            Some("sid=three; sid=two")
        );
    }

    #[test]
    fn delete_with_max_age_zero() {
        let jar = CookieJar::new();
        let url = u("https://example.com/");
        jar.store_response(
            1,
            &url,
            &["a=1; Path=/".to_string(), "b=2; Path=/".to_string()],
        );
        assert_eq!(jar.list(1).len(), 2);

        jar.store_response(1, &url, &["a=gone; Path=/; Max-Age=0".to_string()]);
        let list = jar.list(1);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "b");
        assert_eq!(jar.header_for(1, &url).as_deref(), Some("b=2"));

        // 删除不存在的记录不应报错或写入
        jar.store_response(1, &url, &["zzz=1; Path=/; Max-Age=-5".to_string()]);
        assert_eq!(jar.list(1).len(), 1);
    }

    #[test]
    fn expired_cookies_are_filtered() {
        let jar = CookieJar::new();
        let url = u("https://example.com/");
        jar.store_response(
            1,
            &url,
            &[
                "old=1; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT".to_string(),
                "future=2; Path=/; Expires=Wed, 21 Oct 2099 07:28:00 GMT".to_string(),
                "maxage=3; Path=/; Max-Age=3600".to_string(),
                "neg=4; Path=/; Max-Age=-1".to_string(),
                "badexp=5; Path=/; Expires=not a date".to_string(),
            ],
        );
        let list = jar.list(1);
        assert!(list.iter().any(|c| c.name == "future" && c.expires_at.is_some()));
        assert!(list.iter().any(|c| c.name == "maxage" && c.expires_at.is_some()));
        assert!(!list.iter().any(|c| c.name == "old"));
        assert!(!list.iter().any(|c| c.name == "neg"));
        // 无法解析的 Expires 被忽略 → 作为会话 Cookie 保存
        assert!(list
            .iter()
            .any(|c| c.name == "badexp" && c.expires_at.is_none()));

        let header = jar.header_for(1, &url).unwrap();
        assert!(header.contains("future=2"));
        assert!(header.contains("maxage=3"));
        assert!(!header.contains("old=1"));
        assert!(!header.contains("neg=4"));

        // Max-Age 优先于 Expires
        jar.store_response(
            1,
            &url,
            &["prio=x; Path=/; Max-Age=3600; Expires=Thu, 01 Jan 1970 00:00:00 GMT".to_string()],
        );
        assert!(jar.list(1).iter().any(|c| c.name == "prio"));
    }

    #[test]
    fn domain_matching() {
        let jar = CookieJar::new();
        let url = u("https://sub.example.com/");
        // host-only：未指定 Domain，domain 设为主机名
        jar.store_response(1, &url, &["hostonly=1; Path=/".to_string()]);
        // Domain 属性匹配父域（大小写不敏感、去前导点）
        jar.store_response(
            1,
            &url,
            &["parent=2; Path=/; Domain=.Example.com".to_string()],
        );
        // 非法 Domain（不是主机后缀）被忽略
        jar.store_response(
            1,
            &url,
            &[
                "bad=3; Path=/; Domain=notexample.com".to_string(),
                "evil=4; Path=/; Domain=example.com.evil.com".to_string(),
            ],
        );

        let h = jar.header_for(1, &u("https://sub.example.com/x")).unwrap();
        assert!(h.contains("hostonly=1"));
        assert!(h.contains("parent=2"));
        assert!(!h.contains("bad=3"));
        assert!(!h.contains("evil=4"));

        // parent 对父域生效，hostonly 不发给父域
        let h = jar.header_for(1, &u("https://example.com/")).unwrap();
        assert!(h.contains("parent=2"));
        assert!(!h.contains("hostonly=1"));

        // 恶意后缀 notexample.com 不应匹配 example.com
        assert!(jar.header_for(1, &u("https://notexample.com/")).is_none());
        assert!(jar
            .header_for(1, &u("https://example.com.evil.com/"))
            .is_none());
    }

    #[test]
    fn path_matching_and_default_path() {
        let jar = CookieJar::new();
        // 默认 Path：/a/b/c → /a/b
        jar.store_response(1, &u("https://example.com/a/b/c"), &["def=1".to_string()]);
        assert_eq!(jar.list(1)[0].path, "/a/b");
        // 根目录默认 /
        jar.store_response(1, &u("https://example.com/"), &["root=2".to_string()]);
        let root = jar.list(1);
        assert_eq!(root.iter().find(|c| c.name == "root").unwrap().path, "/");
        let _ = root;

        let jar = CookieJar::new();
        let url = u("https://example.com/");
        jar.store_response(
            1,
            &url,
            &[
                "a=1; Path=/".to_string(),
                "b=2; Path=/api".to_string(),
                "c=3; Path=/api/v1".to_string(),
                "d=4; Path=/dir/".to_string(),
            ],
        );
        assert_eq!(
            jar.header_for(1, &u("https://example.com/api/v1/users"))
                .as_deref(),
            Some("c=3; b=2; a=1")
        );
        assert_eq!(
            jar.header_for(1, &u("https://example.com/api")).as_deref(),
            Some("b=2; a=1")
        );
        // /api 不应匹配 /apix（下一边界不是 /）
        assert_eq!(
            jar.header_for(1, &u("https://example.com/apix")).as_deref(),
            Some("a=1")
        );
        // 以 / 结尾的 cookie path 为前缀匹配
        assert_eq!(
            jar.header_for(1, &u("https://example.com/dir/x")).as_deref(),
            Some("d=4; a=1")
        );
        // /dir/ 不匹配 /dir
        assert_eq!(
            jar.header_for(1, &u("https://example.com/dir")).as_deref(),
            Some("a=1")
        );
    }

    #[test]
    fn secure_cookies_require_https() {
        let jar = CookieJar::new();
        let https = u("https://example.com/");
        jar.store_response(
            1,
            &https,
            &[
                "sec=1; Path=/; Secure; HttpOnly".to_string(),
                "plain=2; Path=/".to_string(),
            ],
        );
        let list = jar.list(1);
        let sec = list.iter().find(|c| c.name == "sec").unwrap();
        assert!(sec.secure && sec.http_only);
        let plain = list.iter().find(|c| c.name == "plain").unwrap();
        assert!(!plain.secure && !plain.http_only);

        let h = jar.header_for(1, &u("http://example.com/")).unwrap();
        assert!(!h.contains("sec=1"));
        assert!(h.contains("plain=2"));
        let h = jar.header_for(1, &https).unwrap();
        assert!(h.contains("sec=1") && h.contains("plain=2"));
    }

    #[test]
    fn scope_isolation_and_clear() {
        let jar = CookieJar::new();
        let url = u("https://example.com/");
        jar.store_response(1, &url, &["a=1".to_string()]);
        jar.store_response(2, &url, &["b=2".to_string()]);
        assert_eq!(jar.header_for(1, &url).as_deref(), Some("a=1"));
        assert_eq!(jar.header_for(2, &url).as_deref(), Some("b=2"));
        assert!(jar.header_for(3, &url).is_none());

        jar.clear(1);
        assert!(jar.header_for(1, &url).is_none());
        assert!(jar.list(1).is_empty());
        assert_eq!(jar.header_for(2, &url).as_deref(), Some("b=2"));
        assert_eq!(jar.list(2).len(), 1);
    }
}
