# tfscope

**Interactive terminal UI for exploring Terraform & OpenTofu plans, state files, and cascading blast radii.**

![tfscope demo](assets/demo.gif)

Reading a 2,000-line `terraform plan` JSON output or tracing downstream dependencies in `.tfstate` during an incident or PR review is slow and error-prone. `tfscope` turns Terraform/OpenTofu JSON into an interactive 3-pane dependency explorer right in your terminal—with zero cloud credentials required.

## Features

* **Zero-Config Ingestion:** Pipe directly from `terraform show -json` via `stdin`, open local `plan.json` or `.tfstate` files, or test immediately with `--demo`.
* **Topological Blast-Radius Tree:** Powered by `petgraph`, visualizing both upstream dependencies (`depends_on`) and cascading downstream impacts in topological depth order.
* **Secret-Safe Diff & State Inspector:** Automatically masks `before_sensitive` and `after_sensitive` fields as `[REDACTED]` by default, with a single-key toggle (`s`) to reveal when needed.
* **Instant Fuzzy Search & Action Filters:** Filter hundreds of resources in milliseconds using `nucleo-matcher` (`/`) or isolate `create`, `update`, `delete`, and `replace` actions (`1`–`4`).
* **One-Key PR Checklist Export:** Press `e` to export a Markdown impact checklist (`tfscope-impact.md`)—with secrets strictly redacted—ready to paste into GitHub/GitLab PR descriptions.

## Installation

### From Source (Cargo)
```bash
cargo install --git https://github.com/Gidraff/tfscope
```

### Build Locally
```bash
https://github.com/Gidraff/tfscope.git
cd tfscope
cargo build --release
```

### Homebrew (macOS & Linux)
```bash
brew install Gidraff/tap/tfscope
```

To upgrade to the latest release later:
```bash
brew upgrade tfscope
```

## Quick Start

Try `tfscope` immediately with the built-in multi-tier AWS sample plan:
```bash
tfscope --demo
```

### Real-World Workflows

**Inspect a Terraform / OpenTofu plan via pipe:**
```bash
terraform plan -out=tfplan
terraform show -json tfplan | tfscope
```

**Open a saved plan JSON or state file directly:**
```bash
tfscope plan.json
tfscope terraform.tfstate
```

## Keybindings

| Key | Action |
| :--- | :--- |
| `j` / `k` or `↑` / `↓` | Navigate resource list |
| `Tab` / `h` / `l` | Switch focus between panes |
| `Enter` | Jump to selected node in Blast Radius pane |
| `Ctrl+d` / `Ctrl+u` | Scroll Diff / Attribute pane |
| `/` | Fuzzy search resources by address or type |
| `1` / `2` / `3` / `4` | Filter by action (`+` Create, `~` Update, `-` Delete, `-/+` Replace) |
| `0` / `Esc` | Reset active filters / exit search |
| `s` | Toggle sensitive value redaction (`[MASKED]` / `[REVEALED]`) |
| `e` | Export selected blast radius to `tfscope-impact.md` |
| `q` | Quit |

## Architecture

```text
src/
├── parser/   # Unified ResourceNode normalization for plan.json & .tfstate v4
├── graph/    # petgraph DAG construction & topological blast-radius traversal
└── tui/      # Ratatui 3-pane UI, secret-redacting diff renderer, and input loop
```

## License

MIT
