#!/usr/bin/env python3
"""Copy what --target=wsl builds against into a Windows install tree, for the
zip distributions: the files of the WSL component of the installers.

  add-wsl-runtime.py <tree> <linux-tree>
"""

import os
import shutil
import sys

from files import wsl_files


def main(tree, linux):
  tree = os.path.abspath(tree)
  for rel, path in wsl_files(tree, os.path.abspath(linux)):
    dest = os.path.join(tree, rel)
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    shutil.copy2(path, dest)


if __name__ == '__main__':
  if len(sys.argv) != 3:
    sys.exit('usage: add-wsl-runtime.py <tree> <linux-tree>')
  main(*sys.argv[1:])
