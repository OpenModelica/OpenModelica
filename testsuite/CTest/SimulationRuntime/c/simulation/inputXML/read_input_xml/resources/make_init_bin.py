#!/usr/bin/env python3
"""Writes the <prefix>_init.bin test inputs of the read_input tests.

The format is described in
OMCompiler/SimulationRuntime/c/util/omc_init_bin.h.
The CTest build runs it in the directory the files go to.
"""
import struct

CLASS = {"rSta": 0, "rDer": 1, "rAlg": 2, "rPar": 3, "rAli": 4, "iAlg": 5, "iPar": 6}
REAL, INTEGER = 0, 1
CONTINUOUS, PARAMETER = 0, 2
DISCRETE, CHANGEABLE, FIXED, FILE_WRITABLE, ARRAY = 1, 2, 32, 128, 256


def write(path, variables, equations=(), functions=()):
    """equations: {index, section, tag, what it defines: a variable's position or a name}."""
    strings, offsets = bytearray(b"\0"), {"": 0}
    kinds, names, reals, integers = bytearray(), bytearray(), [], []

    def s(text):
        if text not in offsets:
            offsets[text] = len(strings)
            strings.extend(text.encode() + b"\0")
        return offsets[text]

    for v in variables:
        attrs = [v.get(a, []) for a in ["start", "min", "max", "nominal"]]
        given = sum(1 << a for a, vs in enumerate(attrs) if vs)
        kinds += struct.pack("<I", CLASS[v["class"]] | v["base"] << 4 | v["variability"] << 7 | 1 << 14
                             | v["flags"] << 16 | given << 28)
        names += v["name"].encode() + b"\0"
        if v["flags"] & ARRAY:
            integers += [len(v["dims"])] + [x for d in v["dims"] for x in d] + [len(vs) for vs in attrs if vs]
        for vs in attrs:
            (reals if v["base"] == REAL else integers).extend(vs)
    aliases = sum(v["class"] == "rAli" for v in variables)
    model = struct.pack("<7I30i", *(s(x) for x in ["RealArrayVariable", "RealArrayVariable", "", "test-guid", "", "", ""]),
                        0, 0, 0, 0, 0, len(functions), aliases, *[0] * 6, max([e[0] + 1 for e in equations], default=0),
                        *[0] * 16)
    records, refs = bytearray(), []
    for index, section, tag, defines in equations:
        records += struct.pack("<5I", index, section + 256 * tag, len(refs), len(defines), 0)
        refs += [2 * s(d) + 1 if isinstance(d, str) else 2 * d for d in defines]
    function_names = struct.pack("<%dI" % len(functions), *(s(f) for f in functions))
    experiment = struct.pack("<4d3I", 0.0, 1.0, 0.002, 1e-6, s("dassl"), s("mat"), s(".*"))
    files = struct.pack("<I", s(""))
    sections = [(2, 148, model), (3, 44, experiment), (6, 4, bytes(kinds)), (7, 0, bytes(names)), (8, 4, files),
                (9, 2, struct.pack("<%dH" % len(variables), *[0] * len(variables))), (10, 10, bytes(10)),
                (11, 8, struct.pack("<%dd" % len(reals), *reals)),
                (12, 4, struct.pack("<%di" % len(integers), *integers)), (1, 0, bytes(strings)),
                (23, 20, bytes(records)), (24, 4, struct.pack("<%dI" % len(refs), *refs)), (25, 4, function_names)]
    pad = lambda n: (8 - n % 8) % 8
    offset = 8 + 12 * len(sections)
    offset += pad(offset)
    table, body = bytearray(), bytearray()
    for sid, width, data in sections:
        table += struct.pack("<HHII", sid, width, offset + len(body), len(data))
        body += data + b"\0" * pad(len(data))
    head = b"OMCI" + struct.pack("<HH", 4, len(sections)) + table
    with open(path, "wb") as f:
        f.write(head + b"\0" * pad(len(head)) + body)


write("01_RealArrayVariable_init.bin", [
    dict(name="x", vr=1000, ci=0, **{"class": "rAlg"}, base=REAL, variability=CONTINUOUS, flags=FILE_WRITABLE | ARRAY,
         dims=[(4, -1)], start=[7.0], min=[-0.2], max=[13.3]),
    dict(name="p", vr=1001, ci=0, **{"class": "iPar"}, base=INTEGER, variability=PARAMETER,
         flags=DISCRETE | CHANGEABLE | FIXED | FILE_WRITABLE, start=[5]),
])
write("02_RealMatrixVariable_init.bin", [
    dict(name="A", vr=1000, ci=0, **{"class": "rAlg"}, base=REAL, variability=CONTINUOUS, flags=FILE_WRITABLE | ARRAY,
         dims=[(3, -1), (2, -1)], start=[0.0, 0.1, 1.0, 1.1, 2.0, 2.1],
         nominal=[10.1, 10.2, 10.3, 10.4, 10.5, 10.6], min=[-0.01, 0.02, 0.03, 0.04, 0.05, 0.06],
         max=[100.1, 100.2, 100.3, 100.4, 100.5, 100.6]),
])
write("03_IntTensorVariable_init.bin", [
    dict(name="T", vr=1000, ci=0, **{"class": "iPar"}, base=INTEGER, variability=PARAMETER,
         flags=DISCRETE | CHANGEABLE | FIXED | FILE_WRITABLE | ARRAY, dims=[(-1, 1001), (3, -1), (4, -1)],
         start=list(range(1, 25))),
    dict(name="dim1", vr=1001, ci=1, **{"class": "iPar"}, base=INTEGER, variability=PARAMETER,
         flags=DISCRETE | FIXED | FILE_WRITABLE, start=[2]),
])

XY = [dict(name=n, vr=1000 + i, ci=i, **{"class": "rAlg"}, base=REAL, variability=CONTINUOUS, flags=FILE_WRITABLE)
      for i, n in enumerate(["x", "y"])]
INITIAL, REGULAR = 1, 4
ASSIGN, SYSTEM = 2, 5
write("04_Equations_init.bin", XY, functions=["f", "P.g"], equations=[
    (3, REGULAR, SYSTEM, [1, "$START.y", 0]),
    (1, INITIAL, ASSIGN, [0]),
])
write("05_BrokenEquations_init.bin", XY, equations=[(1, REGULAR, ASSIGN, [2])])
