# Generics, Option and Result

Generics are written `class Box[T]` and `def f[T]` and are compiled once per use (no boxing). `Option` and `Result`
are generic enums; `.try_()` returns early on `Err`/`Nothing`.

```seto
class Stack[T]:
    def __init__(self):
        self.items: list[T] = []
    def push(self: mut[Stack[T]], x: T):
        self.items.append(x)
    def pop(self: mut[Stack[T]]) -> T:
        return self.items.pop()

def parse_digit(s: ref[str]) -> Result[i64, str]:
    match s:
        case "1": return Ok(1)
        case "2": return Ok(2)
        case _: return Err("not a digit: " + s)

def add(a: ref[str], b: ref[str]) -> Result[i64, str]:
    x = parse_digit(a).try_()
    y = parse_digit(b).try_()
    return Ok(x + y)

st = Stack[i64]()
st.push(4)
print(st.pop())
print(add("1", "2"))
print(add("1", "x"))
```
