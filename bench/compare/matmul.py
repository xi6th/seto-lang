n = 250
a = [(i * 7 + 3) % 10 for i in range(n * n)]
b = [(i * 5 + 1) % 10 for i in range(n * n)]
c = [0] * (n * n)
for i in range(n):
    for j in range(n):
        s = 0
        for k in range(n):
            s += a[i * n + k] * b[k * n + j]
        c[i * n + j] = s
total = 0
for v in c:
    total += v
print(total)
