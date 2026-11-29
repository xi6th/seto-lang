#include <cstdint>
#include <cstdio>

int main() {
    const int64_t size = 600, limit = 200;
    int64_t inside = 0;
    for (int64_t py = 0; py < size; py++) {
        double ci = 2.0 * (double)py / (double)size - 1.0;
        for (int64_t px = 0; px < size; px++) {
            double cr = 3.0 * (double)px / (double)size - 2.0;
            double zr = 0.0, zi = 0.0;
            int64_t k = 0;
            while (k < limit && zr * zr + zi * zi <= 4.0) {
                double t = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = t;
                k++;
            }
            if (k == limit) inside++;
        }
    }
    std::printf("%lld\n", (long long)inside);
}
