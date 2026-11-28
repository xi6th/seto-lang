// Seto Script runtime, C++ layer: built-in functions callable from compiled programs.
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

// Heap objects share a header {rc, kind}. Every heap value has exactly one owner (the compiler moves
// values and drops them when their owner goes away); rc < 0 marks an immortal object (the string
// literals the compiler emits), which rt_drop leaves alone. Runtime functions BORROW their heap
// arguments unless noted as taking ownership, and every heap result is a fresh, owned value.
enum Kind : long { K_STR = 1, K_LIST = 2, K_STRUCT = 3, K_ENUM = 4, K_TUPLE = 20 };
// Element tags, stored in each list so release/equality/printing know what the words are.
// Must match Ty::tag() in parser.rs; tags >= T_STR are heap pointers.
enum Tag : long { T_INT = 0, T_UINT = 1, T_FLOAT = 2, T_BOOL = 3, T_STR = 4, T_LIST = 5, T_OBJ = 6, T_TUPLE = 7 };
// A tuple: n elements w[0..n) followed by their n element tags w[n..2n). Codegen reads element i at
// byte offset 24 + 8*i, so keep the layout in step with compiler/src/codegen/tuples.rs.
struct Tuple { long rc; long kind; long n; long w[]; };
static bool tag_heap(long t) { return t >= T_STR; }

struct Obj { long rc; long kind; };
struct Str { long rc; long kind; long len; char data[]; };  // data is also NUL-terminated for C calls
// Field offsets are hard-coded in codegen (len at +16, data pointer at +40): keep in sync.
struct List { long rc; long kind; long len; long cap; long tag; long *data; };

struct Object;
// A class or enum. The compiler emits one descriptor per type; a class has exactly one "variant"
// (its fields). Offsets are hard-coded in codegen: variant at +24, fields from +32.
struct VDesc {
    const char *name;
    long nfields;
    const char *const *fnames;  // field names (null for an enum payload: positional)
    const long *tags;           // element tag of each field
};
struct Desc {
    const char *name;
    long kind;  // K_STRUCT or K_ENUM
    long nvariants;
    const VDesc *variants;
    // Compiled special methods (null when the class does not define them); they follow the C
    // calling convention, so the runtime can call them directly.
    Str *(*str_fn)(Object *);
    Str *(*repr_fn)(Object *);
    long (*eq_fn)(Object *, Object *);
    void (*del_fn)(Object *);
    const Desc *parent;       // base class, or null
    void *const *vtable;      // virtual methods by slot (see codegen: vtable at +72)
    const struct ITEntry *itable;  // protocols this class implements (at +80), ends with a null entry
    Object *(*copy_fn)(Object *);  // __copy__: what .clone() does for this class (at +88), or null
    void *init_fn;                 // the class's __init__ (at +96), for cls(...) in a classmethod
};
struct ITEntry { const Desc *proto; void *const *table; };
struct Object { long rc; long kind; const Desc *desc; long variant; long f[]; };

static std::atomic<long> live_objects{0};  // atomic: tasks (threads) allocate and free objects too
extern "C" long rt_conc_live();           // cores (tasks, channels, atomics) alive, from conc.cpp; for SETO_DEBUG_LEAKS

