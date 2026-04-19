use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::{WalkBuilder, WalkState};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const DEFAULT_EXCLUDES: &[&str] = &[
    "**/node_modules/**",
    "**/dist/**",
    "**/build/**",
    "**/.next/**",
    "**/.turbo/**",
    "**/.cache/**",
    "**/coverage/**",
    "**/out/**",
    "**/.svelte-kit/**",
];

const DEFAULT_INCLUDES: &[&str] = &["**/*.js", "**/*.jsx", "**/*.ts", "**/*.tsx", "**/*.mjs"];

pub fn collect_files(
    root: &Path,
    includes: &[String],
    excludes: &[String],
) -> Result<Vec<PathBuf>> {
    let include_set = build_glob_set(
        if includes.is_empty() {
            DEFAULT_INCLUDES
        } else {
            &[]
        },
        includes,
        "include",
    )?;
    let exclude_set = build_glob_set(DEFAULT_EXCLUDES, excludes, "exclude")?;

    // Parallel walker — `ignore` spawns one closure per thread. We push each
    // match into a shared Vec under a short-lived lock; contention is
    // negligible next to the AST parse step that runs afterwards on the same
    // paths.
    let files: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));
    let include_set = Arc::new(include_set);
    let exclude_set = Arc::new(exclude_set);
    let root_owned = root.to_path_buf();

    WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .follow_links(false)
        .build_parallel()
        .run(|| {
            let files = Arc::clone(&files);
            let include_set = Arc::clone(&include_set);
            let exclude_set = Arc::clone(&exclude_set);
            let root = root_owned.clone();
            Box::new(move |result| {
                let Ok(entry) = result else {
                    return WalkState::Continue;
                };
                if !entry.file_type().is_some_and(|t| t.is_file()) {
                    return WalkState::Continue;
                }
                let path = entry.path();
                let rel = path.strip_prefix(&root).unwrap_or(path);
                if exclude_set.is_match(rel) {
                    return WalkState::Continue;
                }
                if include_set.is_match(rel) {
                    files.lock().unwrap().push(path.to_path_buf());
                }
                WalkState::Continue
            })
        });

    let files = Arc::try_unwrap(files)
        .map_err(|_| anyhow::anyhow!("walker Arc had outstanding refs"))?
        .into_inner()
        .map_err(|e| anyhow::anyhow!("walker mutex poisoned: {e}"))?;
    Ok(files)
}

fn build_glob_set(defaults: &[&str], extras: &[String], label: &str) -> Result<GlobSet> {
    let mut b = GlobSetBuilder::new();
    for g in defaults {
        b.add(Glob::new(g).unwrap());
    }
    for g in extras {
        b.add(Glob::new(g).with_context(|| format!("invalid {label} glob: {g}"))?);
    }
    Ok(b.build()?)
}
