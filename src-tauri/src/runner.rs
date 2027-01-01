//! 自动化测试（用例/测试集）与流程测试的执行器。
//! 注意：数据库连接由 std::sync::Mutex 保护，所有加锁都必须发生在 await 之外。

use std::sync::{Arc, Mutex};
use std::time::Instant;

use rusqlite::Connection;

use crate::assert::extract_value;
use crate::db;
use crate::http::{self, EngineVars, HttpEngine, truncate_chars};
use crate::inherit;
use crate::model::*;

use futures_util::StreamExt;

pub type SharedDb = Arc<Mutex<Connection>>;

fn with_db<T>(db: &SharedDb, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    f(&conn)
}

pub fn apply_vars(base: &mut Vec<KeyValue>, updates: &[KeyValue], removals: &[String]) {
    for u in updates {
        if let Some(existing) = base.iter_mut().find(|k| k.key == u.key) {
            existing.value = u.value.clone();
            existing.enabled = true;
        } else {
            base.push(u.clone());
        }
    }
    if !removals.is_empty() {
        base.retain(|k| !removals.contains(&k.key));
    }
}

/// 解析出具体环境：env_id 为 0 时取设置里的激活环境，再退回第一个环境；没有任何环境时创建一个默认环境。
pub fn resolve_env(conn: &Connection, settings: &AppSettings, env_id: i64) -> Result<Environment, String> {
    let target = if env_id != 0 { env_id } else { db::resolve_active_env_for_project(conn, settings.last_project_id) };
    if target != 0 {
        if let Some(env) = db::get_environment(conn, target).map_err(|e| e.to_string())? {
            return Ok(env);
        }
    }
    let envs = db::list_environments(conn).map_err(|e| e.to_string())?;
    if let Some(first) = envs.into_iter().next() {
        return Ok(first);
    }
    db::save_environment(conn, &Environment { name: DEFAULT_ENV_NAME.to_string(), ..Default::default() }).map_err(|e| e.to_string())
}

