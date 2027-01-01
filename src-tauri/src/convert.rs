//! 导入导出（Apistudio JSON / Postman Collection / OpenAPI）、cURL 解析与代码生成。

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db;
use crate::model::*;
use crate::variables;

// ---------------------------------------------------------------------------
// 代码生成
// ---------------------------------------------------------------------------

fn join_url(base: &str, query: &[(String, String)]) -> String {
    if query.is_empty() {
        return base.to_string();
    }
    let qs: Vec<String> = query
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect();
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}{}", qs.join("&"))
}

/// 把请求规格展开成「可生成代码」的最终形态：变量已替换，认证/Cookie 已并入头或查询串。
struct FlatRequest {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    body_kind: String,
}

fn flatten(spec: &RequestSpec, vars: &[KeyValue]) -> FlatRequest {
    let sub = |s: &str| variables::substitute(s, vars);
    let method = if spec.method.trim().is_empty() { "GET".into() } else { spec.method.trim().to_uppercase() };
    let mut query: Vec<(String, String)> = spec
        .query
        .iter()
        .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
        .map(|kv| (sub(kv.key.trim()), sub(&kv.value)))
        .collect();

    let mut headers: Vec<(String, String)> = spec
        .headers
        .iter()
        .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
        .map(|kv| (sub(kv.key.trim()), sub(&kv.value)))
        .collect();

    match spec.auth.auth_type.as_str() {
        "bearer" => {
            let t = sub(&spec.auth.bearer_token);
            if !t.trim().is_empty() {
                headers.push(("Authorization".into(), format!("Bearer {}", t.trim())));
            }
        }
        "basic" => {
            use base64::Engine as _;
            let raw = format!("{}:{}", sub(&spec.auth.basic_username), sub(&spec.auth.basic_password));
            headers.push(("Authorization".into(), format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(raw))));
        }
        "apikey" => {
            let name = sub(&spec.auth.api_key_name);
            let val = sub(&spec.auth.api_key_value);
            if !name.trim().is_empty() {
                if spec.auth.api_key_in == "query" {
                    query.push((name.trim().into(), val));
                } else {
                    headers.push((name.trim().into(), val));
                }
            }
        }
        "oauth2" => {
            let t = sub(&spec.auth.oauth2_token);
            if !t.trim().is_empty() {
                if spec.auth.oauth2_add_to == "query" {
                    let name = if spec.auth.oauth2_query_name.trim().is_empty() { "access_token" } else { spec.auth.oauth2_query_name.trim() };
                    query.push((name.into(), t.trim().into()));
                } else {
                    let prefix = if spec.auth.oauth2_header_prefix.trim().is_empty() { "Bearer" } else { spec.auth.oauth2_header_prefix.trim() };
                    headers.push(("Authorization".into(), format!("{prefix} {}", t.trim())));
                }
            }
        }
        _ => {}
    }

    let cookies: Vec<String> = spec
        .cookies
        .iter()
        .filter(|c| c.enabled && !c.key.trim().is_empty())
        .map(|c| format!("{}={}", sub(c.key.trim()), sub(&c.value)))
        .collect();
    if !cookies.is_empty() {
        headers.retain(|(k, _)| !k.eq_ignore_ascii_case("cookie"));
        headers.push(("Cookie".into(), cookies.join("; ")));
    }

    let mut url = sub(spec.url.trim());
    let body_type = spec.body_type.as_str();
    let mut body: Option<String> = None;
    let mut body_kind = body_type.to_string();

    let has_ct = |headers: &[(String, String)]| headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type"));
    match body_type {
        "json" | "graphql" => {
            if !has_ct(&headers) {
                headers.push(("Content-Type".into(), "application/json".into()));
            }
            body = Some(sub(&spec.body));
        }
        "xml" => {
            if !has_ct(&headers) {
                headers.push(("Content-Type".into(), "application/xml".into()));
            }
            body = Some(sub(&spec.body));
        }
        "html" => {
            if !has_ct(&headers) {
                headers.push(("Content-Type".into(), "text/html".into()));
            }
            body = Some(sub(&spec.body));
        }
        "text" => {
            if !has_ct(&headers) {
                headers.push(("Content-Type".into(), "text/plain".into()));
            }
            body = Some(sub(&spec.body));
        }
        "urlencoded" => {
            if !has_ct(&headers) {
                headers.push(("Content-Type".into(), "application/x-www-form-urlencoded".into()));
            }
            let encoded: Vec<String> = spec
                .urlencoded
                .iter()
                .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
                .map(|kv| format!("{}={}", urlencoding::encode(&sub(kv.key.trim())), urlencoding::encode(&sub(&kv.value))))
                .collect();
            body = Some(encoded.join("&"));
        }
        "form_data" => {
            body_kind = "form_data".into();
            let pairs: Vec<String> = spec
                .form_data
                .iter()
                .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
                .map(|kv| format!("{}={}", sub(kv.key.trim()), sub(&kv.value)))
                .collect();
            body = Some(pairs.join("&"));
        }
        "binary" => {
            if !has_ct(&headers) {
                headers.push(("Content-Type".into(), "application/octet-stream".into()));
            }
            body = Some(sub(&spec.body));
        }
        _ => {}
    }
    url = join_url(&url, &query);
    FlatRequest { method, url, headers, body, body_kind }
}

fn curl_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn code_curl(f: &FlatRequest) -> String {
    let mut out = format!("curl -X {}", f.method);
    for (k, v) in &f.headers {
        out.push_str(&format!(" \\\n  -H {}", curl_quote(&format!("{k}: {v}"))));
    }
    if let Some(b) = &f.body {
        if f.body_kind == "form_data" {
            for pair in b.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if let Some(path) = v.strip_prefix('@') {
                        out.push_str(&format!(" \\\n  -F {}", curl_quote(&format!("{k}=@{path}"))));
                    } else {
                        out.push_str(&format!(" \\\n  -F {}", curl_quote(&format!("{k}={v}"))));
                    }
                }
            }
        } else {
            out.push_str(&format!(" \\\n  -d {}", curl_quote(b)));
        }
    }
    out.push_str(&format!(" \\\n  {}", curl_quote(&f.url)));
    out
}

fn js_double_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn code_fetch(f: &FlatRequest) -> String {
    let headers: Vec<String> = f.headers.iter().map(|(k, v)| format!("    {}: {}", js_double_quote(k), js_double_quote(v))).collect();
    let mut out = format!("const response = await fetch({}, {{\n  method: {},\n", js_double_quote(&f.url), js_double_quote(&f.method));
    if !headers.is_empty() {
        out.push_str(&format!("  headers: {{\n{}\n  }},\n", headers.join(",\n")));
    }
    if let Some(b) = &f.body {
        if f.body_kind == "form_data" {
            out.push_str("  body: new URLSearchParams(",);
            out.push_str(&js_double_quote(b));
            out.push_str("),\n");
        } else {
            out.push_str(&format!("  body: {},\n", js_double_quote(b)));
        }
    }
    out.push_str("});\nconst text = await response.text();\ntry {\n  console.log(response.status, JSON.parse(text));\n} catch {\n  console.log(response.status, text);\n}");
    out
}

fn code_axios(f: &FlatRequest) -> String {
    let headers: Vec<String> = f.headers.iter().map(|(k, v)| format!("    {}: {}", js_double_quote(k), js_double_quote(v))).collect();
    let mut out = format!("import axios from \"axios\";\n\nconst response = await axios({{\n  method: {},\n  url: {},\n", js_double_quote(&f.method.to_lowercase()), js_double_quote(&f.url));
    if !headers.is_empty() {
        out.push_str(&format!("  headers: {{\n{}\n  }},\n", headers.join(",\n")));
    }
    if let Some(b) = &f.body {
        out.push_str(&format!("  data: {},\n", js_double_quote(b)));
    }
    out.push_str("});\nconsole.log(response.status, response.data);");
    out
}

fn py_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('\'', "\\'").replace('\n', "\\n");
    format!("'{escaped}'")
}

fn code_python(f: &FlatRequest) -> String {
    let mut out = String::from("import requests\n\nheaders = {\n");
    for (k, v) in &f.headers {
        out.push_str(&format!("    {}: {},\n", py_quote(k), py_quote(v)));
    }
    out.push_str("}\n");
    if let Some(b) = &f.body {
        if f.body_kind == "form_data" {
            out.push_str(&format!("data = {}\n", py_quote(b)));
            out.push_str(&format!("response = requests.request({}, {}, headers=headers, data=data, timeout=60)\n", py_quote(&f.method), py_quote(&f.url)));
        } else {
            out.push_str(&format!("data = {}\n", py_quote(b)));
            out.push_str(&format!("response = requests.request({}, {}, headers=headers, data=data.encode(\"utf-8\"), timeout=60)\n", py_quote(&f.method), py_quote(&f.url)));
        }
    } else {
        out.push_str(&format!("response = requests.request({}, {}, headers=headers, timeout=60)\n", py_quote(&f.method), py_quote(&f.url)));
    }
    out.push_str("print(response.status_code)\nprint(response.text)");
    out
}

