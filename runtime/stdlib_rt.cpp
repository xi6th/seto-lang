// Standard library runtime: string methods, math, I/O and process helpers, and dict.
// This file is included at the end of rt.cpp (one translation unit), so it can use the
// runtime's static helpers (str_alloc, list_alloc, fatal, val_eq, clone_val, repr_val ...).
//
// Conventions as everywhere in the runtime: heap arguments are borrowed, heap results are fresh
// owned values, floats travel as raw bits in a `long`.

#include <cctype>
#include <ctime>
#include <sys/time.h>
#include <cstdint>
#include <vector>

static Str *mkstr(const char *p, long n) {
    Str *r = str_alloc(n);
    if (n > 0) std::memcpy(r->data, p, (size_t)n);
    return r;
}

static bool is_ws(char c) { return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f'; }

static std::string g_io;  // scratch for the Result/Option-returning I/O wrappers in stdlib.seto

extern "C" {
// ---------------------------------------------------------------- strings
Str *rt_str_upper(Str *s) {
    Str *r = mkstr(s->data, s->len);
    for (long i = 0; i < r->len; i++) r->data[i] = (char)std::toupper((unsigned char)r->data[i]);
    return r;
}

Str *rt_str_lower(Str *s) {
    Str *r = mkstr(s->data, s->len);
    for (long i = 0; i < r->len; i++) r->data[i] = (char)std::tolower((unsigned char)r->data[i]);
    return r;
}

Str *rt_str_capitalize(Str *s) {
    Str *r = rt_str_lower(s);
    if (r->len > 0) r->data[0] = (char)std::toupper((unsigned char)r->data[0]);
    return r;
}

long rt_str_startswith(Str *s, Str *p) { return p->len <= s->len && std::memcmp(s->data, p->data, (size_t)p->len) == 0; }

long rt_str_endswith(Str *s, Str *p) {
    return p->len <= s->len && std::memcmp(s->data + s->len - p->len, p->data, (size_t)p->len) == 0;
}

long rt_str_find(Str *s, Str *sub) {
    if (sub->len == 0) return 0;
    if (sub->len > s->len) return -1;
    const void *at = memmem(s->data, (size_t)s->len, sub->data, (size_t)sub->len);
    return at ? (const char *)at - s->data : -1;
}

long rt_str_rfind(Str *s, Str *sub) {
    if (sub->len == 0) return s->len;
    for (long i = s->len - sub->len; i >= 0; i--)
        if (std::memcmp(s->data + i, sub->data, (size_t)sub->len) == 0) return i;
    return -1;
}

long rt_str_count(Str *s, Str *sub) {
    if (sub->len == 0) return s->len + 1;
    long n = 0, i = 0;
    while (i + sub->len <= s->len) {
        if (std::memcmp(s->data + i, sub->data, (size_t)sub->len) == 0) { n++; i += sub->len; }
        else i++;
    }
    return n;
}

Str *rt_str_replace(Str *s, Str *from, Str *to) {
    if (from->len == 0) fatal("replace: the text to replace is empty");
    std::string out;
    long i = 0;
    while (i < s->len) {
        if (i + from->len <= s->len && std::memcmp(s->data + i, from->data, (size_t)from->len) == 0) {
            out.append(to->data, (size_t)to->len);
            i += from->len;
        } else {
            out += s->data[i++];
        }
    }
    return mkstr(out.data(), (long)out.size());
}

List *rt_str_split(Str *s, Str *sep) {
    if (sep->len == 0) fatal("split: the separator is empty");
    List *l = list_alloc(4, T_STR);
    long start = 0, i = 0;
    while (i + sep->len <= s->len) {
        if (std::memcmp(s->data + i, sep->data, (size_t)sep->len) == 0) {
            list_push(l, (long)mkstr(s->data + start, i - start));
            i += sep->len;
            start = i;
        } else {
            i++;
        }
    }
    list_push(l, (long)mkstr(s->data + start, s->len - start));
    return l;
}

List *rt_str_split_ws(Str *s) {
    List *l = list_alloc(4, T_STR);
    long i = 0;
    while (i < s->len) {
        while (i < s->len && is_ws(s->data[i])) i++;
        long st = i;
        while (i < s->len && !is_ws(s->data[i])) i++;
        if (i > st) list_push(l, (long)mkstr(s->data + st, i - st));
    }
    return l;
}

List *rt_str_splitlines(Str *s) {
    List *l = list_alloc(4, T_STR);
    long st = 0;
    for (long i = 0; i < s->len; i++) {
        if (s->data[i] == '\n') {
            long e = i;
            if (e > st && s->data[e - 1] == '\r') e--;
            list_push(l, (long)mkstr(s->data + st, e - st));
            st = i + 1;
        }
    }
    if (st < s->len) list_push(l, (long)mkstr(s->data + st, s->len - st));
    return l;
}

Str *rt_str_join(Str *sep, List *parts) {
    std::string out;
    for (long i = 0; i < parts->len; i++) {
        if (i) out.append(sep->data, (size_t)sep->len);
        const Str *p = (const Str *)parts->data[i];
        out.append(p->data, (size_t)p->len);
    }
    return mkstr(out.data(), (long)out.size());
}

Str *rt_str_strip(Str *s) {
    long a = 0, b = s->len;
    while (a < b && is_ws(s->data[a])) a++;
    while (b > a && is_ws(s->data[b - 1])) b--;
    return mkstr(s->data + a, b - a);
}

Str *rt_str_lstrip(Str *s) {
    long a = 0;
    while (a < s->len && is_ws(s->data[a])) a++;
    return mkstr(s->data + a, s->len - a);
}

Str *rt_str_rstrip(Str *s) {
    long b = s->len;
    while (b > 0 && is_ws(s->data[b - 1])) b--;
    return mkstr(s->data, b);
}

#define STR_ALL(name, test)                                                  \
    long name(Str *s) {                                                      \
        if (s->len == 0) return 0;                                           \
        for (long i = 0; i < s->len; i++)                                    \
            if (!(test((unsigned char)s->data[i]))) return 0;                \
        return 1;                                                            \
    }
STR_ALL(rt_str_isdigit, std::isdigit)
STR_ALL(rt_str_isalpha, std::isalpha)
STR_ALL(rt_str_isalnum, std::isalnum)
STR_ALL(rt_str_isspace, std::isspace)

long rt_str_isupper(Str *s) {
    bool any = false;
    for (long i = 0; i < s->len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (std::islower(c)) return 0;
        if (std::isupper(c)) any = true;
    }
    return any;
}

long rt_str_islower(Str *s) {
    bool any = false;
    for (long i = 0; i < s->len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (std::isupper(c)) return 0;
        if (std::islower(c)) any = true;
    }
    return any;
}

Str *rt_str_ljust(Str *s, long w) {
    if (w <= s->len) return mkstr(s->data, s->len);
    std::string out(s->data, (size_t)s->len);
    out.append((size_t)(w - s->len), ' ');
    return mkstr(out.data(), (long)out.size());
}

Str *rt_str_rjust(Str *s, long w) {
    if (w <= s->len) return mkstr(s->data, s->len);
    std::string out((size_t)(w - s->len), ' ');
    out.append(s->data, (size_t)s->len);
    return mkstr(out.data(), (long)out.size());
}

Str *rt_str_zfill(Str *s, long w) {
    if (w <= s->len) return mkstr(s->data, s->len);
    long pad = w - s->len;
    std::string out;
    long st = 0;
    if (s->len > 0 && (s->data[0] == '-' || s->data[0] == '+')) { out += s->data[0]; st = 1; }
    out.append((size_t)pad, '0');
    out.append(s->data + st, (size_t)(s->len - st));
    return mkstr(out.data(), (long)out.size());
}

Str *rt_str_repeat(Str *s, long n) {
    if (n <= 0 || s->len == 0) return str_alloc(0);
    Str *r = str_alloc(s->len * n);
    for (long i = 0; i < n; i++) std::memcpy(r->data + i * s->len, s->data, (size_t)s->len);
    return r;
}

List *rt_list_repeat(List *l, long n) {
    List *r = list_alloc(l->len * (n > 0 ? n : 0), l->tag);
    for (long k = 0; k < n; k++)
        for (long i = 0; i < l->len; i++) list_push(r, clone_val(l->tag, l->data[i]));
    return r;
}

long rt_ord(Str *s) {
    if (s->len != 1) fatal("ord() needs a string of exactly one character");
    return (unsigned char)s->data[0];
}

Str *rt_chr(long c) {
    if (c < 0 || c > 255) fatal("chr() needs a value from 0 to 255");
    char ch = (char)c;
    return mkstr(&ch, 1);
}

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

// print() pieces, for print(a, b, sep=..., end=...)
void rt_write_int(long v) { char b[32]; int n = std::snprintf(b, sizeof b, "%ld", v); rt_sys_write(1, b, n); }
void rt_write_uint(long v) { char b[32]; int n = std::snprintf(b, sizeof b, "%lu", (unsigned long)v); rt_sys_write(1, b, n); }
void rt_write_float(long bits) { char b[64]; int n = fmt_float(as_double(bits), b, sizeof b); rt_sys_write(1, b, n); }
void rt_write_bool(long v) { if (v) rt_sys_write(1, "true", 4); else rt_sys_write(1, "false", 5); }
void rt_write_str(Str *s) { rt_sys_write(1, s->data, s->len); }
}

static void write_repr(long tag, long v, bool as_str) {
    std::string s;
    if (as_str && tag == T_OBJ) str_obj(s, (const Object *)v);
    else repr_val(s, tag, v);
    rt_sys_write(1, s.data(), (long)s.size());
}

extern "C" {
void rt_write_list(List *l) { write_repr(T_LIST, (long)l, false); }
void rt_write_obj(Object *o) { write_repr(T_OBJ, (long)o, true); }
}

// ---------------------------------------------------------------- list methods
// Items are ordered by their runtime tag: integers, floats and strings (anything else is an error).
static int cmp_val(long tag, long a, long b) {
    switch (tag) {
        case T_INT: return a < b ? -1 : a > b;
        case T_UINT: return (unsigned long)a < (unsigned long)b ? -1 : (unsigned long)a > (unsigned long)b;
        case T_FLOAT: { double x = as_double(a), y = as_double(b); return x < y ? -1 : x > y; }
        case T_STR: {
            const Str *x = (const Str *)a, *y = (const Str *)b;
            long n = x->len < y->len ? x->len : y->len;
            int c = std::memcmp(x->data, y->data, (size_t)n);
            return c != 0 ? (c < 0 ? -1 : 1) : (x->len < y->len ? -1 : x->len > y->len);
        }
        default: fatal("these items cannot be ordered (only integers, floats and strings)");
    }
}

static void sort_list(List *l) {
    long tag = l->tag;
    std::stable_sort(l->data, l->data + l->len, [tag](long a, long b) { return cmp_val(tag, a, b) < 0; });
}

extern "C" {
void rt_list_sort(List *l) { sort_list(l); }

void rt_list_reverse(List *l) { std::reverse(l->data, l->data + l->len); }

void rt_list_clear(List *l) {
    if (tag_heap(l->tag))
        for (long i = 0; i < l->len; i++) rt_drop((void *)l->data[i]);
    l->len = 0;
}

// insert(i, x): x moves in; a negative i counts from the end, a too-large i appends (as in Python)
void rt_list_insert(List *l, long i, long v) {
    if (i < 0) i = (i + l->len < 0) ? 0 : i + l->len;
    if (i > l->len) i = l->len;
    list_push(l, 0);  // grow by one
    for (long k = l->len - 1; k > i; k--) l->data[k] = l->data[k - 1];
    l->data[i] = v;
}

long rt_list_remove(List *l, long x) {  // removes the first item equal to x; 1 if there was one
    for (long i = 0; i < l->len; i++) {
        if (val_eq(l->tag, l->data[i], x)) {
            if (tag_heap(l->tag)) rt_drop((void *)l->data[i]);
            for (long k = i; k + 1 < l->len; k++) l->data[k] = l->data[k + 1];
            l->len--;
            return 1;
        }
    }
    return 0;
}

long rt_list_pop_at(List *l, long i) {  // the item moves out to the caller
    if (i < 0) i += l->len;
    if (i < 0 || i >= l->len) fatal("pop index out of range");
    long v = l->data[i];
    for (long k = i; k + 1 < l->len; k++) l->data[k] = l->data[k + 1];
    l->len--;
    return v;
}

long rt_list_index(List *l, long x) {
    for (long i = 0; i < l->len; i++)
        if (val_eq(l->tag, l->data[i], x)) return i;
    return -1;
}

long rt_list_count(List *l, long x) {
    long n = 0;
    for (long i = 0; i < l->len; i++) n += val_eq(l->tag, l->data[i], x);
    return n;
}

void rt_list_extend(List *l, List *other) {  // copies the items of other
    long n = other->len;  // (extending a list with itself is not possible: both would be borrowed)
    for (long i = 0; i < n; i++) list_push(l, clone_val(other->tag, other->data[i]));
}

List *rt_list_sorted(List *l) {
    List *r = list_clone(l);
    sort_list(r);
    return r;
}

List *rt_list_reversed(List *l) {
    List *r = list_alloc(l->len, l->tag);
    for (long i = l->len - 1; i >= 0; i--) list_push(r, clone_val(l->tag, l->data[i]));
    return r;
}

long rt_list_min(List *l) {
    if (l->len == 0) fatal("min() of an empty list");
    long best = l->data[0];
    for (long i = 1; i < l->len; i++)
        if (cmp_val(l->tag, l->data[i], best) < 0) best = l->data[i];
    return clone_val(l->tag, best);
}

long rt_list_max(List *l) {
    if (l->len == 0) fatal("max() of an empty list");
    long best = l->data[0];
    for (long i = 1; i < l->len; i++)
        if (cmp_val(l->tag, l->data[i], best) > 0) best = l->data[i];
    return clone_val(l->tag, best);
}

long rt_list_sum_int(List *l, long bits, long is_signed) {
    __int128 lo = is_signed ? -((__int128)1 << (bits - 1)) : 0;
    __int128 hi = is_signed ? ((__int128)1 << (bits - 1)) - 1 : (((__int128)1 << bits) - 1);
    __int128 s = 0;
    for (long i = 0; i < l->len; i++) {
        s += is_signed ? (__int128)l->data[i] : (__int128)(unsigned long)l->data[i];
        if (s < lo || s > hi) fatal("integer overflow");
    }
    return (long)s;
}

long rt_list_sum_float(List *l) {
    double s = 0;
    for (long i = 0; i < l->len; i++) s += as_double(l->data[i]);
    return as_bits(s);
}
}

// The dict type and the hooks that let the core runtime drop / clone / compare / print it.
#include "dict_rt.cpp"
