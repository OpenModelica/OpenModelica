#!/usr/bin/env python3
"""The libraries that an FMU of one platform links (the static ones that
OMCompiler/SimulationRuntime/fmi/export/buildproject/CMakeLists.txt.in finds,
the Rust runtime of a C+Rust FMU, and OpenBLAS), carried from the nightly build of that
platform to the install trees of the others, so that one installation can
export FMUs for all of them.

  fmu-libs.py collect <tree> <out> <triple>
      Copy them from <tree>/lib/<dir>/omc to <out>/lib/<dir>/omc. The universal
      macOS directory becomes <triple>, as the FMU loaders name theirs. <tree>
      is an installation, or the fmu-libs/ of a build directory (fmu_libs target).
  fmu-libs.py add <tree> <dir>...
      Copy each <dir>/lib/*/omc into <tree>, unless <tree> has that runtime.
"""

import glob
import os
import shutil
import sys

LIBRARIES = [
  'SimulationRuntimeFMI', 'SimulationRuntimeFMICompat',
  'sundials_kinsol', 'sundials_cvode', 'sundials_idas', 'sundials_sunlinsolklu',
  'sundials_sunlinsollapackdense', 'sundials_sunlinsoldense', 'sundials_sunmatrixsparse',
  'sundials_sunmatrixdense', 'sundials_nvecserial', 'sundials_core',
  'klu', 'amd', 'colamd', 'btf', 'suitesparseconfig', 'lis',
  'ModelicaStandardTables', 'ModelicaIO', 'ModelicaMatIO', 'ModelicaExternalC',
  'zlib', 'zlibstatic',
]
RUNTIME = LIBRARIES[0]
# Named so on every platform. SimulationRuntimeRust.lib is the import library of the DLL.
RUST_RUNTIME = 'libSimulationRuntimeRust.a'
OPENBLAS = ['libopenblas.so.0', 'libopenblas.dll']


def files(omc):
  found = [f for f in [RUST_RUNTIME, 'libgcc_fmu.a'] + OPENBLAS if os.path.isfile(os.path.join(omc, f))]
  for lib in LIBRARIES:
    for name in ['lib%s.a' % lib, '%s.lib' % lib, '%s_static.lib' % lib]:
      if os.path.isfile(os.path.join(omc, name)):
        found.append(name)
  return found


def has_runtime(omc):
  return any(n.startswith(('lib' + RUNTIME, RUNTIME)) for n in files(omc))


def collect(tree, out, triple):
  dirs = [d for d in glob.glob(os.path.join(tree, 'lib', '*', 'omc')) if has_runtime(d)]
  if len(dirs) != 1:
    sys.exit('%s has no single lib/<dir>/omc with the %s library' % (tree, RUNTIME))
  name = os.path.basename(os.path.dirname(dirs[0]))
  if name == 'universal-apple-darwin':
    name = triple
  dest = os.path.join(out, 'lib', name, 'omc')
  os.makedirs(dest, exist_ok=True)
  for f in files(dirs[0]):
    shutil.copy2(os.path.join(dirs[0], f), dest)
  dll = os.path.join(tree, 'bin', 'libopenblas.dll')
  if os.path.isfile(dll):
    shutil.copy2(dll, dest)


def add(tree, sources):
  universal = os.path.join(tree, 'lib', 'universal-apple-darwin', 'omc')
  for src in sources:
    for omc in glob.glob(os.path.join(src, 'lib', '*', 'omc')):
      name = os.path.basename(os.path.dirname(omc))
      dest = os.path.join(tree, 'lib', name, 'omc')
      if has_runtime(dest) or (name.endswith('-apple-darwin') and has_runtime(universal)):
        continue
      os.makedirs(dest, exist_ok=True)
      for f in files(omc):
        shutil.copy2(os.path.join(omc, f), dest)


if __name__ == '__main__':
  if len(sys.argv) == 5 and sys.argv[1] == 'collect':
    collect(*sys.argv[2:])
  elif len(sys.argv) >= 3 and sys.argv[1] == 'add':
    add(sys.argv[2], sys.argv[3:])
  else:
    sys.exit(__doc__)
