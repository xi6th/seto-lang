count = 0
for i in range(1000):
    for j in range(1000):
        if (i + j) % 3 == 0:
            count += 1
print(count)
