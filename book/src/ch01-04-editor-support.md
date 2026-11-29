# Editor Support

If a line is underlined in your editor, run the file in a terminal and compare the message
with what the editor shows. You can use the terminal output to check which file the compiler
received and where it first got stuck.

Seto source files are plain text, so any editor can edit them. This page covers two things: the official
extension for **Visual Studio Code**, which adds colours, snippets, error markers and a Run button, and the
few settings to make **any other editor** comfortable.

## The Visual Studio Code extension

### Installing it

If VS Code was installed on your machine when you ran the installer from the
[Installation](ch01-01-installation.md) page, the extension is already in. Restart VS Code, or run
**Developer: Reload Window** from the command palette (`Ctrl+Shift+P`), and open any `.seto` file. The
language shown at the right of the status bar changes from *Plain Text* to **Seto**, and the code is
coloured.

To install the extension by hand, find the file `seto.vsix` (it is in the release archive, and in the
source repository as `editors/vscode/seto-0.1.0.vsix`) and run:

```sh
code --install-extension seto-0.1.0.vsix
```

or open the Extensions panel, choose the `...` menu and pick **Install from VSIX...**. The same command
works for VSCodium (`codium`) and Cursor (`cursor`).

From a copy of the source repository you can rebuild the file with `editors/vscode/build-vsix.py`.

### Syntax highlighting

The extension colours keywords (`def`, `class`, `if`, `match`, `return`), built-in types (`i64`, `str`,
`list`, `Option`), function and class names at their definitions and calls, numbers in every notation,
strings, f-strings (including the expressions inside `{}`), decorators such as `@property` and
`@extern`, and comments. It also teaches VS Code the language's editing habits:

- `#` is the comment character, so `Ctrl+/` toggles comments.
- Brackets and quotes are closed automatically as you type the opening one.
- Pressing Enter after a line that ends in a colon indents the next line.
- Blocks can be folded by their indentation.

### Error squiggles

Whenever you open or save a `.seto` file, the extension runs the compiler on it. If the compiler reports
an error, the offending line is underlined in red and the message appears when you hover, and in the
Problems panel (`Ctrl+Shift+M`).

Take this file:

```text
total = 0
for n in [1, 2, 3]:
    total += n
print(totl)
```

Saving it underlines line 4 and reports `unknown variable 'totl'`. Fix the typo, save again, and the marker
disappears. This is the same check `seto check` performs, with the same messages you have seen throughout
this chapter.

Two details are worth knowing:

- **It checks the saved file**, not the text on the screen. An edit you have not saved is invisible to the
  compiler. If something looks wrong, look for the dot on the tab that means *unsaved*.
- **The compiler stops at the first error**, so you see one marker at a time. Fix it, save, and the next
  one (if any) appears.

### Running programs

The Run button (a triangle at the top right of the editor), the keyboard shortcut **`Ctrl+Alt+R`**, and the
command **Seto: Run File** all do the same thing: save the file, open a terminal called *Seto*, and run
`setoc run` on the file there. Output appears in the terminal exactly as if you had typed the command.

The command palette (`Ctrl+Shift+P`, then type `Seto`) offers four commands:

| Command | What it does |
|---|---|
| **Seto: Run File** | Save and run the current file. |
| **Seto: Run File (release)** | The same with `--release` (wrap on overflow, faster code). |
| **Seto: Build File** | Compile to an executable next to the source file, without running it. |
| **Seto: Show Assembly** | Open the generated assembly beside your code. |

*Show Assembly* is a good way to see what the compiler does with what you write; the
[Reading the Generated Assembly](ch11-06-reading-assembly.md) page uses it.

### Snippets

Snippets are short abbreviations that expand into whole constructs. Type the abbreviation and press `Tab`:

| Type | Expands to |
|---|---|
| `def` | a function with typed parameters and a result |
| `class` | a class with `__init__` and one method |
| `defmut` | a method that changes its object (`self: mut[...]`) |
| `forr` | `for i in range(10):` loop |
| `fore` | `for item in items:` loop |
| `ife` | `if` / `else` |
| `match` | `match` with a default `case _:` |
| `matchopt` | `match` on an `Option` (`Some` / `None`) |
| `matchres` | `match` on a `Result` (`Ok` / `Err`) |
| `pf` | `print(f"label: {value}")` |
| `spawn` | start a thread |
| `defer` | run a call when the function exits |
| `extern` | declare a foreign function |

For example, `forr` followed by Tab produces:

```seto
for i in range(10):
    print(i)
```

```text
0
1
2
3
4
5
6
7
8
9
```

The cursor lands on the first placeholder (`i`); typing replaces it everywhere it appears, and Tab moves
to the next placeholder (`10`, then the body).

### Settings

Two settings (open **Settings**, search for `seto`):

| Setting | Default | Meaning |
|---|---|---|
| `seto.compilerPath` | empty | The compiler to use. Empty means: `target/release/setoc` or `target/debug/setoc` in the open folder if it exists (handy when working on the compiler), otherwise `setoc` from your `PATH`. |
| `seto.checkOnSave` | on | Compile the file when it is opened or saved and show errors as squiggles. Turn it off for very large files or a slow machine. |

In `settings.json` they look like this:

```text
{
    "seto.compilerPath": "/home/you/.local/bin/setoc",
    "seto.checkOnSave": true
}
```

### Troubleshooting the extension

**The status bar still says Plain Text.** The extension is not active. Reload the window. If it still
does not appear, open the Extensions panel and search `@installed seto`; if it is not listed, install the
`.vsix` as shown above. You can also click *Plain Text* in the status bar, choose **Configure File
Association for '.seto'**, and pick **Seto**.

**VS Code says it is in Restricted Mode.** The extension declares itself safe for restricted folders, so
highlighting, snippets, squiggles and the Run button all work there. Trusting the folder (the **Manage**
link in the banner) is optional. Note that **Run** executes your program, so only run code you trust.

**There are no squiggles, or a notice says `setoc not found`.** Set `seto.compilerPath` to the full path
of `setoc`, or add its folder to your `PATH` and restart VS Code (programs started from the desktop do not
always see your shell's `PATH`).

**Pressing `Ctrl+S` does not save.** Another extension has claimed that shortcut. Use **File > Save** to
check, then open the Keyboard Shortcuts editor (`Ctrl+K Ctrl+S`), search for `ctrl+s`, and look at which
command is listed first.

## Other editors

Any editor works if it handles two things well:

1. **Four spaces per indent level, never tabs.** The compiler rejects tab characters (`tabs are not
   allowed, indent with spaces`). Set your editor to insert spaces when you press Tab. In an
   [EditorConfig](https://editorconfig.org) file, which many editors read, that is:

   ```text
   [*.seto]
   indent_style = space
   indent_size = 4
   ```

2. **Recognising `.seto` files.** Without a Seto mode, associate `*.seto` with any generic mode that
   understands `#` comments, quoted strings and indentation, and you get usable colours. Do this in your
   editor's file-association settings.

Because errors are plain text of the form `file: error: line N: message`, followed by the source line,
most editors can jump to them if you run `seto check file.seto` from their built-in terminal or build
command.

## Check your understanding

Open your greeting in the editor and verify that it is recognized as Seto. Run the same file
in a terminal to confirm that the editor and shell are using the intended toolchain.

## Summary

- The VS Code extension adds highlighting, editing behaviour, snippets, error squiggles on save, and a Run
  button (`Ctrl+Alt+R`); the installers set it up when they find VS Code.
- The squiggles come from the real compiler and check the saved file, one error at a time.
- `seto.compilerPath` chooses the compiler; `seto.checkOnSave` turns the checking off.
- In any editor, indent with four spaces and never with tabs.

You now have Seto installed, a first program, a first project and an editor. The next chapter, [Common
Programming Concepts](ch02-00-common-concepts.md), teaches the language itself, starting with variables.
