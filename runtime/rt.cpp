// Seto Script runtime, C++ layer: built-in functions callable from compiled programs.
#include <arpa/inet.h>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <netdb.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

// Heap objects share a header {rc, kind}. rc < 0 marks an immortal object (string literals
// emitted by the compiler), which retain/release leave alone. Every runtime function that takes a
// heap argument CONSUMES it (releases it when done) and every heap result is a new owned reference.
enum Kind : long { K_STR = 1 };

struct Obj { long rc; long kind; };
struct Str { long rc; long kind; long len; char data[]; };  // data is also NUL-terminated for C calls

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
    }
    live_objects--;
    std::free(o);
}

[[noreturn]] void rt_unbound(Str *msg) { fatal(msg->data); }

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

Str *rt_str_from_int(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%ld", v);
    Str *r = str_alloc(n);
    std::memcpy(r->data, buf, (size_t)n);
    return r;
}

void rt_sleep_ms(long ms) { usleep((useconds_t)ms * 1000); }
}
