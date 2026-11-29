#include <cstdint>
#include <cstdio>

int main() {
    int64_t best = 0, best_start = 0;
    for (int64_t start = 1; start < 300000; start++) {
        int64_t n = start, steps = 0;
        while (n != 1) {
            if (n % 2 == 0) n /= 2; else n = 3 * n + 1;
            steps++;
        }
        if (steps > best) { best = steps; best_start = start; }
    }
    std::printf("%lld %lld\n", (long long)best_start, (long long)best);
}
