#!/usr/bin/env python3
"""Build the .deb and .rpm packages of a Linux nightly from its deployed tree.

  linux-packages.py cli --tree T --out O --files F --describe D --triple X [--nightly]
  linux-packages.py gui --tree T --out O --files F --describe D --triple X \\
                        --qt-version 6.12.1 [--published URL] [--nightly]

cli packages the tree linux-deploy.sh made without Qt as openmodelica-<X.Y>
and writes its paths to F. gui packages the tree deployed with Qt: the paths
not in F as openmodelica-<X.Y>-gui, and lib/<triple>/omc/qt as
openmodelica-qt-<Qt X.Y>. Below 2.0 the names are openmodelica-rust-<X.Y>, as
the C omc packages of those releases are openmodelica-<X.Y>.

Everything installs into /opt/<name>, so different releases install side by
side. /usr/bin/omc-<X.Y> (and the same for the other tools) runs one of them;
the "openmodelica" alternatives group, which the C omc RPMs also use, selects
the one /usr/bin/omc runs.

The graphical clients get a menu entry per release series, named after it
("OMEdit 2.0"), as the packages of different series install side by side.

--nightly also makes openmodelica-nightly (cli) or openmodelica-nightly-gui
(gui), which depend on the packages of this release series by name. Their
version is the series, so they change only when the series does. The RPMs
have epoch 1, as the RPMs of the earlier C nightly builds were also named
openmodelica-nightly.

The Qt package changes only when its content does. Its revision is the first
one whose manifest under --published is missing or the same as this one.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

ARCHES = {
    'x86_64-linux-gnu': ('amd64', 'x86_64', 0x3E),
    'aarch64-linux-gnu': ('arm64', 'aarch64', 0xB7),
}

ALTERNATIVES_SLAVES = ['OMSimulator', 'omgendoc', 'OMEdit', 'OMShell', 'OMShell-terminal', 'OMNotebook', 'OMPlot']

REPO = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))

# The menu entries: icon in the source tree, comment, categories, terminal, arguments.
DESKTOP_ENTRIES = {
    'OMEdit': ('OMEdit/OMEditLIB/Resources/icons/omedit.png', 'A Modelica connection editor',
               'Science;Math;Engineering;', False, ' %f'),
    'OMNotebook': ('OMNotebook/OMNotebook/OMNotebookGUI/Resources/OMNotebook_icon.svg',
                   'An electronic notebook for Modelica', 'Science;Math;Engineering;', False, ' %f'),
    'OMShell': ('OMShell/OMShell/OMShellGUI/Resources/omshell-large.svg', 'An interactive OpenModelica session',
                'Development;IDE;', False, ''),
    'OMShell-terminal': ('OMShell/OMShell/OMShellGUI/Resources/omshell-terminal-large.svg',
                         'An interactive OpenModelica session in a terminal', 'Development;IDE;', True, ''),
}

# The libraries linux-deploy.sh leaves to the target system, with the Debian
# package that has each.
SYSTEM_LIBS = [
    (r'ld-linux.*|lib(c|m|dl|pthread|rt|resolv|nsl|util|mvec|anl)\.so\.[0-9]+', 'libc6'),
    (r'libcrypt\.so\.1', 'libcrypt1'),
    (r'libstdc\+\+\.so\.6', 'libstdc++6'),
    (r'libgcc_s\.so\.1', 'libgcc-s1'),
    (r'libGL\.so\.1', 'libgl1'),
    (r'libGLX\.so\.0', 'libglx0'),
    (r'libGLdispatch\.so\.0', 'libglvnd0'),
    (r'libOpenGL\.so\.0', 'libopengl0'),
    (r'libEGL\.so\.1', 'libegl1'),
    (r'libdrm\.so\.2', 'libdrm2'),
    (r'libgbm\.so\.1', 'libgbm1'),
    (r'libz\.so\.1', 'zlib1g'),
    (r'libexpat\.so\.1', 'libexpat1'),
]

# The GCC release that introduced a GLIBCXX symbol version.
GLIBCXX_GCC = {30: '12', 29: '11', 28: '10', 26: '9', 25: '8', 24: '7', 22: '6', 21: '5'}

MAINTAINER = 'OpenModelica Build System <build@openmodelica.org>'
HOMEPAGE = 'https://openmodelica.org'


class Version:
    def __init__(self, describe):
        desc = describe.removeprefix('v')
        m = re.fullmatch(r'([0-9]+)\.([0-9]+)\.([0-9]+)(-[0-9A-Za-z.-]+)?', desc)
        if not m:
            sys.exit(f'linux-packages.py: "{describe}" is not a version from git describe')
        self.major, self.minor, self.patch = (int(g) for g in m.groups()[:3])
        tag = re.sub(r'-[0-9]+-g[0-9a-f]+$', '', desc)
        self.prerelease = '-' in tag
        # The renderings of cmake/omc_git_revision.cmake (Debian) and of the RPM
        # nightlies in apt-build, so these sort like the other OpenModelica packages.
        self.deb = desc.replace('-', '~', 1)
        self.rpm = re.sub(r'-([0-9]+)-g([0-9a-f]+)$', r'^\1.g\2', self.deb).replace('-', '~')
        series = f'{self.major}.{self.minor}'
        self.name = f'openmodelica-{series}' if self.major >= 2 else f'openmodelica-rust-{series}'
        self.suffix = self.name.removeprefix('openmodelica-')
        if self.major >= 2 and not self.prerelease:
            self.priority = self.major * 1000000 + self.minor * 1000 + self.patch
        else:
            self.priority = self.major * 1000 + self.minor


def run(*cmd, **kw):
    subprocess.run(cmd, check=True, **kw)


def tree_paths(root):
    """Every file, symlink and directory under root, relative to it."""
    out = []
    for dirpath, dirnames, filenames in os.walk(root):
        rel = os.path.relpath(dirpath, root)
        for name in dirnames + filenames:
            out.append(os.path.normpath(os.path.join(rel, name)))
    return sorted(out)


def copy_path(src_root, rel, dst_root):
    src = os.path.join(src_root, rel)
    dst = os.path.join(dst_root, rel)
    if os.path.isdir(src) and not os.path.islink(src):
        os.makedirs(dst, exist_ok=True)
        return
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if os.path.islink(src):
        os.symlink(os.readlink(src), dst)
    else:
        try:
            os.link(src, dst)
        except OSError:
            shutil.copy2(src, dst)


def elf_machine(path):
    try:
        with open(path, 'rb') as f:
            head = f.read(20)
    except OSError:
        return None
    if len(head) < 20 or head[:4] != b'\x7fELF':
        return None
    return int.from_bytes(head[18:20], 'little')


def elf_needs(path):
    """{soname: {symbol versions}} of what path needs."""
    out = subprocess.run(['readelf', '-dVW', path], check=True, capture_output=True, text=True).stdout
    needs = {}
    in_needs = False
    current = None
    for line in out.splitlines():
        m = re.search(r'\(NEEDED\).*\[(.*)\]', line)
        if m:
            needs.setdefault(m.group(1), set())
            continue
        if line.startswith('Version needs section'):
            in_needs = True
            continue
        if line.startswith('Version '):
            in_needs = False
            continue
        if not in_needs:
            continue
        m = re.search(r'File: (\S+)', line)
        if m:
            current = m.group(1)
            needs.setdefault(current, set())
            continue
        m = re.search(r'Name: (\S+)', line)
        if m and current:
            needs[current].add(m.group(1))
    return needs


def system_needs(root, machine, provided):
    """What the ELF files of the target architecture under root need from the
    system. Anything else they need must be in provided."""
    system = {}
    missing = []
    for rel in tree_paths(root):
        path = os.path.join(root, rel)
        # The FMU libraries for FreeBSD, which is not always in the ELF header.
        if re.match(r'(.*/)?lib/[^/]*-freebsd/', rel):
            continue
        if os.path.islink(path) or not os.path.isfile(path) or elf_machine(path) != machine:
            continue
        for soname, versions in elf_needs(path).items():
            if any(re.fullmatch(pat, soname) for pat, _ in SYSTEM_LIBS):
                system.setdefault(soname, set()).update(versions)
            elif soname not in provided:
                missing.append(f'{rel}: {soname}')
    if missing:
        sys.exit('linux-packages.py: not in the packages and not a system library:\n  ' + '\n  '.join(missing))
    return system


def version_key(v):
    return tuple(int(p) for p in v.split('.'))


def deb_depends(system):
    deps = {}
    for soname, versions in system.items():
        pkg = next(p for pat, p in SYSTEM_LIBS if re.fullmatch(pat, soname))
        deps.setdefault(pkg, set()).update(versions)
    out = []
    for pkg, versions in sorted(deps.items()):
        if pkg == 'libc6':
            glibc = [v.removeprefix('GLIBC_') for v in versions if re.fullmatch(r'GLIBC_[0-9.]+', v)]
            out.append(f'libc6 (>= {max(glibc, key=version_key)})' if glibc else pkg)
        elif pkg == 'libstdc++6':
            cxx = [int(v.split('.')[-1]) for v in versions if re.fullmatch(r'GLIBCXX_3\.4\.[0-9]+', v)]
            gcc = GLIBCXX_GCC.get(max(cxx)) if cxx else None
            out.append(f'libstdc++6 (>= {gcc})' if gcc else pkg)
        else:
            out.append(pkg)
    return out


def rpm_requires(system):
    """The capabilities rpm's own ELF dependency generator would ask for."""
    out = set()
    for soname, versions in system.items():
        out.add(f'{soname}()(64bit)')
        out.update(f'{soname}({v})(64bit)' for v in versions if v != 'GLIBC_PRIVATE')
    return sorted(out)


