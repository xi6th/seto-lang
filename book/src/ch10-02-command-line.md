# The Command Line

While editing a package, `seto check` is a quick way to get compiler feedback. Run the program
afterward with a sample input when you want feedback about what the code actually does.

## Choose a command for the job

| Command | When to use it |
|---|---|
| `seto hello.seto` | Run one source file. |
| `seto build hello.seto -o hello` | Keep a standalone executable from one source file. |
| `seto run -- Ada` | Run the current package and pass `Ada` to the program. |
| `seto check` | Check the current package without linking. |
| `seto test` | Run the package tests. |
| `seto help build` | Read the installed command's build help. |

## Find the right error

The package command handles dependencies and invokes `setoc` for compilation.
If `seto` cannot locate the compiler, check `SETOC`, the directory containing the `seto`
executable, and `PATH`, in that order. If the compiler reports a source error,
start with the file and line named in its diagnostic.
