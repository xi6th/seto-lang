# Seto for VS Code

Syntax highlighting, snippets, compiler errors as squiggles, and a Run button for `.seto` files.

* **Run**: the play button in the editor title bar, `Ctrl+Alt+R`, or "Seto: Run File" (runs `setoc run`).
* **Build**, **Run (release)** and **Show Assembly** are in the command palette.
* Errors from `setoc` appear as squiggles when a file is opened or saved.
* Snippets: `def`, `class`, `forr`, `forpar`, `forparx`, `fore`, `ife`, `match`, `matchopt`, `matchres`, `pf`, `spawn`, `defer`, `extern`.

The compiler is found from the `seto.compilerPath` setting, then `target/release/setoc` or
`target/debug/setoc` in the workspace, then `setoc` on the PATH.

Install from this folder: `./install.sh` (copies it into `~/.vscode/extensions`), then reload VS Code.
