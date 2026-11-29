#include <cstdint>
#include <cstdio>
#include <vector>

int main() {
    const int64_t n = 250;
    std::vector<int64_t> a(n * n), b(n * n), c(n * n, 0);
    for (int64_t i = 0; i < n * n; i++) { a[i] = (i * 7 + 3) % 10; b[i] = (i * 5 + 1) % 10; }
    for (int64_t i = 0; i < n; i++)
        for (int64_t j = 0; j < n; j++) {
            int64_t s = 0;
            for (int64_t k = 0; k < n; k++) s += a[i * n + k] * b[k * n + j];
            c[i * n + j] = s;
        }
    int64_t total = 0;
    for (int64_t v : c) total += v;
    std::printf("%lld\n", (long long)total);
}
