// Seto Script runtime, C++ layer: built-in functions callable from compiled programs.
#include <arpa/inet.h>
#include <algorithm>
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

// Heap objects share a header {rc, kind}. rc < 0 marks an immortal object (string literals
// emitted by the compiler), which retain/release leave alone. Every runtime function that takes a
// heap argument CONSUMES it (releases it when done) and every heap result is a new owned reference.
enum Kind : long { K_STR = 1, K_LIST = 2 };
// Element tags, stored in each list so release/equality/printing know what the words are.
// Must match Ty::tag() in parser.rs; tags >= T_STR are heap pointers.
enum Tag : long { T_INT = 0, T_FLOAT = 1, T_BOOL = 2, T_STR = 3, T_LIST = 4 };
static bool tag_heap(long t) { return t >= T_STR; }

struct Obj { long rc; long kind; };
struct Str { long rc; long kind; long len; char data[]; };  // data is also NUL-terminated for C calls
// Field offsets are hard-coded in codegen (len at +16, data pointer at +40): keep in sync.
struct List { long rc; long kind; long len; long cap; long tag; long *data; };

static long live_objects = 0;  // for SETO_DEBUG_LEAKS

extern "C" {
long rt_sys_write(long fd, const char *buf, long len);  // implemented in sys.s
}

[[noreturn]] static void fatal(const char *msg) {
    rt_sys_write(2, "seto: ", 6);
    rt_sys_write(2, msg, (long)std::strlen(msg));
    rt_sys_write(2, "\n", 1);
    std::exit(1);
}

[[noreturn]] static void fatal_at(long line, const char *msg) {
    char buf[96];
    std::snprintf(buf, sizeof buf, "line %ld: %s", line, msg);
    fatal(buf);
}

static void leak_report() {
    if (live_objects != 0) {
        char buf[64];
        int n = std::snprintf(buf, sizeof buf, "seto: leaked %ld object(s)\n", live_objects);
        rt_sys_write(2, buf, n);
    }
}

static struct LeakInit {
    LeakInit() { if (std::getenv("SETO_DEBUG_LEAKS")) std::atexit(leak_report); }
} leak_init;

static Str *str_alloc(long len) {
    Str *s = (Str *)std::malloc(sizeof(Str) + (size_t)len + 1);
    if (!s) fatal("out of memory");
    s->rc = 1;
    s->kind = K_STR;
    s->len = len;
    s->data[len] = 0;
    live_objects++;
    return s;
}

extern "C" {
void *rt_retain(void *p) {
    Obj *o = (Obj *)p;
    if (o && o->rc >= 0) o->rc++;
    return p;
}

void rt_release(void *p) {
    Obj *o = (Obj *)p;
    if (!o || o->rc < 0) return;
    if (--o->rc > 0) return;
    switch (o->kind) {
        case K_STR: break;
        case K_LIST: {
            List *l = (List *)o;
            if (tag_heap(l->tag))
                for (long i = 0; i < l->len; i++) rt_release((void *)l->data[i]);
            std::free(l->data);
            break;
        }
    }
    live_objects--;
    std::free(o);
}

[[noreturn]] void rt_die(Str *msg) { fatal(msg->data); }

void rt_print_str(Str *s) {
    rt_sys_write(1, s->data, s->len);
    rt_sys_write(1, "\n", 1);
    rt_release(s);
}

void rt_print_int(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%ld\n", v);
    rt_sys_write(1, buf, n);
}

void rt_print_bool(long v) {
    if (v) rt_sys_write(1, "true\n", 5);
    else rt_sys_write(1, "false\n", 6);
}

// TCP connect check with a 1s timeout. Returns 1 if the port accepts a connection.
long rt_tcp_open(Str *host_s, long port) {
    const char *host = host_s->data;
    char portstr[16];
    std::snprintf(portstr, sizeof portstr, "%ld", port);
    addrinfo hints{}, *res = nullptr;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host, portstr, &hints, &res) != 0) {
        rt_release(host_s);
        return 0;
    }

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
    rt_release(host_s);
    return open;
}

// ---- floats travel as raw 64-bit patterns in integer registers (see codegen).
static double as_double(long bits) { double d; std::memcpy(&d, &bits, sizeof d); return d; }
static long as_bits(double d) { long b; std::memcpy(&b, &d, sizeof b); return b; }

