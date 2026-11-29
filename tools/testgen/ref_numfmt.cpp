// Reference implementation of number formatting: the C++ the Seto runtime (runtime/core/{dtoa,fmt}.seto)
// replaced, kept as a test oracle. tools/testgen/gen_float.py builds it and compares its output with
// the Seto runtime's. It is NOT part of the runtime. Input lines on stdin:
//   t <bits>                                         default float text (shortest, laid out like Rust {:?})
//   i <v> <fill> <align> <width> <flags>             rt_fmt_int
//   f <bits> <fill> <align> <width> <prec> <flags>   rt_fmt_float
//   s <hex of text, or - for the empty string> <fill> <align> <width> <prec>    rt_fmt_str
// and each prints its result on one line.
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <unistd.h>

struct Str { long rc; long kind; long len; char data[]; };
static Str *rt_str_alloc(long len) {
    Str *s = (Str *)std::malloc(sizeof(Str) + (size_t)len + 1);
    s->rc = 1; s->kind = 1; s->len = len; s->data[len] = 0;
    return s;
}
static void rt_drop(void *p) { std::free(p); }
static double as_double(long bits) { double d; std::memcpy(&d, &bits, sizeof d); return d; }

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


static Str *rt_str_from_float(long bits) {
    char buf[64];
    int n = fmt_float(as_double(bits), buf, sizeof buf);
    Str *r = rt_str_alloc(n);
    std::memcpy(r->data, buf, (size_t)n);
    return r;
}

enum { F_ZERO = 1, F_COMMA = 2, F_PLUS = 4, F_UNSIGNED = 8 };

static Str *mk(const std::string &s) {
    Str *r = rt_str_alloc((long)s.size());
    std::memcpy(r->data, s.data(), s.size());
    return r;
}

// Characters in a UTF-8 string (width and precision count characters, as Python does).
static long chars_of(const std::string &s) {
    long n = 0;
    for (unsigned char c : s)
        if ((c & 0xC0) != 0x80) n++;
    return n;
}

// Pad `body` to `width` characters with `fill`. `def` is the alignment when none was given.
static std::string pad(const std::string &body, long fill, long align, long width, char def) {
    long len = chars_of(body);
    if (len >= width) return body;
    long extra = width - len;
    char a = align ? (char)align : def;
    long left = a == '>' ? extra : a == '^' ? extra / 2 : 0;
    long right = extra - left;
    return std::string((size_t)left, (char)fill) + body + std::string((size_t)right, (char)fill);
}

// Zero padding goes between the sign and the digits: -0042.
static std::string zero_pad(const std::string &sign, const std::string &digits, long width) {
    long len = (long)sign.size() + chars_of(digits);
    if (len >= width) return sign + digits;
    return sign + std::string((size_t)(width - len), '0') + digits;
}

// 1234567 -> 1,234,567 (only the integer digits).
static std::string group(const std::string &digits) {
    std::string out;
    long n = (long)digits.size();
    for (long i = 0; i < n; i++) {
        out += digits[(size_t)i];
        long left = n - 1 - i;
        if (left > 0 && left % 3 == 0) out += ',';
    }
    return out;
}

static std::string finish(const std::string &sign, std::string digits, long fill, long align, long width, long flags) {
    if ((flags & F_ZERO) && !align) return zero_pad(sign, digits, width);
    return pad(sign + digits, fill, align, width, '>');
}



Str *rt_fmt_int(long v, long fill, long align, long width, long flags) {
    char type = (char)((flags >> 8) & 255);
    bool neg = !(flags & F_UNSIGNED) && v < 0;
    unsigned long mag = neg ? (unsigned long)(-(v + 1)) + 1 : (unsigned long)v;
    std::string digits;
    unsigned base = type == 'x' || type == 'X' ? 16 : type == 'b' ? 2 : type == 'o' ? 8 : 10;
    const char *alpha = type == 'X' ? "0123456789ABCDEF" : "0123456789abcdef";
    if (mag == 0) digits = "0";
    for (; mag; mag /= base) digits.insert(digits.begin(), alpha[mag % base]);
    if ((flags & F_COMMA) && base == 10) digits = group(digits);
    std::string sign = neg ? "-" : (flags & F_PLUS) ? "+" : "";
    return mk(finish(sign, digits, fill, align, width, flags));
}

