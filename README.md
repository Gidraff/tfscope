# tfscope

**Interactive terminal UI for exploring Terraform & OpenTofu plans, state files, and cascading blast radii.**

![tfscope demo](assets/demo.gif)

Reading a 2,000-line `terraform plan` JSON output or tracing downstream dependencies in `.tfstate` during an incident or PR review is slow and error-prone. `tfscope` turns Terraform/OpenTofu JSON into an interactive 3-pane dependency explorer right in your terminal—with zero cloud credentials required.

## Features

* **Zero-Config Ingestion:** Pipe directly from `terraform show -json` via `stdin`, open local `plan.json` or `.tfstate` files, or test immediately with `--demo`.
* **Topological Blast-Radius Tree:** Powered by `petgraph`, visualizing both upstream dependencies (`depends_on`) and cascading downstream impacts in topological depth order.
* **Secret-Safe Diff & State Inspector:** Automatically masks `before_sensitive` and `after_sensitive` fields as `[REDACTED]` by default, with a single-key toggle (`s`) to reveal when needed.
* **Instant Fuzzy Search & Action Filters:** Filter hundreds of resources in milliseconds using `nucleo-matcher` (`/`) or isolate `create`, `update`, `delete`, and `replace` actions (`1`–`4`).
* **Fuzzy Command Palette (`:` / `Ctrl+p`):** Find and run common actions such as exporting an impact report, sorting by risk, clearing simulated taints, and managing module groups.
* **Interactive What-If Taint Simulator (`d` / `D`):** Simulate replacing any resource, including no-op plan resources and `.tfstate` nodes, and highlight cascading downstream impacts with `[TAINT -/+]` and `[CASCADE -/+]`.
* **Live File Watching (`--watch` / `-w`):** Keep `tfscope` open in a split pane and automatically reload when a plan JSON or `.tfstate` file changes on disk.
* **Collapsible Module-Grouped Tree (`m`):** Group resources by Terraform module prefix (`root`, `module.*`) and fold or expand module groups.
* **Actionable Input Errors:** Get clear guidance for empty input and `.terraform/terraform.tfstate` backend pointer files, including the `terraform state pull | tfscope` workflow.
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

**Watch a saved plan or state file for updates:**
```bash
tfscope --watch plan.json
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
| `Enter` | Toggle selected module in module view, or jump to selected node in Blast Radius pane |
| `Space` | Expand or collapse selected module in module view |
| `Ctrl+d` / `Ctrl+u` | Scroll Diff / Attribute pane |
| `?` | Open the keybinding help modal (`Esc` or `?` closes it) |
| `:` / `Ctrl+p` | Open the fuzzy command palette (`Enter` executes; `Esc` cancels) |
| `/` | Fuzzy search resources by address or type |
| `1` / `2` / `3` / `4` | Filter by action (`+` Create, `~` Update, `-` Delete, `-/+` Replace) |
| `5` | Filter to drifted resources in refresh-only plans |
| `r` | Toggle sorting by risk score (highest risk first) |
| `g` | Toggle local dependency topology view; use `j` / `k` and `Enter` to re-center |
| `[` / `]` | Navigate backward / forward through inspection history |
| `0` / `Esc` | Reset active filters and risk sorting / exit search |
| `s` | Toggle sensitive value redaction (`[MASKED]` / `[REVEALED]`) |
| `d` / `D` | Toggle simulated taint on selected resource / clear all simulated taints |
| `m` | Toggle module-grouped tree view |
| `c` / `C` | Collapse all modules / expand all modules |
| `e` | Export selected blast radius and plan-wide risk summary to `tfscope-impact.md` |
| `q` | Quit |

Risk scores start at 1 for create/update and 2 for delete/replace. Critical stateful
resource types, IAM policies, and open `0.0.0.0/0` ingress each add 3 points; three
or more downstream dependents add 2 points. Scores of 4 or higher receive `[HIGH RISK]`.

## Architecture

```text
src/
├── parser/   # Unified ResourceNode normalization for plan.json & .tfstate v4
├── graph/    # petgraph DAG construction & topological blast-radius traversal
└── tui/      # Ratatui 3-pane UI, secret-redacting diff renderer, and input loop
```

## License

MIT
