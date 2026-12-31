"""usage: NBTimeAlias.py <fmu> <output_txt>"""
import sys

from fmpy import simulate_fmu

result = simulate_fmu(sys.argv[1], stop_time=1.0, output_interval=0.5, relative_tolerance=1e-8,
                      output=["y", "z", "w", "x"])
with open(sys.argv[2], "w") as f:
    for row in result:
        f.write("%s\n" % ["%.4f" % (v + 0.0) for v in row])
