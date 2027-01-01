use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::Value;

fn parse_csp_directives(csp: &Value) -> BTreeMap<String, String> {
    let map = csp
        .as_object()
        .expect("app.security.csp must be a JSON object of directives");

    map.iter()
        .map(|(directive, val)| {
            let rendered = match val {
                Value::String(s) => s.clone(),
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                other => panic!("unexpected CSP directive value for {directive}: {other}"),
            };
            (directive.clone(), rendered)
        })
        .collect()
}

#[test]
fn tauri_conf_enforces_strict_csp_and_disables_global_tauri() {
    let raw = include_str!("../tauri.conf.json");
    let conf: Value = serde_json::from_str(raw).expect("valid tauri.conf.json");

    let app = conf.get("app").expect("app section must exist");
    assert_ne!(
        app.get("withGlobalTauri").and_then(Value::as_bool),
        Some(true),
        "app.withGlobalTauri must not be true"
    );

    let csp_val = app
        .get("security")
        .and_then(|s| s.get("csp"))
        .expect("app.security.csp must exist");
    assert!(!csp_val.is_null(), "app.security.csp must not be null");

    let directives = parse_csp_directives(csp_val);

    // 阶段 2a 精确断言：img-src 仅放行 data:，style-src 仅放行 'unsafe-inline'（用于拖拽动态位移样式），
    // script-src 保持 'self' 不变，其余指令一字不改且无多余指令
    let expected: BTreeMap<String, String> = [
        ("default-src", "'self'"),
        ("script-src", "'self'"),
        ("style-src", "'self' 'unsafe-inline'"),
        ("img-src", "'self' data:"),
        ("font-src", "'self'"),
        ("connect-src", "ipc: http://ipc.localhost"),
        ("object-src", "'none'"),
        ("base-uri", "'self'"),
        ("form-action", "'none'"),
        ("frame-src", "'none'"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();

    assert_eq!(
        directives, expected,
        "CSP directives must strictly match Stage 2a baseline"
    );

    let csp_text = directives
        .iter()
        .map(|(k, v)| format!("{k} {v}"))
        .collect::<Vec<_>>()
        .join("; ");

    // 全局禁止项保持不变
    for forbidden in ["*", "https:", "'unsafe-eval'"] {
        assert!(
            !csp_text.contains(forbidden),
            "CSP must not contain forbidden token {forbidden}, got: {csp_text}"
        );
    }

    // 除 img-src 外，任何指令仍严禁出现 data:
    // 除 style-src 外，任何指令（尤其 script-src）仍严禁出现 'unsafe-inline'
    for (directive, value) in &directives {
        if directive != "img-src" {
            assert!(
                !value.contains("data:"),
                "CSP directive {directive} must not allow data:, got: {value}"
            );
        }
        if directive != "style-src" {
            assert!(
                !value.contains("'unsafe-inline'"),
                "CSP directive {directive} must not allow 'unsafe-inline', got: {value}"
            );
        }
    }

    let without_ipc_localhost = csp_text.replace("http://ipc.localhost", "");
    assert!(
        !without_ipc_localhost.contains("http:"),
        "CSP must not contain any http: origin other than http://ipc.localhost, got: {csp_text}"
    );
}

#[test]
fn capabilities_contain_only_minimal_whitelisted_permissions() {
    let caps_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let mut permissions = BTreeSet::new();
    let mut file_count = 0usize;

    for entry in fs::read_dir(&caps_dir).expect("capabilities directory must exist") {
        let path = entry.expect("valid dir entry").path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        file_count += 1;
        let content = fs::read_to_string(&path).expect("read capability json");
        let parsed: Value = serde_json::from_str(&content).expect("valid capability json");
        let list = parsed
            .get("permissions")
            .and_then(Value::as_array)
            .expect("capability must have permissions array");

        for item in list {
            let perm = match item {
                Value::String(s) => s.clone(),
                Value::Object(obj) => obj
                    .get("identifier")
                    .and_then(Value::as_str)
                    .expect("permission object must have identifier")
                    .to_string(),
                other => panic!("unexpected permission entry: {other}"),
            };
            permissions.insert(perm);
        }
    }

    assert!(
        file_count > 0,
        "at least one capability json must exist in capabilities/"
    );

    let forbidden_prefixes = [
        "shell:",
        "opener:",
        "fs:",
        "http:",
        "process:",
        "global-shortcut:",
        "autostart:",
    ];
    for perm in &permissions {
        for prefix in forbidden_prefixes {
            assert!(
                !perm.starts_with(prefix),
                "forbidden capability permission prefix {prefix} found in {perm}"
            );
        }
        if perm.starts_with("core:") {
            assert_eq!(
                perm, "core:event:allow-listen",
                "only core:event:allow-listen is allowed among core:* permissions, got: {perm}"
            );
        }
    }

    let expected = BTreeSet::from([
        "allow-list-apps".to_string(),
        "allow-rescan-apps".to_string(),
        "allow-launch-app".to_string(),
        "allow-get-app-status".to_string(),
        "allow-set-autostart".to_string(),
        "allow-hide-window".to_string(),
        "allow-save-layout".to_string(),
        "allow-update-settings".to_string(),
        "core:event:allow-listen".to_string(),
    ]);
    assert_eq!(
        permissions, expected,
        "capabilities permissions must exactly equal {expected:?}"
    );
}

#[test]
fn cargo_toml_forbids_high_risk_plugins() {
    let raw = include_str!("../Cargo.toml");
    for forbidden in [
        "tauri-plugin-shell",
        "tauri-plugin-opener",
        "tauri-plugin-fs",
        "tauri-plugin-http",
    ] {
        assert!(
            !raw.contains(forbidden),
            "Cargo.toml must not depend on {forbidden}"
        );
    }
}

#[test]
fn single_instance_plugin_is_registered_first() {
    let raw = include_str!("../src/lib.rs");
    let after_first = raw
        .split_once(".plugin(")
        .expect("lib.rs must register at least one plugin")
        .1
        .trim_start();
    assert!(
        after_first.starts_with("tauri_plugin_single_instance"),
        "the first registered plugin must be tauri_plugin_single_instance, found: {}",
        after_first.chars().take(60).collect::<String>()
    );
}
