# List Methods

Before calling a list method, ask whether you need to see the old order again. This matters if
one part of your program sorts scores for display while another still expects them in arrival
order.

## Change a list in place

A list stores items of one element type. Use `append` to add an item and `sort` to reorder the list.

```seto
scores = [30, 10, 20]
scores.append(15)
scores.sort()
print(scores)
```

This prints `[10, 15, 20, 30]`. Both calls change `scores` itself.

## Keep a separate order

Call `copy()` before sorting when you need to keep the original order. Use `pop(index)` when
you want to remove an item and use its value. Read [Moves and Clones](ch03-02-moves-and-clones.md)
before copying a list of owned values in a performance-sensitive path.