fn rust_quote(s: &str) -> String {
    format!("{:?}", s)
}

fn code_rust(f: &FlatRequest) -> String {
    let mut out = String::from("// Cargo.toml: reqwest = { version = \"0.13\", features = [\"json\", \"rustls\"] }\n\n#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {\n    let client = reqwest::Client::new();\n");
    out.push_str(&format!("    let resp = client\n        .request(reqwest::Method::from_bytes(b{})?, {})\n", rust_quote(&f.method), rust_quote(&f.url)));
    for (k, v) in &f.headers {
        out.push_str(&format!("        .header({}, {})\n", rust_quote(k), rust_quote(v)));
    }
    if let Some(b) = &f.body {
        out.push_str(&format!("        .body({})\n", rust_quote(b)));
    }
    out.push_str("        .send()\n        .await?;\n    println!(\"status: {}\", resp.status());\n    println!(\"{}\", resp.text().await?);\n    Ok(())\n}");
    out
}

fn go_quote(s: &str) -> String {
    format!("{:?}", s)
}

fn code_go(f: &FlatRequest) -> String {
    let mut out = format!("package main\n\nimport (\n    \"fmt\"\n    \"io\"\n    \"net/http\"\n    \"strings\"\n)\n\nfunc main() {{\n    var body *strings.Reader\n");
    if let Some(b) = &f.body {
        out.push_str(&format!("    body = strings.NewReader({})\n", go_quote(b)));
    } else {
        out.push_str("    body = strings.NewReader(\"\")\n");
    }
    out.push_str(&format!("    req, err := http.NewRequest({}, {}, body)\n    if err != nil {{\n        panic(err)\n    }}\n", go_quote(&f.method), go_quote(&f.url)));
    for (k, v) in &f.headers {
        out.push_str(&format!("    req.Header.Set({}, {})\n", go_quote(k), go_quote(v)));
    }
    out.push_str("    resp, err := http.DefaultClient.Do(req)\n    if err != nil {\n        panic(err)\n    }\n    defer resp.Body.Close()\n    data, _ := io.ReadAll(resp.Body)\n    fmt.Println(resp.Status)\n    fmt.Println(string(data))\n}");
    out
}

fn php_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// HTTP 原始报文：请求行 + Host + 请求头 + Content-Length + 空行 + 请求体。
fn code_http(f: &FlatRequest) -> String {
    let (host, path) = match url::Url::parse(&f.url) {
        Ok(u) => {
            let host = match (u.host_str(), u.port()) {
                (Some(h), Some(p)) => format!("{h}:{p}"),
                (Some(h), None) => h.to_string(),
                _ => String::new(),
            };
            let mut path = u.path().to_string();
            if path.is_empty() {
                path.push('/');
            }
            if let Some(q) = u.query() {
                path.push('?');
                path.push_str(q);
            }
            (host, path)
        }
        Err(_) => (String::new(), f.url.clone()),
    };
    let mut out = format!("{} {} HTTP/1.1\n", f.method, path);
    if !host.is_empty() {
        out.push_str(&format!("Host: {host}\n"));
    }
    for (k, v) in &f.headers {
        out.push_str(&format!("{k}: {v}\n"));
    }
    if let Some(b) = &f.body {
        out.push_str(&format!("Content-Length: {}\n", b.len()));
    }
    out.push('\n');
    if let Some(b) = &f.body {
        out.push_str(b);
    }
    out
}

fn code_java_http(f: &FlatRequest) -> String {
    let mut out = String::from(
        "import java.net.URI;\nimport java.net.http.HttpClient;\nimport java.net.http.HttpRequest;\nimport java.net.http.HttpResponse;\n\npublic class Main {\n    public static void main(String[] args) throws Exception {\n        HttpClient client = HttpClient.newHttpClient();\n        HttpRequest request = HttpRequest.newBuilder()\n",
    );
    out.push_str(&format!("                .uri(URI.create({}))\n", rust_quote(&f.url)));
    for (k, v) in &f.headers {
        // Java HttpClient 禁止手动设置 Content-Length 与 Host
        if k.eq_ignore_ascii_case("content-length") || k.eq_ignore_ascii_case("host") {
            continue;
        }
        out.push_str(&format!("                .header({}, {})\n", rust_quote(k), rust_quote(v)));
    }
    match &f.body {
        Some(b) => out.push_str(&format!(
            "                .method({}, HttpRequest.BodyPublishers.ofString({}))\n",
            rust_quote(&f.method),
            rust_quote(b)
        )),
        None => out.push_str(&format!(
            "                .method({}, HttpRequest.BodyPublishers.noBody())\n",
            rust_quote(&f.method)
        )),
    }
    out.push_str("                .build();\n        HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString());\n        System.out.println(response.statusCode());\n        System.out.println(response.body());\n    }\n}");
    out
}

fn code_java_okhttp(f: &FlatRequest) -> String {
    let mut out = String::from(
        "import okhttp3.MediaType;\nimport okhttp3.OkHttpClient;\nimport okhttp3.Request;\nimport okhttp3.RequestBody;\nimport okhttp3.Response;\n\npublic class Main {\n    public static void main(String[] args) throws Exception {\n        OkHttpClient client = new OkHttpClient();\n        Request request = new Request.Builder()\n",
    );
    out.push_str(&format!("                .url({})\n", rust_quote(&f.url)));
    for (k, v) in &f.headers {
        out.push_str(&format!("                .header({}, {})\n", rust_quote(k), rust_quote(v)));
    }
    match &f.body {
        Some(b) => out.push_str(&format!(
            "                .method({}, RequestBody.create({}, MediaType.parse(\"application/octet-stream\")))\n",
            rust_quote(&f.method),
            rust_quote(b)
        )),
        None if f.method.eq_ignore_ascii_case("GET") => out.push_str("                .get()\n"),
        None => out.push_str(&format!(
            "                .method({}, RequestBody.create(new byte[0], null))\n",
            rust_quote(&f.method)
        )),
    }
    out.push_str("                .build();\n        try (Response response = client.newCall(request).execute()) {\n            System.out.println(response.code());\n            System.out.println(response.body() != null ? response.body().string() : \"\");\n        }\n    }\n}");
    out
}

fn code_kotlin(f: &FlatRequest) -> String {
    let mut out = String::from(
        "import okhttp3.MediaType.Companion.toMediaType\nimport okhttp3.OkHttpClient\nimport okhttp3.Request\nimport okhttp3.RequestBody.Companion.toRequestBody\n\nfun main() {\n    val client = OkHttpClient()\n    val request = Request.Builder()\n",
    );
    out.push_str(&format!("        .url({})\n", rust_quote(&f.url)));
    for (k, v) in &f.headers {
        out.push_str(&format!("        .header({}, {})\n", rust_quote(k), rust_quote(v)));
    }
    match &f.body {
        Some(b) => out.push_str(&format!(
            "        .method({}, {}.toRequestBody(\"application/octet-stream\".toMediaType()))\n",
            rust_quote(&f.method),
            rust_quote(b)
        )),
        None if f.method.eq_ignore_ascii_case("GET") => out.push_str("        .get()\n"),
        None => out.push_str(&format!(
            "        .method({}, ByteArray(0).toRequestBody(null))\n",
            rust_quote(&f.method)
        )),
    }
    out.push_str("        .build()\n    client.newCall(request).execute().use { response ->\n        println(response.code)\n        println(response.body?.string())\n    }\n}");
    out
}

