# String Methods

A value can look right when you print it and still include leading or trailing spaces. Put a
pair of visible delimiters around it while debugging to see the whitespace, then decide where
to trim it.

## Normalize text before comparing it

Strip surrounding whitespace and convert ASCII letters to a common case when comparing labels.

```seto
label = "  Ready  ".strip().lower()
print(label == "ready")
```

This prints `true`. These methods produce strings you can use in the next call.

## Search and split

Use `startswith` or `endswith` for boundary checks and `find` for a byte position.
`find` returns `-1` when the text is absent. Use `split` when you need the actual fields.

```seto
parts = "red,green,blue".split(",")
print(parts[1])
```

This prints `green`. For byte indexing and slicing, see [Strings](ch02-04-strings.md).
