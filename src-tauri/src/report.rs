//! 无界面执行器的报告器：console / json / junit / html。
//!
//! 出口一律经 `redact::scrub` 脱敏（R6，不可关闭）：认证五字段、secret 键值行与
//! URL 敏感查询参数全部掩码；报告不包含响应体，凭据值只进内存、永不落报告。

use std::path::Path;

use serde_json::Value;

use crate::headless::RunReport;
use crate::redact;

/// 值级脱敏：把输出文本中出现的任何密钥明文替换为统一掩码（R6 的最后一道兜底，
/// 覆盖断言消息、错误文案等结构化脱敏规则覆盖不到的自由文本）。
pub fn mask_text(text: &str, secret_values: &[String]) -> String {
    let mut out = text.to_string();
    for v in secret_values {
        if !v.is_empty() {
            out = out.replace(v.as_str(), redact::MASK);
        }
    }
    out
}

/// 输出全部选定的报告器；console 打到标准输出，文件类写入 out_dir 并打印落盘路径。
pub fn emit(report: &RunReport, reporters: &[crate::headless::ReporterKind], out_dir: &Path, quiet: bool, secret_values: &[String]) {
    for kind in reporters {
        match kind {
            crate::headless::ReporterKind::Console => print_console(report, quiet, secret_values),
            crate::headless::ReporterKind::Json => write_file_report(report, out_dir, "report.json", |r| {
                Ok(mask_text(&serde_json::to_string_pretty(r).map_err(|e| e.to_string())?, secret_values))
            }),
            crate::headless::ReporterKind::Junit => write_file_report(report, out_dir, "junit.xml", |r| {
                Ok(mask_text(&junit_xml(r)?, secret_values))
            }),
            crate::headless::ReporterKind::Html => write_file_report(report, out_dir, "report.html", |r| {
                Ok(mask_text(&html_report(r)?, secret_values))
            }),
        }
    }
}

fn scrubbed(report: &RunReport) -> Value {
    let mut v = serde_json::to_value(report).expect("RunReport 序列化不会失败");
    redact::scrub(&mut v);
    v
}

fn write_file_report(report: &RunReport, out_dir: &Path, file_name: &str, render: impl Fn(&RunReport) -> Result<String, String>) {
    let content = match render(report) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[apistudio] 生成报告 {file_name} 失败: {e}");
            return;
        }
    };
    let path = out_dir.join(file_name);
    match crate::workspace::atomic_write(&path, content.as_bytes()) {
        Ok(()) => println!("报告: {}", path.display()),
        Err(e) => eprintln!("[apistudio] 写入报告 {} 失败: {e}", path.display()),
    }
}

// ---------------------------------------------------------------------------
// console
// ---------------------------------------------------------------------------

fn pass_marker() -> &'static str {
    "\x1b[32m✓\x1b[0m"
}

fn fail_marker() -> &'static str {
    "\x1b[31m✗\x1b[0m"
}

fn failure_reasons(results: &[crate::model::TestResult]) -> Vec<String> {
    results.iter().filter(|t| !t.passed).map(|t| format!("{}: {}", t.name, t.message)).collect()
}

fn print_case_line(case: &crate::model::TestCaseResult, quiet: bool, secrets: &[String]) {
    let head = mask_text(&format!("{} {} — {} {}ms", case.name, case.method, case.url, case.duration_ms), secrets);
    if case.passed {
        if quiet {
            return;
        }
        println!("  {} {}", pass_marker(), head);
        return;
    }
    println!("  {} {}", fail_marker(), head);
    if let Some(e) = &case.error {
        println!("      {}", mask_text(&format!("执行错误: {e}"), secrets));
    }
    for reason in failure_reasons(&case.results) {
        println!("      {}", mask_text(&format!("断言失败: {reason}"), secrets));
    }
}

fn print_step_line(step: &crate::model::FlowStepResult, quiet: bool, secrets: &[String]) {
    let head = mask_text(&format!("{} {} — {} {}ms", step.name, step.method, step.url, step.duration_ms), secrets);
    if step.passed {
        if quiet {
            return;
        }
        println!("  {} {}", pass_marker(), head);
        return;
    }
    println!("  {} {}", fail_marker(), head);
    if let Some(e) = &step.error {
        println!("      {}", mask_text(&format!("执行错误: {e}"), secrets));
    }
    for reason in failure_reasons(&step.results) {
        println!("      {}", mask_text(&format!("断言失败: {reason}"), secrets));
    }
}

