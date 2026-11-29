# Numbers and Variables

Integers are sized (`i8` `i16` `i32` `i64` `u8` `u16` `u32` `u64`; `int` is `i64`) and floats are `f64`.
Arithmetic traps on overflow (or wraps with `setoc --release`), `//` and `%` truncate toward zero,
`/` is for floats, and nothing converts implicitly: write `f64(x)`, `i32(x)`, `u8(x)`.

```seto
a: u8 = 200
print(a + 55)              # 255; the literal takes the type of a
print(-7 // 2)             # -3, truncating toward zero
print(f64(7) / 2.0)        # 3.5
print(0xFF & 0b1010)       # 10
print(i32(3.99))           # 3: float to int saturates and truncates
print(u8(300))             # 44: int casts wrap
```
