use clap::Parser;
use color_eyre::{eyre::eyre, Result};
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;

mod graph;
mod parser;
mod tui;
mod watcher;

#[derive(Parser, Debug)]
#[command(author, version, about)]
struct Cli {
    /// Path to Terraform/OpenTofu plan.json or .tfstate file
    #[arg(value_name = "FILE")]
    file: Option<PathBuf>,

    /// Launch with built-in sample infrastructure data
    #[arg(long)]
    demo: bool,

    /// Reload the file when it changes on disk
    #[arg(short, long)]
    watch: bool,
}

fn main() -> Result<()> {
    color_eyre::install()?;
    let cli = Cli::parse();

    if cli.watch && cli.demo {
        return Err(eyre!(
            "--watch cannot be combined with --demo; provide a file path."
        ));
    }
    if cli.watch && cli.file.is_none() {
        return Err(eyre!(
            "--watch requires a file path and cannot watch piped stdin."
        ));
    }
    if cli.watch && !io::stdout().is_terminal() {
        return Err(eyre!("--watch requires an interactive terminal on stdout."));
    }

    let source_name = if cli.demo {
        "demo".to_owned()
    } else if let Some(path) = cli.file.as_ref() {
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    } else {
        "stdin".to_owned()
    };

    let watch = if cli.watch {
        Some(watcher::watch_file(
            cli.file
                .as_deref()
                .ok_or_else(|| eyre!("--watch requires a file path."))?,
        )?)
    } else {
        None
    };

    let raw_json = if cli.demo {
        include_str!("../tests/fixtures/demo_plan.json").to_string()
    } else if let Some(path) = cli.file.as_ref() {
        fs::read_to_string(path)?
    } else if !io::stdin().is_terminal() {
        let mut buffer = String::new();
        io::stdin().read_to_string(&mut buffer)?;
        buffer
    } else {
        eprintln!("Error: Provide a file path, pipe JSON via stdin, or pass --demo.");
        std::process::exit(1);
    };

    let resources = parser::parse_terraform_json(&raw_json)?;
    let graph = graph::DependencyGraph::new(resources);
    if io::stdout().is_terminal() {
        tui::run(graph, source_name, watch)?;
    } else {
        println!(
            "Parsed {} resources with {} dependency edges.",
            graph.graph().node_count(),
            graph.graph().edge_count()
        );
    }
    Ok(())
}
