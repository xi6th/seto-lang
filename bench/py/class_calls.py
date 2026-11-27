class Counter:
    def __init__(self):
        self.n = 0
    def add(self, k):
        self.n += k
    def get(self):
        return self.n
c = Counter()
for i in range(3000000):
    c.add(i % 5)
print(c.get())
