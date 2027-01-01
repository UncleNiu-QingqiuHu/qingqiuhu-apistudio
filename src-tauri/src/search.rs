//! 全局搜索：在项目、目录与接口上做多关键字模糊匹配，返回分组结果与匹配总数。
//!
//! 该模块只读取名称、描述、URL 与 HTTP 方法，不做凭据回填（hydrate），避免在项目与接口规模
//! 上千时为了搜索而逐个读取并解密密封凭据文件。

use std::collections::HashMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 每组返回条数上限，超出部分只体现在 totals 中。
const MAX_PROJECTS: usize = 20;
const MAX_FOLDERS: usize = 30;
const MAX_APIS: usize = 60;
/// 关键字拆分后的最多词项数，防止超长输入拼出过大的 SQL。
const MAX_TOKENS: usize = 6;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchProjectHit {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFolderHit {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub parent_id: i64,
    pub name: String,
    /// 从根目录到当前目录的完整路径，例如 `用户中心 / 登录`。
    pub path: String,
    /// 从根目录到父目录的目录 id 链，前端据此展开并定位。
    pub ancestor_ids: Vec<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchApiHit {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub folder_id: i64,
    pub folder_path: String,
    pub name: String,
    pub method: String,
    pub url: String,
    pub description: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchTotals {
    pub projects: usize,
    pub folders: usize,
    pub apis: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResult {
    pub projects: Vec<SearchProjectHit>,
    pub folders: Vec<SearchFolderHit>,
    pub apis: Vec<SearchApiHit>,
    pub totals: SearchTotals,
}

/// 关键字查询：整句用于排序打分，拆出的词项用于 AND 匹配。
struct Query {
    phrase: String,
    tokens: Vec<String>,
}

impl Query {
    fn parse(keyword: &str) -> Option<Self> {
        let phrase = keyword.trim().to_lowercase();
        if phrase.is_empty() {
            return None;
        }
        let tokens: Vec<String> = phrase.split_whitespace().take(MAX_TOKENS).map(str::to_string).collect();
        if tokens.is_empty() {
            None
        } else {
            Some(Self { phrase, tokens })
        }
    }

    fn matches(&self, hay_lower: &str) -> bool {
        self.tokens.iter().all(|t| hay_lower.contains(t.as_str()))
    }

    /// 名称完全相等 > 名称前缀 > 名称包含 > 其它字段包含 > 仅词项命中。
    fn score(&self, name_lower: &str, hay_lower: &str) -> i32 {
        if name_lower == self.phrase {
            100
        } else if name_lower.starts_with(&self.phrase) {
            90
        } else if name_lower.contains(&self.phrase) {
            80
        } else if hay_lower.contains(&self.phrase) {
            60
        } else {
            40
        }
    }
}

/// 把词项转为 LIKE 模式，转义 `\`、`%` 与 `_`，避免用户输入的 `%` 变成通配符。
fn like_pattern(token: &str) -> String {
    let mut out = String::with_capacity(token.len() + 2);
    out.push('%');
    for ch in token.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

#[derive(Clone)]
struct FolderRow {
    id: i64,
    project_id: i64,
    parent_id: i64,
    name: String,
    project_name: String,
}

/// 沿父链向上收集目录链（根在前、自身在后），带深度上限与环路保护。
fn folder_chain(id: i64, map: &HashMap<i64, FolderRow>) -> Vec<i64> {
    let mut chain = Vec::new();
    let mut cur = id;
    for _ in 0..64 {
        let Some(row) = map.get(&cur) else { break };
        chain.push(cur);
        if row.parent_id == 0 || chain.contains(&row.parent_id) {
            break;
        }
        cur = row.parent_id;
    }
    chain.reverse();
    chain
}

fn folder_path_of(id: i64, map: &HashMap<i64, FolderRow>, cache: &mut HashMap<i64, String>) -> String {
    if id == 0 {
        return String::new();
    }
    if let Some(path) = cache.get(&id) {
        return path.clone();
    }
    let chain = folder_chain(id, map);
    let path = chain
        .iter()
        .filter_map(|fid| map.get(fid).map(|r| r.name.as_str()))
        .collect::<Vec<_>>()
        .join(" / ");
    cache.insert(id, path.clone());
    path
}

/// 全局搜索入口：`status` 只过滤接口，不影响项目与目录；`project_scope` 非 0 时限定单个项目。
pub fn global_search(
    conn: &Connection,
    keyword: &str,
    status: Option<&str>,
    project_scope: Option<i64>,
) -> Result<SearchResult, String> {
    let Some(q) = Query::parse(keyword) else {
        return Ok(SearchResult::default());
    };
    let status = status.map(str::trim).filter(|s| !s.is_empty());
    let scope = project_scope.filter(|id| *id > 0);

    // ---- 项目 ----
    let mut stmt = conn.prepare("SELECT id, name, description, updated_at FROM projects").map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SearchProjectHit {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut scored_projects: Vec<(i32, SearchProjectHit)> = Vec::new();
    for row in rows {
        let hit = row.map_err(|e| e.to_string())?;
        if scope.is_some_and(|id| id != hit.id) {
            continue;
        }
        let hay = format!("{} {}", hit.name, hit.description).to_lowercase();
        if q.matches(&hay) {
            let score = q.score(&hit.name.to_lowercase(), &hay);
            scored_projects.push((score, hit));
        }
    }
    scored_projects.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.updated_at.cmp(&a.1.updated_at))
            .then_with(|| a.1.name.cmp(&b.1.name))
    });
    let total_projects = scored_projects.len();
    let projects: Vec<SearchProjectHit> = scored_projects.into_iter().take(MAX_PROJECTS).map(|(_, h)| h).collect();

    // ---- 目录 ----
    let mut stmt = conn
        .prepare(
            "SELECT f.id, f.project_id, f.parent_id, f.name, COALESCE(p.name, '') \
             FROM folders f LEFT JOIN projects p ON p.id = f.project_id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(FolderRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                parent_id: row.get(2)?,
                name: row.get(3)?,
                project_name: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut folder_rows: Vec<FolderRow> = Vec::new();
    for row in rows {
        let row = row.map_err(|e| e.to_string())?;
        if scope.is_some_and(|id| id != row.project_id) {
            continue;
        }
        folder_rows.push(row);
    }
    let folder_map: HashMap<i64, FolderRow> = folder_rows.iter().map(|r| (r.id, r.clone())).collect();
    let mut path_cache: HashMap<i64, String> = HashMap::new();
    let mut matched_folders: Vec<(i32, SearchFolderHit)> = Vec::new();
    for row in &folder_rows {
        let chain = folder_chain(row.id, &folder_map);
        let path = folder_path_of(row.id, &folder_map, &mut path_cache);
        if !q.matches(&path.to_lowercase()) {
            continue;
        }
        path_cache.entry(row.id).or_insert_with(|| path.clone());
        let score = q.score(&row.name.to_lowercase(), &path.to_lowercase());
        matched_folders.push((
            score,
            SearchFolderHit {
                id: row.id,
                project_id: row.project_id,
                project_name: row.project_name.clone(),
                parent_id: row.parent_id,
                name: row.name.clone(),
                path,
                ancestor_ids: chain.into_iter().filter(|fid| *fid != row.id).collect(),
            },
        ));
    }
    matched_folders.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.path.cmp(&b.1.path))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    let total_folders = matched_folders.len();
    let folders: Vec<SearchFolderHit> = matched_folders.into_iter().take(MAX_FOLDERS).map(|(_, h)| h).collect();

    // ---- 接口 ----
    // 词项匹配放在 SQL 里做，只把候选行送回 Rust 层打分，避免全量接口跨 FFI 搬运；
    // 只匹配名称/描述/URL/方法与所属项目名，不解析 spec 其余字段，也不读取凭据。
    let mut sql = String::from(
        "SELECT a.id, a.project_id, COALESCE(p.name, ''), a.folder_id, a.name, a.description, a.status, \
                COALESCE(json_extract(a.spec, '$.method'), 'GET'), \
                COALESCE(json_extract(a.spec, '$.url'), '') \
         FROM apis a LEFT JOIN projects p ON p.id = a.project_id WHERE 1 = 1",
    );
    let mut binds: Vec<String> = Vec::new();
    for token in &q.tokens {
        sql.push_str(
            " AND (lower(a.name) LIKE ? ESCAPE '\\' \
               OR lower(a.description) LIKE ? ESCAPE '\\' \
               OR lower(COALESCE(json_extract(a.spec, '$.url'), '')) LIKE ? ESCAPE '\\' \
               OR lower(COALESCE(json_extract(a.spec, '$.method'), '')) LIKE ? ESCAPE '\\' \
               OR lower(COALESCE(p.name, '')) LIKE ? ESCAPE '\\')",
        );
        let pat = like_pattern(token);
        for _ in 0..5 {
            binds.push(pat.clone());
        }
    }
    if let Some(st) = status {
        sql.push_str(" AND a.status = ?");
        binds.push(st.to_string());
    }
    if let Some(pid) = scope {
        sql.push_str(" AND a.project_id = ?");
        binds.push(pid.to_string());
    }
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |row| {
            Ok(SearchApiHit {
                id: row.get(0)?,
                project_id: row.get(1)?,
                project_name: row.get(2)?,
                folder_id: row.get(3)?,
                folder_path: String::new(),
                name: row.get(4)?,
                description: row.get(5)?,
                status: row.get(6)?,
                method: row.get::<_, String>(7)?.to_uppercase(),
                url: row.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut scored_apis: Vec<(i32, SearchApiHit)> = Vec::new();
    for row in rows {
        let mut hit = row.map_err(|e| e.to_string())?;
        hit.folder_path = folder_path_of(hit.folder_id, &folder_map, &mut path_cache);
        let hay = format!(
            "{} {} {} {} {} {}",
            hit.name, hit.url, hit.description, hit.method, hit.project_name, hit.folder_path
        )
        .to_lowercase();
        let mut score = q.score(&hit.name.to_lowercase(), &hay);
        if score < 70 && hit.folder_path.to_lowercase().contains(&q.phrase) {
            score = 70;
        }
        scored_apis.push((score, hit));
    }
    scored_apis.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.cmp(&b.1.name))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    let total_apis = scored_apis.len();
    let apis: Vec<SearchApiHit> = scored_apis.into_iter().take(MAX_APIS).map(|(_, h)| h).collect();

    Ok(SearchResult {
        projects,
        folders,
        apis,
        totals: SearchTotals {
            projects: total_projects,
            folders: total_folders,
            apis: total_apis,
        },
    })
}

/// 轻量列出接口摘要（不回填凭据）：供 Agent/MCP 的 `search_apis` 在关键字为空时枚举接口使用。
/// 排序沿用项目列表的 `updated_at DESC`，项目内按接口的 `sort_order`。
pub fn api_summaries(conn: &Connection, project_scope: Option<i64>) -> Result<Vec<SearchApiHit>, String> {
    let mut sql = String::from(
        "SELECT a.id, a.project_id, COALESCE(p.name, ''), a.folder_id, a.name, a.description, a.status, \
                COALESCE(json_extract(a.spec, '$.method'), 'GET'), \
                COALESCE(json_extract(a.spec, '$.url'), '') \
         FROM apis a LEFT JOIN projects p ON p.id = a.project_id WHERE 1 = 1",
    );
    let mut binds: Vec<String> = Vec::new();
    let scope = project_scope.filter(|id| *id > 0);
    if let Some(pid) = scope {
        sql.push_str(" AND a.project_id = ?");
        binds.push(pid.to_string());
    }
    sql.push_str(" ORDER BY p.updated_at DESC, p.id ASC, a.sort_order ASC, a.id ASC");
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |row| {
            Ok(SearchApiHit {
                id: row.get(0)?,
                project_id: row.get(1)?,
                project_name: row.get(2)?,
                folder_id: row.get(3)?,
                folder_path: String::new(),
                name: row.get(4)?,
                description: row.get(5)?,
                status: row.get(6)?,
                method: row.get::<_, String>(7)?.to_uppercase(),
                url: row.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut folder_map: HashMap<i64, FolderRow> = HashMap::new();
    {
        let mut fstmt = conn
            .prepare(
                "SELECT f.id, f.project_id, f.parent_id, f.name, COALESCE(p.name, '') \
                 FROM folders f LEFT JOIN projects p ON p.id = f.project_id",
            )
            .map_err(|e| e.to_string())?;
        let frows = fstmt
            .query_map([], |row| {
                Ok(FolderRow {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    parent_id: row.get(2)?,
                    name: row.get(3)?,
                    project_name: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in frows {
            let r = row.map_err(|e| e.to_string())?;
            folder_map.insert(r.id, r);
        }
    }
    let mut path_cache: HashMap<i64, String> = HashMap::new();
    let mut out: Vec<SearchApiHit> = Vec::new();
    for row in rows {
        let mut hit = row.map_err(|e| e.to_string())?;
        hit.folder_path = folder_path_of(hit.folder_id, &folder_map, &mut path_cache);
        out.push(hit);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn setup() -> (Connection, i64, i64, i64, i64) {
        let conn = db::init_memory().unwrap();
        let now = "2027-01-01T00:00:00Z";
        conn.execute(
            "INSERT INTO projects (name, description, shared, workspace_id, dir_name, created_at, updated_at) \
             VALUES ('订单系统', '电商订单与支付', '{}', 0, '', ?1, ?1)",
            rusqlite::params![now],
        )
        .unwrap();
        let project_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO folders (project_id, parent_id, name, sort_order, shared, created_at, updated_at) \
             VALUES (?1, 0, '用户中心', 0, '{}', ?2, ?2)",
            rusqlite::params![project_id, now],
        )
        .unwrap();
        let parent_folder = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO folders (project_id, parent_id, name, sort_order, shared, created_at, updated_at) \
             VALUES (?1, ?2, '登录', 0, '{}', ?3, ?3)",
            rusqlite::params![project_id, parent_folder, now],
        )
        .unwrap();
        let login_folder = conn.last_insert_rowid();
        let insert_api = |folder: i64, name: &str, method: &str, url: &str, desc: &str, status: &str| -> i64 {
            let spec = serde_json::json!({ "method": method, "url": url, "body": "" }).to_string();
            conn.execute(
                "INSERT INTO apis (project_id, folder_id, name, description, status, sort_order, spec, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?7)",
                rusqlite::params![project_id, folder, name, desc, status, spec, now],
            )
            .unwrap();
            conn.last_insert_rowid()
        };
        let create_order = insert_api(0, "创建订单", "POST", "https://api.example.com/api/orders", "提交订单并锁定库存", "developing");
        insert_api(login_folder, "用户登录", "GET", "https://api.example.com/api/users/login", "账号密码登录", "done");
        insert_api(0, "100% 折扣活动", "GET", "https://api.example.com/api/promo", "百分比折扣", "deprecated");
        (conn, project_id, parent_folder, login_folder, create_order)
    }

    #[test]
    fn empty_keyword_returns_nothing() {
        let (conn, _, _, _, _) = setup();
        let out = global_search(&conn, "   ", None, None).unwrap();
        assert_eq!(out, SearchResult::default());
    }

    #[test]
    fn matches_projects_folders_and_apis_with_path_and_ancestors() {
        let (conn, project_id, parent_folder, login_folder, create_order) = setup();

        let out = global_search(&conn, "订单", None, None).unwrap();
        assert!(out.projects.iter().any(|p| p.name == "订单系统"));
        assert_eq!(out.totals.projects, out.projects.len());
        let api = out.apis.iter().find(|a| a.id == create_order).expect("接口名命中");
        assert_eq!(api.project_id, project_id);
        assert_eq!(api.project_name, "订单系统");
        assert_eq!(api.method, "POST");
        assert_eq!(api.url, "https://api.example.com/api/orders");

        let out = global_search(&conn, "登录", None, None).unwrap();
        let folder = out.folders.iter().find(|f| f.id == login_folder).expect("目录名命中");
        assert_eq!(folder.path, "用户中心 / 登录");
        assert_eq!(folder.ancestor_ids, vec![parent_folder]);
        let api = out.apis.iter().find(|a| a.name == "用户登录").expect("接口名命中");
        assert_eq!(api.folder_path, "用户中心 / 登录");
        assert_eq!(api.status, "done");
    }

    #[test]
    fn multiple_tokens_are_matched_with_and_and_span_fields() {
        let (conn, _, _, _, create_order) = setup();
        // “订单”出现在名称，“库存”只出现在描述，两个词必须同时命中
        let out = global_search(&conn, "订单 库存", None, None).unwrap();
        assert_eq!(out.apis.len(), 1);
        assert_eq!(out.apis[0].id, create_order);
        assert!(out.projects.is_empty(), "项目描述不同时包含两个词");

        let out = global_search(&conn, "订单 不存在的词", None, None).unwrap();
        assert!(out.projects.is_empty() && out.folders.is_empty() && out.apis.is_empty());
    }

    #[test]
    fn matches_method_project_name_and_url() {
        let (conn, _, _, _, create_order) = setup();
        let by_url = global_search(&conn, "/api/users/login", None, None).unwrap();
        assert!(by_url.apis.iter().any(|a| a.name == "用户登录"));

        let by_method = global_search(&conn, "post", None, None).unwrap();
        assert!(by_method.apis.iter().any(|a| a.id == create_order));

        // 项目名命中时，其下接口也会列出（搜索项目名应能看到该项目里的接口）
        let by_project = global_search(&conn, "订单系统", None, None).unwrap();
        assert!(by_project.projects.iter().any(|p| p.name == "订单系统"));
        assert!(by_project.apis.iter().any(|a| a.id == create_order));
    }

    #[test]
    fn status_filter_only_applies_to_apis() {
        let (conn, _, _, _, _) = setup();
        let out = global_search(&conn, "登录", Some("done"), None).unwrap();
        assert_eq!(out.apis.len(), 1);
        let out = global_search(&conn, "登录", Some("developing"), None).unwrap();
        assert!(out.apis.is_empty());
        assert!(!out.folders.is_empty(), "状态筛选不应过滤目录");
        // 空状态字符串视为不筛选
        let out = global_search(&conn, "登录", Some("  "), None).unwrap();
        assert_eq!(out.apis.len(), 1);
    }

    #[test]
    fn like_wildcards_are_treated_literally() {
        let (conn, _, _, _, _) = setup();
        let out = global_search(&conn, "%", None, None).unwrap();
        assert_eq!(out.apis.len(), 1);
        assert_eq!(out.apis[0].name, "100% 折扣活动");
        assert!(out.projects.is_empty());
        let out = global_search(&conn, "_", None, None).unwrap();
        assert!(out.apis.is_empty(), "下划线应按字面量匹配，不应命中任意字符");
    }

    #[test]
    fn project_scope_limits_all_groups() {
        let (conn, project_id, _, login_folder, _) = setup();
        let out = global_search(&conn, "订单", None, Some(project_id)).unwrap();
        assert!(out.projects.iter().all(|p| p.id == project_id));
        assert!(out.folders.iter().all(|f| f.project_id == project_id));
        assert!(out.apis.iter().all(|a| a.project_id == project_id));
        assert!(out.apis.iter().any(|a| a.name == "创建订单"), "项目范围内应命中其接口");

        // 目录按路径匹配：范围内搜“登录”应命中目录及其祖先链
        let out = global_search(&conn, "登录", None, Some(project_id)).unwrap();
        assert!(out.folders.iter().any(|f| f.id == login_folder), "应命中登录目录");
        assert!(out.apis.iter().any(|a| a.name == "用户登录"));

        let out = global_search(&conn, "订单", None, Some(999_999)).unwrap();
        assert!(out.projects.is_empty() && out.folders.is_empty() && out.apis.is_empty());

        // 空关键字时 api_summaries 仍按范围枚举
        let all = api_summaries(&conn, None).unwrap();
        let scoped = api_summaries(&conn, Some(project_id)).unwrap();
        assert_eq!(scoped.len(), all.len(), "种子库只有一个真实项目");
        assert!(scoped.iter().any(|a| a.folder_path == "用户中心 / 登录"));
        assert!(all.windows(2).all(|w| w[0].project_name.len() >= w[1].project_name.len() || w[0].project_name == w[1].project_name));
    }

    #[test]
    fn truncates_each_group_and_reports_totals() {
        let (conn, project_id, _, _, _) = setup();
        let now = "2027-01-01T00:00:00Z";
        for i in 0..70 {
            let spec = serde_json::json!({ "method": "GET", "url": format!("https://api.example.com/bulk/{i}") }).to_string();
            conn.execute(
                "INSERT INTO apis (project_id, folder_id, name, description, status, sort_order, spec, created_at, updated_at) \
                 VALUES (?1, 0, ?2, '', 'developing', 0, ?3, ?4, ?4)",
                rusqlite::params![project_id, format!("批量接口 {i:02}"), spec, now],
            )
            .unwrap();
        }
        let out = global_search(&conn, "批量接口", None, None).unwrap();
        assert_eq!(out.apis.len(), MAX_APIS);
        assert_eq!(out.totals.apis, 70);
    }

    #[test]
    fn ranks_name_prefix_and_exact_matches_before_others() {
        let (conn, project_id, _, _, _) = setup();
        let now = "2027-01-01T00:00:00Z";
        let add = |name: &str, url: &str| {
            let spec = serde_json::json!({ "method": "GET", "url": url }).to_string();
            conn.execute(
                "INSERT INTO apis (project_id, folder_id, name, description, status, sort_order, spec, created_at, updated_at) \
                 VALUES (?1, 0, ?2, '', 'developing', 0, ?3, ?4, ?4)",
                rusqlite::params![project_id, name, spec, now],
            )
            .unwrap();
        };
        add("查询支付记录", "https://api.example.com/a");
        add("支付", "https://api.example.com/b");
        add("支付网关记录", "https://api.example.com/c");
        add("账单", "https://api.example.com/v1/支付/notify");
        let out = global_search(&conn, "支付", None, None).unwrap();
        let names: Vec<&str> = out.apis.iter().map(|a| a.name.as_str()).collect();
        let exact = names.iter().position(|n| *n == "支付").expect("名称完全相等命中");
        let prefix = names.iter().position(|n| *n == "支付网关记录").expect("名称前缀命中");
        let contains = names.iter().position(|n| *n == "查询支付记录").expect("名称包含命中");
        let url_only = names.iter().position(|n| *n == "账单").expect("仅 URL 命中");
        assert_eq!(exact, 0, "名称完全相等排最前: {names:?}");
        assert!(exact < prefix && prefix <= contains && contains < url_only, "排序应为 完全相等 < 前缀 < 包含 < 仅URL: {names:?}");
    }
}
