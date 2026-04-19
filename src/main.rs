mod analyzer;
mod cleanup;
mod cli;
mod config;
mod deep;
mod report;
mod walker;
mod workspace;

use anyhow::{Context, Result};
use clap::Parser;
use mimalloc::MiMalloc;
use rayon::prelude::*;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use cli::{AiArgs, CleanupArgs, Cli, Command, OutputFormat};

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    match cli.command {
        Command::Scan(args) => scan(args),
        Command::Doctor => doctor(),
        Command::Ai(args) => ai(args),
        Command::Cleanup(args) => cleanup(args),
    }
}

fn cleanup(args: CleanupArgs) -> Result<ExitCode> {
    let root = args
        .path
        .canonicalize()
        .with_context(|| format!("invalid path: {}", args.path.display()))?;

    let root_cfg = config::detect(&root, args.config.as_deref())?;
    let workspaces = workspace::discover(&root).unwrap_or_default();
    let resolver = workspace::ConfigResolver::new(root_cfg, workspaces);
    let files = walker::collect_files(&root, &[], &[])?;

    let mut hunks: Vec<cleanup::Hunk> = files
        .par_iter()
        .flat_map(|path| {
            let cfg = resolver.resolve(path);
            cleanup::scan_file(path, &root, cfg).unwrap_or_default()
        })
        .collect();

    hunks.sort_by(|a, b| a.file.cmp(&b.file).then(a.start.cmp(&b.start)));

    if args.apply {
        let (files_modified, hunks_applied) = cleanup::apply(&hunks)?;
        println!(
            "applied {} hunk(s) across {} file(s)",
            hunks_applied, files_modified
        );
        return Ok(ExitCode::SUCCESS);
    }

    let rendered = if args.json {
        serde_json::to_string_pretty(&hunks)?
    } else {
        cleanup::render_text(&hunks)
    };

    let stdout = std::io::stdout();
    let mut handle = stdout.lock();
    handle.write_all(rendered.as_bytes())?;
    if !rendered.ends_with('\n') {
        handle.write_all(b"\n")?;
    }
    Ok(ExitCode::SUCCESS)
}

