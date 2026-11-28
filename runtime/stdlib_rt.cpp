// Standard library runtime, the part still in C++: parsing, math, time, random numbers and I/O helpers.
// (The string and list methods are Seto now: runtime/core/strings.seto and lists.seto.)
// This file is included at the end of rt.cpp (one translation unit), so it can use the runtime's static
// helpers (str_alloc, list_alloc, fatal, as_double, fmt_float ...).
//
// Conventions as everywhere in the runtime: heap arguments are borrowed, heap results are fresh
// owned values, floats travel as raw bits in a `long`.

#include <cctype>
#include <ctime>
#include <sys/time.h>
#include <cstdint>

static Str *mkstr(const char *p, long n) {
    Str *r = str_alloc(n);
    if (n > 0) std::memcpy(r->data, p, (size_t)n);
    return r;
}

static bool is_ws(char c) { return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f'; }

static std::string g_io;  // scratch for the Result/Option-returning I/O wrappers in stdlib.seto

extern "C" {
// int("..") / float("..") that report failure instead of stopping: used by parse_int / parse_float
static bool parse_long(const Str *s, long *out) {
    long a = 0, b = s->len;
    while (a < b && is_ws(s->data[a])) a++;
    while (b > a && is_ws(s->data[b - 1])) b--;
    if (a == b) return false;
    std::string t(s->data + a, (size_t)(b - a));
    char *end = nullptr;
    errno = 0;
    long v = std::strtol(t.c_str(), &end, 10);
    if (errno != 0 || *end != 0) return false;
    *out = v;
    return true;
}

static bool parse_dbl(const Str *s, double *out) {
    long a = 0, b = s->len;
    while (a < b && is_ws(s->data[a])) a++;
    while (b > a && is_ws(s->data[b - 1])) b--;
    if (a == b) return false;
    std::string t(s->data + a, (size_t)(b - a));
    char *end = nullptr;
    double v = std::strtod(t.c_str(), &end);
    if (*end != 0) return false;
    *out = v;
    return true;
}

long rt_parse_int_ok(Str *s) { long v; return parse_long(s, &v); }
long rt_parse_int_val(Str *s) { long v = 0; parse_long(s, &v); return v; }
long rt_parse_float_ok(Str *s) { double v; return parse_dbl(s, &v); }
long rt_parse_float_val(Str *s) { double v = 0; parse_dbl(s, &v); return as_bits(v); }

// ---------------------------------------------------------------- math (floats are bit patterns)
#define F1(name, expr) long rt_##name(long a) { double x = as_double(a); return as_bits(expr); }
#define F2(name, expr) long rt_##name(long a, long b) { double x = as_double(a), y = as_double(b); return as_bits(expr); }
F1(sqrt, std::sqrt(x))
F1(floor, std::floor(x))
F1(ceil, std::ceil(x))
F1(round, std::round(x))
F1(trunc, std::trunc(x))
F1(sin, std::sin(x))
F1(cos, std::cos(x))
F1(tan, std::tan(x))
F1(asin, std::asin(x))
F1(acos, std::acos(x))
F1(atan, std::atan(x))
F1(exp, std::exp(x))
F1(log, std::log(x))
F1(log10, std::log10(x))
F1(log2, std::log2(x))
F1(fabs, std::fabs(x))
F2(pow, std::pow(x, y))
F2(atan2, std::atan2(x, y))
F2(hypot, std::hypot(x, y))

long rt_gcd(long a, long b) {
    unsigned long x = a < 0 ? 0UL - (unsigned long)a : (unsigned long)a;
    unsigned long y = b < 0 ? 0UL - (unsigned long)b : (unsigned long)b;
    while (y) { unsigned long t = x % y; x = y; y = t; }
    return (long)x;
}

// base ** exp for integers of the given width: stops on overflow when `checked`, wraps otherwise.
long rt_ipow(long base, long exp, long bits, long is_signed, long checked) {
    if (exp < 0) fatal("integer ** a negative exponent");
    __int128 lo = is_signed ? -((__int128)1 << (bits - 1)) : 0;
    __int128 hi = is_signed ? ((__int128)1 << (bits - 1)) - 1 : (((__int128)1 << bits) - 1);
    __int128 b = is_signed ? (__int128)base : (__int128)(unsigned long)base;
    __int128 r = 1;
    unsigned long mask = bits == 64 ? ~0UL : ((1UL << bits) - 1);
    for (long i = 0; i < exp; i++) {
        r *= b;
        if (r < lo || r > hi) {
            if (checked) fatal("integer overflow");
            unsigned long w = (unsigned long)r & mask;  // wrap into the type
            r = is_signed && bits < 64 && (w >> (bits - 1)) ? (__int128)((long)(w | ~mask)) : (__int128)(is_signed ? (long)w : w);
        }
    }
    return (long)r;
}

// ---------------------------------------------------------------- process, time, I/O
long rt_time_ms() {
    struct timeval tv;
    gettimeofday(&tv, nullptr);
    return (long)tv.tv_sec * 1000 + tv.tv_usec / 1000;
}

static uint64_t g_rng = 0x9E3779B97F4A7C15ULL;

void rt_rand_seed(long s) { g_rng = (uint64_t)s * 0x9E3779B97F4A7C15ULL + 1; }

static uint64_t next_rand() {
    g_rng ^= g_rng << 13;
    g_rng ^= g_rng >> 7;
    g_rng ^= g_rng << 17;
    return g_rng;
}

long rt_rand_int(long lo, long hi) {  // inclusive on both ends, like Python's randint
    if (lo > hi) fatal("rand_int: lo is greater than hi");
    unsigned long span = (unsigned long)hi - (unsigned long)lo + 1;
    return span == 0 ? (long)next_rand() : lo + (long)(next_rand() % span);
}

// rt_exit is Seto now (runtime/core/sys.seto): it runs the leak report, then leaves the process.

List *rt_args() {  // the program's arguments after its own name
    List *l = list_alloc(4, T_STR);
    FILE *f = std::fopen("/proc/self/cmdline", "rb");
    if (!f) return l;
    std::string all;
    char buf[4096];
    size_t n;
    while ((n = std::fread(buf, 1, sizeof buf, f)) > 0) all.append(buf, n);
    std::fclose(f);
    size_t i = 0;
    bool first = true;
    while (i < all.size()) {
        size_t e = all.find('\0', i);
        if (e == std::string::npos) e = all.size();
        if (!first) list_push(l, (long)mkstr(all.data() + i, (long)(e - i)));
        first = false;
        i = e + 1;
    }
    return l;
}

long rt_rl_next() {  // read a line into the scratch buffer; 0 at end of input
    char *line = nullptr;
    size_t cap = 0;
    ssize_t n = getline(&line, &cap, stdin);
    if (n < 0) { std::free(line); return 0; }
    if (n > 0 && line[n - 1] == '\n') n--;
    if (n > 0 && line[n - 1] == '\r') n--;
    g_io.assign(line, (size_t)n);
    std::free(line);
    return 1;
}

Str *rt_io_take() { return mkstr(g_io.data(), (long)g_io.size()); }

long rt_file_read(Str *path) {
    FILE *f = std::fopen(path->data, "rb");
    if (!f) { g_io = std::string("cannot open ") + path->data + ": " + std::strerror(errno); return 0; }
    g_io.clear();
    char buf[8192];
    size_t n;
    while ((n = std::fread(buf, 1, sizeof buf, f)) > 0) g_io.append(buf, n);
    std::fclose(f);
    return 1;
}

long rt_file_write(Str *path, Str *text) {
    FILE *f = std::fopen(path->data, "wb");
    if (!f) { g_io = std::string("cannot write ") + path->data + ": " + std::strerror(errno); return 0; }
    std::fwrite(text->data, 1, (size_t)text->len, f);
    std::fclose(f);
    return 1;
}

long rt_env_get(Str *name) {
    const char *v = std::getenv(name->data);
    if (!v) return 0;
    g_io = v;
    return 1;
}

// print() pieces, for print(a, b, sep=..., end=...): the others (int, uint, bool, str, list, obj, dict)
// are Seto now (runtime/core/objects.seto).
void rt_write_float(long bits) { char b[64]; int n = fmt_float(as_double(bits), b, sizeof b); rt_sys_write(1, b, n); }
}
