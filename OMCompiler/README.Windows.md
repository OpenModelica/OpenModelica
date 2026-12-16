# Windows Instructions

OpenModelica for Windows is built for the MSVC ABI (`x86_64-pc-windows-msvc`). There are
two ways to build it:

- Cross-compile it on Linux. On a Windows computer, use WSL 2 (Windows Subsystem for
  Linux), sections 1 to 6. The C/C++ code is compiled with clang-cl and
  [cargo-xwin](https://github.com/rust-cross/cargo-xwin). The nightly builds and the
  `cross-build-omc-msvc` stage of the CI build it in this way. The result is a Windows
  installation of OpenModelica: `omc.exe`, the simulation runtimes and, if you want, the
  GUI clients.
- Compile it natively with Visual Studio, see
  [7](#7-native-build-with-visual-studio). This needs no Linux, but it is not tested as
  much.

> [!NOTE]
> OMDev and MSYS2 cannot compile omc any more, because omc is now built from Rust (see
> [Compiler/OpenModelica.rs](Compiler/OpenModelica.rs/README.md)). They can only build
> the simulation runtimes (`-DOM_OMC_ENABLE_COMPILER=OFF`), as the Jenkins job OM_Win
> does.

## Table of content

- [1 Set up WSL](#1-set-up-wsl)
  - [1.1 Install Ubuntu](#11-install-ubuntu)
  - [1.2 Memory](#12-memory)
  - [1.3 Clone OpenModelica](#13-clone-openmodelica)
- [2 Build dependencies](#2-build-dependencies)
  - [2.1 Linux build dependencies](#21-linux-build-dependencies)
  - [2.2 Rust](#22-rust)
  - [2.3 Cross-compilers for Windows](#23-cross-compilers-for-windows)
  - [2.4 Qt for the GUI clients](#24-qt-for-the-gui-clients)
- [3 Compile OpenModelica for Windows](#3-compile-openmodelica-for-windows)
  - [3.1 omc and the simulation runtimes](#31-omc-and-the-simulation-runtimes)
  - [3.2 GUI clients](#32-gui-clients)
  - [3.3 Run OpenModelica on Windows](#33-run-openmodelica-on-windows)
- [4 Installer](#4-installer)
- [5 OpenModelica for Linux in WSL](#5-openmodelica-for-linux-in-wsl)
- [6 Test Suite](#6-test-suite)
- [7 Native build with Visual Studio](#7-native-build-with-visual-studio)
  - [7.1 Requirements](#71-requirements)
  - [7.2 Clone OpenModelica](#72-clone-openmodelica)
  - [7.3 Compile](#73-compile)

## 1 Set up WSL

### 1.1 Install Ubuntu

In PowerShell:

```powershell
wsl --install -d Ubuntu-26.04
```

`wsl --list --online` shows the names of the distributions that you can install. The CI
cross-compiles on Ubuntu 26.04. Other distributions can work, but they are not tested.
Make sure that the distribution uses WSL 2: `wsl --list --verbose` shows the version.

### 1.2 Memory

The Rust compiler needs much memory for the large crates of omc. By default, WSL 2 gets
half of the memory of the computer. If the build stops with `signal: 9, SIGKILL`, the
compiler did not have sufficient memory. Then build with fewer parallel jobs, or give
WSL more memory and swap in `%UserProfile%\.wslconfig`, for example:

```ini
[wsl2]
memory=32GB
swap=32GB
```

Then restart WSL with `wsl --shutdown`.

### 1.3 Clone OpenModelica

Clone into the Linux file system of WSL, for example `~/OpenModelica`. Do not clone into
a Windows drive (`/mnt/c/...`): WSL accesses the Windows drives much more slowly, and they
do not keep the Linux file permissions. Use the git of the distribution, not Git for
Windows, so that the files have LF line endings.

```bash
git clone --recurse-submodules https://github.com/OpenModelica/OpenModelica.git ~/OpenModelica
```

From Windows, the files are in `\\wsl.localhost\Ubuntu-26.04\home\<user>\OpenModelica`.
Visual Studio Code can open the folder in WSL with its WSL extension.

## 2 Build dependencies

The CI builds in the Docker image
`docker.openmodelica.org/build-deps:ubuntu-26.04-rust-qt-win-x86_64-2.0.0`, which has all
dependencies. It is made from
[apt/Dockerfile](https://github.com/OpenModelica/build-deps/blob/main/apt/Dockerfile) of
OpenModelica/build-deps, stages `rust` and `rust-qt-win-x86_64`. If you are not sure what
to install, or which version, look there. With Docker in WSL, you can also build in such
an image instead of installing the dependencies (see
[.devcontainer/README.md](../.devcontainer/README.md)).

### 2.1 Linux build dependencies

Install the build dependencies for Linux as described in
[README.Linux.md](README.Linux.md#1-build-dependencies). Some parts of the build run on
Linux (mmtorust, susan and the WebAssembly parts). With these dependencies, you can also
build OpenModelica for Linux (see [5](#5-openmodelica-for-linux-in-wsl)).

### 2.2 Rust

Install rustup, the toolchain of
[rust-toolchain.toml](Compiler/OpenModelica.rs/rust-toolchain.toml), and the WebAssembly
targets and tools as described in [Setup](Compiler/OpenModelica.rs/README.md#setup).
`omc.exe` contains the wasm-jit runtime, so the WebAssembly parts are necessary also for a
Windows build.

### 2.3 Cross-compilers for Windows

```bash
# clang-cl, lld-link, llvm-lib and llvm-rc
sudo apt install clang lld llvm
cargo install --locked cargo-xwin
# The MSVC CRT and the Windows SDK, into ~/.cache/cargo-xwin/xwin
cargo xwin cache xwin
# The Windows target, for the default toolchain and for the toolchain of omc
rustup target add x86_64-pc-windows-msvc
cd ~/OpenModelica/OMCompiler/Compiler/OpenModelica.rs
rustup target add x86_64-pc-windows-msvc
```

- The toolchain file
  [xwin-toolchain.cmake](Compiler/OpenModelica.rs/.cmake/xwin-toolchain.cmake) looks for
  the names without a version number (`clang-cl`, not `clang-cl-21`). The packages
  `clang`, `lld` and `llvm` of Ubuntu supply them.
- cargo-xwin downloads the MSVC CRT and the Windows SDK from Microsoft. If you use them,
  you accept the Microsoft license for them (see the cargo-xwin README).
- The configure step of CMake downloads or builds the libraries that the C/C++ parts need
  on Windows (OpenBLAS, PThreads4W), see
  [windows-deps.cmake](Compiler/OpenModelica.rs/.cmake/windows-deps.cmake). The downloads
  go into `OM_DOWNLOADS_DIR` (default `<build directory>/downloads`). Set it to a
  directory outside of the build directory to keep them when you remove the build
  directory.

### 2.4 Qt for the GUI clients

Only the GUI clients (OMEdit, OMPlot, OMShell, OMNotebook) need Qt. You need two Qt kits
of the same version: the Windows kit (`msvc2022_64`), and the Linux kit (`gcc_64`), which
supplies the tools that run during the build (moc, uic, rcc, lrelease). The CI uses
Qt 6.12.1 and installs it with aqtinstall. The released aqtinstall 3.3.0 does not find the
Windows kits and Qt WebEngine of Qt 6.12, so install it from git, as the CI does:

```bash
python3 -m venv ~/aqt-venv
~/aqt-venv/bin/pip install "aqtinstall @ git+https://github.com/miurahr/aqtinstall.git@4c759852b1108cc801d8e24979136b895b5155d4"
modules="qt5compat qtwebchannel qtwebengine qtwebsockets qtpositioning qthttpserver qtquick3d qtquicktimeline qtshadertools"
~/aqt-venv/bin/aqt install-qt linux desktop 6.12.1 linux_gcc_64 -m $modules -O ~/Qt
~/aqt-venv/bin/aqt install-qt windows desktop 6.12.1 win64_msvc2022_64 -m $modules -O ~/Qt
```

## 3 Compile OpenModelica for Windows

### 3.1 omc and the simulation runtimes

Check [README.cmake.md](../README.cmake.md) for the configuration options. Most options
below come from the CI (`nightlyTarget('win64')` in
[.CI/common.groovy](../.CI/common.groovy)):

```bash
cd ~/OpenModelica
cmake -S . -B build-win \
  -DCMAKE_TOOLCHAIN_FILE=OMCompiler/Compiler/OpenModelica.rs/.cmake/xwin-toolchain.cmake \
  -DRUST_OMC_TARGET=x86_64-pc-windows-msvc \
  -DCMAKE_BUILD_TYPE=Release \
  -DRUST_OMC_PROFILE=release \
  -DOM_USE_CCACHE=OFF \
  -DOM_OMC_ENABLE_FORTRAN=OFF -DOM_OMC_ENABLE_MOO=OFF -DOM_OMC_ENABLE_OPTIMIZATION=OFF \
  -DENABLE_CPACK=OFF -DZMQ_BUILD_TESTS=OFF \
  -DOM_ENABLE_GUI_CLIENTS=OFF \
  -DCMAKE_INSTALL_PREFIX=/mnt/c/OpenModelica-dev
# Replace <Nr. of cores> with the number of your cores
cmake --build build-win --target install --parallel <Nr. of cores>
```

- `CMAKE_TOOLCHAIN_FILE` compiles the C/C++ code with clang-cl and links it with lld-link
  against the CRT and SDK of cargo-xwin.
- `RUST_OMC_TARGET` builds `omc.exe` and `OpenModelicaCompiler.dll` for Windows. The tools
  that run during the build are built for Linux. A cross build must use the release
  profile (`RUST_OMC_PROFILE=release`).
- There is no Fortran: flang can compile for `windows-msvc`, but it cannot link yet. MOO
  and the dynamic optimization with Ipopt need Fortran.
- `CMAKE_INSTALL_PREFIX` is on a Windows drive, so that you can start the programs from
  Windows. Keep the build directory in the Linux file system.
- Add `-DOM_ENABLE_OMSIMULATOR=OFF` if you do not need OMSimulator, to make the build
  shorter.
- Add `-DRUST_OMC_FAST_RELEASE=ON` for development. Cargo then builds its release profile
  without LTO and at `opt-level` 1, which is about twice as fast. The programs run slower,
  so do not give such a build to others.

The first build takes a long time: it transpiles the MetaModelica code to Rust, builds
the WebAssembly runtime and compiles omc. Check the result from WSL:

```bash
/mnt/c/OpenModelica-dev/bin/omc.exe --version
```

### 3.2 GUI clients

To build the GUI clients too, configure with these options instead of
`-DOM_ENABLE_GUI_CLIENTS=OFF`:

```bash
  -DOM_ENABLE_GUI_CLIENTS=ON \
  -DCMAKE_PREFIX_PATH=$HOME/Qt/6.12.1/msvc2022_64 \
  -DQT_HOST_PATH=$HOME/Qt/6.12.1/gcc_64
```

If the build directory was first configured without the GUI clients, also add
`-DRUST_OMC_SCRIPTING_API=ON`. It compiles the API that the GUI clients use into
`OpenModelicaCompiler.dll`.

### 3.3 Run OpenModelica on Windows

In PowerShell or cmd:

```powershell
C:\OpenModelica-dev\bin\omc.exe --help
C:\OpenModelica-dev\bin\OMEdit.exe
```

To simulate a model with the default code generator, omc compiles the generated C
code with a C compiler for Windows: Visual Studio (`--target=msvc`), MinGW
(`--target=clang`) or WSL (`--target=wsl`). The code generators
`--simCodeTarget=cranelift`, `llvm` and `wasm-jit` need no C compiler. See
[Code Generators and C Compilers](../doc/UsersGuide/source/introduction.rst#code-generators-and-c-compilers)
and
[C Compilers on Windows](../doc/UsersGuide/source/introduction.rst#c-compilers-on-windows)
in the User's Guide.

## 4 Installer

[.CI/scripts/windows-installer.sh](../.CI/scripts/windows-installer.sh) makes the
installer (`.exe`, with NSIS) or the `.msi` (with wixl) of an installation:

```bash
sudo apt install nsis wixl
.CI/scripts/windows-installer.sh /mnt/c/OpenModelica-dev OpenModelica-dev.exe
```

The version comes from `git describe`, so the clone must have the tags.

## 5 OpenModelica for Linux in WSL

You can also build OpenModelica for Linux in the same distribution and use it in WSL.
Follow [README.Linux.md](README.Linux.md#2-compile-openmodelica), with a different build
directory than the Windows build.

## 6 Test Suite

Run the test suite with OpenModelica for Linux, see
[6. Running Tests](../README.cmake.md#6-running-tests) in README.cmake.md.

For the Windows build, the CI runs the smoke set of the test suite (the tests with
`// suite: smoke`) against `omc.exe` under wine, with
[testsuite/runWindowsTests.sh](../testsuite/runWindowsTests.sh) `--wine`. For the
steps, see `testWindowsSmokeWine()` in [.CI/common.groovy](../.CI/common.groovy).

## 7 Native build with Visual Studio

This builds `omc.exe` and the C simulation runtime on Windows with Visual Studio (MSVC),
without WSL. Compared with the cross build:

- OMSimulator does not compile with MSVC yet. The GUI clients and the C++ runtime are not
  tested.
- The test suite runs only on Linux, see [6](#6-test-suite).

### 7.1 Requirements

- Visual Studio 2022 or the Build Tools for Visual Studio 2022, with the workload
  "Desktop development with C++". The workload includes CMake and Ninja.
- Git, for example [Git for Windows](https://gitforwindows.org/) or the git of MSYS2.
  The build of wasi-libc also needs `sed`. CMake finds the `sed` of Git for Windows and
  MSYS2 in their default directories; else set `-DSED_EXECUTABLE=<path to sed.exe>`.
- rustup from <https://rust-lang.org/tools/install/>. Keep the default host,
  `x86_64-pc-windows-msvc`. The build installs the toolchain of
  [rust-toolchain.toml](Compiler/OpenModelica.rs/rust-toolchain.toml) when it runs cargo
  for the first time.
- LLVM, for the WebAssembly parts of omc: `winget install LLVM.LLVM`. It installs into
  `C:\Program Files\LLVM`, but does not add it to `PATH`. LLVM for Windows has no
  compiler-rt builtins for wasm32; the build downloads those of wasi-sdk
  (`-DRUST_OMC_DOWNLOAD_WASI_BUILTINS=ON` below).
- binaryen 120 or newer, for `wasm-opt`. Download
  `binaryen-version_<N>-x86_64-windows.tar.gz` from
  <https://github.com/WebAssembly/binaryen/releases> and unpack it, for example:
  `tar -xzf binaryen-version_133-x86_64-windows.tar.gz -C $env:LOCALAPPDATA\Programs`.
  The commands below use version 133.

As for the cross build, the configure step downloads OpenBLAS, and downloads and builds
PThreads4W (see [2.3](#23-cross-compilers-for-windows)).

### 7.2 Clone OpenModelica

The build makes paths longer than 260 characters. Enable long paths in Windows, as
administrator:

```powershell
New-ItemProperty -Path HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem -Name LongPathsEnabled -Value 1 -PropertyType DWORD -Force
```

Clone into a short path, for example `C:\OpenModelica`:

```powershell
git clone --recurse-submodules https://github.com/OpenModelica/OpenModelica.git C:\OpenModelica
```

The build was tested with LF line endings, which the git of MSYS2 keeps. Git for Windows
changes them to CRLF by default; to prevent this, run
`git config --global core.autocrlf false` before you clone.

### 7.3 Compile

In PowerShell, start the 64-bit developer environment of Visual Studio. The "Developer
PowerShell for VS 2022" of the Start menu is for 32-bit x86; do not use it.

```powershell
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
& "$vs\Common7\Tools\Launch-VsDevShell.ps1" -Arch amd64 -HostArch amd64
$env:PATH += ";$env:ProgramFiles\LLVM\bin;$env:LOCALAPPDATA\Programs\binaryen-version_133\bin"
cd C:\OpenModelica
cmake -S . -B build_cmake -G Ninja `
  -DCMAKE_C_COMPILER=cl -DCMAKE_CXX_COMPILER=cl `
  -DCMAKE_BUILD_TYPE=Release `
  -DRUST_OMC_PROFILE=release `
  -DOM_USE_CCACHE=OFF `
  -DOM_OMC_ENABLE_FORTRAN=OFF -DOM_OMC_ENABLE_MOO=OFF -DOM_OMC_ENABLE_OPTIMIZATION=OFF `
  -DOM_OMC_ENABLE_CPP_RUNTIME=OFF -DOM_ENABLE_OMSIMULATOR=OFF `
  -DENABLE_CPACK=OFF -DZMQ_BUILD_TESTS=OFF `
  -DOM_ENABLE_GUI_CLIENTS=OFF `
  -DRUST_OMC_DOWNLOAD_WASI_BUILTINS=ON
# Replace <Nr. of cores> with the number of your cores
cmake --build build_cmake --target install --parallel <Nr. of cores>
build_cmake\install_cmake\bin\omc.exe --version
```

- `-G Ninja` uses the Ninja of the developer environment. The Visual Studio generator is
  not tested.
- The C/C++ code is compiled with `cl.exe`. LLVM compiles only the WebAssembly parts.
  Without `CMAKE_C_COMPILER=cl`, CMake can take another compiler on `PATH`, for example
  the `clang` of LLVM.
- Without `RUST_OMC_TARGET`, omc is built for the host, `x86_64-pc-windows-msvc`.
- Add `-DRUST_OMC_FAST_RELEASE=ON` for development. Cargo then builds its release profile
  without LTO and at `opt-level` 1, which is about twice as fast. The programs run slower,
  so do not give such a build to others.
- The version of omc comes from `git describe`. CMake finds Git for Windows on `PATH`. For
  the git of MSYS2, add `-DGIT_EXECUTABLE=C:/msys64/usr/bin/git.exe`, but do not put
  `C:\msys64\usr\bin` on `PATH`: its `link.exe` is not the MSVC linker.
- The installation goes into `build_cmake\install_cmake`. Set `CMAKE_INSTALL_PREFIX` to
  install somewhere else.

To simulate a model, see [3.3](#33-run-openmodelica-on-windows).