// Hooks for the standard library's own heap types (dict), defined in stdlib_rt.cpp.
static void ext_drop(void *obj);
static long ext_clone(long tag, long v);
static bool ext_eq(long tag, long a, long b);
static void ext_repr(std::string &out, long tag, long v);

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
    long live = live_objects.load() + rt_conc_live();
    if (live != 0) {
        char buf[64];
        int n = std::snprintf(buf, sizeof buf, "seto: leaked %ld object(s)\n", live);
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
// Free an owned heap value (and everything it owns). Null and immortal literals are ignored.
void rt_drop(void *p) {
    Obj *o = (Obj *)p;
    if (!o || o->rc < 0) return;
    switch (o->kind) {
        case K_STR: break;
        case K_STRUCT:
        case K_ENUM: {
            Object *ob = (Object *)o;
            if (ob->desc->del_fn) ob->desc->del_fn(ob);  // __del__ runs while the object is still whole
            const VDesc &v = ob->desc->variants[ob->variant];
            for (long i = 0; i < v.nfields; i++)
                if (tag_heap(v.tags[i])) rt_drop((void *)ob->f[i]);
            break;
        }
        case K_LIST: {
            List *l = (List *)o;
            if (tag_heap(l->tag))
                for (long i = 0; i < l->len; i++) rt_drop((void *)l->data[i]);
            std::free(l->data);
            break;
        }
        case K_TUPLE: {
            Tuple *t = (Tuple *)o;
            for (long i = 0; i < t->n; i++)
                if (tag_heap(t->w[t->n + i])) rt_drop((void *)t->w[i]);  // a moved-out element is null
            break;
        }
        default: ext_drop(o); break;
    }
    live_objects--;
    std::free(o);
}

[[noreturn]] void rt_die(Str *msg) { fatal(msg->data); }

[[noreturn]] void rt_panic(Str *msg) {
    std::string m = std::string("panic: ") + std::string(msg->data, (size_t)msg->len);
    fatal(m.c_str());
}

void rt_print_str(Str *s) {
    std::string out(s->data, (size_t)s->len);  // one write, so lines from different threads do not mix
    out += '\n';
    rt_sys_write(1, out.data(), (long)out.size());
}

void rt_print_int(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%ld\n", v);
    rt_sys_write(1, buf, n);
}

void rt_print_uint(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%lu\n", (unsigned long)v);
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
static long clone_val(long tag, long v);
static Tuple *tuple_clone(const Tuple *t);
static bool tuple_eq(const Tuple *a, const Tuple *b);
static void repr_tuple(std::string &out, const Tuple *t);
static Object *obj_clone(const Object *o);
static bool obj_eq(const Object *a, const Object *b);
static void repr_obj(std::string &out, const Object *o);
static void repr_val(std::string &out, long tag, long v);

static List *list_clone(const List *l) {
    List *r = list_alloc(l->len, l->tag);
    for (long i = 0; i < l->len; i++) list_push(r, clone_val(l->tag, l->data[i]));
    return r;
}

static Str *str_clone(const Str *s) {
    if (s->rc < 0) return (Str *)s;  // immortal literal: sharing it is safe
    Str *r = str_alloc(s->len);
    std::memcpy(r->data, s->data, (size_t)s->len);
    return r;
}

// An independent copy of one item (deep for strings and lists).
static long clone_val(long tag, long v) {
    switch (tag) {
        case T_STR: return (long)str_clone((const Str *)v);
        case T_LIST: return (long)list_clone((const List *)v);
        case T_OBJ: return (long)obj_clone((const Object *)v);
        case T_TUPLE: return (long)tuple_clone((const Tuple *)v);
        default: return ext_clone(tag, v);
    }
}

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
        case T_OBJ: return obj_eq((const Object *)a, (const Object *)b);
        case T_TUPLE: return tuple_eq((const Tuple *)a, (const Tuple *)b);
        default: return ext_eq(tag, a, b);
    }
}

static Object *obj_alloc(const Desc *d, long variant, long nfields) {
    Object *o = (Object *)std::malloc(sizeof(Object) + (size_t)nfields * sizeof(long));
    if (!o) fatal("out of memory");
    o->rc = 1;
    o->kind = d->kind;
    o->desc = d;
    o->variant = variant;
    for (long i = 0; i < nfields; i++) o->f[i] = 0;
    live_objects++;
    return o;
}

static Object *obj_clone(const Object *o) {
    if (o->rc < 0) return (Object *)o;  // a unit variant: one immortal copy
    if (o->desc->copy_fn) return o->desc->copy_fn((Object *)o);  // a user-defined __copy__
    const VDesc &v = o->desc->variants[o->variant];
    Object *r = obj_alloc(o->desc, o->variant, v.nfields);
    for (long i = 0; i < v.nfields; i++) r->f[i] = clone_val(v.tags[i], o->f[i]);
    return r;
}

