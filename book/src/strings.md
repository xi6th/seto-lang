# Strings and Printing

f-strings take any expression, `{{` and `}}` escapes, and format specs
(`[[fill]align][+][0][width][,][.precision][type]` with types `d x X b o f e E s`).
The values are only borrowed, nothing in the braces is moved. `print` accepts several arguments
and the keywords `sep` and `end`.

```seto
name = "ada"
age = 36
score = 3.14159
print(f"{name} is {age}, next year {age + 1}")
print(f"[{name:>6}] [{name:*^9}] [{age:05}] [{score:8.2f}]")
print(f"{255:x} {255:#<6b}| {1234567:,} {{braces}}")
print("a", "b", 3, sep="-")
print("no newline", end="")
print("!")
```