/// 把脚本写入的变量（环境变量、全局变量）持久化。
pub fn persist_outcome(conn: &Connection, settings: &AppSettings, env_id: i64, out: &ExecuteOutcome) -> Result<(), String> {
    if !out.env_updates.is_empty() || !out.env_removals.is_empty() {
        let mut env = resolve_env(conn, settings, env_id)?;
        apply_vars(&mut env.vars, &out.env_updates, &out.env_removals);
        db::save_environment(conn, &env).map_err(|e| e.to_string())?;
    }
    if !out.global_updates.is_empty() || !out.global_removals.is_empty() {
        let mut globals = settings.global_vars.clone();
        apply_vars(&mut globals, &out.global_updates, &out.global_removals);
        let mut next = settings.clone();
        next.global_vars = globals;
        db::save_settings(conn, &next).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 执行单个测试用例。
pub async fn run_test_case(db: &SharedDb, engine: &HttpEngine, settings: &AppSettings, case: &TestCase) -> TestCaseResult {
    let mut result = TestCaseResult {
        case_id: case.id,
        name: case.name.clone(),
        api_id: case.api_id,
        ..Default::default()
    };

    let resolved = with_db(db, |conn| {
        let api = db::get_api(conn, case.api_id).map_err(|e| e.to_string())?;
        let Some(api) = api else {
            return Ok(None);
        };
        let env = resolve_env(conn, settings, case.env_id)?;
        // 接口实际发送时合并项目 / 目录统一参数（接口自身 > 就近目录 > 项目）
        let effective = inherit::effective_spec(conn, api.project_id, api.folder_id, &api.spec);
        Ok(Some((api, env, effective)))
    });

    let (api, env, effective) = match resolved {
        Ok(Some(triple)) => triple,
        Ok(None) => {
            result.error = Some("关联的接口不存在（可能已被删除）".into());
            return result;
        }
        Err(e) => {
            result.error = Some(e);
            return result;
        }
    };

    result.api_name = api.name.clone();
    result.method = api.spec.method.clone();
    result.url = api.spec.url.clone();

    let mut spec = effective;
    if case.assertions.iter().any(|a| a.enabled) {
        spec.assertions = case.assertions.clone();
    }

    let outcome = match http::execute_scoped(
        engine,
        &spec,
        EngineVars { global_vars: &settings.global_vars, env_vars: &env.vars, runtime_vars: &[] },
        Some(api.project_id),
    )
    .await
    {
        Ok(o) => o,
        Err(e) => {
            result.error = Some(e);
            return result;
        }
    };

    let _ = with_db(db, |conn| persist_outcome(conn, settings, env.id, &outcome));

    result.method = outcome.request.method.clone();
    result.url = outcome.request.url.clone();
    result.status = outcome.response.status as i64;
    result.duration_ms = outcome.response.duration_ms as i64;
    result.size_bytes = outcome.response.size_bytes as i64;
    result.results = outcome.tests.clone();
    result.error = outcome.script_error.clone();
    result.body_preview = truncate_chars(&outcome.response.body, 2000);
    result.passed = outcome.script_error.is_none() && outcome.tests.iter().all(|t| t.passed);
    result
}

/// 测试集用例的并发度：各自 persist_outcome 走 write_tx 独立事务，锁竞争由重试兜底；
/// 取值适中以避免对本机目标服务造成过量并发压力。
const SUITE_CONCURRENCY: usize = 6;

/// 执行整个测试集并返回报告。
pub async fn run_test_suite(db: &SharedDb, engine: &HttpEngine, settings: &AppSettings, suite_id: i64) -> Result<SuiteReport, String> {
    let (suite, env_name) = with_db(db, |conn| {
        let suite = db::get_test_suite(conn, suite_id).map_err(|e| e.to_string())?.ok_or_else(|| "测试集不存在".to_string())?;
        let env_name = resolve_env(conn, settings, 0).map(|e| e.name).unwrap_or_default();
        Ok((suite, env_name))
    })?;
    let started = Instant::now();
    let started_at = db::now();

    // 先串行完成全部取数（SQLite 单连接，锁必须不跨 await），再按固定并发执行用例
    let mut to_run: Vec<(usize, TestCase)> = Vec::new();
    let mut missing: Vec<(usize, i64)> = Vec::new();
    for (idx, case_id) in suite.case_ids.iter().enumerate() {
        let case = with_db(db, |conn| db::get_test_case(conn, *case_id).map_err(|e| e.to_string()))?;
        match case {
            Some(c) if c.enabled => to_run.push((idx, c)),
            Some(_) => {}
            None => missing.push((idx, *case_id)),
        }
    }

    let executed: Vec<(usize, TestCaseResult)> = futures_util::stream::iter(to_run)
        .map(|(idx, c)| async move { (idx, run_test_case(db, engine, settings, &c).await) })
        .buffered(SUITE_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;

    let mut slots: Vec<Option<TestCaseResult>> = (0..suite.case_ids.len()).map(|_| None).collect();
    for (idx, r) in executed {
        slots[idx] = Some(r);
    }
    for (idx, case_id) in missing {
        slots[idx] = Some(TestCaseResult { case_id, name: format!("用例 #{case_id}"), error: Some("用例不存在".into()), ..Default::default() });
    }
    let cases: Vec<TestCaseResult> = slots.into_iter().map(|s| s.expect("所有槽位均已填充")).collect();

    let total = cases.len();
    let passed = cases.iter().filter(|c| c.passed).count();
    Ok(SuiteReport {
        suite_id: suite.id,
        suite_name: suite.name.clone(),
        project_id: suite.project_id,
        env_name,
        total,
        passed,
        failed: total - passed,
        duration_ms: started.elapsed().as_millis() as i64,
        started_at,
        cases,
    })
}

/// 执行流程测试：按步骤顺序发起请求、提取变量供后续步骤使用、逐步骤断言。
pub async fn run_flow(db: &SharedDb, engine: &HttpEngine, settings: &AppSettings, flow_id: i64) -> Result<FlowReport, String> {
    let (flow, env) = with_db(db, |conn| {
        let flow = db::get_flow(conn, flow_id).map_err(|e| e.to_string())?.ok_or_else(|| "流程不存在".to_string())?;
        let env = resolve_env(conn, settings, 0)?;
        Ok((flow, env))
    })?;
    let started = Instant::now();
    let started_at = db::now();
    let env_name = env.name.clone();
    let mut env_vars = env.vars.clone();
    let mut runtime_vars: Vec<KeyValue> = Vec::new();
    let mut step_results: Vec<FlowStepResult> = Vec::new();

    for step in flow.steps.iter().filter(|s| s.enabled) {
        let mut sr = FlowStepResult {
            step_id: step.id.clone(),
            name: if step.name.trim().is_empty() { format!("步骤 {}", step.api_id) } else { step.name.clone() },
            api_id: step.api_id,
            ..Default::default()
        };
        let loaded = with_db(db, |conn| {
            let api = db::get_api(conn, step.api_id).map_err(|e| e.to_string())?;
            Ok(api.map(|api| {
                let effective = inherit::effective_spec(conn, api.project_id, api.folder_id, &api.spec);
                (api, effective)
            }))
        })?;
        let Some((api, effective)) = loaded else {
            sr.error = Some("步骤关联的接口不存在（可能已被删除）".into());
            sr.results.push(TestResult { name: "接口存在".into(), passed: false, message: sr.error.clone().unwrap_or_default(), expected: None, actual: None });
            step_results.push(sr);
            continue;
        };
        sr.api_name = api.name.clone();
        let mut spec = effective;
        if step.assertions.iter().any(|a| a.enabled) {
            spec.assertions = step.assertions.clone();
        }
        sr.method = spec.method.clone();
        sr.url = spec.url.clone();

        let outcome = match http::execute_scoped(
            engine,
            &spec,
            EngineVars { global_vars: &settings.global_vars, env_vars: &env_vars, runtime_vars: &runtime_vars },
            Some(api.project_id),
        )
        .await
        {
            Ok(o) => o,
            Err(e) => {
                sr.error = Some(e);
                step_results.push(sr);
                continue;
            }
        };

        sr.method = outcome.request.method.clone();
        sr.url = outcome.request.url.clone();
        sr.status = outcome.response.status as i64;
        sr.duration_ms = outcome.response.duration_ms as i64;
        sr.results = outcome.tests.clone();
        sr.error = outcome.script_error.clone();
        sr.body_preview = truncate_chars(&outcome.response.body, 2000);

        // 提取变量供后续步骤使用
        for rule in &step.extract {
            if rule.var_name.trim().is_empty() {
                continue;
            }
            match extract_value(&rule.source, &rule.expression, &outcome.response) {
                Ok(v) => {
                    let name = rule.var_name.trim().to_string();
                    if let Some(existing) = runtime_vars.iter_mut().find(|k| k.key == name) {
                        existing.value = v.clone();
                    } else {
                        runtime_vars.push(KeyValue::new(name.as_str(), v.as_str()));
                    }
                    sr.extracted.push(KeyValue::new(name, v));
                }
                Err(e) => {
                    sr.results.push(TestResult {
                        name: format!("提取变量 {}", rule.var_name),
                        passed: false,
                        message: e,
                        expected: Some(rule.expression.clone()),
                        actual: None,
                    });
                }
            }
        }

        // 脚本写入的环境变量对后续步骤立即生效，并持久化
        apply_vars(&mut env_vars, &outcome.env_updates, &outcome.env_removals);
        let _ = with_db(db, |conn| persist_outcome(conn, settings, env.id, &outcome));

        sr.passed = outcome.script_error.is_none() && sr.results.iter().all(|t| t.passed);
        step_results.push(sr);
    }

    let total = step_results.len();
    let passed = step_results.iter().filter(|s| s.passed).count();
    Ok(FlowReport {
        flow_id: flow.id,
        flow_name: flow.name.clone(),
        project_id: flow.project_id,
        env_name,
        total,
        passed,
        failed: total - passed,
        duration_ms: started.elapsed().as_millis() as i64,
        started_at,
        steps: step_results,
    })
}