def installed_size(root):
    total = 0
    for dirpath, _, filenames in os.walk(root):
        for name in filenames:
            path = os.path.join(dirpath, name)
            if not os.path.islink(path):
                total += os.path.getsize(path)
    return (total + 1023) // 1024


def write_script(path, body):
    with open(path, 'w') as f:
        f.write('#!/bin/sh\nset -e\n' + body)
    os.chmod(path, 0o755)


class Package:
    def __init__(self, name, deb_version, rpm_version, summary, description, revision=1, epoch=0):
        self.name = name
        self.deb_version = deb_version
        self.rpm_version = rpm_version
        self.revision = revision
        self.epoch = epoch
        self.summary = summary
        self.description = description
        self.depends = []
        self.recommends = []
        self.requires = []
        self.rpm_recommends = []
        self.postinst = ''
        self.prerm = ''
        self.postrm = ''
        self.rpm_post = ''
        self.rpm_preun = ''
        self.rpm_postun = ''

    def build_deb(self, root, arch, out):
        control = os.path.join(root, 'DEBIAN')
        os.makedirs(control)
        lines = [
            f'Package: {self.name}',
            f'Version: {self.deb_version}-{self.revision}',
            f'Architecture: {arch}',
            f'Maintainer: {MAINTAINER}',
            f'Installed-Size: {installed_size(root)}',
        ]
        if self.depends:
            lines.append('Depends: ' + ', '.join(self.depends))
        if self.recommends:
            lines.append('Recommends: ' + ', '.join(self.recommends))
        lines += [
            'Section: math',
            'Priority: optional',
            f'Homepage: {HOMEPAGE}',
            f'Description: {self.summary}',
        ]
        lines += [' ' + line if line else ' .' for line in self.description.splitlines()]
        with open(os.path.join(control, 'control'), 'w') as f:
            f.write('\n'.join(lines) + '\n')
        for script, body in (('postinst', self.postinst), ('prerm', self.prerm), ('postrm', self.postrm)):
            if body:
                write_script(os.path.join(control, script), body)
        deb = os.path.join(out, f'{self.name}_{self.deb_version}-{self.revision}_{arch}.deb')
        run('dpkg-deb', '--root-owner-group', '-Zxz', '--build', root, deb, stdout=subprocess.DEVNULL)
        shutil.rmtree(control)
        return deb

    def build_rpm(self, root, arch, out, work):
        spec = os.path.join(work, f'{self.name}.spec')
        lines = [
            '%define __spec_install_post %{nil}',
            '%define __os_install_post %{nil}',
            '%define debug_package %{nil}',
            '%define _build_id_links none',
            f'Name: {self.name}',
        ]
        if self.epoch:
            lines.append(f'Epoch: {self.epoch}')
        lines += [
            f'Version: {self.rpm_version}',
            f'Release: {self.revision}',
            f'Summary: {self.summary}',
            'License: OSMC-PL',
            f'URL: {HOMEPAGE}',
            'AutoReqProv: no',
        ]
        lines += [f'Requires: {r}' for r in self.requires]
        lines += [f'Recommends: {r}' for r in self.rpm_recommends]
        if self.rpm_post or self.rpm_preun or self.rpm_postun:
            lines += ['Requires(post): /usr/sbin/update-alternatives',
                      'Requires(preun): /usr/sbin/update-alternatives',
                      'Requires(postun): /usr/sbin/update-alternatives']
        lines += ['', '%description', self.description, '', '%install',
                  f'cp -al "{root}"/. "%{{buildroot}}"/', '']
        for section, body in (('%post', self.rpm_post), ('%preun', self.rpm_preun), ('%postun', self.rpm_postun)):
            if body:
                lines += [section, body, '']
        lines += ['%files', '%defattr(-,root,root,-)']
        for d in ('/opt', '/usr/bin', '/usr/share/applications'):
            if os.path.isdir(root + d):
                lines += [f'{d}/{rel}' for rel in sorted(os.listdir(root + d))]
        with open(spec, 'w') as f:
            f.write('\n'.join(lines) + '\n')
        run('rpmbuild', '-bb', '--quiet', '--target', f'{arch}-linux',
            '--dbpath', f'{work}/rpmdb',
            '--define', f'_topdir {work}/rpmbuild',
            '--define', f'_rpmdir {out}',
            '--define', '_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm',
            '--define', '_binary_payload w19T.zstdio',
            spec, stdout=subprocess.DEVNULL)
        return os.path.join(out, f'{self.name}-{self.rpm_version}-{self.revision}.{arch}.rpm')


