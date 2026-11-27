def apply(acc, op):
    match op:
        case ("add", k):
            return acc + k
        case ("sub", k):
            return acc - k
        case _:
            return acc
ops = [("add", 3), ("sub", 1), ("nop", 0), ("add", 2)]
acc = 0
for i in range(2000000):
    acc = apply(acc, ops[i % 4])
print(acc)
