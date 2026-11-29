# Dictionaries

A dictionary is useful when a question starts with a key such as a product name. Looking up a
product by name avoids depending on where it happened to appear in the original input.

## Check whether a key is present

A dictionary maps keys to values and keeps keys in insertion order.
Use `in` when the data may omit a key.

```seto
stock = {"pencils": 3, "pens": 2}
stock["pens"] = 4
if "pens" in stock:
    print(stock["pens"])
```

This prints `4`. Assigning an existing key replaces its value.

## Iterate over entries

Use `items()` when you need each key and value together. For example, change the program
to print one line per entry using `for name, count in stock.items():`. The entries will
appear in the order you inserted the keys.
