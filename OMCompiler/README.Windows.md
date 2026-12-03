# Windows Instructions

OpenModelica for Windows is cross-compiled on Linux. On a Windows computer, use WSL 2
(Windows Subsystem for Linux). The result is a Windows installation of OpenModelica:
`omc.exe`, the simulation runtimes and, if you want, the GUI clients. It is built for the
MSVC ABI (`x86_64-pc-windows-msvc`) with clang-cl and
[cargo-xwin](https://github.com/rust-cross/cargo-xwin). The nightly builds and the
`cross-build-omc-msvc` stage of the CI build it in the same way.

> [!NOTE]
> OMDev and MSYS2 cannot compile omc any more, because omc is now built from Rust (see
> [Compiler/OpenModelica.rs](Compiler/OpenModelica.rs/README.md)). They can only build
> the simulation runtimes (`-DOM_OMC_ENABLE_COMPILER=OFF`), as the Jenkins job OM_Win
> does. A native build on Windows with MSVC is not documented yet.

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
Qt 6.11.2 and installs it with aqtinstall. The released aqtinstall 3.3.0 does not find the
Qt 6.11 Windows kits, so install it from git, as the Dockerfile does:

```bash
python3 -m venv ~/aqt-venv
~/aqt-venv/bin/pip install "aqtinstall @ git+https://github.com/miurahr/aqtinstall.git@16db45a70b5905ad596941b223469bc86a56901e"
modules="qt5compat qtwebchannel qtwebengine qtwebsockets qtpositioning qthttpserver qtquick3d qtquicktimeline qtshadertools"
~/aqt-venv/bin/aqt install-qt linux desktop 6.11.2 linux_gcc_64 -m $modules -O ~/Qt
~/aqt-venv/bin/aqt install-qt windows desktop 6.11.2 win64_msvc2022_64 -m $modules -O ~/Qt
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
  -DCMAKE_PREFIX_PATH=$HOME/Qt/6.11.2/msvc2022_64 \
  -DQT_HOST_PATH=$HOME/Qt/6.11.2/gcc_64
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

To simulate a model, omc compiles the generated C code with a C compiler for Windows:
Visual Studio (`--target=msvc`), MinGW (`--target=gcc`) or WSL (`--target=wsl`).
`--simCodeTarget=wasm-jit` needs no C compiler. See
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
