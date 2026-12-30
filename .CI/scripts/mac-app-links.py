#!/usr/bin/env python3
"""Make the app bundles of mac-app-bundle.sh ready for the zip of
openmodelicaup. The other clients are hard links of OMEdit.app, which a zip
would store once more for each client.

  mac-app-links.py <dir>

Replaces what the other bundles in <dir> share with OMEdit.app by symbolic
links, whole directories where possible, and lists these links in
<dir>/.hardlinks: openmodelicaup installs them as hard links again. It keeps
all other symbolic links, such as those of the Qt frameworks. The program of
each client stays a file, so that the bundle also starts where the links are
symbolic: in an unpacked zip, or with an openmodelicaup before 0.5.0.
"""

import os
import shutil
import sys

MAIN = "OMEdit.app"


def shared(a, b, own):
    """Whether b is the same as a: hard links of its files, and no other files."""
    if b == own:
        return False
    if os.path.islink(a) or os.path.islink(b):
        return os.path.islink(a) and os.path.islink(b) and os.readlink(a) == os.readlink(b)
    if os.path.isdir(a) and os.path.isdir(b):
        names = os.listdir(b)
        return sorted(os.listdir(a)) == sorted(names) and all(
            shared(os.path.join(a, n), os.path.join(b, n), own) for n in names
        )
    return os.path.isfile(a) and os.path.isfile(b) and os.path.samefile(a, b)


def link(a, b, own, links):
    """Replaces what b shares with a, and adds the new links to links."""
    # A symbolic link that both have is not one of ours, so it stays.
    if os.path.islink(b) or not os.path.lexists(a):
        return
    if shared(a, b, own):
        if os.path.isdir(b):
            shutil.rmtree(b)
        else:
            os.remove(b)
        os.symlink(os.path.relpath(a, os.path.dirname(b)), b)
        links.append(b)
    elif os.path.isdir(a) and os.path.isdir(b):
        for name in sorted(os.listdir(b)):
            link(os.path.join(a, name), os.path.join(b, name), own, links)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    os.chdir(sys.argv[1])
    links = []
    for app in sorted(os.listdir(".")):
        if app.endswith(".app") and app != MAIN:
            own = os.path.join(app, "Contents", "MacOS", app[: -len(".app")])
            if not os.path.isfile(own):
                sys.exit(f"ERROR: {own} is missing")
            count = len(links)
            link(MAIN, app, own, links)
            if len(links) == count:
                sys.exit(f"ERROR: {app} shares nothing with {MAIN}")
    with open(".hardlinks", "w", encoding="utf-8") as f:
        f.writelines(f"{path}\n" for path in links)
    print("\n".join(links))


if __name__ == "__main__":
    main()