fn print_console(report: &RunReport, quiet: bool, secrets: &[String]) {
    let label = match report.kind.as_str() {
        "flow" => "流程",
        "case" => "用例",
        _ => "用例集",
    };
    println!("== {label}「{}」 ==", report.target_name);
    for case in &report.cases {
        print_case_line(case, quiet, secrets);
    }
    for step in &report.steps {
        print_step_line(step, quiet, secrets);
    }
    println!(
        "汇总: {} 通过 / {} 失败 / 共 {} — 耗时 {}ms — 环境: {}",
        report.passed,
        report.failed,
        report.total,
        report.duration_ms,
        if report.env_name.is_empty() { "-" } else { &report.env_name }
    );
}

// ---------------------------------------------------------------------------
// junit
// ---------------------------------------------------------------------------

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn testcase_xml(name: &str, classname: &str, duration_ms: i64, error: Option<&str>, failures: &[String]) -> String {
    let time = format!("{:.3}", duration_ms as f64 / 1000.0);
    // 注意：time 的闭合引号必须写进字符串内容；若依赖 r#"..."# 的终止引号，
    // 该引号会被 Rust 当作字符串边界吞掉，产物变成 time="0.195/> 的非法 XML
    let mut out = format!(r#"    <testcase name="{}" classname="{}" time="{}""#, xml_escape(name), xml_escape(classname), time);
    if error.is_none() && failures.is_empty() {
        out.push_str("/>\n");
        return out;
    }
    out.push_str(">\n");
    if let Some(e) = error {
        out.push_str(&format!(r#"      <error message="{}" type="execution">{}</error>"#, xml_escape(e), xml_escape(e)));
        out.push('\n');
    }
    for f in failures {
        out.push_str(&format!(r#"      <failure message="{}" type="assertion">{}</failure>"#, xml_escape(f), xml_escape(f)));
        out.push('\n');
    }
    out.push_str("    </testcase>\n");
    out
}

fn junit_xml(report: &RunReport) -> Result<String, String> {
    let value = scrubbed(report);
    let class = format!("apistudio.{}", report.kind);
    let mut body = String::new();
    let mut cases = 0usize;
    let mut failures = 0usize;
    let mut errors = 0usize;
    // 用例与步骤的取值以脱敏后的 JSON 为准，避免原文案中残留敏感值
    if let Some(Value::Array(items)) = value.get("cases") {
        for c in items {
            cases += 1;
            let asserts: Vec<String> = c["results"]
                .as_array()
                .map(|rs| {
                    rs.iter()
                        .filter(|t| t["passed"].as_bool() != Some(true))
                        .map(|t| format!("{}: {}", t["name"].as_str().unwrap_or(""), t["message"].as_str().unwrap_or("")))
                        .collect()
                })
                .unwrap_or_default();
            failures += asserts.len();
            if c["error"].is_string() {
                errors += 1;
            }
            body.push_str(&testcase_xml(
                c["name"].as_str().unwrap_or("unnamed"),
                &class,
                c["duration_ms"].as_i64().unwrap_or(0),
                c["error"].as_str(),
                &asserts,
            ));
        }
    }
    if let Some(Value::Array(items)) = value.get("steps") {
        for s in items {
            cases += 1;
            let asserts: Vec<String> = s["results"]
                .as_array()
                .map(|rs| {
                    rs.iter()
                        .filter(|t| t["passed"].as_bool() != Some(true))
                        .map(|t| format!("{}: {}", t["name"].as_str().unwrap_or(""), t["message"].as_str().unwrap_or("")))
                        .collect()
                })
                .unwrap_or_default();
            failures += asserts.len();
            if s["error"].is_string() {
                errors += 1;
            }
            body.push_str(&testcase_xml(
                s["name"].as_str().unwrap_or("unnamed"),
                &class,
                s["duration_ms"].as_i64().unwrap_or(0),
                s["error"].as_str(),
                &asserts,
            ));
        }
    }
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        r#"<testsuites tests="{cases}" failures="{failures}" errors="{errors}">
  <testsuite name="{}" tests="{cases}" failures="{failures}" errors="{errors}" time="{:.3}" timestamp="{}">
"#,
        xml_escape(&format!("{}「{}」", report.kind, report.target_name)),
        report.duration_ms as f64 / 1000.0,
        xml_escape(&report.started_at),
    ));
    out.push_str(&body);
    out.push_str("  </testsuite>\n</testsuites>\n");
    Ok(out)
}

// ---------------------------------------------------------------------------
// html（单文件、内嵌样式、无外部依赖）
// ---------------------------------------------------------------------------

fn html_rows(items: &[Value], kind_step: bool) -> String {
    let mut out = String::new();
    for it in items {
        let passed = it["passed"].as_bool().unwrap_or(false);
        let status = it["status"].as_i64().unwrap_or(0);
        let status_text = if status > 0 { format!("{status}") } else { "-".to_string() };
        let mut detail = String::new();
        if let Some(e) = it["error"].as_str() {
            detail.push_str(&format!("<div class=\"err\">执行错误: {}</div>", html_escape(e)));
        }
        for t in it["results"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            if t["passed"].as_bool() == Some(false) {
                detail.push_str(&format!(
                    "<div class=\"err\">断言失败 {} — 期望 {}，实际 {}：{}</div>",
                    html_escape(t["name"].as_str().unwrap_or("")),
                    html_escape(t["expected"].as_str().unwrap_or("")),
                    html_escape(t["actual"].as_str().unwrap_or("")),
                    html_escape(t["message"].as_str().unwrap_or(""))
                ));
            }
        }
        let extracted = if kind_step && it["extracted"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
            let names: Vec<&str> = it["extracted"].as_array().unwrap().iter().filter_map(|kv| kv["key"].as_str()).collect();
            format!("<div class=\"muted\">提取变量: {}</div>", html_escape(&names.join(", ")))
        } else {
            String::new()
        };
        out.push_str(&format!(
            "<tr class=\"{}\"><td>{}</td><td>{}</td><td>{}</td><td>{}ms</td><td>{}</td><td>{}{}</td></tr>\n",
            if passed { "pass" } else { "fail" },
            if passed { "通过" } else { "失败" },
            html_escape(it["name"].as_str().unwrap_or("")),
            html_escape(&format!("{} {}", it["method"].as_str().unwrap_or(""), it["url"].as_str().unwrap_or(""))),
            it["duration_ms"].as_i64().unwrap_or(0),
            status_text,
            detail,
            extracted
        ));
    }
    out
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn html_report(report: &RunReport) -> Result<String, String> {
    let value = scrubbed(report);
    let label = match report.kind.as_str() {
        "flow" => "流程",
        "case" => "用例",
        _ => "用例集",
    };
    let cases_html = html_rows(value["cases"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), false);
    let steps_html = html_rows(value["steps"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), true);    let badge = if report.failed == 0 {
        "<span class=\"ok\">全部通过</span>"
    } else {
        "<span class=\"bad\">存在失败</span>"
    };
    Ok(format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<title>ApiStudio 运行报告 — {label}「{name}」</title>
<style>
body {{ font-family: -apple-system, "Segoe UI", "Microsoft YaHei", sans-serif; margin: 24px; color: #1f2328; background: #fafbfc; }}
h1 {{ font-size: 20px; }} h2 {{ font-size: 16px; margin-top: 28px; }}
.meta, table {{ font-size: 13px; }}
.meta {{ color: #57606a; line-height: 1.7; }}
.ok {{ color: #0a7d32; font-weight: 600; }} .bad {{ color: #b3261e; font-weight: 600; }}
table {{ border-collapse: collapse; width: 100%; background: #fff; }}
th, td {{ border: 1px solid #d0d7de; padding: 6px 10px; text-align: left; vertical-align: top; }}
th {{ background: #f6f8fa; }}
tr.fail td {{ background: #fff5f4; }}
.err {{ color: #b3261e; white-space: pre-wrap; }}
.muted {{ color: #57606a; }}
</style>
</head>
<body>
<h1>{label}「{name}」 {badge}</h1>
<div class="meta">
工作区：{ws}<br>
Git：{branch} @ {commit}<br>
环境：{env}<br>
开始：{started} — 结束：{finished} — 耗时：{duration}ms<br>
汇总：{passed} 通过 / {failed} 失败 / 共 {total}
</div>
{sections}
</body>
</html>
"#,
        label = label,
        name = html_escape(&report.target_name),
        badge = badge,
        ws = html_escape(&report.workspace),
        branch = html_escape(&report.git_branch),
        commit = html_escape(&report.git_commit),
        env = html_escape(&report.env_name),
        started = html_escape(&report.started_at),
        finished = html_escape(&report.finished_at),
        duration = report.duration_ms,
        passed = report.passed,
        failed = report.failed,
        total = report.total,
        sections = {
            let mut s = String::new();
            if !cases_html.is_empty() {
                s.push_str("<h2>用例</h2>\n<table><tr><th>结果</th><th>名称</th><th>请求</th><th>耗时</th><th>状态码</th><th>明细</th></tr>\n");
                s.push_str(&cases_html);
                s.push_str("</table>\n");
            }
            if !steps_html.is_empty() {
                s.push_str("<h2>流程步骤</h2>\n<table><tr><th>结果</th><th>名称</th><th>请求</th><th>耗时</th><th>状态码</th><th>明细</th></tr>\n");
                s.push_str(&steps_html);
                s.push_str("</table>\n");
            }
            s
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{TestCaseResult, TestResult};

    #[test]
    fn junit_escapes_and_marks_failures() {
        let mut report = RunReport { kind: "suite".into(), target_name: "主<流程>".into(), total: 2, passed: 1, failed: 1, ..Default::default() };
        report.cases.push(TestCaseResult { name: "通过用例".into(), passed: true, duration_ms: 12, ..Default::default() });
        report.cases.push(TestCaseResult {
            name: "失败<用例>".into(),
            passed: false,
            duration_ms: 34,
            results: vec![TestResult { name: "状态码".into(), passed: false, message: "期望 200 \"实际\" 500".into(), expected: Some("200".into()), actual: Some("500".into()) }],
            ..Default::default()
        });
        let xml = junit_xml(&report).unwrap();
        assert!(xml.contains(r#"name="失败&lt;用例&gt;""#), "{xml}");
        assert!(xml.contains("<failure"), "{xml}");
        assert!(xml.contains(r#"tests="2""#) && xml.contains(r#"failures="1""#), "{xml}");
        assert!(!xml.contains('&') || xml.contains("&lt;") || xml.contains("&amp;"), "裸 & 必须转义: {xml}");
        assert!(xml.starts_with("<?xml"), "{xml}");
        // 回归：time 属性必须带闭合引号（曾因 raw string 终止符吞引号产出非法 XML）
        assert!(xml.contains(r#"time="0.012"/>"#), "通过用例应产出合法自闭合标签: {xml}");
        assert!(xml.contains(r#"time="0.034">"#), "失败用例应产出闭合标签: {xml}");
    }

    #[test]
    fn junit_masks_secret_like_assertion_values() {
        let mut report = RunReport { kind: "case".into(), target_name: "t".into(), total: 1, passed: 0, failed: 1, ..Default::default() };
        report.cases.push(TestCaseResult {
            name: "泄露检查".into(),
            passed: false,
            url: "https://example.com/api?token=supersecret&page=1".into(),
            results: vec![TestResult { name: "token 校验".into(), passed: false, message: "token=supersecret 不匹配".into(), ..Default::default() }],
            ..Default::default()
        });
        let xml = mask_text(&junit_xml(&report).unwrap(), &["supersecret".to_string()]);
        assert!(xml.contains("token=******"), "URL 敏感参数应脱敏: {xml}");
        assert!(!xml.contains("supersecret"), "断言消息中的密钥明文必须被值级脱敏: {xml}");
    }

    #[test]
    fn html_is_single_file_with_inline_styles() {
        let report = RunReport { kind: "flow".into(), target_name: "下单流程".into(), total: 1, passed: 1, ..Default::default() };
        let html = html_report(&report).unwrap();
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<style>"), "样式必须内嵌");
        assert!(!html.contains("src=") && !html.contains("href=\"http"), "不得引用外部资源");
        assert!(html.contains("下单流程"));
    }

    #[test]
    fn scrubbed_report_hides_secret_extraction() {
        let mut report = RunReport { kind: "flow".into(), target_name: "t".into(), total: 1, passed: 1, ..Default::default() };
        report.steps.push(crate::model::FlowStepResult {
            name: "登录".into(),
            passed: true,
            extracted: vec![crate::model::KeyValue::new("token", "real-secret-value")],
            ..Default::default()
        });
        let v = scrubbed(&report);
        let text = serde_json::to_string(&v).unwrap();
        assert!(!text.contains("real-secret-value"), "提取的敏感值必须掩码: {text}");
    }
}
