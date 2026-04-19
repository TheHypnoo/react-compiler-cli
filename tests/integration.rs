//! Integration tests — run the compiled binary against the fixture projects
//! and assert on the JSON output.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> PathBuf {
    // Cargo sets CARGO_BIN_EXE_<name> for integration tests.
    PathBuf::from(env!("CARGO_BIN_EXE_react-compiler-cli"))
}

fn fixtures_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn scan_json(fixture: &str, extra_args: &[&str]) -> Value {
    let out = Command::new(bin())
        .arg("scan")
        .arg(fixtures_root().join(fixture))
        .arg("--format")
        .arg("json")
        .args(extra_args)
        .output()
        .expect("running binary");
    assert!(
        out.status.success(),
        "binary failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("parsing JSON output")
}

fn status_counts(report: &Value) -> &serde_json::Map<String, Value> {
    report["summary"]["byStatus"].as_object().expect("byStatus object")
}

#[test]
fn vite_enabled_reports_compiler_on() {
    let report = scan_json("vite-enabled", &[]);
    assert_eq!(report["project"]["compiler"]["enabled"], Value::Bool(true));
    assert_eq!(report["project"]["compiler"]["mode"], "infer");

    let counts = status_counts(&report);
    assert_eq!(counts["enabled"], 4);
    assert_eq!(counts["opted-out-file"], 0);
    assert_eq!(counts["opted-out-component"], 0);
    assert_eq!(counts["disabled-project"], 0);

    // Expected components: Header, Counter, MemoizedCard, App.
    let files = report["files"].as_array().unwrap();
    let comps = files[0]["components"].as_array().unwrap();
    let names: Vec<&str> = comps.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Header"));
    assert!(names.contains(&"Counter"));
    assert!(names.contains(&"MemoizedCard"));
    assert!(names.contains(&"App"));

    // Counter should have useMemo=1 and useCallback=1.
    let counter = comps
        .iter()
        .find(|c| c["name"] == "Counter")
        .expect("Counter component");
    assert_eq!(counter["manualMemo"]["useMemo"], 1);
    assert_eq!(counter["manualMemo"]["useCallback"], 1);

    // MemoizedCard should be detected as react-memo wrapper.
    let card = comps
        .iter()
        .find(|c| c["name"] == "MemoizedCard")
        .expect("MemoizedCard component");
    assert_eq!(card["kind"], "react-memo");
    assert_eq!(card["manualMemo"]["reactMemo"], true);
}

#[test]
fn opt_out_fixture_distinguishes_file_vs_component_directives() {
    let report = scan_json("opt-out", &[]);
    let counts = status_counts(&report);
    // FileOptOut.tsx has 2 components, both opted-out-file.
    assert_eq!(counts["opted-out-file"], 2);
    // Mixed.tsx: 1 enabled + 1 opted-out-component.
    assert_eq!(counts["enabled"], 1);
    assert_eq!(counts["opted-out-component"], 1);
}

#[test]
fn no_compiler_fixture_marks_all_disabled() {
    let report = scan_json("no-compiler", &[]);
    assert_eq!(report["project"]["compiler"]["enabled"], Value::Bool(false));
    let counts = status_counts(&report);
    assert_eq!(counts["disabled-project"], 1);
    assert_eq!(counts["enabled"], 0);
}

#[test]
fn annotation_mode_fixture() {
    let report = scan_json("annotation", &[]);
    assert_eq!(report["project"]["compiler"]["mode"], "annotation");
    let counts = status_counts(&report);
    assert_eq!(counts["opted-in-component"], 1);
    assert_eq!(counts["disabled-project"], 1);
    assert_eq!(counts["enabled"], 0);
}

#[test]
fn fail_on_issues_exits_nonzero_when_issues_present() {
    let status = Command::new(bin())
        .arg("scan")
        .arg(fixtures_root().join("opt-out"))
        .arg("--format")
        .arg("json")
        .arg("--fail-on-issues")
        .output()
        .expect("running binary");
    assert!(!status.status.success());
    assert_eq!(status.status.code(), Some(1));
}

#[test]
fn fail_on_issues_exits_zero_when_clean() {
    let status = Command::new(bin())
        .arg("scan")
        .arg(fixtures_root().join("vite-enabled"))
        .arg("--format")
        .arg("json")
        .arg("--fail-on-issues")
        .output()
        .expect("running binary");
    assert!(status.status.success());
}

#[test]
fn ai_subcommand_emits_compact_markdown() {
    let out = Command::new(bin())
        .arg("ai")
        .arg(fixtures_root().join("opt-out"))
        .output()
        .expect("running binary");
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    // Structural expectations.
    assert!(s.starts_with("compiler:"), "got: {s}");
    assert!(s.contains("stats:"));
    assert!(s.contains("issues:"));
    // Opt-out fixture: the two file-opted-out and one component-opted-out
    // must show up.
    assert!(s.contains("opted-out-file"));
    assert!(s.contains("opted-out-component"));
    // No JSON braces and much smaller than the full report.
    assert!(!s.contains('{'));
}

#[test]
fn ai_subcommand_json_is_compact() {
    let compact = Command::new(bin())
        .arg("ai")
        .arg(fixtures_root().join("opt-out"))
        .arg("--json")
        .output()
        .expect("running binary");
    assert!(compact.status.success());
    let full = Command::new(bin())
        .arg("scan")
        .arg(fixtures_root().join("opt-out"))
        .arg("--format")
        .arg("json")
        .output()
        .expect("running binary");
    assert!(full.status.success());
    // Compact output must be strictly smaller than the full pretty-printed JSON.
    assert!(compact.stdout.len() < full.stdout.len());
    // And still parseable.
    let v: Value = serde_json::from_slice(&compact.stdout).expect("valid JSON");
    assert!(v["compiler"]["enabled"].is_boolean());
    assert_eq!(v["stats"]["opted-out-file"], 2);
}

#[test]
fn scan_summary_flag_emits_compact_json() {
    let out = Command::new(bin())
        .arg("scan")
        .arg(fixtures_root().join("vite-enabled"))
        .arg("--summary")
        .output()
        .expect("running binary");
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    // Summary payload has no per-file/per-component full records.
    assert!(v.get("files").is_none());
    // But it has the summary stats.
    assert_eq!(v["stats"]["enabled"], 4);
}

#[test]
fn issues_only_drops_clean_enabled_components() {
    let out = Command::new(bin())
        .arg("scan")
        .arg(fixtures_root().join("vite-enabled"))
        .arg("--format")
        .arg("json")
        .arg("--issues-only")
        .output()
        .expect("running binary");
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    // vite-enabled fixture has 4 components. Header and App are plain-enabled
    // with no manual memo — they should be dropped. Counter (useMemo/useCallback)
    // and MemoizedCard (React.memo) must survive.
    let files = v["files"].as_array().unwrap();
    let names: Vec<String> = files
        .iter()
        .flat_map(|f| f["components"].as_array().unwrap())
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"Counter".to_string()));
    assert!(names.contains(&"MemoizedCard".to_string()));
    assert!(!names.contains(&"Header".to_string()));
    assert!(!names.contains(&"App".to_string()));
}

