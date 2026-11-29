# The Command Line

```text
seto prog.seto [args...]           compile and run (the exit code is the program's)
seto build prog.seto -o prog       compile to an executable
seto asm prog.seto                 write the generated assembly
seto prog.seto --release           wrap on integer overflow instead of trapping
```

Errors print the file, the line and the offending source line:

```text
geometry.seto: error: line 4: function returns i64, found str
     4 |     return "text"
       |     ^^^^^^^^^^^^^
```
