s = 0.0
for i in range(1, 5000000):
    x = float(i)
    s += 1.0 / (x * x)
print(s)