// Shortest text that reads back as the same double, always looking like a float ("2.0", not "2").
static int fmt_float(double d, char *buf, size_t n) {
    if (std::isnan(d)) return std::snprintf(buf, n, "nan");
    if (std::isinf(d)) return std::snprintf(buf, n, d < 0 ? "-inf" : "inf");
    // Fewest significant digits (1..17) that round-trip, then Python's layout rule:
    // positional notation for 1e-4 <= |x| < 1e16, scientific otherwise.
    int len = 0, p = 1;
    for (; p <= 17; p++) {
        len = std::snprintf(buf, n, "%.*e", p - 1, d);
        if (std::strtod(buf, nullptr) == d) break;
    }
    int exp10 = std::atoi(std::strchr(buf, 'e') + 1);
    if (exp10 >= -4 && exp10 < 16) len = std::snprintf(buf, n, "%.*f", std::max(p - 1 - exp10, 0), d);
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

// Same algorithm as CPython's float divmod, so results match it bit for bit (a // b is not
// simply floor(a / b): the division can round up across an integer).
static void float_divmod(double vx, double wx, double *div_out, double *mod_out) {
    double mod = std::fmod(vx, wx);
    double div = (vx - mod) / wx;
    if (mod != 0) {
        if ((wx < 0) != (mod < 0)) {
            mod += wx;
            div -= 1.0;
        }
    } else {
        mod = std::copysign(0.0, wx);
    }
    double floordiv;
    if (div != 0) {
        floordiv = std::floor(div);
        if (div - floordiv > 0.5) floordiv += 1.0;
    } else {
        floordiv = std::copysign(0.0, vx / wx);
    }
    *div_out = floordiv;
    *mod_out = mod;
}

long rt_float_floordiv(long a, long b) {
    double d, m, y = as_double(b);
    if (y == 0) fatal("float floor division by zero");
    float_divmod(as_double(a), y, &d, &m);
    return as_bits(d);
}

long rt_float_mod(long a, long b) {
    double d, m, y = as_double(b);
    if (y == 0) fatal("float modulo by zero");
    float_divmod(as_double(a), y, &d, &m);
    return as_bits(m);
}

// ---- lists. Elements are 64-bit words: ints, bool, float bits, or owned heap pointers.
// Every function consumes its heap arguments unless noted; a stored element is an owned reference.
static List *list_alloc(long cap, long tag) {
    List *l = (List *)std::malloc(sizeof(List));
    if (!l) fatal("out of memory");
    l->rc = 1;
    l->kind = K_LIST;
    l->len = 0;
    l->cap = cap < 4 ? 4 : cap;
    l->tag = tag;
    l->data = (long *)std::malloc((size_t)l->cap * sizeof(long));
    if (!l->data) fatal("out of memory");
    live_objects++;
    return l;
}

static void list_push(List *l, long v) {  // takes ownership of v
    if (l->len == l->cap) {
        l->cap *= 2;
        l->data = (long *)std::realloc(l->data, (size_t)l->cap * sizeof(long));
        if (!l->data) fatal("out of memory");
    }
    l->data[l->len++] = v;
}

// Python indexing: negative counts from the end. Returns the real index or stops the program.
static long norm_index(long i, long n, long line, const char *what) {
    if (i < 0) i += n;
    if (i < 0 || i >= n) fatal_at(line, what);
    return i;
}

static bool val_eq(long tag, long a, long b);

static bool list_eq(const List *a, const List *b) {
    if (a->len != b->len) return false;
    for (long i = 0; i < a->len; i++)
        if (!val_eq(a->tag, a->data[i], b->data[i])) return false;
    return true;
}

static bool val_eq(long tag, long a, long b) {
    switch (tag) {
        case T_FLOAT: return as_double(a) == as_double(b);
        case T_STR: {
            const Str *x = (const Str *)a, *y = (const Str *)b;
            return x->len == y->len && std::memcmp(x->data, y->data, (size_t)x->len) == 0;
        }
        case T_LIST: return list_eq((const List *)a, (const List *)b);
        default: return a == b;
    }
}

static void repr_str(std::string &out, const Str *s) {
    bool has_sq = std::memchr(s->data, '\'', (size_t)s->len) != nullptr;
    bool has_dq = std::memchr(s->data, '"', (size_t)s->len) != nullptr;
    char q = (has_sq && !has_dq) ? '"' : '\'';
    out += q;
    for (long i = 0; i < s->len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (c == (unsigned char)q || c == '\\') { out += '\\'; out += (char)c; }
        else if (c == '\n') out += "\\n";
        else if (c == '\r') out += "\\r";
        else if (c == '\t') out += "\\t";
        else if (c < 32 || c == 127) { char b[8]; std::snprintf(b, sizeof b, "\\x%02x", c); out += b; }
        else out += (char)c;
    }
    out += q;
}

static void repr_val(std::string &out, long tag, long v);

static void repr_list(std::string &out, const List *l) {
    out += '[';
    for (long i = 0; i < l->len; i++) {
        if (i) out += ", ";
        repr_val(out, l->tag, l->data[i]);
    }
    out += ']';
}

static void repr_val(std::string &out, long tag, long v) {
    char buf[64];
    switch (tag) {
        case T_INT: std::snprintf(buf, sizeof buf, "%ld", v); out += buf; break;
        case T_FLOAT: { int n = fmt_float(as_double(v), buf, sizeof buf); out.append(buf, (size_t)n); break; }
        case T_BOOL: out += v ? "true" : "false"; break;
        case T_STR: repr_str(out, (const Str *)v); break;
        case T_LIST: repr_list(out, (const List *)v); break;
    }
}

extern "C" {
// Build a list from n owned words laid out in REVERSE (they come straight off the machine stack,
// where the first element was pushed first and so sits at the highest address).
List *rt_list_from_rev(long n, long tag, const long *rev) {
    List *l = list_alloc(n, tag);
    for (long i = n - 1; i >= 0; i--) list_push(l, rev[i]);
    return l;
}

// Borrows l (the caller keeps its reference), takes ownership of v, returns l.
List *rt_list_append(List *l, long v) {
    list_push(l, v);
    return l;
}

long rt_list_len(List *l) {
    long n = l->len;
    rt_release(l);
    return n;
}

long rt_list_get(List *l, long i, long line) {
    i = norm_index(i, l->len, line, "list index out of range");
    long v = l->data[i];
    if (tag_heap(l->tag)) rt_retain((void *)v);
    rt_release(l);
    return v;
}

void rt_list_set(List *l, long i, long v, long line) {
    if (i < 0) i += l->len;
    if (i < 0 || i >= l->len) {
        if (tag_heap(l->tag)) rt_release((void *)v);
        rt_release(l);
        fatal_at(line, "list assignment index out of range");
    }
    if (tag_heap(l->tag)) rt_release((void *)l->data[i]);
    l->data[i] = v;
    rt_release(l);
}

long rt_list_pop(List *l, long line) {
    if (l->len == 0) fatal_at(line, "pop from empty list");
    long v = l->data[--l->len];  // ownership moves to the caller
    rt_release(l);
    return v;
}

List *rt_list_slice(List *l, long lo, long hi) {
    long n = l->len;
    if (lo < 0) lo = (lo + n < 0) ? 0 : lo + n;
    if (hi < 0) hi = (hi + n < 0) ? 0 : hi + n;
    if (lo > n) lo = n;
    if (hi > n) hi = n;
    if (hi < lo) hi = lo;
    List *r = list_alloc(hi - lo, l->tag);
    for (long i = lo; i < hi; i++) {
        if (tag_heap(l->tag)) rt_retain((void *)l->data[i]);
        list_push(r, l->data[i]);
    }
    rt_release(l);
    return r;
}

List *rt_list_concat(List *a, List *b) {
    List *r = list_alloc(a->len + b->len, a->tag);
    for (const List *src : {a, b})
        for (long i = 0; i < src->len; i++) {
            if (tag_heap(src->tag)) rt_retain((void *)src->data[i]);
            list_push(r, src->data[i]);
        }
    rt_release(a);
    rt_release(b);
    return r;
}

long rt_list_eq(List *a, List *b) {
    long eq = list_eq(a, b);
    rt_release(a);
    rt_release(b);
    return eq;
}

// `v in list`; consumes both the list and (when it is a heap value) v.
long rt_list_contains(List *l, long v) {
    long found = 0;
    for (long i = 0; i < l->len && !found; i++) found = val_eq(l->tag, l->data[i], v);
    if (tag_heap(l->tag)) rt_release((void *)v);
    rt_release(l);
    return found;
}

Str *rt_str_from_list(List *l) {
    std::string s;
    repr_list(s, l);
    Str *r = str_alloc((long)s.size());
    std::memcpy(r->data, s.data(), s.size());
    rt_release(l);
    return r;
}

void rt_print_list(List *l) {
    std::string s;
    repr_list(s, l);
    s += '\n';
    rt_sys_write(1, s.data(), (long)s.size());
    rt_release(l);
}

Str *rt_str_index(Str *s, long i, long line) {
    i = norm_index(i, s->len, line, "string index out of range");
    Str *r = str_alloc(1);
    r->data[0] = s->data[i];
    rt_release(s);
    return r;
}

// `needle in haystack` for strings; consumes both.
long rt_str_contains(Str *hay, Str *needle) {
    bool found = needle->len == 0 ||
        (hay->len >= needle->len && memmem(hay->data, (size_t)hay->len, needle->data, (size_t)needle->len));
    rt_release(hay);
    rt_release(needle);
    return found;
}
}

// ---- strings (binary-safe: the length is stored, NUL bytes are allowed)
long rt_str_len(Str *s) {
    long n = s->len;
    rt_release(s);
    return n;
}

long rt_str_eq(Str *a, Str *b) {
    long eq = a->len == b->len && std::memcmp(a->data, b->data, (size_t)a->len) == 0;
    rt_release(a);
    rt_release(b);
    return eq;
}

Str *rt_str_concat(Str *a, Str *b) {
    Str *r = str_alloc(a->len + b->len);
    std::memcpy(r->data, a->data, (size_t)a->len);
    std::memcpy(r->data + a->len, b->data, (size_t)b->len);
    rt_release(a);
    rt_release(b);
    return r;
}

// Python slice semantics: negative bounds count from the end, out-of-range bounds clamp.
Str *rt_str_slice(Str *s, long lo, long hi) {
    long n = s->len;
    if (lo < 0) lo = (lo + n < 0) ? 0 : lo + n;
    if (hi < 0) hi = (hi + n < 0) ? 0 : hi + n;
    if (lo > n) lo = n;
    if (hi > n) hi = n;
    if (hi < lo) hi = lo;
    Str *r = str_alloc(hi - lo);
    std::memcpy(r->data, s->data + lo, (size_t)(hi - lo));
    rt_release(s);
    return r;
}

Str *rt_str_from_float(long bits) {
    char buf[64];
    int n = fmt_float(as_double(bits), buf, sizeof buf);
    Str *r = str_alloc(n);
    std::memcpy(r->data, buf, (size_t)n);
    return r;
}

Str *rt_str_from_bool(long v) {
    Str *r = str_alloc(v ? 4 : 5);
    std::memcpy(r->data, v ? "true" : "false", v ? 4 : 5);
    return r;
}

// int("42") / float("1.5"): surrounding spaces are allowed; anything else stops the program.
long rt_str_to_int(Str *s) {
    char *end = nullptr;
    errno = 0;
    long v = std::strtol(s->data, &end, 10);
    bool ok = end != s->data && errno == 0 && end == s->data + s->len;
    while (!ok && end && *end == ' ' && end < s->data + s->len) { end++; ok = end == s->data + s->len; }
    rt_release(s);
    if (!ok) fatal("invalid literal for int()");
    return v;
}

long rt_str_to_float(Str *s) {
    char *end = nullptr;
    double v = std::strtod(s->data, &end);
    bool ok = end != s->data && end == s->data + s->len;
    while (!ok && end && *end == ' ' && end < s->data + s->len) { end++; ok = end == s->data + s->len; }
    rt_release(s);
    if (!ok) fatal("invalid literal for float()");
    return as_bits(v);
}

Str *rt_str_from_int(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%ld", v);
    Str *r = str_alloc(n);
    std::memcpy(r->data, buf, (size_t)n);
    return r;
}

void rt_sleep_ms(long ms) { usleep((useconds_t)ms * 1000); }
}