def usr_bin_links(stage, prefix, suffix, tools):
    os.makedirs(os.path.join(stage, 'usr/bin'), exist_ok=True)
    for tool in tools:
        os.symlink(os.path.relpath(f'{prefix}/bin/{tool}', '/usr/bin'), os.path.join(stage, f'usr/bin/{tool}-{suffix}'))


def desktop_entries(stage, prefix, v, tools):
    apps = os.path.join(stage, 'usr/share/applications')
    pixmaps = stage + prefix + '/share/pixmaps'
    for tool in tools:
        if tool not in DESKTOP_ENTRIES:
            continue
        icon, comment, categories, terminal, args = DESKTOP_ENTRIES[tool]
        os.makedirs(apps, exist_ok=True)
        os.makedirs(pixmaps, exist_ok=True)
        shutil.copy(os.path.join(REPO, icon), pixmaps)
        exe = f'{prefix}/bin/{tool}'
        lines = ['[Desktop Entry]', 'Type=Application', f'Name={tool} {v.major}.{v.minor}',
                 'GenericName=Physical modeling and simulation tool', f'Comment={comment}',
                 f'TryExec={exe}', f'Exec={exe}{args}', f'Icon={prefix}/share/pixmaps/{os.path.basename(icon)}',
                 f'Terminal={str(terminal).lower()}', f'Categories={categories}']
        if not terminal:
            lines.append('StartupNotify=true')
        with open(os.path.join(apps, f'{v.name}-{tool.lower()}.desktop'), 'w') as f:
            f.write('\n'.join(lines) + '\n')


