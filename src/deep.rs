//! Optional `--deep` mode: runs babel-plugin-react-compiler via Node on the
//! scanned files to confirm which components compiled successfully and which
//! bailed out.
//!
//! The bridge is a small embedded Node script that loads the babel plugin from
//! the project's own node_modules. If Node or the plugin is missing, the whole
//! enrichment is skipped with a warning.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::report::{DeepResult, FileReport, Status};

const BRIDGE_JS: &str = include_str!("deep_bridge.js");

#[derive(Deserialize)]
struct BridgeFileResult {
    path: String,
    components: Vec<BridgeComponentResult>,
}

#[derive(Deserialize)]
struct BridgeComponentResult {
    name: String,
    line: u32,
    compiled: bool,
    reason: Option<String>,
}

pub fn enrich(root: &Path, files: &mut [FileReport], verbose: bool) -> Result<()> {
    let node = which::which("node").context("`node` not found in PATH")?;

    let plugin = root.join("node_modules/babel-plugin-react-compiler");
    if !plugin.exists() {
        bail!(
            "babel-plugin-react-compiler not installed in {}",
            root.display()
        );
    }

    // Write bridge script to a temp file and pass list of absolute paths.
    let tmp_dir = std::env::temp_dir();
    let script_path = tmp_dir.join(format!(
        "rcc-bridge-{}.js",
        std::process::id()
    ));
    std::fs::write(&script_path, BRIDGE_JS)?;

    let paths: Vec<&str> = files
        .iter()
        .map(|f| f.absolute_path.to_str().unwrap_or(""))
        .filter(|s| !s.is_empty())
        .collect();

    let mut child = Command::new(&node)
        .arg(&script_path)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawning node {}", node.display()))?;

    if let Some(mut stdin) = child.stdin.take() {
        let payload = serde_json::json!({ "files": paths });
        stdin.write_all(payload.to_string().as_bytes())?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("bridge script exited non-zero: {}", stderr);
    }
    if verbose {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.is_empty() {
            eprintln!("[deep] {}", stderr);
        }
    }

    let parsed: Vec<BridgeFileResult> =
        serde_json::from_slice(&output.stdout).context("parsing bridge output")?;

    let mut by_path: HashMap<String, Vec<BridgeComponentResult>> = HashMap::new();
    for file in parsed {
        by_path.insert(file.path, file.components);
    }

    for file in files.iter_mut() {
        let key = file.absolute_path.to_string_lossy().to_string();
        let Some(results) = by_path.get(&key) else {
            continue;
        };
        for c in file.components.iter_mut() {
            if let Some(r) = results.iter().find(|r| {
                r.name == c.name && (r.line as i64 - c.loc.start.line as i64).abs() <= 1
            }) {
                c.deep = Some(DeepResult {
                    compiled: r.compiled,
                    reason: r.reason.clone(),
                });
                if !r.compiled && c.status == Status::Enabled {
                    c.status = Status::BailedOut;
                }
            }
        }
    }

    let _ = std::fs::remove_file(&script_path);
    Ok(())
}
