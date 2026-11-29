"""Exact references for tools/accuracy/math_diff.py: the value of a libm function as a Decimal, correct to
about 80 digits, so that rounding it to a double gives the correctly rounded result. Python's decimal
module has exp, ln, log10 and sqrt; sin, cos, atan and the rest are built here from Taylor series, with
pi to 560 digits (so the argument reduction is exact for every double)."""
import math
from decimal import Decimal, ROUND_HALF_EVEN, localcontext


def _pi(prec):
    with localcontext() as c:
        c.prec = prec + 10

        def atan_inv(n):
            x = Decimal(1) / n
            term, total, k = x, x, 0
            while abs(term) > Decimal(10) ** -(prec + 5):
                k += 1
                term = -term / (n * n)
                total += term / (2 * k + 1)
            return total

        return 16 * atan_inv(5) - 4 * atan_inv(239)


PI = _pi(560)
with localcontext() as _c:
    _c.prec = 580
    PIO2 = PI / 2


def d_sincos(x):
    """(sin x, cos x) for a Decimal x."""
    with localcontext() as c:
        c.prec = 560
        n = (x / PIO2).to_integral_value(ROUND_HALF_EVEN)
        r = x - n * PIO2
        q = int(n) % 4
    with localcontext() as c:
        c.prec = 90
        r = +r
        r2 = r * r
        sn, term = r, r
        cs, cterm = Decimal(1), Decimal(1)
        for k in range(1, 40):
            term = -term * r2 / ((2 * k) * (2 * k + 1))
            sn += term
            cterm = -cterm * r2 / ((2 * k - 1) * (2 * k))
            cs += cterm
        return [(sn, cs), (cs, -sn), (-sn, -cs), (-cs, sn)][q]


def d_atan(x):
    with localcontext() as c:
        c.prec = 90
        if x < 0:
            return -d_atan(-x)
        if x > 1:
            return PIO2 - d_atan(1 / x)
        for _ in range(3):
            x = x / (1 + (1 + x * x).sqrt())
        x2 = x * x
        s, term = x, x
        for k in range(1, 45):
            term = -term * x2
            s += term / (2 * k + 1)
        return 8 * s


def exact(name, args):
    """The function's exact value as a Decimal, or None when the input is a special case (zero, nan,
    inf, a domain error, an exact result) that the comparison with glibc covers instead."""
    if not all(math.isfinite(a) for a in args):
        return None
    with localcontext() as c:
        c.prec = 90
        c.Emax, c.Emin = 999999, -999999
        x = Decimal(args[0])
        if name == "sqrt":
            return x.sqrt() if x > 0 else None
        if name == "exp":
            return x.exp()
        if name == "log":
            return x.ln() if x > 0 else None
        if name == "log10":
            return x.log10() if x > 0 else None
        if name == "log2":
            return x.ln() / Decimal(2).ln() if x > 0 else None
        if name in ("sin", "cos", "tan"):
            if x == 0:
                return None
            sn, cs = d_sincos(x)
            return sn if name == "sin" else cs if name == "cos" else sn / cs
        if name == "atan":
            return d_atan(x) if x != 0 else None
        if name in ("asin", "acos"):
            if abs(x) >= 1 or x == 0:
                return None
            a = d_atan(x / (1 - x * x).sqrt())
            return a if name == "asin" else PIO2 - a
        y = Decimal(args[1]) if len(args) > 1 else None
        if name == "pow":
            if x == 0 or y == 0 or (x < 0 and y != y.to_integral_value()) or abs(y) > 1e15:
                return None
            return x ** y
        if name == "atan2":                       # the arguments are (y, x)
            yy, xx = x, y
            if xx == 0 or yy == 0:
                return None
            a = d_atan(abs(yy) / abs(xx))
            if xx < 0:
                a = PI - a
            return -a if yy < 0 else a
        if name == "hypot":
            return (x * x + y * y).sqrt()
    return None


def to_double(v):
    """Round a Decimal to the nearest double (None if it is out of range)."""
    try:
        return float(v)
    except (OverflowError, ValueError):
        return None
