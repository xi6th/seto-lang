# Understanding Ownership

`str` and `list` values have exactly one owner. Using a variable by value *moves* it; reading it
(`len`, `print`, `==`, indexing, `ref[...]` parameters) only borrows. `.clone()` copies explicitly.

```seto
def consume(s: str) -> i64:         # takes ownership
    return len(s)

def peek(s: ref[str]) -> i64:       # only borrows
    return len(s)

def grow(xs: mut[list[str]], extra: ref[str]):
    xs.append(extra.clone())

s = "hello"
print(peek(s))
print(consume(s))                   # s is moved here; using it again is a compile error
names: list[str] = []
grow(names, "ada")
grow(names, "grace")
print(names)
```
