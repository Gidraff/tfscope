# Charmbracelet VHS script for tfscope
# Install VHS: https://github.com/charmbracelet/vhs
# Run: vhs assets/demo.tape

Output assets/demo.gif

Set Shell "bash"
Set FontSize 13
Set Width 1440
Set Height 820
Set Padding 16
Set Theme "Catppuccin Mocha"
Set TypingSpeed 35ms

# Launch the feature-rich sample plan
Type "cargo run --quiet -- --demo"
Enter
Sleep 2s

# Help modal and risk-prioritized review
Type "?"
Sleep 1.5s
Escape
Type "r"
Sleep 1.5s

# Inspect sensitive DB changes with redaction on, then reveal and re-mask
Type "/"
Type "aws_db_instance.orders"
Enter
Sleep 1.5s
Type "s"
Sleep 1s
Type "s"
Sleep 700ms
Type "e"
Sleep 1.5s

# Clear search, then explore and re-center the local dependency topology
Escape
Type "g"
Sleep 1.2s
Down
Sleep 700ms
Enter
Sleep 1.2s
Type "["
Sleep 700ms
Type "]"
Sleep 700ms
Type "g"
Sleep 800ms

# Simulate and clear a cascading replacement
Type "/"
Type "aws_vpc.main"
Enter
Sleep 1s
Type "d"
Sleep 1.2s
Type "D"
Sleep 700ms
Escape

# Show module grouping and use the fuzzy command palette to collapse/expand
Type "m"
Sleep 1s
Type ":"
Type "collapse all"
Sleep 1s
Enter
Sleep 800ms
Type ":"
Type "expand all"
Sleep 1s
Enter
Sleep 800ms
Down
Sleep 500ms
Type "m"
Sleep 700ms

# Filter by replacements and reset
Type "4"
Sleep 1.2s
Type "0"
Sleep 700ms

# Demonstrate drift-only filtering in a refresh-only sample plan
Type "q"
Sleep 700ms
Type "sed -n '1,25p' tfscope-impact.md"
Enter
Sleep 2.5s
Type "clear"
Enter
Sleep 500ms
Type "cargo run --quiet -- assets/demo_drift_plan.json"
Enter
Sleep 2s
Type "5"
Sleep 1.5s
Type "0"
Sleep 800ms
Type "q"
Sleep 700ms