static bool obj_eq(const Object *a, const Object *b) {
    // A user-defined __eq__ is used when both objects share that very implementation (so its
    // parameter type is a common ancestor and reading either object through it is safe).
    if (a->desc->eq_fn && a->desc->eq_fn == b->desc->eq_fn) return a->desc->eq_fn((Object *)a, (Object *)b) != 0;
    if (a->desc != b->desc) return false;
    if (a->variant != b->variant) return false;
    const VDesc &v = a->desc->variants[a->variant];
    for (long i = 0; i < v.nfields; i++)
        if (!val_eq(v.tags[i], a->f[i], b->f[i])) return false;
    return true;
}

// Point(x=1.0, y=2.0)  /  Shape.Circle(2.0)  /  Shape.Empty
static void repr_obj(std::string &out, const Object *o) {
    if (o->desc->repr_fn) {  // a user-defined __repr__
        Str *s = o->desc->repr_fn((Object *)o);
        out.append(s->data, (size_t)s->len);
        rt_drop(s);
        return;
    }
    const VDesc &v = o->desc->variants[o->variant];
    out += o->desc->name;
    if (o->desc->kind == K_ENUM) { out += '.'; out += v.name; }
    if (o->desc->kind == K_ENUM && v.nfields == 0) return;
    out += '(';
    for (long i = 0; i < v.nfields; i++) {
        if (i) out += ", ";
        if (v.fnames) { out += v.fnames[i]; out += '='; }
        repr_val(out, v.tags[i], o->f[i]);
    }
    out += ')';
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
        case T_UINT: std::snprintf(buf, sizeof buf, "%lu", (unsigned long)v); out += buf; break;
        case T_FLOAT: { int n = fmt_float(as_double(v), buf, sizeof buf); out.append(buf, (size_t)n); break; }
        case T_BOOL: out += v ? "true" : "false"; break;
        case T_STR: repr_str(out, (const Str *)v); break;
        case T_LIST: repr_list(out, (const List *)v); break;
        case T_OBJ: repr_obj(out, (const Object *)v); break;
        case T_TUPLE: repr_tuple(out, (const Tuple *)v); break;
        default: ext_repr(out, tag, v); break;
    }
}

static Tuple *tuple_alloc(long n) {
    Tuple *t = (Tuple *)std::malloc(sizeof(Tuple) + (size_t)(2 * n) * sizeof(long));
    if (!t) fatal("out of memory");
    t->rc = 1;
    t->kind = K_TUPLE;
    t->n = n;
    for (long i = 0; i < 2 * n; i++) t->w[i] = 0;
    live_objects++;
    return t;
}

static Tuple *tuple_clone(const Tuple *t) {
    Tuple *r = tuple_alloc(t->n);
    for (long i = 0; i < t->n; i++) {
        r->w[t->n + i] = t->w[t->n + i];
        r->w[i] = clone_val(t->w[t->n + i], t->w[i]);
    }
    return r;
}

static bool tuple_eq(const Tuple *a, const Tuple *b) {
    if (a->n != b->n) return false;
    for (long i = 0; i < a->n; i++)
        if (a->w[a->n + i] != b->w[b->n + i] || !val_eq(a->w[a->n + i], a->w[i], b->w[i])) return false;
    return true;
}

// (1, 'a')  and  (1,)
static void repr_tuple(std::string &out, const Tuple *t) {
    out += '(';
    for (long i = 0; i < t->n; i++) {
        if (i) out += ", ";
        repr_val(out, t->w[t->n + i], t->w[i]);
    }
    if (t->n == 1) out += ',';
    out += ')';
}

