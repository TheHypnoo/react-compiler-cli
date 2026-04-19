use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "react-compiler-cli",
    version,
    about = "Reports which React files and components are processed by React Compiler.",
    long_about = None
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Scan a project and produce a report.
    Scan(ScanArgs),
    /// Inspect environment and project for React Compiler support.
    Doctor,
    /// AI-optimized scan: compact markdown output with only actionable info.
    /// Equivalent to `scan --format markdown --summary --issues-only`.
    Ai(AiArgs),
    /// Suggest removal of manual useMemo/useCallback that the compiler handles.
    /// Use --apply to rewrite files in place.
    Cleanup(CleanupArgs),
}

#[derive(clap::Args, Debug)]
pub struct CleanupArgs {
    /// Root path of the project to scan.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Rewrite files in place. Without this flag, only prints the proposed hunks.
    #[arg(long)]
    pub apply: bool,

    /// Output as JSON instead of text.
    #[arg(long)]
    pub json: bool,

    /// Explicit path to a compiler config file (overrides auto-detection).
    #[arg(long)]
    pub config: Option<PathBuf>,
}

#[derive(clap::Args, Debug)]
pub struct AiArgs {
    /// Root path of the project to scan.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Explicit path to a compiler config file.
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Run babel-plugin-react-compiler via Node to verify bailouts.
    #[arg(long)]
    pub deep: bool,

    /// Maximum number of issues to include in output.
    #[arg(long, default_value_t = 50)]
    pub max_issues: usize,

    /// Output as compact JSON instead of markdown.
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args, Debug)]
pub struct ScanArgs {
    /// Root path of the project to scan.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
    pub format: OutputFormat,

    /// Write output to a file instead of stdout.
    #[arg(long)]
    pub output: Option<PathBuf>,

    /// Glob(s) to include (relative to root).
    #[arg(long, value_delimiter = ',')]
    pub include: Vec<String>,

    /// Glob(s) to exclude (relative to root).
    #[arg(long, value_delimiter = ',')]
    pub exclude: Vec<String>,

    /// Explicit path to a compiler config file (overrides auto-detection).
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Run babel-plugin-react-compiler via Node to verify bailouts. Requires
    /// the plugin installed in the project's node_modules.
    #[arg(long)]
    pub deep: bool,

    /// Exit with code 1 if any file/component has opt-out or bailout issues.
    #[arg(long)]
    pub fail_on_issues: bool,

    /// Emit only summary stats + issues list (drops clean components).
    /// Drastically reduces output size for large projects.
    #[arg(long)]
    pub summary: bool,

    /// Drop components with status=enabled and no manual memoization.
    /// Keeps only actionable entries (opt-out, bail-out, redundant memo).
    #[arg(long)]
    pub issues_only: bool,

    #[arg(long, short = 'v')]
    pub verbose: bool,

    #[arg(long, short = 'q', conflicts_with = "verbose")]
    pub quiet: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum OutputFormat {
    Json,
    Text,
    Markdown,
}
