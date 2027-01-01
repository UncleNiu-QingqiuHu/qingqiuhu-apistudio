//! db 层集成测试。

use rusqlite::{params, Connection};
use crate::model::*;
use super::util::*;
use super::*;

#[cfg(test)]
mod cases {
    use super::*;

    /// 每个测试进程只执行一次：把数据根（含写锁目录）指到本进程专属的临时目录，
    /// 与真实数据目录及其它并发测试进程隔离，杜绝锁文件层面的互相干扰。
    fn ensure_isolated_data_root() {
        use std::sync::Once;
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            let root = std::env::temp_dir().join(format!("apistudio-test-data-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&root);
            crate::runtime::set_data_root_for_tests(&root);
        });
    }

    #[test]
    fn init_seeds_example_apis_rules_and_env_vars() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("seed.db");
        let conn = init(&path).unwrap();

        let projects = list_projects(&conn).unwrap();
        assert_eq!(projects.len(), 1);
        let project_id = projects[0].id;

        let folders = list_folders(&conn, project_id).unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "示例接口");

        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 6);
        assert!(apis.iter().all(|a| a.folder_id == folders[0].id));
        let (ex_pid, ex_folder) = examples_folder_info(&conn).unwrap().expect("新建库应登记置顶示例目录");
        assert_eq!((ex_pid, ex_folder), (project_id, folders[0].id));
        assert!(apis.iter().all(|a| a.spec.url.starts_with("{{baseUrl}}/api/")));
        assert!(apis.iter().any(|a| a.name == "用户列表" && a.spec.method == "GET" && !a.spec.assertions.is_empty()));
        assert!(apis.iter().any(|a| a.name == "创建用户" && a.spec.method == "POST" && a.spec.body_type == "json"));
        assert!(apis.iter().any(|a| a.name == "当前登录用户" && a.spec.headers.iter().any(|h| h.key == "Authorization")));

        let rules = list_mock_rules(&conn, project_id).unwrap();
        assert_eq!(rules.len(), 6);
        assert!(rules.iter().all(|r| r.enabled && r.project_id == project_id));

        let envs = list_environments(&conn).unwrap();
        assert_eq!(envs.len(), 1);
        let vars = &envs[0].vars;
        assert!(vars.iter().any(|v| v.key == "baseUrl" && v.value == "http://127.0.0.1:3658"));
        assert!(vars.iter().any(|v| v.key == "token" && !v.value.is_empty()));
    }

    #[test]
    fn reopen_does_not_seed_examples_again_after_user_deletes_them() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("seed.db");
        let conn = init(&path).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        for api in list_apis(&conn, project_id).unwrap() {
            delete_api(&conn, api.id).unwrap();
        }
        for rule in list_mock_rules(&conn, project_id).unwrap() {
            delete_mock_rule(&conn, rule.id).unwrap();
        }
        for folder in list_folders(&conn, project_id).unwrap() {
            delete_folder(&conn, folder.id).unwrap();
        }
        drop(conn);

        let conn = init(&path).unwrap();
        assert_eq!(list_projects(&conn).unwrap().len(), 1);
        assert!(list_apis(&conn, project_id).unwrap().is_empty());
        assert!(list_mock_rules(&conn, project_id).unwrap().is_empty());
        assert!(list_folders(&conn, project_id).unwrap().is_empty());
    }

    #[tokio::test]
    async fn seeded_examples_pass_against_builtin_mock_after_port_change() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let core = crate::runtime::Core::open(&dir.path().join("e2e.db")).unwrap();

        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        // 只改设置里的 Mock 端口，环境变量 baseUrl 由 update_settings 自动联动到新端口
        let settings = core.update_settings(|s| s.mock_port = port).unwrap();
        core.mock.start(port).unwrap();

        let env = list_environments(&core.db.lock().unwrap()).unwrap().remove(0);
        let base_url = env.vars.iter().find(|v| v.key == "baseUrl").unwrap().value.clone();
        assert_eq!(base_url, format!("http://127.0.0.1:{port}"));

        let engine = core.engine().unwrap();
        let project_id = list_projects(&core.db.lock().unwrap()).unwrap()[0].id;
        let apis = list_apis(&core.db.lock().unwrap(), project_id).unwrap();
        assert_eq!(apis.len(), 6);
        for api in &apis {
            let case = TestCase {
                id: 1,
                project_id,
                name: api.name.clone(),
                api_id: api.id,
                env_id: env.id,
                ..Default::default()
            };
            let result = crate::runner::run_test_case(&core.db, &engine, &settings, &case).await;
            assert!(
                result.passed,
                "示例接口「{}」未通过：status={} error={:?} results={:?}",
                api.name, result.status, result.error, result.results
            );
            assert!(!result.results.is_empty(), "示例接口「{}」应带有断言", api.name);
        }
        core.mock.stop().unwrap();
    }

    #[test]
    fn replace_local_port_matches_only_exact_local_port() {
        assert_eq!(replace_local_port("http://127.0.0.1:3658", 3658, 4100).as_deref(), Some("http://127.0.0.1:4100"));
        assert_eq!(
            replace_local_port("http://localhost:3658/api/users?page=1", 3658, 4100).as_deref(),
            Some("http://localhost:4100/api/users?page=1")
        );
        assert_eq!(replace_local_port("https://127.0.0.1:3658#frag", 3658, 4100).as_deref(), Some("https://127.0.0.1:4100#frag"));
        // 端口前缀误伤与外部地址都不应被改写
        assert_eq!(replace_local_port("http://127.0.0.1:36580", 3658, 4100), None);
        assert_eq!(replace_local_port("http://127.0.0.1:3658x", 3658, 4100), None);
        assert_eq!(replace_local_port("https://api.example.com:3658", 3658, 4100), None);
        assert_eq!(replace_local_port("{{baseUrl}}/api/users", 3658, 4100), None);
    }

    #[test]
    fn retarget_mock_port_updates_env_vars_only_when_port_matches() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("retarget.db")).unwrap();
        let mut env = list_environments(&conn).unwrap().remove(0);
        env.vars.push(KeyValue::new("other", "http://127.0.0.1:36580"));
        env.vars.push(KeyValue::new("remote", "https://api.example.com:3658"));
        save_environment(&conn, &env).unwrap();

        let changed = retarget_mock_port(&conn, 3658, 4100).unwrap();
        assert_eq!(changed, 1);
        let after = list_environments(&conn).unwrap().remove(0);
        let get = |key: &str| after.vars.iter().find(|v| v.key == key).unwrap().value.clone();
        assert_eq!(get("baseUrl"), "http://127.0.0.1:4100");
        assert_eq!(get("token"), "demo-token");
        assert_eq!(get("other"), "http://127.0.0.1:36580");
        assert_eq!(get("remote"), "https://api.example.com:3658");

        // 再次改成同端口不做任何事
        assert_eq!(retarget_mock_port(&conn, 4100, 4100).unwrap(), 0);
    }

    #[test]
    fn deleted_api_goes_to_trash_and_can_be_restored() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 6);
        let target = apis[0].clone();
        let folder_id = target.folder_id;
        let uid_before = entity_uid(&conn, "api", target.id).unwrap().unwrap();

        delete_api(&conn, target.id).unwrap();
        assert_eq!(list_apis(&conn, project_id).unwrap().len(), 5);
        assert!(get_api(&conn, target.id).unwrap().is_none());
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].name, target.name);
        assert_eq!(trash[0].folder_name, "示例接口");
        assert!(trash[0].remaining_days >= 89 && trash[0].remaining_days <= 90, "remaining={}", trash[0].remaining_days);

        let (pid, name) = restore_api(&conn, trash[0].id).unwrap().unwrap();
        assert_eq!(pid, project_id);
        assert_eq!(name, target.name);
        assert!(list_trash(&conn, project_id).unwrap().is_empty());
        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 6);
        let back = apis.iter().find(|a| a.name == target.name).unwrap();
        assert_eq!(back.folder_id, folder_id);
        assert_eq!(entity_uid(&conn, "api", back.id).unwrap().unwrap(), uid_before, "恢复沿用原 uid");
    }

    #[test]
    fn folder_deletion_moves_apis_to_trash_and_restore_falls_back_to_root() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash2.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let folder = list_folders(&conn, project_id).unwrap().remove(0);
        let before = list_apis(&conn, project_id).unwrap().len();
        delete_folder(&conn, folder.id).unwrap();
        assert!(list_apis(&conn, project_id).unwrap().is_empty());
        assert!(list_folders(&conn, project_id).unwrap().is_empty());
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), before);
        assert!(trash.iter().all(|t| t.folder_name == "示例接口"));

        let (_, restored_name) = restore_api(&conn, trash[0].id).unwrap().unwrap();
        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 1);
        assert_eq!(apis[0].name, restored_name);
        assert_eq!(apis[0].folder_id, 0, "原目录已删除时应挂回项目根目录");
    }

    #[test]
    fn purge_empty_and_expired_trash() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash3.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let apis = list_apis(&conn, project_id).unwrap();
        let (a, b, c) = (apis[0].id, apis[1].id, apis[2].id);
        delete_api(&conn, a).unwrap();
        delete_api(&conn, b).unwrap();
        let trash = list_trash(&conn, project_id).unwrap();
        let a_trash = trash.iter().find(|t| t.name == apis[0].name).unwrap().id;
        let old = (chrono::Local::now() - chrono::Duration::days(91)).format("%Y-%m-%d %H:%M:%S").to_string();
        conn.execute("UPDATE trash_items SET deleted_at = ?1 WHERE id = ?2", params![old, a_trash]).unwrap();
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].name, apis[1].name);
        assert!(get_api(&conn, a).unwrap().is_none());

        purge_api(&conn, trash[0].id).unwrap();
        assert!(list_trash(&conn, project_id).unwrap().is_empty());

        delete_api(&conn, c).unwrap();
        assert_eq!(empty_trash(&conn, project_id).unwrap(), 1);
        assert!(list_trash(&conn, project_id).unwrap().is_empty());
        assert_eq!(list_apis(&conn, project_id).unwrap().len(), 3);
    }

    #[test]
    fn purge_expired_trash_clears_test_case_references() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash4.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let api = list_apis(&conn, project_id).unwrap().remove(0);
        let case = save_test_case(
            &conn,
            &TestCase { project_id, name: "引用用例".into(), api_id: api.id, ..Default::default() },
        )
        .unwrap();
        delete_api(&conn, api.id).unwrap();
        // 进入回收站期间用例引用保留，恢复后仍可用
        let after_del = list_test_cases(&conn, project_id).unwrap();
        assert_eq!(after_del.iter().find(|c| c.id == case.id).unwrap().api_id, api.id);
        let old = (chrono::Local::now() - chrono::Duration::days(120)).format("%Y-%m-%d %H:%M:%S").to_string();
        conn.execute("UPDATE trash_items SET deleted_at = ?1 WHERE api_local_id = ?2", params![old, api.id]).unwrap();
        assert_eq!(purge_expired_trash(&conn, TRASH_RETENTION_DAYS).unwrap(), 1);
        let after_purge = list_test_cases(&conn, project_id).unwrap();
        assert_eq!(after_purge.iter().find(|c| c.id == case.id).unwrap().api_id, 0);
    }

    #[test]
    fn old_schema_database_is_discarded_and_rebuilt() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v3.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE projects (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE apis (id INTEGER PRIMARY KEY AUTOINCREMENT, project_id INTEGER NOT NULL, name TEXT NOT NULL, spec TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 INSERT INTO projects (name, description, created_at, updated_at) VALUES ('老项目', '', '2026-01-01 00:00:00', '2026-01-01 00:00:00');
                 INSERT INTO apis (project_id, name, spec, created_at, updated_at) VALUES (1, '旧接口', '{\"method\":\"GET\",\"url\":\"https://example.com\"}', '2026-01-01 00:00:00', '2026-01-01 00:00:00');
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        }
        // 无历史用户：结构版本不一致的旧库直接弃用，按新 schema 重建并种入默认数据
        let conn = init(&path).unwrap();
        let ver: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(ver, SCHEMA_VERSION);
        let projects = list_projects(&conn).unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, DEFAULT_PROJECT_NAME);
        assert!(list_apis(&conn, projects[0].id).unwrap().iter().all(|a| a.name != "旧接口"));
        let ws = crate::store::list_workspace_infos(&conn).unwrap();
        assert_eq!(ws.len(), 1);
        assert!(std::path::Path::new(&ws[0].path).join("projects").is_dir());
    }

    #[test]
    fn api_status_persists_and_defaults() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("status.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let base = ApiDoc { project_id, name: "状态接口".into(), ..Default::default() };
        // 未指定状态时落库为开发中
        let created = save_api(&conn, &base).unwrap();
        assert_eq!(created.status, API_STATUS_DEFAULT);
        assert_eq!(get_api(&conn, created.id).unwrap().unwrap().status, API_STATUS_DEFAULT);
        // 修改状态后重新读取保持一致
        let mut updated = created.clone();
        updated.status = "done".into();
        save_api(&conn, &updated).unwrap();
        assert_eq!(get_api(&conn, created.id).unwrap().unwrap().status, "done");
        // 清空状态回退为开发中
        updated.status = "  ".into();
        save_api(&conn, &updated).unwrap();
        assert_eq!(get_api(&conn, created.id).unwrap().unwrap().status, API_STATUS_DEFAULT);
    }

    #[test]
    fn move_folder_moves_subtree_and_apis_across_projects() {
        ensure_isolated_data_root();
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("move.db")).unwrap();
        let p1 = {
            let saved = save_project(&conn, &Project { name: "源项目".into(), ..Default::default() }).unwrap();
            saved.id
        };
        let p2 = save_project(&conn, &Project { name: "目标项目".into(), ..Default::default() }).unwrap().id;
        let root = save_folder(&conn, &Folder { project_id: p1, parent_id: 0, name: "待移动".into(), ..Default::default() }).unwrap();
        let child = save_folder(&conn, &Folder { project_id: p1, parent_id: root.id, name: "子目录".into(), ..Default::default() }).unwrap();
        let target = save_folder(&conn, &Folder { project_id: p2, parent_id: 0, name: "目标目录".into(), ..Default::default() }).unwrap();
        let api_a = save_api(&conn, &ApiDoc { project_id: p1, folder_id: root.id, name: "根接口".into(), ..Default::default() }).unwrap();
        let api_b = save_api(&conn, &ApiDoc { project_id: p1, folder_id: child.id, name: "子接口".into(), ..Default::default() }).unwrap();
        // 子树收集应包含目录自身与子目录
        let mut ids = folder_subtree_ids(&conn, root.id).unwrap();
        ids.sort();
        let mut expect = vec![root.id, child.id];
        expect.sort();
        assert_eq!(ids, expect);
        // 跨项目移动到目标目录下
        move_folder(&conn, root.id, p2, target.id).unwrap();
        let moved_root = get_folder(&conn, root.id).unwrap().unwrap();
        let moved_child = get_folder(&conn, child.id).unwrap().unwrap();
        assert_eq!((moved_root.project_id, moved_root.parent_id), (p2, target.id));
        assert_eq!((moved_child.project_id, moved_child.parent_id), (p2, root.id));
        assert_eq!(get_api(&conn, api_a.id).unwrap().unwrap().project_id, p2);
        assert_eq!(get_api(&conn, api_b.id).unwrap().unwrap().project_id, p2);
        assert!(list_folders(&conn, p1).unwrap().is_empty());
        assert!(list_apis(&conn, p1).unwrap().is_empty());
        // 同项目内换父目录：挂到项目根目录
        move_folder(&conn, root.id, p2, 0).unwrap();
        assert_eq!(get_folder(&conn, root.id).unwrap().unwrap().parent_id, 0);
        assert_eq!(get_folder(&conn, child.id).unwrap().unwrap().parent_id, root.id);
    }

}
