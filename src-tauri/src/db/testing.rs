//! 自动化测试用例与测试集 CRUD。

use rusqlite::{params, Connection, Result};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 自动化测试
// ---------------------------------------------------------------------------

pub fn list_test_cases(conn: &Connection, project_id: i64) -> Result<Vec<TestCase>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, api_id, env_id, assertions, enabled, created_at, updated_at
         FROM test_cases WHERE project_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![project_id], |row| {
        let raw: String = row.get(5)?;
        Ok(TestCase {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            api_id: row.get(3)?,
            env_id: row.get(4)?,
            assertions: from_json(&raw),
            enabled: row.get::<_, i64>(6)? != 0,
            created_at: row.get(7)?,
            updated_at: row.get(8)?,
        })
    })?;
    rows.collect()
}

pub fn save_test_case(conn: &Connection, c: &TestCase) -> Result<TestCase> {
    if c.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_CASE, c.id).map_err(plain_err)?;
    }
    let t = now();
    let mut saved = c.clone();
    saved.name = if c.name.trim().is_empty() { "未命名用例".to_string() } else { c.name.trim().to_string() };
    saved.updated_at = t.clone();
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    if c.id == 0 {
        conn.execute(
            "INSERT INTO test_cases (project_id, name, api_id, env_id, assertions, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![saved.project_id, saved.name, saved.api_id, saved.env_id, to_json(&saved.assertions), saved.enabled as i64, t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        if let Some(old) = get_test_case(conn, c.id)? {
            saved.created_at = old.created_at;
        }
        conn.execute(
            "UPDATE test_cases SET name = ?1, api_id = ?2, env_id = ?3, assertions = ?4, enabled = ?5, updated_at = ?6 WHERE id = ?7",
            params![saved.name, saved.api_id, saved.env_id, to_json(&saved.assertions), saved.enabled as i64, saved.updated_at, c.id],
        )?;
    }
    crate::store::sync_test_case(conn, &saved);
    Ok(saved)
}

pub fn get_test_case(conn: &Connection, id: i64) -> Result<Option<TestCase>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, api_id, env_id, assertions, enabled, created_at, updated_at FROM test_cases WHERE id = ?1",
    )?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(5)?;
            Ok(Some(TestCase {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                api_id: row.get(3)?,
                env_id: row.get(4)?,
                assertions: from_json(&raw),
                enabled: row.get::<_, i64>(6)? != 0,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            }))
        }
        None => Ok(None),
    }
}

pub fn delete_test_case(conn: &Connection, id: i64) -> Result<()> {
    // 同步清理用例集中对它的引用（用例集文件随之重写）
    let suites = list_test_suites(conn, 0)?;
    for mut s in suites {
        let before = s.case_ids.len();
        s.case_ids.retain(|x| *x != id);
        if s.case_ids.len() != before {
            let _ = save_test_suite(conn, &s);
        }
    }
    wrap_store(crate::store::delete_test_case(conn, id))
}

pub fn list_test_suites(conn: &Connection, project_id: i64) -> Result<Vec<TestSuite>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, case_ids, created_at, updated_at FROM test_suites
         WHERE (?1 = 0 OR project_id = ?1) ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![project_id], |row| {
        let raw: String = row.get(3)?;
        Ok(TestSuite {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            case_ids: from_json(&raw),
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
        })
    })?;
    rows.collect()
}

pub fn save_test_suite(conn: &Connection, s: &TestSuite) -> Result<TestSuite> {
    if s.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_SUITE, s.id).map_err(plain_err)?;
    }
    let t = now();
    let mut saved = s.clone();
    saved.name = if s.name.trim().is_empty() { "未命名测试集".to_string() } else { s.name.trim().to_string() };
    saved.updated_at = t.clone();
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    if s.id == 0 {
        conn.execute(
            "INSERT INTO test_suites (project_id, name, case_ids, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![saved.project_id, saved.name, to_json(&saved.case_ids), t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        if let Some(old) = get_test_suite(conn, s.id)? {
            saved.created_at = old.created_at;
        }
        conn.execute(
            "UPDATE test_suites SET name = ?1, case_ids = ?2, updated_at = ?3 WHERE id = ?4",
            params![saved.name, to_json(&saved.case_ids), saved.updated_at, s.id],
        )?;
    }
    crate::store::sync_test_suite(conn, &saved);
    Ok(saved)
}

pub fn get_test_suite(conn: &Connection, id: i64) -> Result<Option<TestSuite>> {
    let mut stmt = conn.prepare("SELECT id, project_id, name, case_ids, created_at, updated_at FROM test_suites WHERE id = ?1")?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(3)?;
            Ok(Some(TestSuite {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                case_ids: from_json(&raw),
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            }))
        }
        None => Ok(None),
    }
}

pub fn delete_test_suite(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_test_suite(conn, id))
}
