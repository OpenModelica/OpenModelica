#!/usr/bin/env python3

#
# This file belongs to the OpenModelica Run-Time System
#
# Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
# c/o Linköpings universitet, Department of Computer and Information Science,
# SE-58183 Linköping, Sweden. All rights reserved.
#
# THIS PROGRAM IS PROVIDED UNDER THE TERMS OF THE BSD NEW LICENSE OR THE
# AGPL VERSION 3 LICENSE OR THE OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8. ANY
# USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES RECIPIENT'S
# ACCEPTANCE OF THE BSD NEW LICENSE OR THE OSMC PUBLIC LICENSE OR THE AGPL
# VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
#
# The OpenModelica software and the OSMC (Open Source Modelica Consortium) Public License
# (OSMC-PL) are obtained from OSMC, either from the above address, from the URLs:
# http://www.openmodelica.org or https://github.com/OpenModelica/ or
# http://www.ida.liu.se/projects/OpenModelica, and in the OpenModelica distribution.
# GNU AGPL version 3 is obtained from: https://www.gnu.org/licenses/licenses.html#GPL.
# The BSD NEW License is obtained from: http://www.opensource.org/licenses/BSD-3-Clause.
#
# This program is distributed WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY
# SET FORTH IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF
# OSMC-PL.
#

"""Writes the module-definition files of the DLLs of the Windows C runtime
that an FMU links, from the import libraries of an MSVC SDK, e.g. the one of
xwin. omc makes import libraries of them with lld to link an FMU for Windows
on any host. oldnames.txt has the POSIX names that oldnames.lib makes
aliases of, e.g. mkdir of _mkdir.

  make-defs.py <llvm-nm> <sdk> <out dir>
"""

import os
import subprocess
import sys

DLLS = {
  'ucrtbase': 'sdk/lib/ucrt/x86_64/ucrt.lib',
  'vcruntime140': 'crt/lib/x86_64/vcruntime.lib',
  'kernel32': 'sdk/lib/um/x86_64/kernel32.lib',
}


def exports(nm, lib):
  names = set()
  for line in subprocess.run([nm, lib], capture_output=True, text=True, check=True).stdout.splitlines():
    parts = line.split()
    if len(parts) == 3 and parts[1] == 'T':
      names.add(parts[2])
  imports = {n[len('__imp_'):] for n in names if n.startswith('__imp_')}
  return sorted((n, n not in names) for n in imports if n.isidentifier())


def oldnames(nm, lib):
  """The aliases of the weak externals of oldnames.lib, one per object."""
  aliases = []
  weak, target = {}, {}
  for line in subprocess.run([nm, '-A', lib], capture_output=True, text=True, check=True).stdout.splitlines():
    member, _, rest = line.rpartition(': ')
    parts = rest.split()
    if len(parts) >= 2 and parts[-2] == 'W' and not parts[-1].startswith('__imp_'):
      weak[member] = parts[-1]
    elif len(parts) == 2 and parts[0] == 'U' and not parts[1].startswith('__imp_'):
      target[member] = parts[1]
  for member, name in weak.items():
    if member in target:
      aliases.append((name, target[member]))
  return sorted(aliases)


def main(nm, sdk, out):
  for dll, lib in DLLS.items():
    with open(os.path.join(out, dll + '.def'), 'w', newline='\n') as f:
      f.write('LIBRARY %s.dll\nEXPORTS\n' % dll)
      for name, data in exports(nm, os.path.join(sdk, lib)):
        f.write('  %s%s\n' % (name, ' DATA' if data else ''))
  with open(os.path.join(out, 'oldnames.txt'), 'w', newline='\n') as f:
    for name, target in oldnames(nm, os.path.join(sdk, 'crt/lib/x86_64/oldnames.lib')):
      f.write('%s %s\n' % (name, target))


if __name__ == '__main__':
  if len(sys.argv) != 4:
    sys.exit(__doc__)
  main(*sys.argv[1:])
