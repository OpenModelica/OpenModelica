"""Simulate the FMUs and compare y(1) with the exact solution.

usage: FmuSolverFlags.py <output_txt> <fmu>...
"""
import sys
import zipfile

from fmpy import simulate_fmu

EXACT = 0.38395223


def simulate(fmu):
    res = simulate_fmu(fmu, stop_time=1.0, output_interval=0.1, output=["y"], fmi_type="CoSimulation")
    return res["y"][-1]


def with_byte_order_mark(fmu, copy):
    with zipfile.ZipFile(fmu) as src, zipfile.ZipFile(copy, "w") as dst:
        for info in src.infolist():
            mark = b"\xef\xbb\xbf" if info.filename.endswith("_flags.json") else b""
            dst.writestr(info, mark + src.read(info))
    return copy


def is_rejected(fmu):
    try:
        simulate(fmu)
    except Exception as e:
        print(e)
        return "nstantiate" in str(e)
    return False


def main(output, default, order, adams, wrong):
    results = [simulate(fmu) for fmu in (default, order, adams)]
    errors = [abs(y - EXACT) for y in results]
    marked = simulate(with_byte_order_mark(order, "FmuSolverFlagsBom.fmu"))
    with open(output, "w") as f:
        f.write("default: error < 3e-5: %s\n" % (errors[0] < 3e-5))
        f.write("first order: error > 3e-5: %s\n" % (3e-5 < errors[1] < 3e-3))
        f.write("Adams: error < 3e-5: %s, other result: %s\n" % (errors[2] < 3e-5, results[2] != results[0]))
        f.write("first order, with a byte order mark: same result: %s\n" % (marked == results[1]))
        f.write("wrong order: not instantiated: %s\n" % is_rejected(wrong))


main(*sys.argv[1:])
