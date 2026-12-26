"""Reset the FMU many times and compare the size of the heap (glibc only).

usage: FmuResetCvode.py <output_txt> <fmu>
"""
import ctypes
import shutil
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Slave


class Mallinfo2(ctypes.Structure):
    _fields_ = [(name, ctypes.c_size_t) for name in (
        "arena", "ordblks", "smblks", "hblks", "hblkhd",
        "usmblks", "fsmblks", "uordblks", "fordblks", "keepcost")]


def heap():
    try:
        mallinfo2 = ctypes.CDLL(None).mallinfo2
    except (AttributeError, OSError, TypeError):
        return 0
    mallinfo2.restype = Mallinfo2
    return mallinfo2().uordblks


def run(fmu, cycles):
    for _ in range(cycles):
        fmu.reset()
        fmu.setupExperiment(startTime=0.0)
        fmu.enterInitializationMode()
        fmu.exitInitializationMode()
        for i in range(3):
            fmu.doStep(0.1 * i, 0.1)


def main(output, filename):
    unzipdir = extract(filename)
    md = read_model_description(filename)
    fmu = FMU2Slave(guid=md.guid, unzipDirectory=unzipdir, instanceName="fmu",
                    modelIdentifier=md.coSimulation.modelIdentifier)
    fmu.instantiate()
    run(fmu, 50)
    before = heap()
    run(fmu, 1000)
    growth = heap() - before
    print("growth", growth)
    fmu.freeInstance()
    shutil.rmtree(unzipdir, ignore_errors=True)
    with open(output, "w") as f:
        f.write("heap growth < 20 kB: %s\n" % (growth < 20000))


main(sys.argv[1], sys.argv[2])
