size = 600
limit = 200
inside = 0
for py in range(size):
    ci = 2.0 * py / size - 1.0
    for px in range(size):
        cr = 3.0 * px / size - 2.0
        zr = 0.0
        zi = 0.0
        k = 0
        while k < limit and zr * zr + zi * zi <= 4.0:
            t = zr * zr - zi * zi + cr
            zi = 2.0 * zr * zi + ci
            zr = t
            k += 1
        if k == limit:
            inside += 1
print(inside)
