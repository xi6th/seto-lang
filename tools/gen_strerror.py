#!/usr/bin/env python3
"""Regenerate the errno text table in runtime/core/io.seto from the C library's strerror.

Python's os.strerror calls glibc, so the texts are exactly the ones the C++ runtime printed
("No such file or directory", "Permission denied", ...). Errno 0..133 go into five chunks of 32, one
message per line; an unassigned number is an empty line (the runtime prints "Unknown error N").
Usage: python3 tools/gen_strerror.py
"""
import os
import re

SRC = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "runtime", "core", "io.seto")

msgs = []
for n in range(134):
    m = os.strerror(n)
    if m.startswith("Unknown error"):
        m = ""
    assert not any(c in m for c in '"\\\n'), (n, m)
    msgs.append(m)

text = open(SRC).read()
for k in range(5):
    chunk = "\\n".join(msgs[k * 32:(k + 1) * 32])
    pat = re.compile(r'^ERR_TEXT_%d: ptr = cstr\(".*"\)$' % k, re.M)
    assert pat.search(text), "ERR_TEXT_%d line not found" % k
    text = pat.sub(lambda _m: 'ERR_TEXT_%d: ptr = cstr("%s")' % (k, chunk), text)
open(SRC, "w").write(text)
print("wrote", len(msgs), "messages")