#[test]
fn monorepo_fixture_reports_workspaces_independently() {
    let report = scan_json("monorepo", &[]);

    // Root itself has no compiler config.
    assert_eq!(report["project"]["compiler"]["enabled"], Value::Bool(false));

    let workspaces = report["project"]["workspaces"]
        .as_array()
        .expect("workspaces array");
    assert_eq!(workspaces.len(), 3);

    let by_name: std::collections::HashMap<&str, &Value> = workspaces
        .iter()
        .map(|w| (w["name"].as_str().unwrap(), w))
        .collect();

    // apps/a has the compiler dep → enabled
    let a = by_name.get("@mono/app-a").expect("app-a");
    assert_eq!(a["compiler"]["enabled"], Value::Bool(true));
    assert_eq!(a["byStatus"]["enabled"], 1);

    // apps/b has no compiler → disabled-project
    let b = by_name.get("@mono/app-b").expect("app-b");
    assert_eq!(b["compiler"]["enabled"], Value::Bool(false));
    assert_eq!(b["byStatus"]["disabled-project"], 1);
    assert_eq!(b["byStatus"]["enabled"], 0);

    // shared has a component too, no compiler
    let s = by_name.get("@mono/shared").expect("shared");
    assert_eq!(s["componentsFound"], 1);

    // The top-level summary must still tally all files across workspaces.
    let counts = status_counts(&report);
    assert_eq!(counts["enabled"], 1);
    assert_eq!(counts["disabled-project"], 2);
}

