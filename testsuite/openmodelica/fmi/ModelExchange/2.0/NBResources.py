"""usage: NBResources.py <fmu> <output_txt>"""
import sys
import zipfile

from fmpy import simulate_fmu

names = zipfile.ZipFile(sys.argv[1]).namelist()
result = simulate_fmu(sys.argv[1], stop_time=1.5, solver="Euler", step_size=0.1,
                      output=["n", "m[1]", "m[2]", "k", "y"])
with open(sys.argv[2], "w") as f:
    f.write("files: %d\n" % sum(n.endswith(("table_test@utf8.txt", "package.mo")) for n in names))
    f.write("%s\n" % ["%g" % v for v in list(result[-1])[1:]])
