# Charmbracelet VHS script for tfscope
# Install VHS: https://github.com
# Run: vhs assets/demo.tape

Output assets/demo.gif

Set Shell "bash"
Set FontSize 14
Set Width 1440
Set Height 820
Set Padding 16
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

# Launch tfscope in zero-config demo mode
Type "cargo run --quiet -- --demo"
Enter
Sleep 1.5s

# 1. Navigate down to inspect the KMS key replacement and its cascading blast radius
Down
Sleep 400ms
Down
Sleep 1.5s

# 2. Move down to aws_db_instance.orders to show secret redaction in the diff
Down
Sleep 1.5s

# 3. Toggle secret masking off ('s') and back on ('s')
Type "s"
Sleep 1.5s
Type "s"
Sleep 800ms

# 4. Find a root resource and simulate its cascading replacement
Type "/"
Type "aws_vpc.main"
Enter
Sleep 700ms
Escape
Sleep 500ms
Type "d"
Sleep 1.5s
Type "D"
Sleep 800ms

# 5. Cycle through the panes to show focused cyan rounded borders
Tab
Sleep 1s
Tab
Sleep 1s
Tab
Sleep 800ms

# 6. Show the module-grouped tree and collapse/expand the root group
Type "m"
Sleep 800ms
Up
Type " "
Sleep 800ms
Type " "
Sleep 800ms
Type "m"
Sleep 800ms

# 7. Filter by destructive/replace actions ('4')
Type "4"
Sleep 1.5s

# 8. Reset filters ('0') and use fuzzy search ('/')
Type "0"
Sleep 600ms
Type "/"
Sleep 300ms
Type "eks"
Sleep 1s
Enter
Sleep 1.2s

# 9. Clear search ('Esc') and export PR impact checklist ('e')
Escape
Sleep 600ms
Type "e"
Sleep 1.5s

# Quit cleanly
Type "q"
Sleep 500ms