fn code_csharp(f: &FlatRequest) -> String {
    let mut out = String::from(
        "using System;\nusing System.Net.Http;\nusing System.Text;\nusing System.Threading.Tasks;\n\nclass Program\n{\n    static async Task Main()\n    {\n        using var client = new HttpClient();\n",
    );
    out.push_str(&format!(
        "        var request = new HttpRequestMessage(HttpMethod.Parse({}), {});\n",
        rust_quote(&f.method),
        rust_quote(&f.url)
    ));
    if let Some(b) = &f.body {
        out.push_str(&format!(
            "        request.Content = new StringContent({}, Encoding.UTF8);\n",
            rust_quote(b)
        ));
    }
    for (k, v) in &f.headers {
        if k.eq_ignore_ascii_case("content-type") && f.body.is_some() {
            out.push_str(&format!(
                "        request.Content?.Headers.TryAddWithoutValidation({}, {});\n",
                rust_quote(k),
                rust_quote(v)
            ));
        } else {
            out.push_str(&format!(
                "        request.Headers.TryAddWithoutValidation({}, {});\n",
                rust_quote(k),
                rust_quote(v)
            ));
        }
    }
    out.push_str("        var response = await client.SendAsync(request);\n        Console.WriteLine((int)response.StatusCode);\n        Console.WriteLine(await response.Content.ReadAsStringAsync());\n    }\n}");
    out
}

fn code_php(f: &FlatRequest) -> String {
    let mut out = String::from("<?php\n$ch = curl_init();\ncurl_setopt_array($ch, [\n");
    out.push_str(&format!("    CURLOPT_URL => {},\n", php_quote(&f.url)));
    out.push_str(&format!("    CURLOPT_CUSTOMREQUEST => {},\n", php_quote(&f.method)));
    if !f.headers.is_empty() {
        out.push_str("    CURLOPT_HTTPHEADER => [\n");
        for (k, v) in &f.headers {
            out.push_str(&format!("        {},\n", php_quote(&format!("{k}: {v}"))));
        }
        out.push_str("    ],\n");
    }
    if let Some(b) = &f.body {
        out.push_str(&format!("    CURLOPT_POSTFIELDS => {},\n", php_quote(b)));
    }
    out.push_str("    CURLOPT_RETURNTRANSFER => true,\n]);\n$response = curl_exec($ch);\nif ($response === false) {\n    echo curl_error($ch);\n} else {\n    echo $response;\n}\ncurl_close($ch);");
    out
}

fn code_ruby(f: &FlatRequest) -> String {
    let klass = match f.method.to_uppercase().as_str() {
        "POST" => "Post",
        "PUT" => "Put",
        "DELETE" => "Delete",
        "PATCH" => "Patch",
        "HEAD" => "Head",
        "OPTIONS" => "Options",
        _ => "Get",
    };
    let mut out = String::from("require \"net/http\"\nrequire \"uri\"\n\n");
    out.push_str(&format!("uri = URI({})\n", rust_quote(&f.url)));
    out.push_str(&format!("request = Net::HTTP::{klass}.new(uri)\n"));
    for (k, v) in &f.headers {
        out.push_str(&format!("request[{}] = {}\n", rust_quote(k), rust_quote(v)));
    }
    if let Some(b) = &f.body {
        out.push_str(&format!("request.body = {}\n", rust_quote(b)));
    }
    out.push_str("response = Net::HTTP.start(uri.hostname, uri.port, use_ssl: uri.scheme == \"https\") { |http| http.request(request) }\nputs response.code\nputs response.body");
    out
}

fn code_swift(f: &FlatRequest) -> String {
    let mut out = String::from("import Foundation\n\n");
    out.push_str(&format!("var request = URLRequest(url: URL(string: {})!)\n", rust_quote(&f.url)));
    out.push_str(&format!("request.httpMethod = {}\n", rust_quote(&f.method)));
    for (k, v) in &f.headers {
        out.push_str(&format!("request.setValue({}, forHTTPHeaderField: {})\n", rust_quote(v), rust_quote(k)));
    }
    if let Some(b) = &f.body {
        out.push_str(&format!("request.httpBody = {}.data(using: .utf8)\n", rust_quote(b)));
    }
    out.push_str("\nlet semaphore = DispatchSemaphore(value: 0)\nURLSession.shared.dataTask(with: request) { data, response, error in\n    if let error = error {\n        print(error)\n    } else if let data = data, let text = String(data: data, encoding: .utf8) {\n        if let http = response as? HTTPURLResponse {\n            print(http.statusCode)\n        }\n        print(text)\n    }\n    semaphore.signal()\n}.resume()\nsemaphore.wait()");
    out
}

fn code_dart(f: &FlatRequest) -> String {
    let mut out = String::from("import 'package:http/http.dart' as http;\n\nFuture<void> main() async {\n");
    let simple = matches!(f.method.to_uppercase().as_str(), "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD");
    if simple {
        let func = f.method.to_lowercase();
        if f.headers.is_empty() && f.body.is_none() {
            out.push_str(&format!("  final response = await http.{func}(Uri.parse({}));\n", rust_quote(&f.url)));
        } else {
            out.push_str(&format!("  final response = await http.{func}(\n    Uri.parse({}),\n", rust_quote(&f.url)));
            if !f.headers.is_empty() {
                out.push_str("    headers: {\n");
                for (k, v) in &f.headers {
                    out.push_str(&format!("      {}: {},\n", rust_quote(k), rust_quote(v)));
                }
                out.push_str("    },\n");
            }
            if let Some(b) = &f.body {
                out.push_str(&format!("    body: {},\n", rust_quote(b)));
            }
            out.push_str("  );\n");
        }
        out.push_str("  print(response.statusCode);\n  print(response.body);\n}");
    } else {
        out.push_str("  final request = http.Request(");
        out.push_str(&format!("{}, Uri.parse({}));\n", rust_quote(&f.method), rust_quote(&f.url)));
        for (k, v) in &f.headers {
            out.push_str(&format!("  request.headers[{}] = {};\n", rust_quote(k), rust_quote(v)));
        }
        if let Some(b) = &f.body {
            out.push_str(&format!("  request.body = {};\n", rust_quote(b)));
        }
        out.push_str("  final response = await http.Response.fromStream(await request.send());\n  print(response.statusCode);\n  print(response.body);\n}");
    }
    out
}

fn code_terminal(f: &FlatRequest) -> String {
    let mut out = String::from("$ErrorActionPreference = 'Stop'\n");
    if !f.headers.is_empty() {
        out.push_str("$headers = @{\n");
        for (k, v) in &f.headers {
            out.push_str(&format!("    {} = {}\n", ps_quote(k), ps_quote(v)));
        }
        out.push_str("}\n");
    }
    if let Some(b) = &f.body {
        // 请求体单独赋给变量，避免长文本与命令参数挤在一行
        out.push_str(&format!("$body = {}\n", ps_quote(b)));
    }
    let body_arg = if f.body.is_some() { " -Body $body" } else { "" };
    let headers_arg = if f.headers.is_empty() { "" } else { " -Headers $headers" };
    out.push_str(&format!(
        "$response = Invoke-RestMethod -Method {} -Uri {}{}{}\n",
        ps_quote(&f.method),
        ps_quote(&f.url),
        headers_arg,
        body_arg
    ));
    out.push_str("$response | ConvertTo-Json -Depth 10");
    out
}

/// 生成指定语言的请求代码。language: curl | http | fetch | axios | python | java_http | java_okhttp | kotlin | csharp | php | ruby | go | rust | swift | dart | ps
pub fn generate_code(spec: &RequestSpec, vars: &[KeyValue], language: &str) -> Result<String, String> {
    let flat = flatten(spec, vars);
    let code = match language {
        "curl" => code_curl(&flat),
        "http" => code_http(&flat),
        "fetch" => code_fetch(&flat),
        "axios" => code_axios(&flat),
        "python" => code_python(&flat),
        "java_http" => code_java_http(&flat),
        "java_okhttp" => code_java_okhttp(&flat),
        "kotlin" => code_kotlin(&flat),
        "csharp" => code_csharp(&flat),
        "php" => code_php(&flat),
        "ruby" => code_ruby(&flat),
        "go" => code_go(&flat),
        "rust" => code_rust(&flat),
        "swift" => code_swift(&flat),
        "dart" => code_dart(&flat),
        "win_shell" => code_terminal(&flat),
        other => {
            return Err(format!(
                "不支持的代码语言: {other}（可选 curl/http/fetch/axios/python/java_http/java_okhttp/kotlin/csharp/php/ruby/go/rust/swift/dart/win_shell）"
            ));
        }
    };
    Ok(code)
}

// ---------------------------------------------------------------------------
// cURL 解析
// ---------------------------------------------------------------------------

