#include <cstdint>
#include <cstdio>
#include <vector>

int main() {
    const int64_t n = 10000000;
    std::vector<int64_t> flags(n + 1, 1);
    flags[0] = 0;
    flags[1] = 0;
    for (int64_t i = 2; i * i <= n; i++) {
        if (flags[i] == 1) {
            for (int64_t j = i * i; j <= n; j += i) flags[j] = 0;
        }
    }
    int64_t count = 0;
    for (int64_t k = 0; k <= n; k++) count += flags[k];
    std::printf("%lld\n", (long long)count);
}