def alternatives_script(prefix, v):
    tools = ' '.join(ALTERNATIVES_SLAVES)
    return f'''#!/bin/sh
# Adds {v.name} to the "openmodelica" alternatives group, with a slave for
# each of its tools that is installed.
set -e
slaves=
for tool in {tools}; do
  if [ -e /usr/bin/$tool-{v.suffix} ]; then
    slaves="$slaves --slave /usr/bin/$tool openmodelica-$tool /usr/bin/$tool-{v.suffix}"
  fi
done
update-alternatives --install /usr/bin/omc openmodelica /usr/bin/omc-{v.suffix} {v.priority} $slaves
'''


def build_nightly(args, v, deb_arch, rpm_arch, name, depends, summary):
    work = tempfile.mkdtemp(dir=args.out)
    stage = os.path.join(work, 'stage')
    os.makedirs(stage)
    series = f'{v.major}.{v.minor}'
    pkg = Package(name, series, series, summary,
                  f'''Installs {depends[0]}, the release series of the nightly builds of
OpenModelica. When the nightly builds move on to the next series, an upgrade
installs that one.''', epoch=1)
    pkg.depends = depends
    pkg.requires = depends
    print(pkg.build_deb(stage, deb_arch, args.out))
    print(pkg.build_rpm(stage, rpm_arch, args.out, work))
    shutil.rmtree(work)


