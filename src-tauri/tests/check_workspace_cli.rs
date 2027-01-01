//! `apistudio-mcp --check-workspace` 只读校验入口的集成测试。
#![cfg(not(target_os = "none"))]

use std::fs;
use std::process::Command;

fn run_check(dir: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_apistudio-mcp"))
        .arg("--check-workspace")
        .arg(dir)
        .output()
        .expect("启动 apistudio-mcp 失败")
}

fn write_workspace(dir: &std::path::Path, broken_ref: bool) {
    fs::create_dir_all(dir.join("projects/订单中心/apis")).unwrap();
    fs::create_dir_all(dir.join("projects/订单中心/tests/cases")).unwrap();
    fs::write(dir.join("apistudio.workspace.json"), r#"{"format_version":1,"name":"测试工作区"}"#).unwrap();
    fs::write(
        dir.join("projects/订单中心/project.json"),
        r#"{"uid":"p1","name":"订单中心","description":"","shared":{"headers":[],"query":[],"cookies":[],"auth":{"auth_type":"none"}}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("projects/订单中心/apis/登录.json"),
        r#"{"uid":"a1","name":"登录","description":"","status":"developing","sort_order":0,"method":"POST","url":"https://example.test/login"}"#,
    )
    .unwrap();
    if broken_ref {
        fs::write(
            dir.join("projects/订单中心/tests/cases/用例.json"),
            r#"{"uid":"c1","name":"用例","api_uid":"missing-api-uid","env_uid":"","assertions":[],"enabled":true}"#,
        )
        .unwrap();
        fs::write(dir.join("projects/订单中心/apis/坏文件.json"), "{ broken json").unwrap();
    }
}

#[test]
fn check_workspace_reports_dangling_refs_and_invalid_files() {
    let dir = tempfile::tempdir().unwrap();
    write_workspace(dir.path(), true);
    let out = run_check(dir.path());
    assert!(!out.status.success(), "存在悬空引用时应返回非零退出码");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("悬空引用"), "应输出悬空引用: {stdout}");
    assert!(stdout.contains("非法文件"), "应输出非法文件: {stdout}");
}

#[test]
fn check_workspace_passes_on_clean_workspace() {
    let dir = tempfile::tempdir().unwrap();
    write_workspace(dir.path(), false);
    let out = run_check(dir.path());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "干净工作区应校验通过: {stdout}");
    assert!(stdout.contains("校验通过"), "{stdout}");
}

#[test]
fn check_workspace_missing_meta_points_to_not_a_workspace() {
    // 空目录（无 apistudio.workspace.json）此前被误报为「格式版本高于支持版本」，误导排查方向；
    // 现按三态区分：缺失 → 与 --list 相同的「不是 ApiStudio 工作区」提示并退出 2。
    let dir = tempfile::tempdir().unwrap();
    let out = run_check(dir.path());
    assert_eq!(out.status.code(), Some(2), "非工作区目录应退出 2");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("不是 ApiStudio 工作区"), "{stdout}");
    assert!(!stdout.contains("版本"), "缺失场景不应再指向版本问题: {stdout}");
}
