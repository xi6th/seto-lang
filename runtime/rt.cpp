// Seto Script runtime, C++ layer: what has not been ported to Seto yet (docs/RUNTIME.md). Strings, lists,
// tuples, objects, dicts and their methods are Seto now (runtime/core/*.seto); what is left here is the
// float formatting and parsing, TCP connect, and (in stdlib_rt.cpp) math, parsing and I/O helpers.
#include <arpa/inet.h>
#include <algorithm>
#include <atomic>
#include <cerrno>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <fcntl.h>
#include <netdb.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

// Heap objects share a header {rc, kind}; rc < 0 marks an immortal object (the string literals the
// compiler emits). Element tags, stored in each list, must match Ty::tag() in parser.rs.
enum Tag : long { T_INT = 0, T_UINT = 1, T_FLOAT = 2, T_BOOL = 3, T_STR = 4, T_LIST = 5, T_OBJ = 6, T_TUPLE = 7 };

struct Str { long rc; long kind; long len; char data[]; };  // data is also NUL-terminated for C calls
struct List { long rc; long kind; long len; long cap; long tag; long *data; };

extern "C" {
void *rt_alloc(long n);
void *rt_realloc(void *p, long n);
void rt_free(void *p);
[[noreturn]] void rt_fatal(const char *msg);
[[noreturn]] void rt_fatal_at(long line, const char *msg);
Str *rt_str_alloc(long len);
List *rt_list_new(long cap, long tag);   // runtime/core/objects.seto
void rt_list_append(List *l, long v);
long rt_init_c(char **envp);
void rt_set_leak_hook(void *f);
void rt_leak_report();
long rt_conc_live();     // cores (tasks, channels, atomics) alive, from conc.cpp; for SETO_DEBUG_LEAKS
long rt_sys_write(long fd, const char *buf, long len);  // runtime/core/sys.seto
}
extern char **environ;

[[noreturn]] static void fatal(const char *msg) { rt_fatal(msg); }

// Start-up while linked with libc: hand the environment to the Seto runtime, which decides whether
// SETO_DEBUG_LEAKS asks for the leak report (it then also poisons freed memory).
static struct LeakInit {
    LeakInit() {
        rt_set_leak_hook((void *)rt_conc_live);
        if (rt_init_c(environ)) std::atexit(rt_leak_report);
    }
} leak_init;

static Str *str_alloc(long len) { return rt_str_alloc(len); }
static List *list_alloc(long cap, long tag) { return rt_list_new(cap, tag); }
static void list_push(List *l, long v) { rt_list_append(l, v); }  // takes ownership of v

extern "C" {
// TCP connect check with a 1s timeout. Returns 1 if the port accepts a connection.
long rt_tcp_open(Str *host_s, long port) {
    const char *host = host_s->data;
    char portstr[16];
    std::snprintf(portstr, sizeof portstr, "%ld", port);
    addrinfo hints{}, *res = nullptr;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host, portstr, &hints, &res) != 0) return 0;

    long open = 0;
    for (addrinfo *p = res; p && !open; p = p->ai_next) {
        int fd = socket(p->ai_family, p->ai_socktype, p->ai_protocol);
        if (fd < 0) continue;
        fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
        int rc = connect(fd, p->ai_addr, p->ai_addrlen);
        if (rc == 0) {
            open = 1;
        } else if (errno == EINPROGRESS) {
            pollfd pfd{fd, POLLOUT, 0};
            if (poll(&pfd, 1, 1000) == 1) {
                int err = 0;
                socklen_t len = sizeof err;
                getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &len);
                open = (err == 0);
            }
        }
        close(fd);
    }
    freeaddrinfo(res);
    return open;
}

// ---- floats travel as raw 64-bit patterns in integer registers (see codegen).
static double as_double(long bits) { double d; std::memcpy(&d, &bits, sizeof d); return d; }
static long as_bits(double d) { long b; std::memcpy(&b, &d, sizeof b); return b; }