def build_cli(args, v, deb_arch, rpm_arch, machine):
    prefix = f'/opt/{v.name}'
    paths = tree_paths(args.tree)
    with open(args.files, 'w') as f:
        f.write('\n'.join(paths) + '\n')
    work = tempfile.mkdtemp(dir=args.out)
    stage = os.path.join(work, 'stage')
    for rel in paths:
        copy_path(args.tree, rel, stage + prefix)
    register = f'{prefix}/share/omc/register-alternatives'
    os.makedirs(os.path.dirname(stage + register), exist_ok=True)
    with open(stage + register, 'w') as f:
        f.write(alternatives_script(prefix, v))
    os.chmod(stage + register, 0o755)
    tools = [t for t in ['omc'] + ALTERNATIVES_SLAVES if os.path.exists(os.path.join(args.tree, 'bin', t))]
    usr_bin_links(stage, prefix, v.suffix, tools)

    system = system_needs(stage, machine, {os.path.basename(p) for p in paths})
    pkg = Package(v.name, v.deb, v.rpm, f'OpenModelica {v.major}.{v.minor} command-line tools',
                  f'''The OpenModelica compiler omc, OMSimulator and omgendoc, in {prefix}.
/usr/bin/omc-{v.suffix} runs this version; the "openmodelica" alternatives
group selects the one /usr/bin/omc runs.''')
    pkg.depends = deb_depends(system) + ['python3', 'python3-lxml', 'clang', 'make']
    pkg.recommends = ['cmake']
    pkg.requires = rpm_requires(system) + ['python3', 'python3-lxml', 'clang', 'make']
    pkg.rpm_recommends = ['cmake']
    pkg.postinst = f'if [ "$1" = configure ]; then\n  {register}\nfi\n'
    remove = f'update-alternatives --remove openmodelica /usr/bin/omc-{v.suffix}'
    pkg.prerm = f'if [ "$1" = remove ] || [ "$1" = deconfigure ]; then\n  {remove}\nfi\n'
    pkg.rpm_post = register
    pkg.rpm_preun = f'if [ $1 -eq 0 ]; then\n  {remove}\nfi'
    print(pkg.build_deb(stage, deb_arch, args.out))
    print(pkg.build_rpm(stage, rpm_arch, args.out, work))
    shutil.rmtree(work)
    if args.nightly:
        build_nightly(args, v, deb_arch, rpm_arch, 'openmodelica-nightly', [v.name],
                      'OpenModelica nightly build, command-line tools')


def manifest(root):
    lines = []
    for rel in tree_paths(root):
        path = os.path.join(root, rel)
        st = os.lstat(path)
        if os.path.islink(path):
            lines.append(f'l {rel} -> {os.readlink(path)}')
        elif os.path.isdir(path):
            lines.append(f'd {oct(st.st_mode & 0o7777)} {rel}')
        else:
            lines.append(f'f {oct(st.st_mode & 0o7777)} {st.st_size} {rel}')
    return '\n'.join(lines) + '\n'


def published_manifest(base, name):
    if not base:
        return None
    if '://' not in base:
        path = os.path.join(base, name)
        return open(path).read() if os.path.exists(path) else None
    try:
        with urllib.request.urlopen(base.rstrip('/') + '/' + name, timeout=60) as r:
            return r.read().decode()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None
        raise


