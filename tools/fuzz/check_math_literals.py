#!/usr/bin/env python3
"""Check the float literals of the fast paths in runtime/core/math.seto against the generated constants.

The fast paths use decimal literals instead of calls of the generated functions (a call costs more than
the load of an immediate). Each such literal carries a comment naming what it is: `# lm_ln2_hi` (a constant
of math_tables.seto, whose value is read from its f64_from_bits) or `# 2^-62` (a power of two). This script
checks that a literal of each annotated line is exactly the constant the annotation names, and fails
otherwise. Exit status 1 on a mismatch.
"""
import os
import re
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
math = open(os.path.join(ROOT, "runtime", "core", "math.seto")).read()
tables = open(os.path.join(ROOT, "runtime", "core", "math_tables.seto")).read()

consts = {}
for m in re.finditer(r"def (lm_\w+)\(\) -> f64:.*\n    return f64_from_bits\((0x[0-9A-Fa-f]+)\)", tables):
    consts[m.group(1)] = struct.unpack("<d", struct.pack("<Q", int(m.group(2), 16)))[0]

start = math.index("# ---- fast paths")
end = math.index("# ---- exp ---")
bad = checked = 0
NUM = r"\d+\.\d+(?:e[-+]?\d+)?"
for line in math[start:end].split("\n"):
    note = re.search(r"(?:#|\[)\s*((?:lm_\w+|2\^-?\d+)(?:,\s*(?:lm_\w+|2\^-?\d+))*)", line)
    if not note:
        continue
    names = [n.strip() for n in note.group(1).split(",")]
    lits = [float(t) for t in re.findall(NUM, line[:note.start()])]
    for name in names:
        want = 2.0 ** int(name[2:]) if name.startswith("2^") else consts.get(name)
        checked += 1
        if want is None or want not in lits:
            bad += 1
            print(f"mismatch: no literal of the line equals {name} = {want!r}: {line.strip()}")
print(f"{checked} annotated literals checked, {bad} wrong")
sys.exit(1 if bad else 0)
