//! 项目 / 目录统一参数的继承解析。
//!
//! 规则：接口自身配置 > 直接目录 > … > 顶层目录 > 项目，按 Key 逐项合并——
//! 高优先级的启用行覆盖低优先级同名项；高优先级出现同名禁用行视为显式关闭，屏蔽继承；
//! Header 与 Cookie 的 Key 匹配忽略大小写，Query 区分大小写。
//! 认证为单一配置：接口自身 auth_type 非 none 时用接口的，否则按就近原则取最近一层非 none 的统一认证。

use rusqlite::Connection;

use crate::db;
use crate::model::{AuthConfig, KeyValue, RequestSpec, SharedParams};

fn same_key(a: &str, b: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn apply_layer(out: &mut Vec<KeyValue>, layer: &[KeyValue], case_insensitive: bool) {
    for item in layer {
        let key = item.key.trim();
        if key.is_empty() {
            continue;
        }
        let pos = out.iter().position(|x| same_key(x.key.trim(), key, case_insensitive));
        match (pos, item.enabled) {
            (Some(i), true) => {
                // 覆盖同名项但保留原位置与字段名原始大小写，维持低优先级层的顺序
                out[i] = KeyValue {
                    key: out[i].key.clone(),
                    value: item.value.clone(),
                    enabled: true,
                    description: item.description.clone(),
                    value_type: item.value_type.clone(),
                    secret: item.secret,
                };
            }
            (Some(i), false) => {
                out.remove(i);
            }
            (None, true) => out.push(KeyValue {
                key: key.to_string(),
                value: item.value.clone(),
                enabled: true,
                description: item.description.clone(),
                value_type: item.value_type.clone(),
                secret: item.secret,
            }),
            (None, false) => {}
        }
    }
}

/// 从项目到直接目录的继承链，低优先级在前；不属于该项目的目录链在越界处截断。
pub fn chain_for(conn: &Connection, project_id: i64, folder_id: i64) -> Vec<SharedParams> {
    let mut chain: Vec<SharedParams> = Vec::new();
    if let Ok(Some(p)) = db::get_project(conn, project_id) {
        chain.push(p.shared);
    }
    let mut folders: Vec<SharedParams> = Vec::new();
    let mut fid = folder_id;
    let mut depth = 0;
    while fid > 0 && depth < 64 {
        depth += 1;
        match db::get_folder(conn, fid) {
            Ok(Some(f)) => {
                let belongs = f.project_id == project_id;
                let parent = f.parent_id;
                folders.push(f.shared);
                if !belongs {
                    break;
                }
                fid = parent;
            }
            _ => break,
        }
    }
    folders.reverse();
    chain.extend(folders);
    chain
}

fn merge_kind<'a>(
    chain: &'a [SharedParams],
    own: &'a [KeyValue],
    pick: impl Fn(&'a SharedParams) -> &'a [KeyValue],
    case_insensitive: bool,
) -> Vec<KeyValue> {
    let mut out = Vec::new();
    for layer in chain {
        apply_layer(&mut out, pick(layer), case_insensitive);
    }
    apply_layer(&mut out, own, case_insensitive);
    out
}

/// 在继承链中就近取第一层已配置的认证；接口自身已配置认证时直接使用接口的。
fn pick_auth(chain: &[SharedParams], own: &AuthConfig) -> AuthConfig {
    if own.is_configured() {
        return own.clone();
    }
    for layer in chain.iter().rev() {
        if layer.auth.is_configured() {
            return layer.auth.clone();
        }
    }
    own.clone()
}

/// 计算接口实际生效的请求定义：合并 headers / query / cookies / auth，其它字段保持接口自身配置。
pub fn effective_spec(conn: &Connection, project_id: i64, folder_id: i64, spec: &RequestSpec) -> RequestSpec {
    let chain = chain_for(conn, project_id, folder_id);
    if chain.iter().all(|p| p.is_empty()) {
        return spec.clone();
    }
    let mut out = spec.clone();
    out.headers = merge_kind(&chain, &spec.headers, |p| &p.headers, true);
    out.query = merge_kind(&chain, &spec.query, |p| &p.query, false);
    out.cookies = merge_kind(&chain, &spec.cookies, |p| &p.cookies, true);
    out.auth = pick_auth(&chain, &spec.auth);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ApiDoc, Folder, Project};

    fn kv(key: &str, value: &str) -> KeyValue {
        KeyValue::new(key, value)
    }

    fn kv_off(key: &str) -> KeyValue {
        KeyValue { key: key.into(), value: String::new(), enabled: false, description: String::new(), ..Default::default() }
    }

    #[test]
    fn apply_layer_overrides_dedupes_and_blocks() {
        let mut out = vec![kv("Accept", "application/json"), kv("Authorization", "Bearer base")];
        // 同名（忽略大小写）覆盖并保留原位置；新增项追加；禁用行移除低层同名项
        apply_layer(
            &mut out,
            &[
                kv("accept", "text/plain"),
                kv("X-Trace", "1"),
                kv_off("authorization"),
                KeyValue { key: "  ".into(), value: "ignored".into(), enabled: true, description: String::new(), ..Default::default() },
            ],
            true,
        );
        let pairs: Vec<(&str, &str)> = out.iter().map(|x| (x.key.as_str(), x.value.as_str())).collect();
        assert_eq!(pairs, vec![("Accept", "text/plain"), ("X-Trace", "1")]);
    }

    #[test]
    fn query_merge_is_case_sensitive() {
        let mut out = vec![kv("page", "1")];
        apply_layer(&mut out, &[kv("Page", "2"), kv("page", "3")], false);
        let pairs: Vec<(&str, &str)> = out.iter().map(|x| (x.key.as_str(), x.value.as_str())).collect();
        assert_eq!(pairs, vec![("page", "3"), ("Page", "2")]);
    }

    #[test]
    fn apply_layer_carries_and_overrides_value_type() {
        let mut out = vec![KeyValue {
            key: "page".into(),
            value: "1".into(),
            enabled: true,
            description: String::new(),
            value_type: "integer".into(),
            secret: false,
        }];
        apply_layer(
            &mut out,
            &[KeyValue {
                key: "PAGE".into(),
                value: "2".into(),
                enabled: true,
                description: String::new(),
                value_type: "number".into(),
                secret: false,
            }],
            true,
        );
        assert_eq!(out[0].value, "2");
        assert_eq!(out[0].value_type, "number", "高层同名项覆盖时类型一并更新");
        apply_layer(&mut out, &[KeyValue::new("q", "x")], false);
        assert_eq!(out[1].value_type, "string", "新增继承项默认 string");
    }

    #[test]
    fn effective_spec_prefers_api_then_nearest_folder_then_project() {
        let conn = db::init_memory().unwrap();
        let project = db::list_projects(&conn).unwrap().remove(0);

        // 项目级：Authorization、Content-Type、X-Project
        let mut project_shared = SharedParams::default();
        project_shared.headers = vec![
            kv("Authorization", "Bearer project"),
            kv("Content-Type", "application/json"),
            kv("X-Project", "p"),
        ];
        project_shared.query = vec![kv("lang", "zh")];
        db::set_project_shared(&conn, project.id, &project_shared).unwrap();

        // 顶层目录：覆盖 Content-Type，新增 X-Folder；关闭 X-Project
        let parent = db::save_folder(
            &conn,
            &Folder {
                project_id: project.id,
                name: "父目录".into(),
                shared: {
                    let mut s = SharedParams::default();
                    s.headers = vec![kv("content-type", "text/xml"), kv("X-Folder", "parent"), kv_off("X-Project")];
                    s.cookies = vec![kv("sid", "parent-cookie")];
                    s
                },
                ..Default::default()
            },
        )
        .unwrap();

        // 子目录：覆盖 Authorization，新增 X-Child
        let child = db::save_folder(
            &conn,
            &Folder {
                project_id: project.id,
                parent_id: parent.id,
                name: "子目录".into(),
                shared: {
                    let mut s = SharedParams::default();
                    s.headers = vec![kv("Authorization", "Bearer child"), kv("X-Child", "c")];
                    s
                },
                ..Default::default()
            },
        )
        .unwrap();

        // 接口自身：覆盖 X-Child，新增 X-Api，携带自己的 query
        let api = db::save_api(
            &conn,
            &ApiDoc {
                project_id: project.id,
                folder_id: child.id,
                name: "演示".into(),
                spec: RequestSpec {
                    method: "GET".into(),
                    url: "https://example.com/users".into(),
                    headers: vec![kv("X-Child", "api"), kv("X-Api", "a")],
                    query: vec![kv("page", "1")],
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();

        let eff = effective_spec(&conn, project.id, api.folder_id, &api.spec);
        let headers: Vec<(&str, &str)> = eff.headers.iter().map(|h| (h.key.as_str(), h.value.as_str())).collect();
        assert_eq!(
            headers,
            vec![
                ("Authorization", "Bearer child"),
                ("Content-Type", "text/xml"),
                ("X-Folder", "parent"),
                ("X-Child", "api"),
                ("X-Api", "a"),
            ]
        );
        // 被目录禁用的 X-Project 不再出现
        assert!(!eff.headers.iter().any(|h| h.key == "X-Project"));
        // Query：项目 lang 继承 + 接口 page，接口同名优先
        let query: Vec<(&str, &str)> = eff.query.iter().map(|q| (q.key.as_str(), q.value.as_str())).collect();
        assert_eq!(query, vec![("lang", "zh"), ("page", "1")]);
        // Cookie 继承自顶层目录
        assert_eq!(eff.cookies, vec![kv("sid", "parent-cookie")]);
        // 其余字段保持接口自身（URL 等）
        assert_eq!(eff.url, "https://example.com/users");
        assert_eq!(eff.method, "GET");
    }

    #[test]
    fn api_with_own_same_key_overrides_all_and_empty_chain_is_noop() {
        let conn = db::init_memory().unwrap();
        let project = db::list_projects(&conn).unwrap().remove(0);
        let mut shared = SharedParams::default();
        shared.headers = vec![kv("X-Token", "from-project")];
        db::set_project_shared(&conn, project.id, &shared).unwrap();

        let spec = RequestSpec {
            method: "GET".into(),
            url: "https://example.com".into(),
            headers: vec![kv("X-Token", "from-api")],
            ..Default::default()
        };
        let eff = effective_spec(&conn, project.id, 0, &spec);
        assert_eq!(eff.headers, vec![kv("X-Token", "from-api")]);

        // 临时请求（folder 0、项目无统一参数时）原样返回
        let other_project = db::save_project(&conn, &Project { name: "空项目".into(), ..Default::default() }).unwrap();
        let plain = RequestSpec { method: "GET".into(), url: "https://example.com".into(), ..Default::default() };
        let eff2 = effective_spec(&conn, other_project.id, 0, &plain);
        assert!(eff2.headers.is_empty());
    }

    #[test]
    fn shared_params_persist_and_survive_rename() {
        let conn = db::init_memory().unwrap();
        let project = db::list_projects(&conn).unwrap().remove(0);
        let mut shared = SharedParams::default();
        shared.query = vec![kv("version", "2026")];
        let saved = db::set_project_shared(&conn, project.id, &shared).unwrap().unwrap();
        assert_eq!(saved.shared.query, vec![kv("version", "2026")]);

        // 改名 / 改描述不应清空统一参数
        let renamed = db::save_project(&conn, &Project { id: project.id, name: "改名项目".into(), ..Default::default() }).unwrap();
        assert_eq!(renamed.name, "改名项目");
        assert_eq!(renamed.shared.query, vec![kv("version", "2026")]);
        let reloaded = db::get_project(&conn, project.id).unwrap().unwrap();
        assert_eq!(reloaded.shared, shared);

        // 目录：更新统一参数后再重命名仍保留
        let folder = db::save_folder(&conn, &Folder { project_id: project.id, name: "目录A".into(), ..Default::default() }).unwrap();
        let mut fshared = SharedParams::default();
        fshared.headers = vec![kv("X-Env", "dev")];
        db::set_folder_shared(&conn, folder.id, &fshared).unwrap().unwrap();
        let f2 = db::save_folder(&conn, &Folder { id: folder.id, project_id: project.id, name: "目录B".into(), ..Default::default() }).unwrap();
        assert_eq!(f2.name, "目录B");
        assert_eq!(f2.shared, fshared);
        assert_eq!(db::get_folder(&conn, folder.id).unwrap().unwrap().shared, fshared);
    }

    #[test]
    fn auth_inherits_nearest_configured_layer_and_api_wins() {
        let conn = db::init_memory().unwrap();
        let project = db::list_projects(&conn).unwrap().remove(0);
        let mut project_shared = SharedParams::default();
        project_shared.auth = AuthConfig { auth_type: "bearer".into(), bearer_token: "project-token".into(), ..Default::default() };
        db::set_project_shared(&conn, project.id, &project_shared).unwrap();

        let parent = db::save_folder(
            &conn,
            &Folder {
                project_id: project.id,
                name: "父目录".into(),
                shared: {
                    let mut s = SharedParams::default();
                    s.auth = AuthConfig { auth_type: "apikey".into(), api_key_name: "X-Key".into(), api_key_value: "parent-key".into(), ..Default::default() };
                    s
                },
                ..Default::default()
            },
        )
        .unwrap();
        // 子目录未配置认证（auth_type none）：沿链向上取父目录的 apikey
        let child = db::save_folder(
            &conn,
            &Folder { project_id: project.id, parent_id: parent.id, name: "子目录".into(), ..Default::default() },
        )
        .unwrap();

        let plain = RequestSpec { method: "GET".into(), url: "https://example.com".into(), ..Default::default() };
        let from_parent = effective_spec(&conn, project.id, child.id, &plain);
        assert_eq!(from_parent.auth.auth_type, "apikey");
        assert_eq!(from_parent.auth.api_key_value, "parent-key");

        // 顶层目录未配置：回到项目级 bearer
        let from_project = effective_spec(&conn, project.id, 0, &plain);
        assert_eq!(from_project.auth.auth_type, "bearer");
        assert_eq!(from_project.auth.bearer_token, "project-token");

        // 接口自身配置 basic：优先于所有统一认证
        let own = RequestSpec {
            method: "GET".into(),
            url: "https://example.com".into(),
            auth: AuthConfig { auth_type: "basic".into(), basic_username: "u".into(), basic_password: "p".into(), ..Default::default() },
            ..Default::default()
        };
        let from_api = effective_spec(&conn, project.id, child.id, &own);
        assert_eq!(from_api.auth.auth_type, "basic");
        assert_eq!(from_api.auth.basic_username, "u");
        // 未配置认证且链上也没有时保持 none
        let empty_project = db::save_project(&conn, &Project { name: "空项目".into(), ..Default::default() }).unwrap();
        let none = effective_spec(&conn, empty_project.id, 0, &plain);
        assert_eq!(none.auth.auth_type, "none");
    }
}
