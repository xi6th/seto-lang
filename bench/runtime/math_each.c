/* the same loops against glibc: gcc -O2 math_each.c -o /tmp/me -lm */
#include <math.h>
#include <stdio.h>
#include <time.h>
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
#define RUN(NAME, EXPR) do { double best = 1e9; for (int r = 0; r < 3; r++) { double t = now(); for (long i = 1; i <= 1000000; i++) { acc += (EXPR); } double d = now() - t; if (d < best) best = d; } printf("%-6s %.0f ns/call\n", NAME, best); } while (0)
int main(void) {
    volatile double sink; double acc = 0.0;
    RUN("sin", sin((double)i * 0.0013)); RUN("cos", cos((double)i * 0.0013)); RUN("tan", tan((double)i * 0.0013));
    RUN("exp", exp((double)i * 0.0003 - 150.0)); RUN("log", log((double)i * 1.37)); RUN("log2", log2((double)i * 1.37));
    RUN("log10", log10((double)i * 1.37)); RUN("pow", pow((double)i * 0.001 + 0.5, 1.5));
    RUN("atan", atan((double)i * 0.0021 - 1000.0)); RUN("atan2", atan2((double)i * 0.0021 - 1000.0, 3.3));
    RUN("asin", asin((double)i / 1000001.0)); RUN("hypot", hypot((double)i * 0.37, 12.5));
    sink = acc; return sink < 0;
}