fn tokenize_shell(input: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_token = true;
                for c2 in chars.by_ref() {
                    if c2 == '\'' {
                        break;
                    }
                    cur.push(c2);
                }
            }
            '"' => {
                in_token = true;
                while let Some(c2) = chars.next() {
                    match c2 {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = chars.next() {
                                match next {
                                    'n' => cur.push('\n'),
                                    'r' => cur.push('\r'),
                                    't' => cur.push('\t'),
                                    '"' | '\\' | '$' | '`' => cur.push(next),
                                    other => {
                                        cur.push('\\');
                                        cur.push(other);
                                    }
                                }
                            }
                        }
                        other => cur.push(other),
                    }
                }
            }
            '\\' => {
                if let Some(next) = chars.next() {
                    // 行尾续行符
                    if next == '\n' {
                        continue;
                    }
                    if next == '\r' {
                        if chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                        continue;
                    }
                    in_token = true;
                    cur.push(next);
                }
            }
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            other => {
                in_token = true;
                cur.push(other);
            }
        }
    }
    if in_token {
        tokens.push(cur);
    }
    Ok(tokens)
}

/// 解析 curl 命令为 RequestSpec（支持 -X/-H/-d/--data-raw/--data-binary/-u/-b/-F/--url/-G）。
pub fn parse_curl(command: &str) -> Result<RequestSpec, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("curl 命令为空".into());
    }
    let tokens = tokenize_shell(trimmed)?;
    let mut spec = RequestSpec::default();
    let mut data_parts: Vec<String> = Vec::new();
    let mut form_rows: Vec<KeyValue> = Vec::new();
    let mut cookie_rows: Vec<KeyValue> = Vec::new();
    let mut explicit_method: Option<String> = None;
    let mut force_get = false;
    let mut url_set = false;

    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        let next = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            tokens.get(*i).cloned().ok_or_else(|| format!("curl 参数缺少取值: {t}"))
        };
        match t {
            "curl" => {}
            "-X" | "--request" => explicit_method = Some(next(&mut i)?.to_uppercase()),
            "-H" | "--header" => {
                let raw = next(&mut i)?;
                let (k, v) = raw.split_once(':').ok_or_else(|| format!("非法的请求头: {raw}"))?;
                spec.headers.push(KeyValue::new(k.trim(), v.trim()));
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii" | "--data-urlencode" => {
                let raw = next(&mut i)?;
                data_parts.push(raw);
            }
            "-F" | "--form" => {
                let raw = next(&mut i)?;
                if let Some((k, v)) = raw.split_once('=') {
                    let value = if v.starts_with('@') || v.starts_with('<') { v.to_string() } else { v.to_string() };
                    form_rows.push(KeyValue::new(k.trim(), value));
                }
            }
            "-u" | "--user" => {
                let raw = next(&mut i)?;
                let (user, pass) = raw.split_once(':').unwrap_or((raw.as_str(), ""));
                spec.auth.auth_type = "basic".into();
                spec.auth.basic_username = user.to_string();
                spec.auth.basic_password = pass.to_string();
            }
            "-b" | "--cookie" => {
                let raw = next(&mut i)?;
                for part in raw.split(';') {
                    if let Some((k, v)) = part.split_once('=') {
                        cookie_rows.push(KeyValue::new(k.trim(), v.trim()));
                    }
                }
            }
            "-G" | "--get" => force_get = true,
            "--url" => {
                spec.url = next(&mut i)?;
                url_set = true;
            }
            "--compressed" | "-k" | "--insecure" | "-s" | "--silent" | "-S" | "--show-error" | "-L" | "--location" | "-i" | "--include" | "-v" | "--verbose" => {}
            "-o" | "--output" | "-A" | "--user-agent" | "-e" | "--referer" | "--connect-timeout" | "-m" | "--max-time" => {
                let _ = next(&mut i)?;
            }
            other if other.starts_with('-') => {
                // 未知参数：如果下一个 token 不像 URL 就跳过取值
                if i + 1 < tokens.len() && !tokens[i + 1].starts_with('-') && !tokens[i + 1].starts_with("http") {
                    i += 1;
                }
            }
            other => {
                if !url_set {
                    spec.url = other.to_string();
                    url_set = true;
                }
            }
        }
        i += 1;
    }

    if spec.url.trim().is_empty() {
        return Err("未在 curl 命令中找到 URL".into());
    }
    if !cookie_rows.is_empty() {
        spec.cookies = cookie_rows;
    }

    let has_form_data = !form_rows.is_empty();
    if has_form_data {
        spec.body_type = "form_data".into();
        spec.form_data = std::mem::take(&mut form_rows);
    } else if !data_parts.is_empty() {
        let joined = data_parts.join("&");
        if force_get {
            for pair in joined.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    spec.query.push(KeyValue::new(
                        urlencoding::decode(k).map(|c| c.to_string()).unwrap_or_else(|_| k.to_string()),
                        urlencoding::decode(v).map(|c| c.to_string()).unwrap_or_else(|_| v.to_string()),
                    ));
                }
            }
        } else {
            let ct = spec
                .headers
                .iter()
                .find(|h| h.key.eq_ignore_ascii_case("content-type"))
                .map(|h| h.value.to_lowercase())
                .unwrap_or_default();
            if ct.contains("application/x-www-form-urlencoded") || (ct.is_empty() && joined.split('&').all(|p| p.contains('=')) && !joined.trim_start().starts_with('{') && !joined.trim_start().starts_with('[')) {
                spec.body_type = "urlencoded".into();
                for pair in joined.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        spec.urlencoded.push(KeyValue::new(
                            urlencoding::decode(k).map(|c| c.to_string()).unwrap_or_else(|_| k.to_string()),
                            urlencoding::decode(v).map(|c| c.to_string()).unwrap_or_else(|_| v.to_string()),
                        ));
                    }
                }
            } else if ct.contains("json") || serde_json::from_str::<Value>(&joined).is_ok() {
                spec.body_type = "json".into();
                spec.body = joined;
            } else if ct.contains("xml") {
                spec.body_type = "xml".into();
                spec.body = joined;
            } else {
                spec.body_type = "text".into();
                spec.body = joined;
            }
        }
    }

    // URL 中的查询串拆到 query 表
    if let Ok(mut parsed) = reqwest::Url::parse(&spec.url) {
        let pairs: Vec<(String, String)> = parsed.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        if !pairs.is_empty() {
            parsed.set_query(None);
            spec.url = parsed.to_string();
            for (k, v) in pairs {
                spec.query.push(KeyValue::new(k, v));
            }
        }
    }

    spec.method = explicit_method
        .unwrap_or_else(|| if spec.body_type == "none" && data_parts.is_empty() && !has_form_data { "GET".into() } else { "POST".into() });
    Ok(spec)
}

// ---------------------------------------------------------------------------
// 导出
// ---------------------------------------------------------------------------

