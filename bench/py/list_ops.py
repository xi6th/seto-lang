xs = []
for i in range(1000000):
    xs.append(i * 2)
total = 0
for i in range(1000000):
    total += xs[i]
print(total)