fn scan(args: cli::ScanArgs) -> Result<ExitCode> {
    let root = args
        .path
        .canonicalize()
        .with_context(|| format!("invalid path: {}", args.path.display()))?;

    let root_cfg = config::detect(&root, args.config.as_deref())?;
    let workspaces = workspace::discover(&root).unwrap_or_default();
    if args.verbose && !workspaces.is_empty() {
        eprintln!(
            "Discovered {} workspaces under {}",
            workspaces.len(),
            root.display()
        );
    }
    let resolver = workspace::ConfigResolver::new(root_cfg.clone(), workspaces);

    let files = walker::collect_files(&root, &args.include, &args.exclude)?;
    if args.verbose {
        eprintln!("Scanning {} files under {}", files.len(), root.display());
    }

    let mut file_reports: Vec<report::FileReport> = files
        .par_iter()
        .filter_map(|path| {
            let cfg = resolver.resolve(path);
            match analyzer::analyze_file(path, &root, cfg) {
                Ok(Some(r)) => Some(r),
                Ok(None) => None,
                Err(e) => {
                    eprintln!("warn: failed to analyze {}: {e:#}", path.display());
                    None
                }
            }
        })
        .collect();

    if args.deep {
        if let Err(e) = deep::enrich(&root, &mut file_reports, args.verbose) {
            eprintln!("warn: --deep mode unavailable: {e:#}");
        }
    }

    let mut report = report::build(&root, root_cfg, resolver.workspaces(), file_reports);

    // Filter AFTER build() so the summary still reflects the full picture.
    if args.issues_only {
        report::filter_issues_only(&mut report.files);
    }

    let rendered = if args.summary {
        report::render_summary_json(&report, usize::MAX)?
    } else {
        match args.format {
            OutputFormat::Json => report::render_json(&report)?,
            OutputFormat::Text => report::render_text(&report),
            OutputFormat::Markdown => report::render_markdown(&report),
        }
    };

    match &args.output {
        Some(path) => {
            fs::write(path, rendered)
                .with_context(|| format!("writing output to {}", path.display()))?;
        }
        None => {
            let stdout = std::io::stdout();
            let mut handle = stdout.lock();
            handle.write_all(rendered.as_bytes())?;
            if !rendered.ends_with('\n') {
                handle.write_all(b"\n")?;
            }
        }
    }

    let has_issues = report.summary.by_status.iter().any(|(status, count)| {
        *count > 0
            && matches!(
                status.as_str(),
                "opted-out-file" | "opted-out-component" | "disabled-project" | "bailed-out"
            )
    });

    if args.fail_on_issues && has_issues {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

fn ai(args: AiArgs) -> Result<ExitCode> {
    let root = args
        .path
        .canonicalize()
        .with_context(|| format!("invalid path: {}", args.path.display()))?;

    let root_cfg = config::detect(&root, args.config.as_deref())?;
    let workspaces = workspace::discover(&root).unwrap_or_default();
    let resolver = workspace::ConfigResolver::new(root_cfg.clone(), workspaces);
    let files = walker::collect_files(&root, &[], &[])?;

    let mut file_reports: Vec<report::FileReport> = files
        .par_iter()
        .filter_map(|path| {
            let cfg = resolver.resolve(path);
            analyzer::analyze_file(path, &root, cfg).ok().flatten()
        })
        .collect();

    if args.deep {
        if let Err(e) = deep::enrich(&root, &mut file_reports, false) {
            eprintln!("warn: --deep mode unavailable: {e:#}");
        }
    }

    let report = report::build(&root, root_cfg, resolver.workspaces(), file_reports);
    let rendered = if args.json {
        report::render_summary_json(&report, args.max_issues)?
    } else {
        report::render_ai_markdown(&report, args.max_issues)
    };

    let stdout = std::io::stdout();
    let mut handle = stdout.lock();
    handle.write_all(rendered.as_bytes())?;
    if !rendered.ends_with('\n') {
        handle.write_all(b"\n")?;
    }
    Ok(ExitCode::SUCCESS)
}

fn doctor() -> Result<ExitCode> {
    let cwd: PathBuf = std::env::current_dir()?;
    let mut ok = true;
    let check = |label: &str, pass: bool, detail: &str| {
        let mark = if pass { "✓" } else { "✗" };
        println!("  {mark} {label:<32} {detail}");
    };

    println!("react-compiler-cli doctor  —  {}", cwd.display());
    println!();

    println!("Project:");
    let root_cfg = match config::detect(&cwd, None) {
        Ok(cfg) => Some(cfg),
        Err(e) => {
            check("React Compiler configured", false, &format!("error: {e}"));
            ok = false;
            None
        }
    };

    let workspaces = workspace::discover(&cwd).unwrap_or_default();
    if let Some(cfg) = &root_cfg {
        if workspaces.is_empty() {
            check(
                "React Compiler configured",
                cfg.enabled,
                &if cfg.enabled {
                    format!(
                        "mode={:?} via {}",
                        cfg.mode,
                        cfg.source
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "(unknown)".into())
                    )
                } else {
                    "no config found".into()
                },
            );
            if !cfg.enabled {
                ok = false;
            }
        } else {
            let enabled_count = workspaces.iter().filter(|w| w.compiler.enabled).count();
            check(
                "Monorepo workspaces",
                enabled_count > 0,
                &format!(
                    "{} workspaces, {} with compiler enabled",
                    workspaces.len(),
                    enabled_count
                ),
            );
            for w in &workspaces {
                let mark = if w.compiler.enabled { "✓" } else { "·" };
                let rel = w
                    .path
                    .strip_prefix(&cwd)
                    .unwrap_or(&w.path)
                    .display()
                    .to_string();
                println!(
                    "    {mark} {:<40} [{}] enabled={} mode={:?}",
                    rel, w.name, w.compiler.enabled, w.compiler.mode
                );
            }
            if enabled_count == 0 {
                ok = false;
            }
        }
    }

    let pkg = cwd.join("package.json");
    check(
        "package.json found",
        pkg.is_file(),
        if pkg.is_file() {
            ""
        } else {
            "(not a React project root?)"
        },
    );

    let plugin = cwd.join("node_modules/babel-plugin-react-compiler");
    let plugin_present = plugin.exists();
    check(
        "babel-plugin-react-compiler",
        plugin_present,
        if plugin_present {
            "installed (--deep available)"
        } else {
            "not installed (--deep disabled)"
        },
    );

    println!();
    println!("Environment:");
    match which::which("node") {
        Ok(p) => check("node", true, &p.display().to_string()),
        Err(_) => {
            check("node", false, "not on PATH (--deep disabled)");
        }
    }

    println!();
    println!("Next steps:");
    if ok && plugin_present {
        println!("  react-compiler-cli ai .            # AI-friendly summary");
        println!("  react-compiler-cli scan . --deep   # run full bailout analysis");
    } else if ok {
        println!("  react-compiler-cli ai .            # AI-friendly summary");
        println!("  npm i -D babel-plugin-react-compiler  # enable --deep mode");
    } else {
        println!("  Install & configure React Compiler:");
        println!("  https://react.dev/learn/react-compiler");
    }

    Ok(ExitCode::SUCCESS)
}