fn export_own(conn: &Connection, project_id: i64) -> Result<String, String> {
    let mut project = db::get_project(conn, project_id).map_err(|e| e.to_string())?.ok_or_else(|| "项目不存在".to_string())?;
    project.shared = crate::workspace::sanitize_shared(&project.shared);
    let folders = db::list_folders(conn, project_id).map_err(|e| e.to_string())?;
    let mut apis = db::list_apis(conn, project_id).map_err(|e| e.to_string())?;
    for a in &mut apis {
        a.spec = crate::workspace::sanitize_spec_for_export(&a.spec);
    }
    let mut envs = db::list_environments(conn).map_err(|e| e.to_string())?;
    for e in &mut envs {
        for kv in &mut e.vars {
            if kv.secret {
                kv.value.clear();
            }
        }
    }
    let value = json!({
        "format": "qingqiuhu-apistudio",
        "version": 1,
        "exported_at": db::now(),
        "project": { "name": project.name, "description": project.description },
        "folders": folders,
        "apis": apis,
        "environments": envs,
    });
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

fn postman_request(api: &ApiDoc) -> Value {
    let spec = &api.spec;
    let headers: Vec<Value> = spec
        .headers
        .iter()
        .filter(|h| !crate::workspace::is_sensitive_key(&h.key))
        .map(|h| json!({ "key": h.key, "value": h.value, "type": "text", "disabled": !h.enabled }))
        .collect();

    // query 拼进 url.raw 与 url.query
    let mut raw_url = spec.url.clone();
    let query_values: Vec<Value> = spec
        .query
        .iter()
        .filter(|q| q.enabled && !q.key.trim().is_empty())
        .map(|q| json!({ "key": q.key, "value": q.value, "disabled": !q.enabled }))
        .collect();
    if !spec.query.is_empty() {
        let qs: Vec<String> = spec
            .query
            .iter()
            .filter(|q| q.enabled && !q.key.trim().is_empty())
            .map(|q| format!("{}={}", urlencoding::encode(q.key.trim()), urlencoding::encode(&q.value)))
            .collect();
        if !qs.is_empty() {
            let sep = if raw_url.contains('?') { '&' } else { '?' };
            raw_url = format!("{raw_url}{sep}{}", qs.join("&"));
        }
    }

    let mut body_obj = Value::Null;
    match spec.body_type.as_str() {
        "json" | "graphql" => {
            body_obj = json!({ "mode": "raw", "raw": spec.body, "options": { "raw": { "language": "json" } } });
        }
        "xml" | "html" | "text" => {
            body_obj = json!({ "mode": "raw", "raw": spec.body, "options": { "raw": { "language": "text" } } });
        }
        "urlencoded" => {
            let rows: Vec<Value> = spec.urlencoded.iter().map(|kv| json!({ "key": kv.key, "value": kv.value, "disabled": !kv.enabled })).collect();
            body_obj = json!({ "mode": "urlencoded", "urlencoded": rows });
        }
        "form_data" => {
            let rows: Vec<Value> = spec.form_data.iter().map(|kv| json!({ "key": kv.key, "value": kv.value, "type": "text", "disabled": !kv.enabled })).collect();
            body_obj = json!({ "mode": "formdata", "formdata": rows });
        }
        _ => {}
    }

    let auth = match spec.auth.auth_type.as_str() {
        "bearer" => json!({ "type": "bearer", "bearer": [{ "key": "token", "value": "", "type": "string" }] }),
        "basic" => json!({ "type": "basic", "basic": [
            { "key": "username", "value": "", "type": "string" },
            { "key": "password", "value": "", "type": "string" }
        ] }),
        "apikey" => json!({ "type": "apikey", "apikey": [
            { "key": "key", "value": spec.auth.api_key_name, "type": "string" },
            { "key": "value", "value": "", "type": "string" },
            { "key": "in", "value": spec.auth.api_key_in, "type": "string" }
        ] }),
        _ => Value::Null,
    };

    let mut request = json!({
        "method": spec.method,
        "header": headers,
        "url": { "raw": raw_url, "query": query_values },
        "description": api.description,
    });
    if !body_obj.is_null() {
        request["body"] = body_obj;
    }
    if !auth.is_null() {
        request["auth"] = auth;
    }
    // Postman 中 content-type 常放在 header 里，这里补上以便导入端识别
    if let Some(arr) = request["header"].as_array_mut() {
        let has_ct = headers.iter().any(|h| h["key"].as_str().map(|k| k.eq_ignore_ascii_case("content-type")).unwrap_or(false));
        if !has_ct {
            let ct = match spec.body_type.as_str() {
                "json" | "graphql" => Some("application/json"),
                "xml" => Some("application/xml"),
                "text" => Some("text/plain"),
                "html" => Some("text/html"),
                _ => None,
            };
            if let Some(ct) = ct {
                arr.push(json!({ "key": "Content-Type", "value": ct, "type": "text" }));
            }
        }
    }

    let mut events: Vec<Value> = Vec::new();
    if !spec.pre_script.trim().is_empty() {
        events.push(json!({ "listen": "prerequest", "script": { "type": "text/javascript", "exec": spec.pre_script.lines().collect::<Vec<_>>() } }));
    }
    if !spec.post_script.trim().is_empty() {
        events.push(json!({ "listen": "test", "script": { "type": "text/javascript", "exec": spec.post_script.lines().collect::<Vec<_>>() } }));
    }

    let mut item = json!({
        "name": api.name,
        "request": request,
        "response": [],
    });
    if !events.is_empty() {
        item["event"] = Value::Array(events);
    }
    item
}

fn build_postman_tree(api: &ApiDoc) -> Value {
    postman_request(api)
}

fn postman_folder(folder: &Folder, folders: &[Folder], apis: &[ApiDoc]) -> Value {
    let mut children: Vec<Value> = folders.iter().filter(|f| f.parent_id == folder.id).map(|f| postman_folder(f, folders, apis)).collect();
    for api in apis.iter().filter(|a| a.folder_id == folder.id) {
        children.push(build_postman_tree(api));
    }
    json!({ "name": folder.name, "item": children })
}

fn export_postman(conn: &Connection, project_id: i64) -> Result<String, String> {
    let project = db::get_project(conn, project_id).map_err(|e| e.to_string())?.ok_or_else(|| "项目不存在".to_string())?;
    let folders = db::list_folders(conn, project_id).map_err(|e| e.to_string())?;
    let apis = db::list_apis(conn, project_id).map_err(|e| e.to_string())?;
    let mut items: Vec<Value> = folders.iter().filter(|f| f.parent_id == 0).map(|f| postman_folder(f, &folders, &apis)).collect();
    for api in apis.iter().filter(|a| a.folder_id == 0) {
        items.push(build_postman_tree(api));
    }
    let collection = json!({
        "info": {
            "name": project.name,
            "description": project.description,
            "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
        },
        "item": items
    });
    serde_json::to_string_pretty(&collection).map_err(|e| e.to_string())
}

/// 导出项目：format 支持 apistudio / postman。
pub fn export_project(conn: &Connection, project_id: i64, format: &str) -> Result<String, String> {
    match format {
        "apistudio" => export_own(conn, project_id),
        "postman" => export_postman(conn, project_id),
        other => Err(format!("不支持的导出格式: {other}（可选 apistudio/postman）")),
    }
}

// ---------------------------------------------------------------------------
// 导入
// ---------------------------------------------------------------------------

fn create_project(conn: &Connection, name: &str, description: &str) -> Result<Project, String> {
    db::save_project(
        conn,
        &Project { name: name.trim().to_string(), description: description.to_string(), ..Default::default() },
    )
    .map_err(|e| e.to_string())
}

fn merge_environments(conn: &Connection, envs: &[Environment]) -> Result<usize, String> {
    let existing = db::list_environments(conn).map_err(|e| e.to_string())?;
    let mut count = 0;
    for src in envs {
        if src.name.trim().is_empty() {
            continue;
        }
        if let Some(found) = existing.iter().find(|e| e.name == src.name) {
            let mut merged = found.clone();
            let mut changed = false;
            for kv in &src.vars {
                if !merged.vars.iter().any(|v| v.key == kv.key) {
                    merged.vars.push(kv.clone());
                    changed = true;
                }
            }
            if changed {
                db::save_environment(conn, &merged).map_err(|e| e.to_string())?;
            }
        } else {
            db::save_environment(conn, &Environment { name: src.name.clone(), vars: src.vars.clone(), ..Default::default() })
                .map_err(|e| e.to_string())?;
            count += 1;
        }
    }
    Ok(count)
}

fn import_own(conn: &Connection, value: &Value) -> Result<ImportSummary, String> {
    let proj_name = value["project"]["name"].as_str().unwrap_or("导入的项目");
    let proj_desc = value["project"]["description"].as_str().unwrap_or("");
    let project = create_project(conn, proj_name, proj_desc)?;
    let mut summary = ImportSummary { format: "apistudio".into(), project_id: project.id, ..Default::default() };

    let mut id_map: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    let folders: Vec<Folder> = value["folders"].as_array().map(|arr| arr.iter().filter_map(|v| serde_json::from_value::<Folder>(v.clone()).ok()).collect()).unwrap_or_default();
    // 多轮插入，保证父目录先于子目录
    let mut pending: Vec<Folder> = folders;
    for _ in 0..8 {
        if pending.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for mut f in pending {
            let parent_new = if f.parent_id == 0 { Some(0) } else { id_map.get(&f.parent_id).copied() };
            match parent_new {
                Some(p) => {
                    let old_id = f.id;
                    f.id = 0;
                    f.project_id = project.id;
                    f.parent_id = p;
                    let saved = db::save_folder(conn, &f).map_err(|e| e.to_string())?;
                    id_map.insert(old_id, saved.id);
                    summary.folder_count += 1;
                }
                None => next.push(f),
            }
        }
        pending = next;
    }

    let apis: Vec<ApiDoc> = value["apis"].as_array().map(|arr| arr.iter().filter_map(|v| serde_json::from_value::<ApiDoc>(v.clone()).ok()).collect()).unwrap_or_default();
    for mut api in apis {
        api.id = 0;
        api.project_id = project.id;
        api.folder_id = id_map.get(&api.folder_id).copied().unwrap_or(0);
        db::save_api(conn, &api).map_err(|e| e.to_string())?;
        summary.api_count += 1;
    }

    let envs: Vec<Environment> = value["environments"].as_array().map(|arr| arr.iter().filter_map(|v| serde_json::from_value::<Environment>(v.clone()).ok()).collect()).unwrap_or_default();
    summary.env_count = merge_environments(conn, &envs)?;
    Ok(summary)
}

fn postman_auth_value(items: &Value, key: &str) -> String {
    items
        .as_array()
        .and_then(|arr| arr.iter().find(|x| x["key"].as_str() == Some(key)))
        .and_then(|x| x["value"].as_str())
        .unwrap_or("")
        .to_string()
}

fn walk_postman(conn: &Connection, project_id: i64, parent_folder: i64, items: &[Value], summary: &mut ImportSummary) -> Result<(), String> {
    for item in items {
        let name = item["name"].as_str().unwrap_or("未命名").to_string();
        if let Some(children) = item["item"].as_array() {
            let folder = db::save_folder(
                conn,
                &Folder { project_id, parent_id: parent_folder, name: name.clone(), ..Default::default() },
            )
            .map_err(|e| e.to_string())?;
            summary.folder_count += 1;
            walk_postman(conn, project_id, folder.id, children, summary)?;
            continue;
        }
        let req = &item["request"];
        if req.is_null() {
            continue;
        }
        let mut spec = RequestSpec { method: "GET".into(), ..Default::default() };
        let mut description = String::new();
        if let Some(url_str) = req.as_str() {
            spec.url = url_str.to_string();
        } else {
            spec.method = req["method"].as_str().unwrap_or("GET").to_uppercase();
            match &req["url"] {
                Value::String(s) => spec.url = s.clone(),
                u => {
                    if let Some(raw) = u["raw"].as_str() {
                        spec.url = raw.to_string();
                    } else {
                        let host = u["host"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(".")).unwrap_or_default();
                        let path = u["path"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("/")).unwrap_or_default();
                        let proto = u["protocol"].as_str().unwrap_or("https");
                        spec.url = format!("{proto}://{host}/{path}");
                    }
                    if let Some(q) = u["query"].as_array() {
                        for row in q {
                            let key = row["key"].as_str().unwrap_or("");
                            if key.is_empty() {
                                continue;
                            }
                            spec.query.push(KeyValue {
                                key: key.to_string(),
                                value: row["value"].as_str().unwrap_or("").to_string(),
                                enabled: !row["disabled"].as_bool().unwrap_or(false),
                                description: String::new(),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            if let Some(hs) = req["header"].as_array() {
                for h in hs {
                    if h["key"].as_str().map(|k| k.starts_with(':')).unwrap_or(false) {
                        continue;
                    }
                    spec.headers.push(KeyValue {
                        key: h["key"].as_str().unwrap_or("").to_string(),
                        value: h["value"].as_str().unwrap_or("").to_string(),
                        enabled: !h["disabled"].as_bool().unwrap_or(false),
                        description: h["description"].as_str().unwrap_or("").to_string(),
                        ..Default::default()
                    });
                }
            }
            // URL 里的查询串也拆出来
            if spec.query.is_empty() {
                if let Ok(mut parsed) = reqwest::Url::parse(&spec.url) {
                    let pairs: Vec<(String, String)> = parsed.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
                    if !pairs.is_empty() {
                        parsed.set_query(None);
                        spec.url = parsed.to_string();
                        for (k, v) in pairs {
                            spec.query.push(KeyValue::new(k, v));
                        }
                    }
                }
            }
            // body
            match req["body"]["mode"].as_str().unwrap_or("") {
                "raw" => {
                    let raw = req["body"]["raw"].as_str().unwrap_or("").to_string();
                    let lang = req["body"]["options"]["raw"]["language"].as_str().unwrap_or("");
                    spec.body_type = if lang == "json" || raw.trim_start().starts_with('{') || raw.trim_start().starts_with('[') {
                        "json".into()
                    } else if lang == "xml" || raw.trim_start().starts_with('<') {
                        "xml".into()
                    } else {
                        "text".into()
                    };
                    spec.body = raw;
                }
                "urlencoded" => {
                    spec.body_type = "urlencoded".into();
                    if let Some(arr) = req["body"]["urlencoded"].as_array() {
                        for row in arr {
                            spec.urlencoded.push(KeyValue {
                                key: row["key"].as_str().unwrap_or("").to_string(),
                                value: row["value"].as_str().unwrap_or("").to_string(),
                                enabled: !row["disabled"].as_bool().unwrap_or(false),
                                description: String::new(),
                                ..Default::default()
                            });
                        }
                    }
                }
                "formdata" => {
                    spec.body_type = "form_data".into();
                    if let Some(arr) = req["body"]["formdata"].as_array() {
                        for row in arr {
                            let value = if row["type"].as_str() == Some("file") {
                                format!("@{}", row["src"].as_str().unwrap_or(""))
                            } else {
                                row["value"].as_str().unwrap_or("").to_string()
                            };
                            spec.form_data.push(KeyValue {
                                key: row["key"].as_str().unwrap_or("").to_string(),
                                value,
                                enabled: !row["disabled"].as_bool().unwrap_or(false),
                                description: String::new(),
                                ..Default::default()
                            });
                        }
                    }
                }
                "graphql" => {
                    spec.body_type = "graphql".into();
                    spec.body = json!({ "query": req["body"]["graphql"]["query"], "variables": req["body"]["graphql"]["variables"] }).to_string();
                }
                _ => {}
            }
            // auth
            match req["auth"]["type"].as_str().unwrap_or("") {
                "bearer" => {
                    spec.auth.auth_type = "bearer".into();
                    spec.auth.bearer_token = postman_auth_value(&req["auth"]["bearer"], "token");
                }
                "basic" => {
                    spec.auth.auth_type = "basic".into();
                    spec.auth.basic_username = postman_auth_value(&req["auth"]["basic"], "username");
                    spec.auth.basic_password = postman_auth_value(&req["auth"]["basic"], "password");
                }
                "apikey" => {
                    spec.auth.auth_type = "apikey".into();
                    spec.auth.api_key_name = postman_auth_value(&req["auth"]["apikey"], "key");
                    spec.auth.api_key_value = postman_auth_value(&req["auth"]["apikey"], "value");
                    let loc = postman_auth_value(&req["auth"]["apikey"], "in");
                    spec.auth.api_key_in = if loc == "query" { "query".into() } else { "header".into() };
                }
                "noauth" | "" => {}
                other => {
                    summary.warnings.push(format!("接口「{name}」使用了暂不支持的认证类型 {other}，已按无认证导入"));
                }
            }
            if let Some(desc) = req["description"].as_str() {
                description = desc.to_string();
            } else if let Some(desc) = req["description"]["content"].as_str() {
                description = desc.to_string();
            }
        }
        // scripts
        if let Some(events) = item["event"].as_array() {
            for ev in events {
                let lines: Vec<String> = ev["script"]["exec"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| s.to_string()).collect())
                    .unwrap_or_default();
                let code = lines.join("\n");
                match ev["listen"].as_str().unwrap_or("") {
                    "prerequest" => spec.pre_script = code,
                    "test" => spec.post_script = code,
                    _ => {}
                }
            }
        }
        db::save_api(
            conn,
            &ApiDoc {
                project_id,
                folder_id: parent_folder,
                name: name.clone(),
                description,
                spec,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        summary.api_count += 1;
    }
    Ok(())
}

fn import_postman(conn: &Connection, value: &Value) -> Result<ImportSummary, String> {
    let name = value["info"]["name"].as_str().unwrap_or("导入的 Postman 集合");
    let desc = value["info"]["description"].as_str().unwrap_or("");
    let project = create_project(conn, name, desc)?;
    let mut summary = ImportSummary { format: "postman".into(), project_id: project.id, ..Default::default() };
    let items = value["item"].as_array().cloned().unwrap_or_default();
    walk_postman(conn, project.id, 0, &items, &mut summary)?;

    if let Some(vars) = value["variable"].as_array() {
        let rows: Vec<KeyValue> = vars
            .iter()
            .filter_map(|v| {
                let key = v["key"].as_str()?;
                Some(KeyValue {
                    key: key.to_string(),
                    value: v["value"].as_str().unwrap_or("").to_string(),
                    enabled: !v["disabled"].as_bool().unwrap_or(false),
                    description: String::new(),
                    ..Default::default()
                })
            })
            .collect();
        if !rows.is_empty() {
            db::save_environment(conn, &Environment { name: format!("{name} 变量"), vars: rows, ..Default::default() })
                .map_err(|e| e.to_string())?;
            summary.env_count += 1;
        }
    }
    Ok(summary)
}

fn sample_from_schema(root: &Value, schema: &Value, depth: usize) -> Value {
    if depth > 6 {
        return Value::Null;
    }
    if let Some(ex) = schema.get("example") {
        return ex.clone();
    }
    if let Some(ex) = schema.get("default") {
        return ex.clone();
    }
    if let Some(r) = schema.get("$ref").and_then(|v| v.as_str()) {
        if let Some(name) = r.strip_prefix("#/components/schemas/").or_else(|| r.strip_prefix("#/definitions/")) {
            let target = root.pointer(&format!("/components/schemas/{name}")).or_else(|| root.pointer(&format!("/definitions/{name}")));
            if let Some(t) = target {
                return sample_from_schema(root, t, depth + 1);
            }
        }
        return Value::Null;
    }
    if let Some(all) = schema.get("allOf").and_then(|v| v.as_array()) {
        let mut obj = serde_json::Map::new();
        for part in all {
            if let Value::Object(m) = sample_from_schema(root, part, depth + 1) {
                obj.extend(m);
            }
        }
        return Value::Object(obj);
    }
    match schema.get("type").and_then(|t| t.as_str()).unwrap_or("") {
        "object" => {
            let mut map = serde_json::Map::new();
            if let Some(props) = schema["properties"].as_object() {
                for (k, v) in props {
                    map.insert(k.clone(), sample_from_schema(root, v, depth + 1));
                }
            }
            Value::Object(map)
        }
        "array" => Value::Array(vec![sample_from_schema(root, &schema["items"], depth + 1)]),
        "integer" | "number" => json!(0),
        "boolean" => json!(false),
        "string" => {
            let fmt = schema.get("format").and_then(|f| f.as_str()).unwrap_or("");
            if fmt == "date-time" {
                json!("2024-01-01T00:00:00Z")
            } else {
                json!("")
            }
        }
        _ => Value::Null,
    }
}

fn import_openapi(conn: &Connection, value: &Value) -> Result<ImportSummary, String> {
    let is_v3 = value.get("openapi").is_some();
    let title = value["info"]["title"].as_str().unwrap_or("导入的 OpenAPI");
    let desc = value["info"]["description"].as_str().unwrap_or("");
    let project = create_project(conn, title, desc)?;
    let mut summary = ImportSummary { format: "openapi".into(), project_id: project.id, ..Default::default() };

    let base_url = if is_v3 {
        value["servers"][0]["url"].as_str().unwrap_or("").trim_end_matches('/').to_string()
    } else {
        let scheme = value["schemes"][0].as_str().unwrap_or("https");
        let host = value["host"].as_str().unwrap_or("localhost");
        let base = value["basePath"].as_str().unwrap_or("");
        format!("{scheme}://{host}{base}").trim_end_matches('/').to_string()
    };
    if base_url.contains('{') {
        summary.warnings.push("OpenAPI 的 servers.url 含有变量，已按原始文本拼接，请手动替换占位符".into());
    }

    let mut folder_cache: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    if let Some(paths) = value["paths"].as_object() {
        for (path, path_item) in paths {
            let path_methods = ["get", "post", "put", "delete", "patch", "head", "options"];
            // path 级参数
            let path_params = path_item["parameters"].as_array().cloned().unwrap_or_default();
            for method in path_methods {
                let op = &path_item[method];
                if op.is_null() {
                    continue;
                }
                let name = op["summary"]
                    .as_str()
                    .or_else(|| op["operationId"].as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("{method_upper} {path}", method_upper = method.to_uppercase()));
                let tag = op["tags"][0].as_str().unwrap_or("默认分组").to_string();
                let folder_id = match folder_cache.get(&tag) {
                    Some(id) => *id,
                    None => {
                        let f = db::save_folder(conn, &Folder { project_id: project.id, parent_id: 0, name: tag.clone(), ..Default::default() })
                            .map_err(|e| e.to_string())?;
                        summary.folder_count += 1;
                        folder_cache.insert(tag.clone(), f.id);
                        f.id
                    }
                };

                let mut spec = RequestSpec { method: method.to_uppercase(), url: format!("{base_url}{path}"), ..Default::default() };
                let description = op["description"].as_str().unwrap_or("").to_string();

                let mut params: Vec<Value> = path_params.clone();
                if let Some(arr) = op["parameters"].as_array() {
                    params.extend(arr.clone());
                }
                for p in params {
                    let pname = p["name"].as_str().unwrap_or("");
                    if pname.is_empty() {
                        continue;
                    }
                    let sample = sample_from_schema(value, &p["schema"], 0);
                    let sample_str = match &sample {
                        Value::String(s) => s.clone(),
                        other if !other.is_null() => other.to_string(),
                        _ => match p.get("example") {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Null) | None => String::new(),
                            Some(e) => e.to_string(),
                        },
                    };
                    match p["in"].as_str().unwrap_or("") {
                        "query" => spec.query.push(KeyValue::new(pname, sample_str)),
                        "header" => spec.headers.push(KeyValue::new(pname, sample_str)),
                        _ => {}
                    }
                }

                if is_v3 {
                    if let Some(content) = op["requestBody"]["content"].as_object() {
                        let (ctype, media) = if let Some(m) = content.get("application/json") {
                            ("json", m)
                        } else if let Some(m) = content.get("application/xml") {
                            ("xml", m)
                        } else if let Some(m) = content.get("application/x-www-form-urlencoded") {
                            ("urlencoded", m)
                        } else if let Some((k, m)) = content.iter().next() {
                            (if k.contains("json") { "json" } else { "text" }, m)
                        } else {
                            ("", &Value::Null)
                        };
                        match ctype {
                            "json" => {
                                spec.body_type = "json".into();
                                spec.body = serde_json::to_string_pretty(&sample_from_schema(value, &media["schema"], 0)).unwrap_or_default();
                            }
                            "xml" => {
                                spec.body_type = "xml".into();
                                spec.body = media["schema"]["xml"]["example"].as_str().unwrap_or("<root/>").to_string();
                            }
                            "urlencoded" => {
                                spec.body_type = "urlencoded".into();
                                if let Some(props) = media["schema"]["properties"].as_object() {
                                    for (k, v) in props {
                                        let sv = sample_from_schema(value, v, 1);
                                        spec.urlencoded.push(KeyValue::new(k.clone(), if sv.is_null() { String::new() } else { sv.to_string().trim_matches('"').to_string() }));
                                    }
                                }
                            }
                            "text" if !ctype.is_empty() => {
                                spec.body_type = "text".into();
                                spec.body = media["example"].as_str().unwrap_or("").to_string();
                            }
                            _ => {}
                        }
                    }
                } else if let Some(arr) = op["parameters"].as_array() {
                    // Swagger 2: body 参数
                    if let Some(body_param) = arr.iter().find(|p| p["in"].as_str() == Some("body")) {
                        spec.body_type = "json".into();
                        spec.body = serde_json::to_string_pretty(&sample_from_schema(value, &body_param["schema"], 0)).unwrap_or_default();
                    }
                }

                db::save_api(
                    conn,
                    &ApiDoc { project_id: project.id, folder_id, name, description: description.clone(), spec, ..Default::default() },
                )
                .map_err(|e| e.to_string())?;
                summary.api_count += 1;
            }
        }
    }
    Ok(summary)
}

/// 导入集合。format: auto | apistudio | postman | openapi。导入总是新建一个项目，避免污染现有数据。
pub fn import_collection(conn: &Connection, _project_id: i64, format: &str, content: &str) -> Result<ImportSummary, String> {
    let value: Value = serde_json::from_str(content).map_err(|e| format!("内容不是合法 JSON: {e}"))?;
    let detected = match format {
        "auto" | "" => {
            if value.get("openapi").is_some() || value.get("swagger").is_some() {
                "openapi"
            } else if value.get("format").and_then(|f| f.as_str()) == Some("qingqiuhu-apistudio") {
                "apistudio"
            } else if value.get("item").is_some() {
                "postman"
            } else {
                return Err("无法识别导入格式，请确认是 Apistudio 导出、Postman Collection v2.1 或 OpenAPI/Swagger JSON".into());
            }
        }
        "openapi" | "swagger" => "openapi",
        "postman" => "postman",
        "apistudio" | "apipost" => "apistudio",
        other => return Err(format!("不支持的导入格式: {other}")),
    };
    match detected {
        "openapi" => import_openapi(conn, &value),
        "postman" => import_postman(conn, &value),
        _ => import_own(conn, &value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSettings;

    fn mem_conn() -> Connection {
        db::init_memory().unwrap()
    }

    #[test]
    fn generate_curl_for_json_post() {
        let spec = RequestSpec {
            method: "POST".into(),
            url: "https://api.example.com/v1/users".into(),
            query: vec![KeyValue::new("debug", "1")],
            headers: vec![KeyValue::new("X-Token", "{{tok}}")],
            auth: AuthConfig { auth_type: "bearer".into(), bearer_token: "{{tok}}".into(), ..Default::default() },
            body_type: "json".into(),
            body: r#"{"name":"牛叔"}"#.into(),
            ..Default::default()
        };
        let vars = vec![KeyValue::new("tok", "abc")];
        let code = generate_code(&spec, &vars, "curl").unwrap();
        assert!(code.contains("curl -X POST"));
        assert!(code.contains("-H 'X-Token: abc'"));
        assert!(code.contains("-H 'Authorization: Bearer abc'"));
        assert!(code.contains("-H 'Content-Type: application/json'"));
        assert!(code.contains(r#"-d '{"name":"牛叔"}'"#));
        assert!(code.contains("https://api.example.com/v1/users?debug=1"));
    }

    #[test]
    fn parse_curl_command() {
        let cmd = r#"curl -X POST 'https://api.example.com/v1/login?debug=1' -H 'Content-Type: application/json' -H "X-Token: abc" -d '{"user":"a","pwd":"b"}' -u admin:secret"#;
        let spec = parse_curl(cmd).unwrap();
        assert_eq!(spec.method, "POST");
        assert_eq!(spec.url, "https://api.example.com/v1/login");
        assert!(spec.query.iter().any(|q| q.key == "debug" && q.value == "1"));
        assert_eq!(spec.body_type, "json");
        assert_eq!(spec.body, r#"{"user":"a","pwd":"b"}"#);
        assert!(spec.headers.iter().any(|h| h.key == "X-Token" && h.value == "abc"));
        assert_eq!(spec.auth.auth_type, "basic");
        assert_eq!(spec.auth.basic_username, "admin");
        assert_eq!(spec.auth.basic_password, "secret");
    }

    #[test]
    fn import_postman_collection_creates_project_folders_and_apis() {
        let conn = mem_conn();
        let collection = json!({
            "info": { "name": "示例集合", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" },
            "item": [
                {
                    "name": "用户",
                    "item": [
                        {
                            "name": "获取用户",
                            "request": {
                                "method": "GET",
                                "header": [{ "key": "X-Token", "value": "{{tok}}" }],
                                "url": { "raw": "https://api.example.com/users?id=1", "query": [{ "key": "id", "value": "1" }] },
                                "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "{{tok}}" }] }
                            }
                        },
                        {
                            "name": "创建用户",
                            "request": {
                                "method": "POST",
                                "header": [],
                                "url": "https://api.example.com/users",
                                "body": { "mode": "raw", "raw": "{\"name\":\"a\"}", "options": { "raw": { "language": "json" } } }
                            },
                            "event": [{ "listen": "test", "script": { "exec": ["pm.test('ok', function(){});"] } }]
                        }
                    ]
                }
            ],
            "variable": [{ "key": "tok", "value": "abc" }]
        });
        let summary = import_collection(&conn, 0, "auto", &collection.to_string()).unwrap();
        assert_eq!(summary.format, "postman");
        assert_eq!(summary.api_count, 2);
        assert_eq!(summary.folder_count, 1);
        assert_eq!(summary.env_count, 1);
        let apis = db::list_apis(&conn, summary.project_id).unwrap();
        assert_eq!(apis.len(), 2);
        let created = apis.iter().find(|a| a.name == "创建用户").unwrap();
        assert_eq!(created.spec.body_type, "json");
        assert_eq!(created.spec.method, "POST");
        assert_eq!(created.spec.post_script, "pm.test('ok', function(){});");
        let get = apis.iter().find(|a| a.name == "获取用户").unwrap();
        assert_eq!(get.spec.auth.auth_type, "bearer");
        assert_eq!(get.spec.auth.bearer_token, "{{tok}}");
        assert!(get.spec.query.iter().any(|q| q.key == "id" && q.value == "1"));
        assert!(get.folder_id != 0, "应挂到「用户」目录下");
    }

    #[test]
    fn import_openapi_creates_apis_with_sample_body() {
        let conn = mem_conn();
        let doc = json!({
            "openapi": "3.0.0",
            "info": { "title": "订单服务", "version": "1.0.0" },
            "servers": [{ "url": "https://orders.example.com/api" }],
            "paths": {
                "/orders/{id}": {
                    "get": {
                        "summary": "查询订单",
                        "tags": ["订单"],
                        "parameters": [
                            { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                            { "name": "verbose", "in": "query", "schema": { "type": "boolean", "default": true } }
                        ]
                    },
                    "post": {
                        "summary": "创建订单",
                        "tags": ["订单"],
                        "requestBody": {
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "properties": {
                                            "sku": { "type": "string", "example": "A-1" },
                                            "count": { "type": "integer", "example": 2 }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
        let summary = import_collection(&conn, 0, "auto", &doc.to_string()).unwrap();
        assert_eq!(summary.format, "openapi");
        assert_eq!(summary.api_count, 2);
        assert_eq!(summary.folder_count, 1);
        let apis = db::list_apis(&conn, summary.project_id).unwrap();
        let get = apis.iter().find(|a| a.name == "查询订单").unwrap();
        assert_eq!(get.spec.url, "https://orders.example.com/api/orders/{id}");
        assert!(get.spec.query.iter().any(|q| q.key == "verbose" && q.value == "true"));
        let post = apis.iter().find(|a| a.name == "创建订单").unwrap();
        assert_eq!(post.spec.body_type, "json");
        let body: Value = serde_json::from_str(&post.spec.body).unwrap();
        assert_eq!(body["sku"], "A-1");
        assert_eq!(body["count"], 2);
    }

    #[test]
    fn export_and_reimport_own_format_roundtrips() {
        let conn = mem_conn();
        let project = db::list_projects(&conn).unwrap().into_iter().next().unwrap();
        let api = db::save_api(
            &conn,
            &ApiDoc {
                project_id: project.id,
                name: "登录".into(),
                spec: RequestSpec {
                    method: "POST".into(),
                    url: "https://api.example.com/login".into(),
                    body_type: "json".into(),
                    body: "{}".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        assert!(api.id > 0);
        let exported = export_project(&conn, project.id, "apistudio").unwrap();
        let summary = import_collection(&conn, 0, "auto", &exported).unwrap();
        assert_eq!(summary.api_count, 1);
        assert_ne!(summary.project_id, project.id, "导入应新建项目");
        let _ = AppSettings::default();
    }

    #[test]
    fn export_postman_has_items() {
        let conn = mem_conn();
        let project = db::list_projects(&conn).unwrap().into_iter().next().unwrap();
        db::save_api(&conn, &ApiDoc { project_id: project.id, name: "ping".into(), spec: RequestSpec { method: "GET".into(), url: "https://x.test/ping".into(), ..Default::default() }, ..Default::default() }).unwrap();
        let out = export_project(&conn, project.id, "postman").unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["info"]["schema"], "https://schema.getpostman.com/json/collection/v2.1.0/collection.json");
        assert_eq!(v["item"][0]["name"], "ping");
        assert_eq!(v["item"][0]["request"]["method"], "GET");
    }
    #[test]
    fn generate_code_supports_all_languages() {
        let spec = RequestSpec {
            method: "POST".into(),
            url: "https://api.example.com/v1/users?debug=1".into(),
            headers: vec![KeyValue::new("X-Token", "abc"), KeyValue::new("Content-Type", "application/json")],
            body_type: "json".into(),
            body: r#"{"name":"牛叔"}"#.into(),
            ..Default::default()
        };
        let vars: Vec<KeyValue> = Vec::new();
        for lang in [
            "curl", "http", "fetch", "axios", "python", "java_http", "java_okhttp", "kotlin", "csharp", "php", "ruby", "go",
            "rust", "swift", "dart", "win_shell",
        ] {
            let code = generate_code(&spec, &vars, lang).unwrap_or_else(|e| panic!("{lang} 生成失败: {e}"));
            assert!(code.to_uppercase().contains("POST"), "{lang} 缺少方法");
            if lang == "http" {
                assert!(code.contains("POST /v1/users?debug=1 HTTP/1.1"), "http 缺少请求行");
                assert!(code.contains("Host: api.example.com"), "http 缺少 Host");
            } else {
                assert!(code.contains("https://api.example.com/v1/users?debug=1"), "{lang} 缺少 URL");
            }
            assert!(code.contains("X-Token"), "{lang} 缺少请求头");
            assert!(code.contains("牛叔"), "{lang} 缺少请求体");
        }
        assert!(generate_code(&spec, &vars, "unknown").is_err());
    }

}