#[test]
fn ai_subcommand_surfaces_workspaces_in_monorepo() {
    let out = Command::new(bin())
        .arg("ai")
        .arg(fixtures_root().join("monorepo"))
        .output()
        .expect("running binary");
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("workspaces: 3"), "stdout: {s}");
    assert!(s.contains("@mono/app-a"));
    assert!(s.contains("@mono/app-b"));
}

#[test]
fn cleanup_suggests_removing_manual_memo_on_enabled_project() {
    let out = Command::new(bin())
        .arg("cleanup")
        .arg(fixtures_root().join("vite-enabled"))
        .arg("--json")
        .output()
        .expect("running binary");
    assert!(
        out.status.success(),
        "cleanup failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let hunks = v.as_array().expect("array of hunks");
    // vite-enabled Counter uses useMemo + useCallback — expect 2 hunks.
    assert_eq!(hunks.len(), 2, "hunks: {v}");
    let kinds: Vec<&str> = hunks
        .iter()
        .map(|h| h["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"use-memo"));
    assert!(kinds.contains(&"use-callback"));
    for h in hunks {
        assert_eq!(h["component"], "Counter");
    }
}

#[test]
fn cleanup_emits_nothing_when_compiler_disabled() {
    let out = Command::new(bin())
        .arg("cleanup")
        .arg(fixtures_root().join("no-compiler"))
        .arg("--json")
        .output()
        .expect("running binary");
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(v.as_array().unwrap().len(), 0);
}

#[test]
fn nx_modern_fixture_discovers_project_json_workspaces() {
    let report = scan_json("nx-modern", &[]);

    // Root has no compiler config of its own.
    assert_eq!(report["project"]["compiler"]["enabled"], Value::Bool(false));

    let workspaces = report["project"]["workspaces"]
        .as_array()
        .expect("workspaces array");
    assert_eq!(workspaces.len(), 2, "workspaces: {workspaces:?}");

    let by_name: std::collections::HashMap<&str, &Value> = workspaces
        .iter()
        .map(|w| (w["name"].as_str().unwrap(), w))
        .collect();

    // apps/web has a package.json with the compiler dep → compiler on.
    let web = by_name.get("@nx-fixture/web").expect("web workspace");
    assert_eq!(web["compiler"]["enabled"], Value::Bool(true));
    assert_eq!(web["byStatus"]["enabled"], 1);

    // libs/ui ships only project.json — name falls back to project.json#name
    // and compiler is disabled (no config at that path).
    let ui = by_name.get("ui").expect("ui workspace");
    assert_eq!(ui["compiler"]["enabled"], Value::Bool(false));
    assert_eq!(ui["byStatus"]["disabled-project"], 1);
}

#[test]
fn markdown_output_contains_table_header() {
    let out = Command::new(bin())
        .arg("scan")
        .arg(fixtures_root().join("vite-enabled"))
        .arg("--format")
        .arg("markdown")
        .output()
        .expect("running binary");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("# React Compiler Report"));
    assert!(stdout.contains("| Status | Count |"));
    assert!(stdout.contains("| File | Component | Kind |"));
}