Str *rt_fmt_float(long bits, long fill, long align, long width, long prec, long flags) {
    char type = (char)((flags >> 8) & 255);
    double d;
    std::memcpy(&d, &bits, sizeof d);
    bool neg = std::signbit(d);
    std::string text;
    if (type == 0 && prec < 0) {
        Str *s = rt_str_from_float(bits);  // Seto's default text, e.g. 0.1 or 1e16
        text.assign(s->data, (size_t)s->len);
        rt_drop(s);
        if (!text.empty() && text[0] == '-') text.erase(0, 1);
    } else {
        char buf[512];
        double a = std::fabs(d);
        const char *fmt = type == 'e' ? "%.*e" : type == 'E' ? "%.*E" : "%.*f";
        std::snprintf(buf, sizeof buf, fmt, prec < 0 ? 6 : (int)prec, a);
        text = buf;
    }
    if (flags & F_COMMA) {
        size_t dot = text.find_first_of(".eEn");  // the integer part ends at '.', an exponent, or 'nan'/'inf'
        std::string ip = text.substr(0, dot == std::string::npos ? text.size() : dot);
        if (!ip.empty() && std::isdigit((unsigned char)ip[0])) text = group(ip) + (dot == std::string::npos ? "" : text.substr(dot));
    }
    std::string sign = neg ? "-" : (flags & F_PLUS) ? "+" : "";
    return mk(finish(sign, text, fill, align, width, flags));
}

Str *rt_fmt_str(Str *s, long fill, long align, long width, long prec) {
    std::string body(s->data, (size_t)s->len);
    if (prec >= 0) {  // truncate to `prec` characters
        long n = 0;
        size_t i = 0;
        for (; i < body.size(); i++) {
            if (((unsigned char)body[i] & 0xC0) != 0x80 && n++ == prec) break;
        }
        body.resize(i);
    }
    return mk(pad(body, fill, align, width, '<'));
}

// Concatenate n strings that are laid out in REVERSE on the machine stack.
Str *rt_fstr_join(long n, Str *const *rev) {
    long total = 0;
    for (long i = 0; i < n; i++) total += rev[i]->len;
    Str *r = rt_str_alloc(total);
    long at = 0;
    for (long i = n - 1; i >= 0; i--) {
        std::memcpy(r->data + at, rev[i]->data, (size_t)rev[i]->len);
        at += rev[i]->len;
    }
    return r;
}

// print(a, b, ..., sep=..., end=...): n strings in reverse order, then the separator and the end.
void rt_print_args(long n, Str *const *rev, Str *sep, Str *end) {
    std::string out;
    for (long i = n - 1; i >= 0; i--) {
        out.append(rev[i]->data, (size_t)rev[i]->len);
        if (i > 0) out.append(sep->data, (size_t)sep->len);
    }
    out.append(end->data, (size_t)end->len);
    const char *p = out.data();
    size_t left = out.size();
    while (left > 0) {  // one logical write (retried if the pipe takes it in parts)
        ssize_t w = write(1, p, left);
        if (w <= 0) break;
        p += w;
        left -= (size_t)w;
    }
}


static std::string unhex(const char *h) {
    std::string out;
    for (size_t i = 0; h[i] && h[i + 1]; i += 2) { char b[3] = {h[i], h[i + 1], 0}; out += (char)std::strtol(b, nullptr, 16); }
    return out;
}

int main() {
    char cmd;
    while (std::scanf(" %c", &cmd) == 1) {
        Str *r = nullptr;
        if (cmd == 't') { long bits; std::scanf("%ld", &bits); r = rt_str_from_float(bits); }
        else if (cmd == 'i') { long v, fill, align, width, flags; std::scanf("%ld %ld %ld %ld %ld", &v, &fill, &align, &width, &flags); r = rt_fmt_int(v, fill, align, width, flags); }
        else if (cmd == 'f') { long bits, fill, align, width, prec, flags; std::scanf("%ld %ld %ld %ld %ld %ld", &bits, &fill, &align, &width, &prec, &flags); r = rt_fmt_float(bits, fill, align, width, prec, flags); }
        else if (cmd == 's') {
            char hex[4096]; long fill, align, width, prec;
            std::scanf("%4095s %ld %ld %ld %ld", hex, &fill, &align, &width, &prec);
            std::string t = std::strcmp(hex, "-") == 0 ? std::string() : unhex(hex);
            Str *in = rt_str_alloc((long)t.size());
            std::memcpy(in->data, t.data(), t.size());
            r = rt_fmt_str(in, fill, align, width, prec);
        }
        if (r) { std::fwrite(r->data, 1, (size_t)r->len, stdout); std::fputc('\n', stdout); }
    }
    return 0;
}
