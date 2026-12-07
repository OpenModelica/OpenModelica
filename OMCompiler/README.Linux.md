# Linux/WSL Instructions

## Table of content

- [1 Build dependencies](#1-build-dependencies)
  - [1.1 Debian/Ubuntu](#11-debianubuntu)
  - [1.2 Other Linux/BSD](#12-other-linuxbsd)
  - [1.3 Rust toolchain](#13-rust-toolchain)
- [2 Compile OpenModelica](#2-compile-openmodelica)
- [3 Test Suite](#3-test-suite)
- [4 General Notes](#4-general-notes)

## 1 Build dependencies

If you are on a Windows Subsystem for Linux (WSL) we recommend using WSL2.

### 1.1 Debian/Ubuntu

The package names are for Debian 12 or newer and Ubuntu 24.04 or newer.

```bash
sudo apt-get update
sudo apt-get install \
  build-essential clang lld llvm cmake pkg-config gfortran ccache flex zip unzip \
  liblapack-dev libcurl4-gnutls-dev libexpat1-dev libminizip-dev zlib1g-dev \
  libhdf5-dev libomp-dev libclang-rt-dev-wasm32 wasi-libc rustup
# For the GUI clients (OM_ENABLE_GUI_CLIENTS)
sudo apt-get install \
  default-jre-headless uuid-dev libgl-dev libreadline-dev libncurses-dev \
  qt6-base-dev qt6-tools-dev qt6-tools-dev-tools qt6-l10n-tools \
  qt6-declarative-dev qt6-quick3d-dev qt6-quick3d-dev-tools qt6-shadertools-dev \
  qt6-webengine-dev qt6-webengine-dev-tools qt6-svg-dev qt6-5compat-dev \
  qt6-websockets-dev qt6-httpserver-dev
```

`binaryen` is optional and makes the WebAssembly files smaller. The build needs
version 120 or newer, so do not install it on Debian 12 or Ubuntu 24.04.

### 1.2 Other Linux/BSD

Install the following dependencies with your package manager:

- [cmake](https://cmake.org), [clang](https://clang.llvm.org/)/clang++, lld, llvm,
  pkg-config
- wasi-libc and the compiler-rt builtins of clang for wasm32 (for the WebAssembly parts)
- gfortran (optional, see `OM_OMC_ENABLE_FORTRAN` in
  [README.cmake.md](../README.cmake.md#412-openmodelicaomcompiler-options))
- ccache (optional, but _highly recommended_) and flex (for `omc-diff`, used by the test
  suite)
- Lapack/BLAS
- libcurl, expat, minizip, zlib
- libhdf5 (optional, MAT v7.3 result files, see `OM_ENABLE_HDF5`)
- zip and unzip
- rustup (see [1.3 Rust toolchain](#13-rust-toolchain))

For the GUI clients:

- Java runtime and libuuid (for the parser generator)
- ncurses and readline (for OMShell-terminal)
- Qt6 with QtWebEngine, Qt5Compat, QtQuick3D, QtSvg and QtHttpServer

### 1.3 Rust toolchain

`omc` and parts of the simulation runtime are built with cargo. Install
[rustup](https://rustup.rs) (or, if there is no rustup package,
`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`) and select the stable
toolchain:

```bash
rustup default stable
```

CMake installs the nightly toolchain of the compiler
([rust-toolchain.toml](Compiler/OpenModelica.rs/rust-toolchain.toml)) when it configures.
See [Compiler/OpenModelica.rs/README.md](Compiler/OpenModelica.rs/README.md#setup) for the
tools for development.

## 2 Compile OpenModelica

OpenModelica is built with CMake. Check [README.cmake.md](../README.cmake.md) for the
configuration options, but in a nutshell run:

```bash
cd OpenModelica
# Configure CMake, create Makefiles in build_cmake
cmake -S . -B build_cmake
# Compile and install into build_cmake/install_cmake
cmake --build build_cmake --parallel <Nr. of cores> --target install
./build_cmake/install_cmake/bin/omc --help
```

For development, add `-DRUST_OMC_FAST_RELEASE=ON` to the configure command. Cargo then
builds its release profile without LTO and at `opt-level` 1, which is about twice as fast.
`omc` and the Rust simulation runtime run slower, so do not use it for packages.

## 3 Test Suite

If you compiled the OpenModelica compiler successfully you can run the test
suite to check if everything is working. Some tests are a bit fragile and depend
on the OS and versions of used 3rd-party tools. So a few failing tests don't
have to be a major concern.

See [6. Running Tests](../README.cmake.md#6-running-tests) in README.cmake.md.

## 4 General Notes

If you run into problems open a
[discussion](https://github.com/OpenModelica/OpenModelica/discussions)
or subscribe to the
[OpenModelicaInterest list](https://www.openmodelica.org/index.php/home/mailing-list)
and then send us an email at
[OpenModelicaInterest@ida.liu.se](mailto:OpenModelicaInterest@ida.liu.se).
