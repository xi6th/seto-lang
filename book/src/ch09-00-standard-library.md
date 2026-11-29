# The Standard Library

Strings, lists, `dict`, math and I/O have short, familiar names. Functions that can fail
return `Option` or `Result`, and `d[k]` for a missing key stops with an error.

```seto
text = "the quick brown fox"
words = text.split()
print(words)
print(", ".join(words))
print(text.upper())
print(text.replace("quick", "slow"))
print(text.find("brown"))
print(words.index("fox"))

counts: dict[str, i64] = {}
for w in ["a", "b", "a", "c", "a"]:
    if w in counts:
        counts[w] += 1
    else:
        counts[w] = 1
print(counts)
print(counts.get("a").unwrap_or(0))
print(counts.get("zzz").unwrap_or(0))

nums = [5, 3, 9, 1]
nums.sort()
print(nums)
print(sum(nums))
print(max(nums))
for i, x in enumerate(nums):
    print(f"{i}: {x}")

print(sqrt(2.0))
print(2 ** 10)
match parse_int("42"):
    case Ok(n):
        print(n + 1)
    case Err(e):
        print(e)
```