def build_gui(args, v, deb_arch, rpm_arch, machine):
    prefix = f'/opt/{v.name}'
    qt_rel = f'lib/{args.triple}/omc/qt'
    qt_series = '.'.join(args.qt_version.split('.')[:2])
    qt_name = f'openmodelica-qt-{qt_series}'
    qt_prefix = f'/opt/{qt_name}'
    with open(args.files) as f:
        cli_paths = set(f.read().split())

    work = tempfile.mkdtemp(dir=args.out)
    qt_stage = os.path.join(work, 'qt')
    for rel in tree_paths(os.path.join(args.tree, qt_rel)):
        copy_path(os.path.join(args.tree, qt_rel), rel, qt_stage + qt_prefix)
    qt_manifest = manifest(qt_stage)
    revision = 1
    while True:
        base = f'{qt_name}_{args.qt_version}-{revision}_{deb_arch}'
        published = published_manifest(args.published, base + '.manifest')
        if published is None or published == qt_manifest:
            break
        revision += 1
    with open(os.path.join(args.out, base + '.manifest'), 'w') as f:
        f.write(qt_manifest)

    qt_names = {os.path.basename(p) for p in tree_paths(qt_stage)}
    qt_system = system_needs(qt_stage, machine, qt_names)
    qt = Package(qt_name, args.qt_version, args.qt_version, f'Qt {qt_series} for the OpenModelica packages',
                 f'''The Qt libraries, plugins and QML modules the graphical clients of the
OpenModelica packages run with, in {qt_prefix}, with the libraries they
need that a system does not always have. Not for use by other programs.''', revision)
    qt.depends = deb_depends(qt_system)
    qt.requires = rpm_requires(qt_system)
    print(qt.build_deb(qt_stage, deb_arch, args.out))
    print(qt.build_rpm(qt_stage, rpm_arch, args.out, work))

    stage = os.path.join(work, 'gui')
    gui_paths = [p for p in tree_paths(args.tree)
                 if p not in cli_paths and p != qt_rel and not p.startswith(qt_rel + '/')]
    for rel in gui_paths:
        copy_path(args.tree, rel, stage + prefix)
    link = stage + prefix + '/' + qt_rel
    os.makedirs(os.path.dirname(link), exist_ok=True)
    os.symlink(os.path.relpath(qt_prefix, os.path.dirname(prefix + '/' + qt_rel)), link)
    tools = [t for t in ALTERNATIVES_SLAVES
             if f'bin/{t}' in gui_paths and os.path.exists(os.path.join(args.tree, 'bin', t))]
    usr_bin_links(stage, prefix, v.suffix, tools)
    desktop_entries(stage, prefix, v, tools)

    provided = {os.path.basename(p) for p in cli_paths | set(gui_paths)} | qt_names
    system = system_needs(stage, machine, provided)
    pkg = Package(f'{v.name}-gui', v.deb, v.rpm, f'OpenModelica {v.major}.{v.minor} graphical clients',
                  f'''OMEdit, OMShell, OMNotebook and OMPlot of {v.name}, and the
OpenModelica User's Guide, in {prefix}, with menu entries.''')
    pkg.depends = [f'{v.name} (= {v.deb}-1)', f'{qt_name} (>= {args.qt_version}-{revision})'] + deb_depends(system)
    pkg.requires = [f'{v.name} = {v.rpm}-1', f'{qt_name} >= {args.qt_version}-{revision}'] + rpm_requires(system)
    register = f'{prefix}/share/omc/register-alternatives'
    pkg.postinst = f'if [ "$1" = configure ]; then\n  {register}\nfi\n'
    pkg.postrm = f'if [ "$1" = remove ] && [ -x {register} ]; then\n  {register}\nfi\n'
    pkg.rpm_post = register
    pkg.rpm_postun = f'if [ $1 -eq 0 ] && [ -x {register} ]; then\n  {register}\nfi'
    print(pkg.build_deb(stage, deb_arch, args.out))
    print(pkg.build_rpm(stage, rpm_arch, args.out, work))
    shutil.rmtree(work)
    if args.nightly:
        build_nightly(args, v, deb_arch, rpm_arch, 'openmodelica-nightly-gui',
                      [f'{v.name}-gui', 'openmodelica-nightly'], 'OpenModelica nightly build, graphical clients')


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('kind', choices=['cli', 'gui'])
    p.add_argument('--tree', required=True)
    p.add_argument('--out', required=True)
    p.add_argument('--files', required=True)
    p.add_argument('--describe', required=True)
    p.add_argument('--triple', required=True, choices=sorted(ARCHES))
    p.add_argument('--qt-version')
    p.add_argument('--published', default='')
    p.add_argument('--nightly', action='store_true')
    args = p.parse_args()
    args.tree = os.path.abspath(args.tree)
    args.out = os.path.abspath(args.out)
    os.makedirs(args.out, exist_ok=True)
    v = Version(args.describe)
    deb_arch, rpm_arch, machine = ARCHES[args.triple]
    if args.kind == 'cli':
        build_cli(args, v, deb_arch, rpm_arch, machine)
    else:
        if not args.qt_version:
            p.error('gui needs --qt-version')
        build_gui(args, v, deb_arch, rpm_arch, machine)


if __name__ == '__main__':
    main()
