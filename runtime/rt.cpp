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

extern "C" {
long rt_sys_write(long fd, const char *buf, long len);  // implemented in sys.s

void rt_print_str(const char *s) {
    rt_sys_write(1, s, (long)std::strlen(s));
    rt_sys_write(1, "\n", 1);
}

void rt_print_int(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%ld\n", v);
    rt_sys_write(1, buf, n);
}

void rt_print_bool(long v) { rt_print_str(v ? "true" : "false"); }

// TCP connect check with a 1s timeout. Returns 1 if the port accepts a connection.
long rt_tcp_open(const char *host, long port) {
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

// ---- strings: NUL-terminated byte strings, so a string cannot contain \0.
// Results are malloc'd and never freed (scripts are short-lived; there is no GC yet).
static char *rt_alloc(size_t n) {
    char *p = (char *)std::malloc(n + 1);
    if (!p) {
        static const char msg[] = "seto: out of memory\n";
        rt_sys_write(2, msg, sizeof msg - 1);
        std::exit(1);
    }
    p[n] = 0;
    return p;
}

long rt_str_len(const char *s) { return (long)std::strlen(s); }

long rt_str_eq(const char *a, const char *b) { return std::strcmp(a, b) == 0; }

char *rt_str_concat(const char *a, const char *b) {
    size_t la = std::strlen(a), lb = std::strlen(b);
    char *r = rt_alloc(la + lb);
    std::memcpy(r, a, la);
    std::memcpy(r + la, b, lb);
    return r;
}

// Python slice semantics: negative bounds count from the end, out-of-range bounds clamp.
char *rt_str_slice(const char *s, long lo, long hi) {
    long n = (long)std::strlen(s);
    if (lo < 0) lo = (lo + n < 0) ? 0 : lo + n;
    if (hi < 0) hi = (hi + n < 0) ? 0 : hi + n;
    if (lo > n) lo = n;
    if (hi > n) hi = n;
    if (hi < lo) hi = lo;
    char *r = rt_alloc((size_t)(hi - lo));
    std::memcpy(r, s + lo, (size_t)(hi - lo));
    return r;
}

char *rt_str_from_int(long v) {
    char buf[32];
    int n = std::snprintf(buf, sizeof buf, "%ld", v);
    char *r = rt_alloc((size_t)n);
    std::memcpy(r, buf, (size_t)n);
    return r;
}

void rt_sleep_ms(long ms) { usleep((useconds_t)ms * 1000); }
}
