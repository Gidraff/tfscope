# tfscope

`tfscope` is an interactive Terminal User Interface (TUI) for exploring, analyzing, and visualizing Terraform and OpenTofu plans (`plan.json`) and state files (`.tfstate`). Built in Rust with `ratatui` and `petgraph`, it provides deep visibility into infrastructure changes, dependency graphs, attribute diffs, and blast radius calculations before applying updates.

---

## Features

- **Plan & State Exploration**: Parse and inspect Terraform/OpenTofu JSON plan files or state files interactively.
- **Dependency Graph Visualization**: Analyze resource dependencies and graph topologies powered by `petgraph`.
- **Blast Radius Analysis**: Understand the downstream impact of modifying or destroying specific resources.
- **Attribute Diff Inspector**: View detailed property changes (additions, modifications, and deletions) for each resource.
- **Fast Fuzzy Search**: Lightning-fast resource filtering using `nucleo-matcher`.
- **Demo Mode**: Test drive the UI instantly with built-in sample infrastructure data (`--demo`).

---

## Installation

Ensure you have Rust (edition 2021 or later) installed on your system.

```bash
# Clone the repository
git clone https://github.com/Gidraff/tfscope.git
cd tfscope

# Build and install the binary locally
cargo install --path .
```

---

## Usage

You can load `tfscope` in three ways:

1. **Demo Mode** (no file required):
   ```bash
   tfscope --demo
   ```

2. **Loading a Plan or State JSON File**:
   ```bash
   terraform plan -out=tfplan.binary
   terraform show -json tfplan.binary > plan.json
   tfscope plan.json
   ```

3. **Piping via STDIN**:
   ```bash
   terraform show -json tfplan.binary | tfscope
   ```

---

## Keyboard Shortcuts

| Key | Action |
|-----|--------|
| `q` / `Ctrl+C` | Quit application |
| `↑` / `↓` or `k` / `j` | Navigate resource list / graph |
| `/` | Filter / search resources |
| `Enter` | Inspect selected resource details and diffs |
| `Tab` | Switch between tabs (Overview, Graph, Diff, Blast Radius) |
| `?` | Toggle help overlay |

---

## Project Architecture

- **`src/main.rs`**: CLI entry point and argument parsing using `clap`.
- **`src/parser/`**: Parsers for Terraform JSON plan and state schemas.
- **`src/graph/`**: Dependency graph construction and topological/blast-radius analysis via `petgraph`.
- **`src/tui/`**: TUI layout, event handling, components, and state management powered by `ratatui` and `crossterm`.

---

## Contributing

Contributions are welcome! Please feel free to submit issues or pull requests.

---

## License

Licensed under the [MIT License](LICENSE).
