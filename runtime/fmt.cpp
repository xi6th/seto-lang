// Seto runtime: formatting for f-strings and print(a, b, sep=..., end=...).
//
// Everything here BORROWS its string arguments and returns a fresh string. A format spec arrives
// already parsed by the compiler: fill character, alignment ('<' '>' '^' or 0 for the default),
// width, precision (-1 for none) and flags (bit0 zero-pad, bit1 thousands separators, bit2 always
// show the sign, bit3 value is unsigned; bits 8..15 hold the type letter or 0).
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <unistd.h>

struct Str { long rc; long kind; long len; char data[]; };

extern "C" {
Str *rt_str_alloc(long len);          // rt.cpp
Str *rt_str_from_float(long bits);    // rt.cpp: the default float text
void rt_drop(void *p);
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

extern "C" {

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
}
