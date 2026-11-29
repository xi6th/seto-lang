# Files and the Console

Start by running the example from the same directory as the file it reads. If it reports that
the file is missing, check your working directory first. It can differ from the directory
where the source file is saved.

## Handle file errors at the point of use

`read_file(path)` returns a `Result` holding the whole file as a string or an error message.
Save this as `show_file.seto` and run it from a directory containing `notes.txt`.

```seto
match read_file("notes.txt"):
    case Ok(text):
        print(text)
    case Err(error):
        print(error)
```

Run it again with the file absent to exercise the error branch. Relative paths are interpreted
from the directory where the program runs.

## Write text and read the console

`write_file(path, text)` replaces the destination contents and returns either a byte count or
an error. Inspect the result before reporting that a save succeeded.

Use [Printing and Input](ch02-05-printing-and-input.md) for interactive input. Whole-file reads
are convenient for small inputs when you can hold the entire contents in memory.