// Shortest text that reads back as the same double, laid out like Rust's {:?} ("2.0", "1e16").
static int fmt_float(double d, char *buf, size_t n) {
    if (std::isnan(d)) return std::snprintf(buf, n, "NaN");
    if (std::isinf(d)) return std::snprintf(buf, n, d < 0 ? "-inf" : "inf");
    // Fewest significant digits (1..17) that round-trip, then the layout rule:
    // positional notation for 1e-4 <= |x| < 1e16, scientific otherwise.
    int len = 0, p = 1;
    for (; p <= 17; p++) {
        len = std::snprintf(buf, n, "%.*e", p - 1, d);
        if (std::strtod(buf, nullptr) == d) break;
    }
    // printf rounds an exact tie to even; Rust's shortest-digits algorithm rounds it up. If the
    // digits after position p are exactly "5000...", try the rounded-up candidate as well.
    {
        char big[128];
        std::snprintf(big, sizeof big, "%.*e", p - 1 + 40, d);
        char digits[64];
        int nd = 0;
        for (const char *c = big; *c && *c != 'e' && nd < 60; c++)
            if (*c >= '0' && *c <= '9') digits[nd++] = *c;
        bool tie = nd > p && digits[p] == '5';
        for (int i = p + 1; tie && i < nd; i++) tie = digits[i] == '0';
        if (tie) {
            int e10 = std::atoi(std::strchr(big, 'e') + 1);
            int i = p - 1;
            while (i >= 0 && digits[i] == '9') digits[i--] = '0';
            if (i >= 0) digits[i]++;
            else { digits[0] = '1'; e10++; }  // 9.5 -> 10: all nines carried out
            char cand[48];
            int k = 0;
            if (d < 0) cand[k++] = '-';
            cand[k++] = digits[0];
            if (p > 1) cand[k++] = '.';
            for (int j = 1; j < p; j++) cand[k++] = digits[j];
            k += std::snprintf(cand + k, sizeof cand - (size_t)k, "e%d", e10);
            if (std::strtod(cand, nullptr) == d) len = std::snprintf(buf, n, "%s", cand);
        }
    }
    int exp10 = std::atoi(std::strchr(buf, 'e') + 1);
    if (exp10 >= -4 && exp10 < 16) {
        // Lay the chosen digits out positionally (not via %f, which would re-round).
        char dig[32];
        int nd = 0;
        for (const char *c = buf; *c && *c != 'e'; c++)
            if (*c >= '0' && *c <= '9') dig[nd++] = *c;
        std::string t = std::signbit(d) ? "-" : "";
        if (exp10 < 0) {
            t += "0." + std::string((size_t)(-exp10 - 1), '0') + std::string(dig, (size_t)nd);
        } else {
            for (int i = 0; i <= exp10; i++) t += i < nd ? dig[i] : '0';
            if (nd > exp10 + 1) t += "." + std::string(dig + exp10 + 1, (size_t)(nd - exp10 - 1));
        }
        len = std::snprintf(buf, n, "%s", t.c_str());
    } else {
        // Rust's layout for the exponent: 1e16 and 1.5e-7, not 1e+16 and 1.5e-07.
        char *e = std::strchr(buf, 'e');
        len = (int)(e - buf) + std::snprintf(e, n - (size_t)(e - buf), "e%d", exp10);
    }
    if (!std::strpbrk(buf, ".e")) {  // "2" -> "2.0" (n is always large enough for 17 digits + ".0")
        buf[len++] = '.';
        buf[len++] = '0';
        buf[len] = 0;
    }
    return len;
}

void rt_print_float(long bits) {
    char buf[64];
    int n = fmt_float(as_double(bits), buf, sizeof buf);
    buf[n++] = '\n';
    rt_sys_write(1, buf, n);
}

// Remainder with the sign of the dividend, like C's fmod and Rust's % on floats.
long rt_float_rem(long a, long b) { return as_bits(std::fmod(as_double(a), as_double(b))); }

// float -> integer cast with saturation (NaN gives 0), like Rust's `as`.
long rt_f2i(long bits, long nbits, long is_signed) {
    double d = as_double(bits);
    if (std::isnan(d)) return 0;
    if (is_signed) {
        double lo = -std::ldexp(1.0, (int)nbits - 1), hi = std::ldexp(1.0, (int)nbits - 1);
        if (d <= lo) return nbits == 64 ? (long)0x8000000000000000UL : (long)lo;
        if (d >= hi) return nbits == 64 ? 0x7fffffffffffffffL : (long)hi - 1;
        return (long)d;
    }
    double hi = std::ldexp(1.0, (int)nbits);
    if (d <= 0) return 0;
    if (d >= hi) return nbits == 64 ? -1L : (long)hi - 1;  // -1L is u64::MAX as bits
    return (long)(unsigned long)d;
}

long rt_u64_to_f64(long v) { return as_bits((double)(unsigned long)v); }

Str *rt_str_from_float(long bits) {
    char buf[64];
    int n = fmt_float(as_double(bits), buf, sizeof buf);
    Str *r = str_alloc(n);
    std::memcpy(r->data, buf, (size_t)n);
    return r;
}

// int("42") / float("1.5"): surrounding spaces are allowed; anything else stops the program.
long rt_str_to_int(Str *s) {
    char *end = nullptr;
    errno = 0;
    long v = std::strtol(s->data, &end, 10);
    bool ok = end != s->data && errno == 0 && end == s->data + s->len;
    while (!ok && end && *end == ' ' && end < s->data + s->len) { end++; ok = end == s->data + s->len; }
    if (!ok) fatal("invalid literal for int()");
    return v;
}

long rt_str_to_float(Str *s) {
    char *end = nullptr;
    double v = std::strtod(s->data, &end);
    bool ok = end != s->data && end == s->data + s->len;
    while (!ok && end && *end == ' ' && end < s->data + s->len) { end++; ok = end == s->data + s->len; }
    if (!ok) fatal("invalid literal for float()");
    return as_bits(v);
}

void rt_sleep_ms(long ms) { usleep((useconds_t)ms * 1000); }
}

// The standard library's runtime (math, parsing, I/O helpers).
#include "stdlib_rt.cpp"