extern "C" {
// Build a class instance or enum variant from n owned words laid out in REVERSE on the stack.
Object *rt_obj_from_rev(const Desc *d, long variant, long n, const long *rev) {
    Object *o = obj_alloc(d, variant, n);
    for (long i = 0; i < n; i++) o->f[i] = rev[n - 1 - i];
    return o;
}

// An instance with every field zeroed (null), to be filled in by __init__.
Object *rt_obj_new(const Desc *d, long variant, long n) { return obj_alloc(d, variant, n); }

// An empty instance of the class described by `d` (cls(...) in a classmethod).
Object *rt_obj_new_dyn(const Desc *d) { return obj_alloc(d, 0, d->variants[0].nfields); }

// The method table of protocol `proto` for an object of class `d` (calls through a protocol value).
void *const *rt_itable(const Desc *d, const Desc *proto) {
    for (const ITEntry *e = d->itable; e && e->proto; e++)
        if (e->proto == proto) return e->table;
    fatal("internal error: the object does not implement the protocol");
}

// isinstance(x, P) for a protocol P.
long rt_implements(Object *o, const Desc *proto) {
    for (const ITEntry *e = o->desc->itable; e && e->proto; e++)
        if (e->proto == proto) return 1;
    return 0;
}

// isinstance(x, C): is x's class C or a subclass of it?
long rt_isinstance(Object *o, const Desc *c) {
    for (const Desc *d = o->desc; d; d = d->parent)
        if (d == c) return 1;
    return 0;
}

Object *rt_obj_clone(Object *o) { return obj_clone(o); }
long rt_obj_eq(Object *a, Object *b) { return obj_eq(a, b); }

// print() and str() use __str__ when there is one, else the representation.
static void str_obj(std::string &out, const Object *o) {
    if (o->desc->str_fn) {
        Str *s = o->desc->str_fn((Object *)o);
        out.append(s->data, (size_t)s->len);
        rt_drop(s);
    } else {
        repr_obj(out, o);
    }
}

void rt_print_obj(Object *o) {
    std::string s;
    str_obj(s, o);
    s += '\n';
    rt_sys_write(1, s.data(), (long)s.size());
}

Str *rt_str_from_obj(Object *o) {
    std::string s;
    str_obj(s, o);
    Str *r = str_alloc((long)s.size());
    std::memcpy(r->data, s.data(), s.size());
    return r;
}

// Build a tuple from n owned words laid out in REVERSE on the stack; `packed` holds each element's
// tag in 4 bits, element 0 in the lowest bits.
Tuple *rt_tuple_from_rev(long n, long packed, const long *rev) {
    Tuple *t = tuple_alloc(n);
    for (long i = 0; i < n; i++) {
        t->w[i] = rev[n - 1 - i];
        t->w[n + i] = (packed >> (4 * i)) & 15;
    }
    return t;
}

Tuple *rt_tuple_clone(Tuple *t) { return tuple_clone(t); }
long rt_tuple_eq(Tuple *a, Tuple *b) { return tuple_eq(a, b); }

void rt_print_tuple(Tuple *t) {
    std::string s;
    repr_tuple(s, t);
    s += '\n';
    rt_sys_write(1, s.data(), (long)s.size());
}

Str *rt_str_from_tuple(Tuple *t) {
    std::string s;
    repr_tuple(s, t);
    Str *r = str_alloc((long)s.size());
    std::memcpy(r->data, s.data(), s.size());
    return r;
}

// For the formatting runtime (fmt.cpp): a fresh string of `len` bytes.
Str *rt_str_alloc(long len) { return str_alloc(len); }

Str *rt_str_clone(Str *s) { return str_clone(s); }
List *rt_list_clone(List *l) { return list_clone(l); }

// Build a list from n owned words laid out in REVERSE (they come straight off the machine stack,
// where the first element was pushed first and so sits at the highest address).
List *rt_list_from_rev(long n, long tag, const long *rev) {
    List *l = list_alloc(n, tag);
    for (long i = n - 1; i >= 0; i--) list_push(l, rev[i]);
    return l;
}

// Appends v, which moves into the list.
void rt_list_append(List *l, long v) { list_push(l, v); }

long rt_list_len(List *l) {
    long n = l->len;
    return n;
}

long rt_list_get(List *l, long i, long line) {
    i = norm_index(i, l->len, line, "list index out of range");
    long v = l->data[i];  // a borrowed item: the list still owns it
    return v;
}

// The address of an item, for passing it as a mut[int] / mut[f64] / mut[bool] parameter.
long rt_list_addr(List *l, long i, long line) {
    i = norm_index(i, l->len, line, "list index out of range");
    return (long)&l->data[i];
}

void rt_list_set(List *l, long i, long v, long line) {
    if (i < 0) i += l->len;
    if (i < 0 || i >= l->len) {
        fatal_at(line, "list assignment index out of range");
    }
    if (tag_heap(l->tag)) rt_drop((void *)l->data[i]);
    l->data[i] = v;  // v moves in
}

long rt_list_pop(List *l, long line) {
    if (l->len == 0) fatal_at(line, "pop from empty list");
    long v = l->data[--l->len];  // ownership moves to the caller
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
    for (long i = lo; i < hi; i++) list_push(r, clone_val(l->tag, l->data[i]));
    return r;
}

List *rt_list_concat(List *a, List *b) {
    List *r = list_alloc(a->len + b->len, a->tag);
    for (const List *src : {a, b})
        for (long i = 0; i < src->len; i++) list_push(r, clone_val(src->tag, src->data[i]));
    return r;
}

long rt_list_eq(List *a, List *b) {
    long eq = list_eq(a, b);
    return eq;
}

// `v in list`; consumes both the list and (when it is a heap value) v.
long rt_list_contains(List *l, long v) {
    long found = 0;
    for (long i = 0; i < l->len && !found; i++) found = val_eq(l->tag, l->data[i], v);
    return found;
}

Str *rt_str_from_list(List *l) {
    std::string s;
    repr_list(s, l);
    Str *r = str_alloc((long)s.size());
    std::memcpy(r->data, s.data(), s.size());
    return r;
}

void rt_print_list(List *l) {
    std::string s;
    repr_list(s, l);
    s += '\n';
    rt_sys_write(1, s.data(), (long)s.size());
}

Str *rt_str_index(Str *s, long i, long line) {
    i = norm_index(i, s->len, line, "string index out of range");
    Str *r = str_alloc(1);
    r->data[0] = s->data[i];
    return r;
}

// `needle in haystack` for strings; consumes both.
long rt_str_contains(Str *hay, Str *needle) {
    bool found = needle->len == 0 ||
        (hay->len >= needle->len && memmem(hay->data, (size_t)hay->len, needle->data, (size_t)needle->len));
    return found;
}
}

// ---- strings (binary-safe: the length is stored, NUL bytes are allowed)
long rt_str_len(Str *s) {
    long n = s->len;
    return n;
}

long rt_str_eq(Str *a, Str *b) {
    long eq = a->len == b->len && std::memcmp(a->data, b->data, (size_t)a->len) == 0;
    return eq;
}

Str *rt_str_concat(Str *a, Str *b) {
    Str *r = str_alloc(a->len + b->len);
    std::memcpy(r->data, a->data, (size_t)a->len);
    std::memcpy(r->data + a->len, b->data, (size_t)b->len);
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
    return r;
}

Str *rt_str_from_uint(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%lu", (unsigned long)v);
    Str *r = str_alloc(n);
    std::memcpy(r->data, buf, (size_t)n);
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

Str *rt_str_from_int(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%ld", v);
    Str *r = str_alloc(n);
    std::memcpy(r->data, buf, (size_t)n);
    return r;
}

void rt_sleep_ms(long ms) { usleep((useconds_t)ms * 1000); }
}

// The standard library's runtime (string methods, math, I/O, dict).
#include "stdlib_rt.cpp"
