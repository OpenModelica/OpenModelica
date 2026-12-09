# Prints the number of variables with dimensions in resources/<name>_init.bin
# of <name>.fmu (format: OMCompiler/SimulationRuntime/c/util/omc_init_bin.h).
import struct, sys, zipfile

name = sys.argv[1]
d = zipfile.ZipFile(name + ".fmu").read("resources/" + name + "_init.bin")
for i in range(struct.unpack_from("<H", d, 6)[0]):
    sid, _, offset, size = struct.unpack_from("<HHII", d, 8 + 12 * i)
    if sid == 6:
        kinds = struct.unpack_from("<%dI" % (size // 4), d, offset)
        print(sum(1 for k in kinds if k >> 16 & 256))
        break
else:
    print(0)
