
def isWindows() {
  return !isUnix()
}

def isMac() {
  return isUnix() && sh(script: 'uname', returnStdout: true).startsWith("Darwin")
}

// Replaces the declarative default checkout (skipDefaultCheckout), including
// its export of GIT_BRANCH etc. to env. A nested submodule that turns into
// plain files (or back) leaves a working tree that `git submodule update`
// refuses to check out over; deinit clears it.
void checkoutSCM() {
  echo "Checking out on ${env.NODE_NAME} in ${env.WORKSPACE}"
  int attempt = 0
  retry(2) {
    if (attempt++ > 0) {
      String deinit = 'git submodule absorbgitdirs && git submodule deinit --all -f'
      isUnix() ? sh(script: deinit, returnStatus: true) : bat(script: deinit, returnStatus: true)
    }
    checkout(scm).each { k, v -> env.setProperty(k, v) }
  }
}

void standardSetup() {
  echo "${env.NODE_NAME}"

  if (isWindows()) {
    echo "PATH: ${env.PATH}"
    bat "git clean -ffdx -e OMSetup && git submodule foreach --recursive \"git clean -ffdx\""
    return
  }

  // Jenkins cleans with -fdx; --ffdx is needed to remove git repositories
  sh "git clean -ffdx && git submodule foreach --recursive git clean -ffdx"
}

def numPhysicalCPU() {
  if (env.JENKINS_NUM_PHYSICAL_CPU) {
    return env.JENKINS_NUM_PHYSICAL_CPU
  }

  if (isWindows())
  {
    return env.NUMBER_OF_PROCESSORS.toInteger() / 2 ?: 1
  }


  def uname = sh script: 'uname', returnStdout: true
  if (uname.startsWith("Darwin")) {
    env.JENKINS_NUM_PHYSICAL_CPU = sh (
      script: 'sysctl hw.physicalcpu_max | cut -d" " -f2',
      returnStdout: true
    ).trim().toInteger() ?: 1
  } else {
    env.JENKINS_NUM_PHYSICAL_CPU = sh (
      script: 'lscpu -p | egrep -v "^#" | sort -u -t, -k 2,4 | wc -l',
      returnStdout: true
    ).trim().toInteger() ?: 1
  }
  return env.JENKINS_NUM_PHYSICAL_CPU
}

def numLogicalCPU() {
  if (env.JENKINS_NUM_LOGICAL_CPU) {
    return env.JENKINS_NUM_LOGICAL_CPU
  }

  if (isWindows())
  {
    return env.NUMBER_OF_PROCESSORS.toInteger() ?: 1
  }

  def uname = sh script: 'uname', returnStdout: true
  if (uname.startsWith("Darwin")) {
    env.JENKINS_NUM_LOGICAL_CPU = sh (
      script: 'sysctl hw.logicalcpu_max | cut -d" " -f2',
      returnStdout: true
    ).trim().toInteger() ?: 1
  } else {
    env.JENKINS_NUM_LOGICAL_CPU = sh (
      script: 'lscpu -p | egrep -v "^#" | wc -l',
      returnStdout: true
    ).trim().toInteger() ?: 1
  }
  return env.JENKINS_NUM_LOGICAL_CPU
}

// 6 GB per parallel test job, at most 80% of the node's RAM. Override 6 and 80
// with OM_PARTEST_MEM_PER_JOB_GB / OM_PARTEST_MEM_PERCENT when a machine hosts
// more than one Jenkins instance. The arithmetic is awk's because the Groovy
// sandbox rejects most of the numeric conversions this would otherwise need.
String testMemoryLimitMB() {
  String vars = "-v jobs=${numPhysicalCPU()}" +
                " -v per_job=\"\${OM_PARTEST_MEM_PER_JOB_GB:-6}\"" +
                " -v percent=\"\${OM_PARTEST_MEM_PERCENT:-80}\""
  String prog = '/^MemTotal:/ { cap = int($2/1024*percent/100); want = per_job*1024*jobs; print (want < cap ? want : cap) }'
  return sh(script: "awk ${vars} '${prog}' /proc/meminfo", returnStdout: true).trim()
}

// The container's cgroup memory.max: covers every process the run spawns and
// charges memory in use, not address space. --memory-swap must equal --memory to
// forbid swapping; docker reads 0 as "unset" and then allows swap up to --memory.
String memoryLimitArgs() {
  String mb = testMemoryLimitMB()
  echo "Test container memory limit: ${mb} MB, no swap"
  return "--memory=${mb}m --memory-swap=${mb}m"
}

String testCacheMounts(String runtestCache) {
  return "--mount type=volume,source=${runtestCache},target=/cache/runtest " +
         "--mount type=volume,source=omlibrary-cache,target=/cache/omlibrary " +
         "-v /var/lib/jenkins/gitcache:/var/lib/jenkins/gitcache"
}

String buildDepsImage(String name) {
  return "docker.openmodelica.org/build-deps:${name}-1.28.1"
}

// Not an `agent { docker { args } }`: those args are evaluated before a node is
// allocated, so the limit could not depend on the node's RAM or CPU count.
void insideTestImage(String image, String extraArgs, Closure body) {
  def img = docker.image(image)
  img.pull()
  img.inside("${memoryLimitArgs()} ${extraArgs}") {
    body()
  }
}

void partest(partition=1,partitionmodulo=1,cache=true,extraArgs='') {
  if (isWindows()) {

  bat ("""
     If Defined LOCALAPPDATA (echo LOCALAPPDATA: %LOCALAPPDATA%) Else (Set "LOCALAPPDATA=C:\\Users\\OpenModelica\\AppData\\Local")
     echo on
     (
     echo export MSYS_WORKSPACE="`cygpath '${WORKSPACE}'`"
     echo echo MSYS_WORKSPACE: \${MSYS_WORKSPACE}
     echo export OPENMODELICAHOME="\${MSYS_WORKSPACE}/build"
     echo export OPENMODELICALIBRARY="${MSYS_WORKSPACE}\\build\\lib\\omlibrary"
     echo cd ${MSYS_WORKSPACE}/testsuite/partest
     echo time perl ./runtests.pl -nocolour -with-xml
     echo CODE=\$?
     echo if test "\$CODE\" = 0 -o "\$CODE" = 7; then
     echo   cp -f ../runtest.db.* "${env.RUNTESTDB}/"
     echo fi
     echo if test "\$CODE" = 0 -o "\$CODE" = 7; then
     echo   exit 0
     echo else
     echo   exit $CODE
     echo fi
     ) > runTestWindows.sh

     set MSYSTEM=UCRT64
     set MSYS2_PATH_TYPE=inherit
     %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -i -c "cd `cygpath '${WORKSPACE}'` && chmod +x runTestWindows.sh && ./runTestWindows.sh && rm -f ./runTestWindows.sh"
  """)

  } else {
  // omc-diff is built and installed into build/bin by the CMake 'install' target
  // (testsuite/difftool/CMakeLists.txt), so it travels with the stashed build
  // tree; just check the stashed one is usable, like partestRust does.
  sh label: 'Check the omc-diff version', script: 'build/bin/omc-diff -v1.4'

  // Susan's generated *.mo live in the CMake build tree.
  withEnv(["OMCOMPILERGENERATEDSOURCES=${generatedMoDir()}"]) {
  sh (label: "Run the testsuite (partition ${partition}/${partitionmodulo}${extraArgs ? ', ' + extraArgs : ''})", script: """#!/bin/bash -x
  ulimit -t 1500
  # On top of the cgroup limit, to catch a single runaway process early
  ulimit -v 6291456 # Max 6GB per process

  .CI/scripts/cgroup-memory.sh check
  cd testsuite/partest
  ./runtests.pl -j${numPhysicalCPU()} -partition=${partition}/${partitionmodulo} -nocolour -with-xml ${extraArgs}
  CODE=\$?
  ../../.CI/scripts/cgroup-memory.sh report
  test \$CODE = 0 -o \$CODE = 7 || exit 1
  """
  + (cache ?
  """
  if test \$CODE = 0; then
    mkdir -p "${env.RUNTESTDB}/${cacheBranchEscape()}/"
    cp ../runtest.db.* "${env.RUNTESTDB}/${cacheBranchEscape()}/"
  fi
  """ : ''))
  }

  }

  junit 'testsuite/partest/result.xml'
}

// Link the shared package cache into the workspace and install the testsuite
// libraries with the omc in build/. These are the steps of cmake's
// libs-for-testing target (wipe, copy index.json so omc uses the repo's pinned
// versions instead of downloading an index, run index.mos), spelled out because
// the stages calling this unstash an install tree, not a configured build tree,
// so no CMake target is available to them.
void installTestLibraries() {
  // env.WORKSPACE is null in the docker agent, so link the package cache afterwards
  sh label: 'Install the testsuite libraries', script: """#!/bin/bash -xe
  test ! -z '${env.LIBRARIES}'
  mkdir -p '${env.LIBRARIES}/om-pkg-cache'
  # Removes the symbolic link, or if it's a directory there... the entire thing
  rm -rf libraries/.openmodelica/cache libraries/.openmodelica/libraries
  mkdir -p libraries/.openmodelica/libraries
  ln -s '${env.LIBRARIES}/om-pkg-cache' libraries/.openmodelica/cache
  ls -lh libraries/.openmodelica/cache/
  cp libraries/index.json libraries/.openmodelica/libraries/
  ( cd libraries && "\$PWD/../build/bin/omc" index.mos )
  """
}

// The Susan-generated *.mo files live in the CMake build tree, not next to the
// templates they come from. Tests that load the compiler sources by path (the
// bootstrapping tests, MatlabTranslator) read OMCOMPILERGENERATEDSOURCES to find
// them; see testsuite/rtest and Compiler/.cmake/template_compilation.cmake.
// env.WORKSPACE is null in the docker agent, so read the path from pwd.
String generatedMoDir() {
  def ws = sh(script: 'pwd', returnStdout: true).trim()
  return "${ws}/build_cmake/OMCompiler/Compiler/generated-mo"
}

// Build the testsuite dependencies against an installed omc in build/, for the
// stages that unstash an install tree rather than a configured build tree (so
// no CMake target is available to them). ReferenceFiles and the FFI test
// library have standalone Makefiles of their own. omc-diff is not built here:
// the CMake 'install' target already put it in build/bin.
void makeLibsAndCache() {
  // If we don't have any result, copy to the master to get a somewhat decent cache
  sh "cp -f ${env.RUNTESTDB}/${cacheBranchEscape()}/runtest.db.* testsuite/ || " +
     "cp -f ${env.RUNTESTDB}/master/runtest.db.* testsuite/ || true"
  def cmd = """#!/bin/bash -xe
  # ffi-test-lib
  ${makeCommand()} -C testsuite/flattening/modelica/ffi/FFITest/Resources/BuildProjects/gcc
  """
  if (env.SHARED_LOCK) {
    lock(env.SHARED_LOCK) {
      installTestLibraries()
      extractReferenceFiles()
      sh cmd
    }
  } else {
    installTestLibraries()
    extractReferenceFiles()
    sh cmd
  }
}

// Decompress testsuite/ReferenceFiles/*/*.mat.xz next to themselves, where the
// tests read them ($REFERENCEFILES, set by rtest). Every stage that runs
// partest has to call this (or makeLibsAndCache()) first.
void extractReferenceFiles() {
  sh label: 'Extract the reference files',
     script: "${makeCommand()} -j${numLogicalCPU()} --output-sync=recurse -C testsuite/ReferenceFiles"
}

/*
 * Perform sanity check.
 *
 * Run script testsuite/sanity-check/runSanity.sh for C and C++ runtime.
 * On Windows an install directory with spaces is checked as well. Only bin/
 * goes on the PATH; the generated <model>.bat adds the runtime's
 * lib/<triple>/omc, which only omc knows the triple of. The Windows
 * testsuite smoke set runs separately, see runWindowsTestsuite() and the
 * 'testsuite-windows' stage: it is its own stage rather than part of the
 * build/sanity-check step so a test failure is reported distinctly from a
 * build failure, and so the stage can grow (more tests, more Windows
 * compute) without touching the build step at all.
 *
 * @param installDir  Path to omc installation directory.
 * @param buildCpp    True if omc was build with Cpp runtime.
 */
void sanityCheck(String installDir, Boolean buildCpp) {
  if (isWindows()) {
    bat (label: 'Sanity check - C', script: """
      set MSYSTEM=UCRT64
      set MSYS2_PATH_TYPE=inherit
      set PATH=%PATH%;${WORKSPACE}\\${installDir}\\bin
      %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -c "cd `cygpath '${WORKSPACE}'` && bash testsuite/sanity-check/runSanity.sh --omc=${installDir}/bin/omc"
    """)
    bat (label: 'Sanity check - C+Rust', script: """
      set MSYSTEM=UCRT64
      set MSYS2_PATH_TYPE=inherit
      set PATH=%PATH%;${WORKSPACE}\\${installDir}\\bin
      %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -c "cd `cygpath '${WORKSPACE}'` && bash testsuite/sanity-check/runSanity.sh --omc=${installDir}/bin/omc --simCodeTarget=C+Rust"
    """)
    bat (label: 'Sanity check - Cpp', script: """
      set MSYSTEM=UCRT64
      set MSYS2_PATH_TYPE=inherit
      set PATH=%PATH%;${WORKSPACE}\\${installDir}\\bin
      %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -c "cd `cygpath '${WORKSPACE}'` && bash testsuite/sanity-check/runSanity.sh --omc=${installDir}/bin/omc --simCodeTarget=Cpp"
    """)
    bat (label: 'Sanity check - Install dir with spaces', script: """
      set MSYSTEM=UCRT64
      set MSYS2_PATH_TYPE=inherit
      set PATH=%PATH%;${WORKSPACE}\\${installDir} but with spaces\\bin
      move "${installDir}" "${installDir} but with spaces"
      %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -c "cd `cygpath '${WORKSPACE}'` && bash testsuite/sanity-check/runSanity.sh --omc='${installDir} but with spaces/bin/omc'" || (move "${installDir} but with spaces" "${installDir}" && exit 1)
      move "${installDir} but with spaces" "${installDir}"
    """)
  } else {
    sh label: 'Sanity check - C', script: "bash testsuite/sanity-check/runSanity.sh --omc=${installDir}/bin/omc"
    sh label: 'Sanity check - C+Rust', script: "bash testsuite/sanity-check/runSanity.sh --omc=${installDir}/bin/omc --simCodeTarget=C+Rust"
    if (buildCpp) {
      sh label: 'Sanity check - Cpp', script: "bash testsuite/sanity-check/runSanity.sh --omc=${installDir}/bin/omc --simCodeTarget=Cpp"
    }
  }
}

/*
 * Run the testsuite smoke set (testsuite/runWindowsTests.sh) against an
 * installed omc. Split out of sanityCheck() so it can run as its own
 * 'tests + extras' stage: see testWindowsSmoke().
 *
 * A test opts into this set with '// suite: smoke' in its own header; there is
 * no separate list of Windows tests to maintain here or on disk.
 *
 * @param installDir  Path to omc installation directory.
 */
void runWindowsTestsuite(String installDir) {
  bat (label: "Windows testsuite", script: """
    If Defined LOCALAPPDATA (echo LOCALAPPDATA: %LOCALAPPDATA%) Else (Set "LOCALAPPDATA=C:\\Users\\OpenModelica\\AppData\\Local")
    set MSYSTEM=UCRT64
    set MSYS2_PATH_TYPE=inherit
    set PATH=%PATH%;${WORKSPACE}\\${installDir}\\bin
    %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -c "cd `cygpath '${WORKSPACE}'` && bash testsuite/runWindowsTests.sh"
  """)
}

/*
 * Install the one Modelica Standard Library version the Windows smoke set
 * needs (libraries/install-windows-smoke.mos), via the omc that
 * runWindowsTestsuite() below is about to run against. Only issue10523.mos
 * (an FMI 2.0 CoSimulation export test in the smoke suite) needs this;
 * every other test in the set runs against nothing but omc itself, same as
 * before. There is no shared package cache wired up for Windows agents
 * (installTestLibraries()'s env.LIBRARIES is a Unix path), so this reaches
 * the default remote package index directly.
 *
 * @param installDir  Path to omc installation directory.
 */
void installWindowsSmokeLibrary(String installDir) {
  bat (label: "Install Modelica for the Windows smoke set", script: """
    If Defined LOCALAPPDATA (echo LOCALAPPDATA: %LOCALAPPDATA%) Else (Set "LOCALAPPDATA=C:\\Users\\OpenModelica\\AppData\\Local")
    set MSYSTEM=UCRT64
    set MSYS2_PATH_TYPE=inherit
    set PATH=%PATH%;${WORKSPACE}\\${installDir}\\bin
    %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -c "cd `cygpath '${WORKSPACE}/libraries'` && omc install-windows-smoke.mos"
  """)
}

/**
 * Configure and build OMC via CMake, and run the sanity check.
 *
 * Detects the current platform and applies the platform-specific setup
 * itself, so callers never need to wrap this in their own withEnv/OMDev
 * boilerplate:
 *  - Windows: clones/updates OMDev and extends PATH with its MSYS2 toolchain.
 *  - macOS: prefers Homebrew/MacPorts tools on PATH.
 *  - Linux: no extra setup.
 *
 * @param cmake_args list of individual CMake "-DFOO=BAR"-style arguments
 *                   (not a pre-joined string); they are joined with spaces
 *                   before being passed to the cmake CLI.
 * @param cmake_exe  the cmake executable to invoke.
 * @param testDeps   also build the 'testsuite-depends' target. Pass false on every
 *                   path that goes on to partest(): those all call
 *                   makeLibsAndCache() first, and that one links the shared
 *                   omlibrary cache before building the same dependencies, so
 *                   doing it here just downloads them a second time uncached.
 */
void buildOMC(List cmake_args, cmake_exe='cmake', Boolean testDeps=true) {
  echo "Running on: ${env.NODE_NAME}"
  standardSetup()

  def cmake_args_str = cmake_args.join(' ')

  if (isWindows()) {
    withEnv (["OMDEV=C:\\OMDevUCRT",
              "PATH=${env.OMDEV}\\tools\\msys\\usr\\bin;${env.OMDEV}\\tools\\msys\\ucrt64;c:\\bin\\jdk\\bin;c:\\bin\\nsis\\;${env.PATH};c:\\bin\\git\\bin;"]) {
      bat "echo PATH: %PATH%"
      cloneOMDev()
      bat (label: 'build', script: """
        If Defined LOCALAPPDATA (echo LOCALAPPDATA: %LOCALAPPDATA%) Else (Set "LOCALAPPDATA=C:\\Users\\OpenModelica\\AppData\\Local")
        echo on
        (
        echo export MSYS_WORKSPACE="`cygpath '${WORKSPACE}'`"
        echo echo MSYS_WORKSPACE: \${MSYS_WORKSPACE}
        echo cd \${MSYS_WORKSPACE}
        echo which cmake
        echo set -ex
        echo trap 'echo "buildOMCWindows.sh: command failed, exit code \$?"' ERR
        echo mkdir build_cmake
        echo ${cmake_exe} --version
        echo ${cmake_exe} -S ./ -B ./build_cmake ${cmake_args_str}
        echo time ${cmake_exe} --build ./build_cmake --parallel ${numPhysicalCPU()} --target install
        ) > buildOMCWindows.sh

        set MSYSTEM=UCRT64
        set MSYS2_PATH_TYPE=inherit
        %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -i -c "cd `cygpath '${WORKSPACE}'` && chmod +x buildOMCWindows.sh && ./buildOMCWindows.sh && rm -f ./buildOMCWindows.sh"
      """)
      sanityCheck('build', true)
      // For the 'testsuite-windows' stage (testWindowsSmoke()): same 'build/**'
      // shape the other CMake stashes use, so the tests it runs need nothing
      // beyond the install tree.
      stash name: 'omc-windows', includes: 'build/**'
    }
  }
  else if (isMac()) {
    withEnv (["PATH=/opt/homebrew/bin:/opt/homebrew/opt/openjdk/bin:/usr/local/bin:${env.PATH}"]) {
      sh "echo PATH: $PATH"
      sh "mkdir ./build_cmake"
      sh "${cmake_exe} --version"
      sh "${cmake_exe} -S ./ -B ./build_cmake ${cmake_args_str}"
      sh "${cmake_exe} --build ./build_cmake --parallel ${numPhysicalCPU()} --target install"
      if (testDeps) {
        sh "${cmake_exe} --build ./build_cmake --parallel ${numPhysicalCPU()} --target testsuite-depends"
      }
      sh "build/bin/omc --version"
      sanityCheck('build', true)
    }
  }
  else {
    sh "mkdir ./build_cmake"
    sh "${cmake_exe} --version"
    sh "${cmake_exe} -S ./ -B ./build_cmake ${cmake_args_str}"
    sh "${cmake_exe} --build ./build_cmake --parallel ${numPhysicalCPU()} --target install"
    if (testDeps) {
      sh "${cmake_exe} --build ./build_cmake --parallel ${numPhysicalCPU()} --target testsuite-depends"
    }
    sh "build/bin/omc --version"
    sanityCheck('build', true)
  }
}

// Fixed path for the Rust working copy (rust_omc.cmake's RUST_OMC_DIR): sccache
// hashes CARGO_MANIFEST_DIR into the Rust cache key and SCCACHE_BASEDIRS does not
// rewrite env values, so a per-job path makes every crate of ours a guaranteed
// miss. Outside the workspace; each build gets its own container.
String rustWorkDir() { return '/tmp/omc-rust' }

// sccache config for the cargo builds: a shared S3 (MinIO) compile cache at
// sccache.openmodelica.org, replacing the per-node /cache/sccache volume so the
// cache is shared across agents (see .CI/sccache/). Incremental must be off for
// sccache to hit. The cache size is bounded server-side (bucket TTL + quota);
// SCCACHE_CACHE_SIZE does not apply to the S3 backend.
//
// The commented-out RUSTC_WRAPPER is a selective shim (rustc-sccache-wrapper.sh)
// running our own crates under bare rustc to keep cargo pipelining. It assumed
// they never hit the cache; they do, now that rustWorkDir() keeps
// CARGO_MANIFEST_DIR constant.
//
// AWS_ACCESS_KEY_ID is the scoped, non-secret key (readwrite on the sccache
// bucket only); the matching secret is injected separately by withSccache() from
// the 'sccache-ci-secret-key' Jenkins credential, never stored here.
def sccacheEnv() {
  return [// "RUSTC_WRAPPER=${env.WORKSPACE}/.CI/scripts/rustc-sccache-wrapper.sh",
          'RUSTC_WRAPPER=sccache',
          'SCCACHE_BUCKET=omc-sccache',
          'SCCACHE_ENDPOINT=https://sccache.openmodelica.org',
          'SCCACHE_REGION=auto',
          'SCCACHE_S3_USE_SSL=true',
          'AWS_ACCESS_KEY_ID=sccache-ci',
          'CARGO_INCREMENTAL=0'
          ]
}

// Run `body` with the shared sccache environment plus the S3 secret key bound
// from the Jenkins credential (the access key is non-secret, see sccacheEnv).
// extraEnv is prepended for callers that need build-specific vars.
def withSccache(List extraEnv = [], Closure body) {
  withCredentials([string(credentialsId: 'sccache-ci-secret-key',
                          variable: 'AWS_SECRET_ACCESS_KEY')]) {
    // Normalise the per-job workspace prefix out of the cache keys. SCCACHE_BASEDIRS
    // (sccache's CCACHE_BASEDIR) strips it from the C/C++ preprocessor output before
    // hashing, but not from the command line, so a compile that spells the workspace
    // out in its arguments (CMake emits absolute -I and source paths) still only hits
    // at the identical path. It must be absolute and must be in the environment of
    // *every* sccache call, since a client auto-restarts a timed-out server and the
    // restarted server inherits the env. env.WORKSPACE is unreliable in the docker
    // agent (see makeLibsAndCache), so read it from pwd.
    def basedir = sh(script: 'pwd', returnStdout: true).trim()
    withEnv(extraEnv + sccacheEnv() + ["SCCACHE_BASEDIRS=${basedir}"]) {
      // Preflight: fail fast if the S3 cache backend is not usable. sccache
      // otherwise silently degrades to read-only / no-cache on a backend error
      // (wrong bucket, endpoint, credential, or an unwritable proxy), hiding a
      // broken cache behind a normal-looking but uncached build. A fresh server
      // runs a storage read+write check at startup; surface its failure.
      sh '''
        set -e
        log="$(mktemp)"
        sccache --stop-server >/dev/null 2>&1 || true
        SCCACHE_ERROR_LOG="$log" SCCACHE_LOG=warn sccache --start-server
        sccache --show-stats
        if grep -qiE "storage (write )?check failed|read-only storage|cache storage failed" "$log"; then
          echo "ERROR: sccache S3 cache backend is not usable; failing build:" >&2
          cat "$log" >&2
          rm -f "$log"
          exit 1
        fi
        rm -f "$log"
      '''
      try {
        body()
      } finally {
        // Post-run stats: compile requests, cache hits/misses and S3 errors for
        // this build. In finally so they surface even when the body fails (which
        // is when the hit rate matters most). Best-effort; never fail the build.
        sh 'sccache --show-stats || true'
      }
    }
  }
}

// The release profile ships LTO at -O3. A lane that builds an omc to test rather
// than to distribute wants none of it: the link is serial and nothing before it
// is reusable.
List cheapReleaseProfile() {
  return ['CARGO_PROFILE_RELEASE_OPT_LEVEL=2',
          'CARGO_PROFILE_RELEASE_LTO=false',
          'CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16']
}

void buildRustOMC() {
  standardSetup()
  // RUST_OMC_THREADS=4 parallelises the rustc front-end on the (near-serial)
  // generated-crate chain. Linking uses mold (RUST_OMC_MOLD defaults ON); the
  // image ships a current mold.
  sh """
    cmake -S . -B build_cmake \
      -DCMAKE_BUILD_TYPE=Release \
      -DOM_OMC_ENABLE_RUST=ON \
      -DRUST_OMC_CI=ON \
      -DOM_ENABLE_GUI_CLIENTS=OFF \
      -DRUST_OMC_SCRIPTING_API=ON \
      -DRUST_OMC_OMGENDOC=ON \
      -DOM_USE_CCACHE=OFF \
      -DCMAKE_C_COMPILER_LAUNCHER=sccache \
      -DCMAKE_CXX_COMPILER_LAUNCHER=sccache \
      -DCMAKE_C_COMPILER=clang \
      -DCMAKE_CXX_COMPILER=clang++ \
      -DCMAKE_INSTALL_PREFIX=build \
      -DRUST_OMC_TIMINGS=ON \
      -DRUST_OMC_THREADS=4 \
      -DRUST_OMC_WORK_DIR=${rustWorkDir()} \
      -DRUST_OMC_FMU_NATIVE_TARGETS=${fmuNativeTargets()} \
      -DRUST_OMC_MACOS_SDK=${fmuMacosSdk()} \
      -DOM_DOWNLOADS_DIR=/cache/thirdparty \
      -DRUST_OMC_WASM_RUNTIME_OUT=${env.WORKSPACE}/runtime.wasm
  """
  withSccache(cheapReleaseProfile()) {
    // install builds the whole tree (incl. rust_omc + the cdylib) and installs in
    // one pass. Don't also pass rust_omc as a goal: recursive sub-makes would re-run
    // the always-run cdylib custom target a second time (a redundant cargo pass).
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target install"
    sh "build/bin/omc --version"
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target rust_wasm_runtime"
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target testsuite-depends"
  }
  // cargo --timings HTML report for the omc artifact builds (RUST_OMC_TIMINGS=ON).
  archiveArtifacts artifacts: 'build_cmake/OMCompiler/Compiler/rust-target/cargo-timings/cargo-timing-*.html', allowEmptyArchive: true, fingerprint: true
  archiveArtifacts artifacts: 'runtime.wasm', fingerprint: true
  stash name: 'wasm-jit-runtime', includes: 'runtime.wasm'
  // The scripting API chapter for buildUsersGuide, which runs on an image with
  // an older glibc than omgendoc was built against.
  sh "rm -rf scripting-api && build/bin/omgendoc --scripting-api scripting-api"
  stash name: 'scripting-api', includes: 'scripting-api/**'
  // Generated by the SimulationRuntime cmake (skipped in the wasm build); the web
  // codegen reads it from the source tree, so hand it over.
  stash name: 'runtime-sources-mo', includes: 'OMCompiler/SimulationRuntime/c/RuntimeSources.mo'
  // testsuite-depends (above) builds ffi-test-lib into the testsuite source tree;
  // partestRust only unstashes this stash and never rebuilds it, so carry the .so
  // along or the flattening/modelica/ffi tests can't find libFFITestLib.so.
  stash name: 'omc-rust',
        includes: 'build/**,' +
                  'testsuite/flattening/modelica/ffi/FFITest/Resources/Library/**'
  // The mmtorust/susan-generated .rs, so the unit-tests-rust stage runs cargo test
  // without re-running codegen. stash reaches only inside the workspace, so stage
  // them there first, relative to the working copy root.
  sh """
    rm -rf rust-generated-src && mkdir -p rust-generated-src
    cd ${rustWorkDir()}/rust-src/Compiler/OpenModelica.rs
    find . -path '*/src/*.rs' -print0 |
      tar --null -T - -cf - | tar -C ${env.WORKSPACE}/rust-generated-src -xf -
  """
  // stash reaches only inside the workspace, and OM_DOWNLOADS_DIR is not.
  sh 'mkdir -p build_cmake/downloads && cp /cache/thirdparty/wasi_snapshot_preview1.reactor.wasm build_cmake/downloads/'
  stash name: 'rust-generated-src',
        includes: 'rust-generated-src/**,' +
                  'build_cmake/rust-wasi-pic-sysroot/**,' +
                  'build_cmake/rust-sundials-wasm/**,' +
                  'build_cmake/downloads/wasi_snapshot_preview1.reactor.wasm'
  stash name: 'omc-rust-gui-inputs',
        includes: 'build_cmake/OMCompiler/Compiler/rust-target/release/libOpenModelicaCompiler.so,' +
                  'build_cmake/OMCompiler/Compiler/scripting-api-qt/**'
  // The cross-built FMU loaders for the web stage. Not stashed in place: that is
  // the web build's own staging directory, which it empties before reading them.
  sh 'rm -rf fmu-loaders && cp -a build_cmake/OMCompiler/Compiler/fmu-loaders .'
  stash name: 'fmu-loaders', includes: 'fmu-loaders/**'
}

// Platforms an exported wasm FMU can also serve natively (the host's own
// x86_64-linux is always built, and is not listed). Each is a cross build of the
// FMU loader library, so **the image must carry that platform's toolchain** —
// naming one it cannot build fails the build rather than quietly shipping an omc
// that offers fewer platforms:
//   rustup target add aarch64-unknown-linux-gnu x86_64-pc-windows-msvc \
//                     aarch64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin
//   cargo install cargo-xwin cargo-zigbuild && pip install ziglang
//   ln -s "$(command -v llvm-lib-21)" /usr/local/bin/llvm-lib   # cc-rs looks for this name
//   a macOS SDK at fmuMacosSdk()                                # the darwin triples
// Drop a triple from this list (or set OMC_FMU_NATIVE_OPTIONAL=1) to build
// without one.
// 32-bit platforms are absent on purpose: the component is compiled by cranelift,
// which has no x86-32 backend, so no `.cwasm` can be produced for them.
String fmuNativeTargets() {
  return 'aarch64-unknown-linux-gnu,x86_64-pc-windows-msvc,' +
         'aarch64-pc-windows-msvc,x86_64-apple-darwin,aarch64-apple-darwin'
}

// Where the stages that build loaders bind-mount the agent's macOS SDK (grep the
// Jenkinsfile for MacOSX.sdk when adding one); a build without it fails.
String fmuMacosSdk() {
  return env.OM_FMU_MACOS_SDK ?: '/mnt/MacOSX.sdk'
}

// Shared web cmake configure; `extra` appends stage-specific flags.
void configureWeb(String extra) {
  sh """
    cmake -S . -B build_cmake \
      -DCMAKE_BUILD_TYPE=Release \
      -DOM_OMC_WASM=ON \
      -DRUST_OMC_WASM_MODE=web-release \
      ${rustWasmOptCMakeFlag()} \
      -DRUST_OMC_WASM_RUNTIME=${env.WORKSPACE}/runtime.wasm \
      -DRUST_OMC_PREBUILT_GENERATED_SRC=ON \
      -DRUST_OMC_TIMINGS=ON \
      -DRUST_OMC_WORK_DIR=${rustWorkDir()} \
      -DRUST_OMC_FMU_NATIVE_TARGETS=${fmuNativeTargets()} \
      -DRUST_OMC_FMU_LOADERS=${env.WORKSPACE}/fmu-loaders \
      -DRUST_OMC_MACOS_SDK=${fmuMacosSdk()} \
      -DOM_USE_CCACHE=OFF \
      -DOM_DOWNLOADS_DIR=/cache/thirdparty \
      -DCMAKE_INSTALL_PREFIX=install_web \
      ${extra}
  """
}

// Lay the stage-1 generated .rs into the working copy, before the cmake configure
// (which writes a placeholder lib.rs only for the ones still missing).
void restoreGeneratedSrc() {
  unstash 'rust-generated-src'
  sh "mkdir -p ${rustWorkDir()}/rust-src/Compiler/OpenModelica.rs && cp -a rust-generated-src/. ${rustWorkDir()}/rust-src/Compiler/OpenModelica.rs/"
}

// Run an em++ build under sccache via the shim (see em-sccache-wrapper.sh).
void withEmSccache(Closure body) {
  def ws = sh(script: 'pwd', returnStdout: true).trim()
  withSccache(["EM_COMPILER_WRAPPER=${ws}/.CI/scripts/em-sccache-wrapper.sh"]) {
    body()
  }
}

// Main web bundle minus the Qt pages (built separately by buildRustWebQt,
// merged by uploadWeb).
void buildRustWeb() {
  standardSetup()
  unstash 'wasm-jit-runtime'
  unstash 'runtime-sources-mo'
  restoreGeneratedSrc()
  unstash 'omc-rust-gui-inputs'
  unstash 'fmu-loaders'
  configureWeb('-DRUST_OMC_WEB_QT=OFF')
  withEmSccache {
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()}"
  }
  sh "cmake --install build_cmake --component web"
  // cargo --timings HTML report for the wasm crate build (RUST_OMC_TIMINGS=ON).
  archiveArtifacts artifacts: 'build_cmake/OMCompiler/Compiler/rust-target/cargo-timings/cargo-timing-*.html', allowEmptyArchive: true, fingerprint: true
  stash name: 'web-partial', includes: 'install_web/share/omc/web/**'
}

// OMEdit's cloud-storage OAuth registrations, from the secret-file credential
// `OMEDIT_CLOUD_API_KEYS_WEB` (see OMEdit/OMEditGUI/wasm/CLOUD-STORAGE.md).
// Only for the builds uploadWeb publishes: the registration names
// playground.openmodelica.org. `body` gets the cmake flag, always passed since
// the variable is cached.
void withOmeditCloudConfig(Closure body) {
  if (!isPublishedBranch()) {
    echo "${env.BRANCH_NAME} is not published: building OMEdit-qt web without the cloud-storage configuration"
    body('-DOMEDIT_CLOUD_CONFIG=')
    return
  }
  // The bound file exists for the closure only, so configure/build/install are
  // all inside it. Expanded by the shell, not Groovy, to keep it out of the log.
  withCredentials([file(credentialsId: 'OMEDIT_CLOUD_API_KEYS_WEB', variable: 'OMEDIT_CLOUD_CONFIG')]) {
    body('-DOMEDIT_CLOUD_CONFIG=$OMEDIT_CLOUD_CONFIG')
  }
}

// The Qt web pages (OMShell/OMNotebook/OMEdit-qt) alone, off the stage-1 prebuilt
// omc. OMEDIT_WASM_OPTIMIZE=ON always: an -O0 OMEdit link does not run in the
// browser (see rust_omc.cmake).
void buildRustWebQt() {
  standardSetup()
  unstash 'wasm-jit-runtime'
  unstash 'runtime-sources-mo'
  restoreGeneratedSrc()
  unstash 'omc-rust-gui-inputs'
  withOmeditCloudConfig { cloudConfigFlag ->
    configureWeb("-DRUST_OMC_WEB_QT=OFF -DRUST_OMC_WEB_QT_STANDALONE=ON -DOMEDIT_WASM_OPTIMIZE=ON ${cloudConfigFlag} " +
                 "-DOMSHELL_QT_WASM_PREFIX=${qtDir('wasm_singlethread')} -DQT_HOST_PATH=${qtLinuxPrefix()}")
    withEmSccache {
      sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target rust_omshell_qt_web rust_omnotebook_qt_web rust_omedit_qt_web"
    }
    sh "cmake --install build_cmake --component web"
  }
  stash name: 'web-qt', includes: 'install_web/share/omc/web/OMShell-qt/**, install_web/share/omc/web/OMNotebook-qt/**, install_web/share/omc/web/OMEdit-qt/**, install_web/share/omc/web/oauth-callback.html'
}

void buildRustGUI() {
  standardSetup()
  unstash 'omc-rust-gui-inputs'
  sh """
    cmake -S . -B build_cmake \
      -DCMAKE_BUILD_TYPE=Release \
      -DOM_OMC_ENABLE_RUST=ON \
      -DOM_ENABLE_GUI_CLIENTS=ON \
      -DRUST_OMC_PREBUILT_CDYLIB=${env.WORKSPACE}/build_cmake/OMCompiler/Compiler/rust-target/release/libOpenModelicaCompiler.so \
      -DRUST_OMC_PREBUILT_SCRIPTING_API_QT_DIR=${env.WORKSPACE}/build_cmake/OMCompiler/Compiler/scripting-api-qt \
      -DRUST_OMC_WORK_DIR=${rustWorkDir()} \
      -DOM_OMC_ENABLE_CPP_RUNTIME=OFF \
      -DOM_USE_CCACHE=OFF \
      -DCMAKE_C_COMPILER_LAUNCHER=sccache \
      -DCMAKE_CXX_COMPILER_LAUNCHER=sccache \
      -DCMAKE_C_COMPILER=clang \
      -DCMAKE_CXX_COMPILER=clang++ \
      -DOM_DOWNLOADS_DIR=/cache/thirdparty \
      -DCMAKE_INSTALL_PREFIX=build_gui_install
  """
  withSccache {
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()}"
  }
}

// ---------------------------------------------------------------------------
// Nightly cross builds. The stages are in .CI/Jenkinsfile.rust-nightly, which
// says what runs where; here is what each stage does.
//
// buildRustNightlyShared() builds everything that does not depend on the target
// platform (the transpile, the Qt scripting-API sources, the wasm half of omc,
// the FMU loaders) and hands it over as one stash, so a target stage runs
// neither the MetaModelica transpiler nor any wasm toolchain -- it compiles Rust
// and C/C++ for its own target and nothing else.
// ---------------------------------------------------------------------------

// Stage 1's output, and where every later stage unstashes it. Relative to the
// workspace: a stash cannot reach outside it.
String nightlySharedDir() { return 'nightly-shared' }

// Install prefix for one target. The omc stage and the GUI stage install into
// the same prefix and stash it under different names, so the packaging stage
// gets one merged tree by unstashing both.
String nightlyInstallDir(String name) { return "install/${name}" }

// The aqt Qt kits are not in the images: the agents sync them to
// /var/lib/jenkins/Qt (the maintenance job of apt-build), and the stages that
// use a kit mount that directory read-only at /opt/Qt.
String qtVersion() { return '6.11.2' }
String qtDir(String kit) { return "/opt/Qt/${qtVersion()}/${kit}" }

// The GUI stages configure against the macOS kit, the packaging stage deploys
// its frameworks into the bundle.
String qtMacPrefix() { return qtDir('macos') }

// Not 22.04's packaged Qt 6.2.4: the three platforms ship the same Qt.
String qtLinuxPrefix() { return qtDir('gcc_64') }

// One nightly cross target:
//   triple    the rustc target triple (RUST_OMC_TARGET, and cargo's subdirectory)
//   toolchain the CMake toolchain file for the C/C++ half of the tree
//   configure the flags only this platform needs
//   qt        the Qt kit for the GUI stage; empty = not configured yet, which
//             makes the stage error out rather than build without Qt
//   sccache   whether this target's C/C++ compiler can run under sccache
//   cdylib    the file name cargo gives libOpenModelicaCompiler for it
//   multiarch the Linux targets' <triple> under lib/; absent elsewhere
//   arch      the Linux targets' archive-name architecture
//   floor     the Linux targets' newest glibc and libstdc++ symbol versions the
//             CLI tree may need: those of the oldest distribution it is for
//   guiFloor  the same for the tree with the GUI clients and Qt
//   compat    linux-glibc-compat.h and .c pin the symbols of the GUI build that
//             are above guiFloor
Map nightlyTarget(String name) {
  String rs = 'OMCompiler/Compiler/OpenModelica.rs/.cmake'
  // Fortran is off for both: flang compiles for either target but links for
  // neither (no flang_rt/clang_rt.builtins), and MOO/optimization need it.
  List noFortran = ['-DOM_OMC_ENABLE_FORTRAN=OFF',
                    '-DOM_OMC_ENABLE_MOO=OFF',
                    '-DOM_OMC_ENABLE_OPTIMIZATION=OFF']
  // Qt's one macOS desktop kit is universal, so both targets share it.
  List qtMac = ["-DCMAKE_PREFIX_PATH=${qtMacPrefix()}",
                "-DQT_HOST_PATH=${qtLinuxPrefix()}"]
  Map all = [
    'win64': [
      triple: 'x86_64-pc-windows-msvc',
      toolchain: "${rs}/xwin-toolchain.cmake",
      // OpenBLAS and PThreads4W are fetched/built by windows-deps.cmake,
      // which the top-level CMakeLists includes when cross-compiling to Windows.
      configure: noFortran + ['-DENABLE_CPACK=OFF', '-DZMQ_BUILD_TESTS=OFF'],
      qt: ["-DCMAKE_PREFIX_PATH=${qtDir('msvc2022_64')}",
           "-DQT_HOST_PATH=${qtLinuxPrefix()}"],
      sccache: true,
      cdylib: 'OpenModelicaCompiler.dll',
    ],
    'mac-x86_64': [
      triple: 'x86_64-apple-darwin',
      toolchain: "${rs}/darwin-toolchain.cmake",
      // ColPack's SMPGC includes omp.h unconditionally and zig ships no OpenMP.
      configure: noFortran + ['-DDARWIN_ARCH=x86_64',
                              "-DDARWIN_SDK=${fmuMacosSdk()}",
                              '-DOM_OMC_ENABLE_COLPACK=OFF'],
      qt: qtMac,
      // `zig cc` reaches the compiler through a generated shell wrapper, which
      // sccache does not recognise as a compiler.
      sccache: false,
      cdylib: 'libOpenModelicaCompiler.dylib',
    ],
    'mac-aarch64': [
      triple: 'aarch64-apple-darwin',
      toolchain: "${rs}/darwin-toolchain.cmake",
      configure: noFortran + ['-DDARWIN_ARCH=arm64',
                              "-DDARWIN_SDK=${fmuMacosSdk()}",
                              '-DOM_OMC_ENABLE_COLPACK=OFF'],
      qt: qtMac,
      sccache: false,
      cdylib: 'libOpenModelicaCompiler.dylib',
    ],
    // The only native target. A distribution needs the glibc and libstdc++ of
    // its build host, so the CLI builds on EL 8 and the GUI on 22.04. The few
    // symbols of the GUI build that 22.04 has in newer versions than EL 9, the
    // oldest distribution that runs Qt's own binaries, are pinned (compat).
    'linux64': [
      triple: '',
      toolchain: '',
      // The expat and minizip of the build host have other paths on other distributions.
      configure: ['-DOM_USE_SYSTEM_EXPAT=OFF', '-DOM_USE_SYSTEM_MINIZIP=OFF'],
      qt: ["-DCMAKE_PREFIX_PATH=${qtLinuxPrefix()}",
           '-DOM_OMEDIT_ANIMATION_QUICK3D=ON'],
      sccache: true,
      cdylib: 'libOpenModelicaCompiler.so',
      arch: 'x86_64',
      multiarch: 'x86_64-linux-gnu',
      floor: [GLIBC: '2.28', GLIBCXX: '3.4.25', CXXABI: '1.3.11'],
      guiFloor: [GLIBC: '2.34', GLIBCXX: '3.4.29', CXXABI: '1.3.13'],
      compat: true,
    ],
    // Cross-compiled on the same 22.04 floor with the distribution's own GNU
    // cross toolchain (the rust-nightly-aarch64 add-on), which has a real gfortran,
    // so Fortran stays in. Qt publishes no ARM64 Linux kit below GLIBC_2.38 and
    // linux-deploy.sh cannot bundle the distribution's own layout, so this
    // target is CLI-only: qt: [] makes the GUI stage error out.
    'linux-aarch64': [
      triple: 'aarch64-unknown-linux-gnu',
      toolchain: "${rs}/linux-cross-toolchain.cmake",
      configure: [],
      qt: [],
      sccache: true,
      cdylib: 'libOpenModelicaCompiler.so',
      arch: 'aarch64',
      multiarch: 'aarch64-linux-gnu',
      floor: [GLIBC: '2.35', GLIBCXX: '3.4.30', CXXABI: '1.3.13'],
    ],
  ]
  Map t = all[name]
  if (!t) {
    error("unknown nightly cross target '${name}'")
  }
  t.name = name
  return t
}

// The flags that hand stage 1's artifacts to a target stage. RUST_OMC_WORK_DIR
// is where restoreNightlyShared() laid the generated Rust down.
List nightlyHandoverFlags() {
  String d = "${env.WORKSPACE}/${nightlySharedDir()}"
  return ['-DRUST_OMC_PREBUILT_GENERATED_SRC=ON',
          "-DRUST_OMC_WORK_DIR=${rustWorkDir()}",
          "-DRUST_OMC_PREBUILT_WASM_DIR=${d}/wasm",
          "-DRUST_OMC_FMU_LOADERS=${d}/fmu-loaders",
          "-DRUST_OMC_FMU_NATIVE_TARGETS=${fmuNativeTargets()}",
          "-DRUST_OMC_MACOS_SDK=${fmuMacosSdk()}"]
}

// Stage 1: the target-independent half of an omc build.
void buildRustNightlyShared() {
  standardSetup()
  String d = "${env.WORKSPACE}/${nightlySharedDir()}"
  sh "rm -rf ${d} && mkdir -p ${d}"
  sh """
    cmake -S . -B build_cmake \
      -DCMAKE_BUILD_TYPE=Release \
      -DOM_OMC_ENABLE_RUST=ON \
      -DRUST_OMC_CI=ON \
      -DOM_ENABLE_GUI_CLIENTS=OFF \
      -DRUST_OMC_SCRIPTING_API=ON \
      -DOM_USE_CCACHE=OFF \
      -DCMAKE_C_COMPILER_LAUNCHER=sccache \
      -DCMAKE_CXX_COMPILER_LAUNCHER=sccache \
      -DCMAKE_C_COMPILER=clang \
      -DCMAKE_CXX_COMPILER=clang++ \
      -DRUST_OMC_THREADS=4 \
      -DRUST_OMC_WORK_DIR=${rustWorkDir()} \
      -DRUST_OMC_FMU_NATIVE_TARGETS=${fmuNativeTargets()} \
      -DRUST_OMC_MACOS_SDK=${fmuMacosSdk()} \
      -DOM_DOWNLOADS_DIR=/cache/thirdparty \
      -DRUST_OMC_WASM_ARTIFACTS_OUT=${d}/wasm
  """
  withSccache {
    // rust_codegen is susan + mmtorust + the Qt scripting API sources;
    // rust_wasm_runtime and rust_wasm_artifacts are the wasm blobs and the FMU
    // loaders. The compiler itself is deliberately not built here: every byte of
    // it is target-specific, so each target stage builds its own.
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target rust_codegen rust_wasm_runtime rust_wasm_artifacts"
  }
  // The generated .rs, staged flat so a target stage can lay them straight back
  // into its own working copy (restoreNightlyShared).
  sh """
    rm -rf ${d}/rust-generated-src && mkdir -p ${d}/rust-generated-src
    cd ${rustWorkDir()}/rust-src/Compiler/OpenModelica.rs
    find . -path '*/src/*.rs' -print0 |
      tar --null -T - -cf - | tar -C ${d}/rust-generated-src -xf -
  """
  sh """
    cp -a build_cmake/OMCompiler/Compiler/fmu-loaders ${d}/fmu-loaders
    cp -a build_cmake/OMCompiler/Compiler/scripting-api-qt ${d}/scripting-api-qt
    du -sh ${d}/*
  """
  stash name: 'nightly-shared', includes: "${nightlySharedDir()}/**"
  stashNightlyUnsigned('shared', "${d}/fmu-loaders", 'lib')
}

// Lay stage 1's hand-over back down: the stash into the workspace, and the
// generated .rs into the working copy the cmake configure mirrors from. Must run
// after standardSetup(), which cleans the workspace.
void restoreNightlyShared() {
  unstash 'nightly-shared'
  sh """
    mkdir -p ${rustWorkDir()}/rust-src/Compiler/OpenModelica.rs
    cp -a ${nightlySharedDir()}/rust-generated-src/. ${rustWorkDir()}/rust-src/Compiler/OpenModelica.rs/
  """
}

// The configure flags shared by a target's omc stage and its GUI stage.
List nightlyCommonFlags(Map t) {
  List flags = ['-DCMAKE_BUILD_TYPE=Release',
                '-DOM_OMC_ENABLE_RUST=ON',
                '-DRUST_OMC_CI=ON',
                "-DRUST_OMC_TARGET=${t.triple}",
                '-DOM_USE_CCACHE=OFF',
                // The downloads default under the build tree, which
                // standardSetup()'s `git clean -ffdx` deletes first, so they
                // would be re-fetched once per stage per night.
                '-DOM_DOWNLOADS_DIR=/cache/thirdparty',
                "-DCMAKE_INSTALL_PREFIX=${env.WORKSPACE}/${nightlyInstallDir(t.name)}"]
  // linux64 is native, so it has neither.
  if (t.toolchain) {
    flags += ["-DCMAKE_TOOLCHAIN_FILE=${t.toolchain}", "-DRUST_OMC_TARGET=${t.triple}"]
  }
  if (t.sccache) {
    flags += ['-DCMAKE_C_COMPILER_LAUNCHER=sccache', '-DCMAKE_CXX_COMPILER_LAUNCHER=sccache']
  }
  return flags + t.configure
}

// A cross build cannot run what it produced, so check the file format instead --
// a host binary left in bin/ by a misconfigured stage would otherwise ship. On
// the Linux targets the floor is checked on top, because it is what can regress
// there.
void nightlyCheckArtifacts(Map t) {
  String exe = t.triple.contains('windows') ? '.exe' : ''
  sh """#!/bin/bash
    set -eu
    bin=${nightlyInstallDir(t.name)}/bin/omc${exe}
    test -f "\$bin"
    magic=\$(od -An -tx1 -N4 "\$bin" | tr -d ' \\n')
    echo "\$bin: \$magic"
    case '${t.triple}' in
      *windows*) test "\${magic:0:4}" = 4d5a ;;  # MZ
      *darwin*)  test "\$magic" = cffaedfe ;;    # 64-bit Mach-O, little endian
      # ELF says nothing here (a host binary is one), so: e_machine, at 18.
      *aarch64-unknown-linux-gnu)
        test "\$magic" = 7f454c46
        test "\$(od -An -tx1 -j18 -N2 "\$bin" | tr -d ' \\n')" = b700 ;;
    esac
  """
  if (t.multiarch) {
    nightlyCheckFloor(nightlyInstallDir(t.name), t.floor)
  }
}

// Every versioned glibc and libstdc++ reference in a tree, against a floor of
// nightlyTarget. A stage that silently moved to a newer image would otherwise
// ship a distribution that dies with "version `GLIBC_2.39' not found" on the
// machines it is built for.
// Only over real ELF: bin/OMSimulator is a Python wrapper and the wasi sysroot's
// .so are linker scripts, and a reader exiting non-zero on one of those takes
// the pipeline down under `pipefail`. readelf also reads a foreign architecture.
void nightlyCheckFloor(String tree, Map floor) {
  String checks = floor.collect { k, v -> "check ${k} ${v}" }.join('\n')
  sh """#!/bin/bash
    set -euo pipefail
    elfs=()
    while read -r f; do
      if [ "\$(od -An -tx1 -N4 "\$f" | tr -d ' \\n')" = 7f454c46 ]; then
        elfs+=("\$f")
      fi
    done < <(find ${tree}/bin ${tree}/lib -type f \\( -name '*.so' -o -name '*.so.*' -o -perm -u+x \\))
    if [ \${#elfs[@]} = 0 ]; then
      echo "ERROR: no ELF files under ${tree}" >&2
      exit 1
    fi
    versions=\$(readelf -V "\${elfs[@]}" | grep -o -E '(GLIBC|GLIBCXX|CXXABI)_[0-9][0-9.]*' | sort -u)
    if ! grep -q '^GLIBC_' <<<"\$versions"; then
      echo "ERROR: no glibc reference at all; the scan cannot have worked" >&2
      exit 1
    fi
    fail=0
    check() {
      local max
      max=\$(grep "^\$1_" <<<"\$versions" | sort -V | tail -1 || true)
      echo "highest \$1 reference in \${#elfs[@]} ELF files under ${tree}: \${max:-none}"
      if [ -n "\$max" ] && [ "\$(printf '%s\\n' "\${max#\$1_}" "\$2" | sort -V | tail -1)" != "\$2" ]; then
        echo "ERROR: needs \$max, above the \$1_\$2 floor:" >&2
        for f in "\${elfs[@]}"; do
          if readelf -V "\$f" | grep -w -F "\$max" >/dev/null; then
            echo "  \$f" >&2
          fi
        done
        fail=1
      fi
    }
    ${checks}
    exit \$fail
  """
}

// The environment that pins the symbols above the GUI floor of t (t.compat): C and
// C++ include linux-glibc-compat.h, and every Rust library and program links
// the wrappers of linux-glibc-compat.c, which rust_omc.cmake keeps among the
// host rustflags it sets itself.
List nightlyCompatEnv(Map t) {
  if (!t.compat) {
    return []
  }
  String src = "${env.WORKSPACE}/.CI/scripts/linux-glibc-compat"
  String obj = "${env.WORKSPACE}/nightly-compat/linux-glibc-compat.o"
  sh "mkdir -p ${env.WORKSPACE}/nightly-compat && cc -O2 -fPIC -c ${src}.c -o ${obj}"
  String h = "${src}.h"
  return ["CFLAGS=-include ${h}", "CXXFLAGS=-include ${h}",
          "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS=-Clink-arg=${obj}"]
}

// Stage 2: omc and the simulation runtime for one target, GUI clients off.
// RUST_OMC_SCRIPTING_API is forced on so the cdylib carries the OMEdit C ABI the
// GUI stage links against, without that stage running cargo over the compiler.
void buildRustNightlyOMC(String name) {
  Map t = nightlyTarget(name)
  standardSetup()
  restoreNightlyShared()
  List flags = nightlyCommonFlags(t) + nightlyHandoverFlags() +
               ['-DOM_ENABLE_GUI_CLIENTS=OFF', '-DRUST_OMC_SCRIPTING_API=ON',
                '-DOM_OMC_ENABLE_CPP_RUNTIME=ON']
  sh "cmake -S . -B build_cmake ${flags.join(' ')}"
  withSccache {
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target install"
  }
  nightlyCheckArtifacts(t)
  // The cdylib (and on Windows its import library) for the GUI stage, staged in
  // the workspace: the cargo target directory is in a build tree that stage does
  // not have.
  // A native cargo build has no <triple>/ level under the target directory.
  String sub = t.triple ? "${t.triple}/release" : 'release'
  String cdylib = "build_cmake/OMCompiler/Compiler/rust-target/${sub}/${t.cdylib}"
  sh """
    rm -rf nightly-cdylib && mkdir -p nightly-cdylib
    cp -a ${cdylib} nightly-cdylib/
    cp -a ${cdylib}.lib nightly-cdylib/ 2>/dev/null || true
  """
  stash name: "nightly-cdylib-${name}", includes: 'nightly-cdylib/**'
  stash name: "nightly-omc-${name}", includes: "${nightlyInstallDir(name)}/**"
  if (t.triple.contains('windows')) {
    sh "mkdir -p ${nightlySignDir()} && .CI/scripts/windows-installer.sh --uninstaller ${nightlySignDir()}/Uninstall.exe"
    stashNightlyUnsigned("omc-${name}", nightlyInstallDir(name))
  }
}

// Stage 3: the Qt GUI clients for one target, linked against the cdylib the omc
// stage built (RUST_OMC_PREBUILT_CDYLIB), so no cargo build of the compiler runs
// here. They install into the omc stage's prefix, which the packaging stage
// merges by unstashing both.
void buildRustNightlyGUI(String name) {
  Map t = nightlyTarget(name)
  if (!t.qt) {
    error("no Qt kit for ${name} on this image, so the GUI stage cannot run (see nightlyTarget in common.groovy)")
  }
  standardSetup()
  restoreNightlyShared()
  unstash "nightly-cdylib-${name}"
  String d = "${env.WORKSPACE}/${nightlySharedDir()}"
  // The hand-over flags again: rust_omc.cmake is included in this mode too, and
  // would otherwise fetch the wasi-libc sources and the preview1 adapter for a
  // stage that builds no wasm at all.
  List flags = nightlyCommonFlags(t) + nightlyHandoverFlags() + t.qt +
               ['-DOM_ENABLE_GUI_CLIENTS=ON',
                "-DRUST_OMC_PREBUILT_CDYLIB=${env.WORKSPACE}/nightly-cdylib/${t.cdylib}",
                "-DRUST_OMC_PREBUILT_SCRIPTING_API_QT_DIR=${d}/scripting-api-qt"]
  withEnv(nightlyCompatEnv(t)) {
    sh "cmake -S . -B build_cmake ${flags.join(' ')}"
    withSccache {
      sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target install"
    }
  }
  stash name: "nightly-gui-${name}", includes: "${nightlyInstallDir(name)}/**"
  if (t.triple.contains('windows')) {
    stashNightlyUnsigned("gui-${name}", nightlyInstallDir(name))
  }
}

// Stage 4, on the release build machine like signRustNightlyWindowsInstallers:
// sign the .exe and .dll files that the stages before stashed unsigned, those of
// the Windows distribution and the Windows FMU loaders that all distributions
// carry. The packaging stages put them in (applyNightlySignatures).
void signRustNightlyWindowsBinaries() {
  deleteDir()
  List stashes = ['nightly-unsigned-shared']
  if (params.BUILD_WINDOWS) {
    stashes << 'nightly-unsigned-omc-win64'
    if (params.BUILD_GUI_CLIENTS) {
      stashes << 'nightly-unsigned-gui-win64'
    }
  }
  for (s in stashes) {
    unstash s
  }
  // A binary that did not change keeps last night's signature, and the zips its
  // bytes. Not for the installers, which change every night.
  withEnv(['SIGN_CACHE=C:\\dev\\sign\\cache']) {
    withCredentials([string(credentialsId: 'osmc-token-password', variable: 'TOKEN_PW')]) {
      powershell ".\\.CI\\scripts\\windows-sign.ps1 ${nightlySignDir()}"
    }
  }
  stash name: 'nightly-signed-windows', includes: "${nightlySignDir()}/**"
}

// The NSIS uninstaller, and the binaries to sign: those of each stash in a
// directory of its own, laid out like the install tree. Two stages can install
// the same file (the GUI stage builds OMSimulator again).
String nightlySignDir() { return 'nightly-sign' }

void stashNightlyUnsigned(String name, String tree, String prefix = '') {
  String out = "${nightlySignDir()}/${name}" + (prefix ? "/${prefix}" : '')
  sh "python3 .CI/scripts/pe-signatures.py collect ${tree} ${out}"
  stash name: "nightly-unsigned-${name}", includes: "${nightlySignDir()}/**,.CI/scripts/windows-sign.ps1"
}

// The signed binaries of stashNightlyUnsigned's `name` over the unsigned ones in
// the trees. `name` can end in a subdirectory, which then corresponds to the root
// of the trees.
void applyNightlySignatures(List trees, String name) {
  if (!params.SIGN_WINDOWS) {
    return
  }
  unstash 'nightly-signed-windows'
  sh "python3 .CI/scripts/pe-signatures.py apply ${nightlySignDir()}/${name} ${trees.join(' ')}"
}

// Stage 5, Windows. Two distributions off the same install tree: the CLI one is
// the omc stages' tree alone, the full one is that tree with the GUI stages'
// files unstashed on top, so the CLI zip has to be made before they are. The
// full one ships as a zip, an installer and an MSI (.CI/installer). The
// installers are uploaded by signRustNightlyWindowsInstallers when they are
// signed.
void packageRustNightlyWindows(List omcStashes, List guiStashes) {
  standardSetup()
  for (s in omcStashes) {
    unstash s
  }
  applyNightlySignatures([nightlyInstallDir('win64')], 'omc-win64')
  zipRustNightlyWindows('win64', 'OpenModelica-CLI')
  if (!guiStashes) {
    return
  }
  for (s in guiStashes) {
    unstash s
  }
  applyNightlySignatures([nightlyInstallDir('win64')], 'gui-win64')
  addNightlyUsersGuide(nightlyInstallDir('win64'))
  zipRustNightlyWindows('win64-gui', 'OpenModelica')
  List installers = nightlyWindowsInstallers()
  withEnv(params.SIGN_WINDOWS ? ["UNINSTALLER=${nightlySignDir()}/Uninstall.exe"] : []) {
    for (f in installers) {
      sh ".CI/scripts/windows-installer.sh ${nightlyInstallDir('win64')} ${f}"
      sh ".CI/scripts/windows-installer-check.sh ${f}"
    }
  }
  if (params.SIGN_WINDOWS) {
    stash name: 'nightly-windows-installers', includes: (installers + ['.CI/scripts/windows-sign.ps1']).join(',')
  } else {
    uploadRustNightlyInstallers('windows', installers)
  }
}

List nightlyWindowsInstallers() {
  return ["OpenModelica-${nightlyTag()}-x86_64-windows.exe", "OpenModelica-${nightlyTag()}-x86_64-windows.msi"]
}

// Stage 7, on the release build machine, the only node with the eToken: sign the
// installers as Jenkinsfile.BuildWindowsRelease of OpenModelicaSetup signs the
// release installer (credential osmc-token-password), then upload them.
void signRustNightlyWindowsInstallers() {
  deleteDir()
  unstash 'nightly-windows-installers'
  List installers = nightlyWindowsInstallers()
  withCredentials([string(credentialsId: 'osmc-token-password', variable: 'TOKEN_PW')]) {
    powershell ".\\.CI\\scripts\\windows-sign.ps1 ${installers.join(' ')}"
  }
  uploadRustNightlyInstallers('windows', installers)
}

void zipRustNightlyWindows(String name, String prefix) {
  stashRustNightlyZip(name, nightlyZipsDir('windows'), zipRustNightly(nightlyInstallDir('win64'), prefix, 'x86_64-windows'))
}

// openmodelicaup (https://github.com/OpenModelica/openmodelicaup) keeps an
// install in sync with the zips of the nightly, and writes their manifests.
String openmodelicaupVersion() { return '0.3.0' }

String openmodelicaup() {
  String exe = ".openmodelicaup/${openmodelicaupVersion()}/openmodelicaup"
  sh """
    if ! test -x ${exe}; then
      mkdir -p \$(dirname ${exe})
      curl -fsSL -o ${exe}.tmp https://github.com/OpenModelica/openmodelicaup/releases/download/v${openmodelicaupVersion()}/openmodelicaup-x86_64-linux
      chmod +x ${exe}.tmp && mv ${exe}.tmp ${exe}
    fi
  """
  return exe
}

String nightlyDescribe() {
  return env.OM_DESCRIBE ?: sh(script: 'git describe --match "v*.*" --always', returnStdout: true).trim()
}

// The files of a zip of the nightly, e.g. of prefix OpenModelica-CLI and
// platform x86_64-linux: the zip, named after the version, so that a client
// never reads the manifest of one build and the zip of another; the usual name
// of the zip, for those who download it; the manifest for openmodelicaup, also
// under the name of the version for the older builds; the zips of all the
// versions.
Map nightlyZip(String prefix, String platform) {
  return [zip: "${prefix}-${nightlyDescribe()}-${platform}.zip",
          link: "${prefix}-${nightlyTag()}-${platform}.zip",
          manifest: "${prefix}-${nightlyTag()}-${platform}.zip.manifest.json",
          versionManifest: "${prefix}-${nightlyDescribe()}-${platform}.zip.manifest.json",
          versions: "${prefix}-v*-${platform}.zip"]
}

Map zipRustNightly(String tree, String prefix, String platform) {
  Map z = nightlyZip(prefix, platform)
  sh "rm -f ${z.versions} && (cd ${tree} && zip -q -r -9 -y ${env.WORKSPACE}/${z.zip} .)"
  sh "${openmodelicaup()} manifest ${z.zip} --build-version ${nightlyDescribe()} -o ${z.manifest} && ls -l ${z.zip} ${z.manifest}"
  return z
}

// The directory under omc/builds/ of the zips of a platform; the other files of
// the build are in <platform>/<nightlyDir()>/.
String nightlyZipsDir(String platform) { return "${platform}/openmodelicaup" }

// Stashes a zip of zipRustNightly as nightly-zip-<name>, with the directory
// under omc/builds/ that it goes to, for the checks and for
// publishRustNightlyZips. Elsewhere than on master and the maintenance
// branches it is uploaded at once.
void stashRustNightlyZip(String name, String platform, Map z) {
  writeFile file: "nightly-zip-${name}.txt", text: "${platform} ${z.zip} ${z.link} ${z.manifest} ${z.versionManifest}"
  stash name: "nightly-zip-${name}", includes: "${z.zip},${z.manifest},nightly-zip-${name}.txt"
  if (!nightlyDir()) {
    uploadRustNightly(z.zip)
    uploadRustNightly(z.manifest)
  }
}

// Stage 7, on the build server itself, after every other stage passed: puts
// the zips of stashRustNightlyZip into omc/builds/<platform>/<nightlyDir()>/.
// All of them are unstashed first. Then for each, the zip, a hard link of it
// under the usual name and the manifest, under both names, go into place, each
// through a rename. The older versions stay until nightly-retention.py of
// LINUX_BUILDS (apt-build) deletes them. A build of the same version again
// replaces its zip; a client in the middle of reading it fails the SHA-256
// check and gets the new one at its next update.
void publishRustNightlyZips(List names) {
  dir('nightly-zips') {
    deleteDir()
    for (n in names) {
      unstash "nightly-zip-${n}"
    }
    for (n in names) {
      List f = readFile("nightly-zip-${n}.txt").trim().tokenize(' ')
      Map z = [zip: f[1], link: f[2], manifest: f[3], versionManifest: f[4]]
      String path = "${buildServerRoot()}/omc/builds/${f[0]}/${nightlyDir()}"
      sh """
        set -e
        mkdir -p ${path}
        cp ${z.zip} ${path}/.${z.zip}.tmp && mv -f ${path}/.${z.zip}.tmp ${path}/${z.zip}
        ln -f ${path}/${z.zip} ${path}/.${z.link}.tmp && mv -f ${path}/.${z.link}.tmp ${path}/${z.link}
        cp ${z.manifest} ${path}/.${z.versionManifest}.tmp && mv -f ${path}/.${z.versionManifest}.tmp ${path}/${z.versionManifest}
        cp ${z.manifest} ${path}/.${z.manifest}.tmp && mv -f ${path}/.${z.manifest}.tmp ${path}/${z.manifest}
      """
    }
    deleteDir()
  }
}

// Stage 5, Linux: the same two-distribution split as Windows, for one target,
// as zips and as .deb and .rpm packages (.CI/scripts/linux-packages.py).
// This is the CLI distribution, which linux-aarch64 ships alone;
// packageRustNightlyLinuxGUI adds the GUI to the tree it deploys.
void packageRustNightlyLinux(String name, List omcStashes) {
  Map t = nightlyTarget(name)
  standardSetup()
  for (s in omcStashes) {
    unstash s
  }
  applyNightlySignatures([nightlyInstallDir(name)], 'shared')
  String pkgs = nightlyLinuxPackagesDir(name)
  sh "rm -rf ${pkgs}"
  // No Qt prefix: the CLI tree has no GUI clients, but it still needs its own
  // libraries bundled -- omc pulls in libgfortran, which a target is not
  // required to have.
  deployRustNightlyLinux(t, '', t.floor)
  Map zip = zipRustNightly(nightlyInstallDir(name), 'OpenModelica-CLI', "${t.arch}-linux")
  sh ".CI/scripts/linux-packages.py cli ${nightlyLinuxPackagesArgs(t, pkgs)}"
  if (t.guiFloor) {
    stash name: "nightly-cli-${name}", includes: "${nightlyInstallDir(name)}/**,cli-files-${name}.txt"
  }
  sh "ls -l ${pkgs}"
  stash name: "nightly-packages-${name}", includes: "${pkgs}/**"
  stashRustNightlyZip(name, nightlyZipsDir('linux'), zip)
}

// Stage 5, Linux, on the image of the GUI stage, after packageRustNightlyLinux:
// the GUI clients and Qt, with the libraries of this image, on top of the
// deployed CLI tree. The files the GUI stage built again stay those of the CLI
// package.
void packageRustNightlyLinuxGUI(String name, List guiStashes) {
  Map t = nightlyTarget(name)
  standardSetup()
  String tree = nightlyInstallDir(name)
  for (s in guiStashes) {
    unstash s
  }
  sh "rm -rf nightly-gui-tree && mv ${tree} nightly-gui-tree"
  unstash "nightly-cli-${name}"
  sh "cp -a -n nightly-gui-tree/. ${tree}/ && rm -rf nightly-gui-tree"
  applyNightlySignatures([tree], 'shared')
  addNightlyUsersGuide(tree)
  String pkgs = nightlyLinuxPackagesDir("${name}-gui")
  sh "rm -rf ${pkgs}"
  deployRustNightlyLinux(t, qtLinuxPrefix(), t.guiFloor)
  Map zip = zipRustNightly(tree, 'OpenModelica', "${t.arch}-linux")
  sh ".CI/scripts/linux-packages.py gui ${nightlyLinuxPackagesArgs(t, pkgs)} --qt-version ${qtVersion()} --published ${nightlyLinuxPackagesUrl()}"
  sh "ls -l ${pkgs}"
  stash name: "nightly-packages-${name}-gui", includes: "${pkgs}/**"
  stashRustNightlyZip("${name}-gui", nightlyZipsDir('linux'), zip)
}

String nightlyLinuxPackagesArgs(Map t, String out) {
  return "--tree ${nightlyInstallDir(t.name)} --out ${out} --files cli-files-${t.name}.txt " +
         "--describe ${nightlyDescribe()} --triple ${t.multiarch}" + (nightlyTag() == 'latest' ? ' --nightly' : '')
}

String nightlyLinuxPackagesDir(String name) { return "linux-packages-${name}" }

// The pool of the universal APT suite: the .deb packages and the manifests of
// the Qt packages. LINUX_BUILDS (apt-build) makes the suite out of it and out of
// nightlyRpmRepo(), and signs it.
String nightlyAptPool() { return 'apt/pool/contrib-rust' }
String nightlyRpmRepo() { return 'rpm/universal' }
String nightlyLinuxPackagesUrl() { return "https://build.openmodelica.org/${nightlyAptPool()}/" }

// The last stage: the .deb and .rpm packages of these targets, once every one of
// them was built and checked. A file that is already in the repository is not
// uploaded again. A pull request's go to omc/rust/pr-testing/ instead.
void publishRustNightlyLinuxPackages(List names) {
  List files = []
  for (name in names) {
    unstash "nightly-packages-${name}"
    files += findFiles(glob: "${nightlyLinuxPackagesDir(name)}/*.*").collect { it.path }
  }
  if (isPR() || !nightlyDir()) {
    for (f in files) {
      uploadRustNightly(f)
    }
    return
  }
  uploadToBuildServer(nightlyAptPool(), files.findAll { !it.endsWith('.rpm') }, true)
  uploadToBuildServer(nightlyRpmRepo(), files.findAll { it.endsWith('.rpm') }, true)
}

void deployRustNightlyLinux(Map t, String qtPrefix, Map floor) {
  String tree = nightlyInstallDir(t.name)
  // Self-contain the tree before it is zipped: the Qt kit lives in /opt on the
  // agent and nowhere on a user's machine, and several of the libraries omc
  // links are not standard on a target either.
  sh "TRIPLE=${t.multiarch} .CI/scripts/linux-deploy.sh ${tree} ${qtPrefix}"
  nightlyCheckFloor(tree, floor)
}

// Stage 6: the CLI zip and the .deb packages on a bare distribution newer
// than the one they were built on, with only the C toolchain a user is told to
// install. The build agents have every -dev package, so a build-host path on a
// generated link line only fails here. Runs as root for apt-get, so nothing is
// written into the workspace. gui adds the packages of
// packageRustNightlyLinuxGUI.
void checkRustNightlyLinux(String name, boolean gui) {
  Map t = nightlyTarget(name)
  List dirs = unstashNightlyLinuxPackages(name, gui)
  String zip = nightlyZip('OpenModelica-CLI', "${t.arch}-linux").zip
  unstash "nightly-zip-${name}"
  sh """#!/bin/bash
    set -euo pipefail
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends clang make cmake ca-certificates unzip >/dev/null
    tree=\$(mktemp -d)
    unzip -q ${zip} -d "\$tree"
    .CI/scripts/linux-tarball-check.sh "\$tree"
    .CI/scripts/linux-packages-check.sh ${dirs.join(' ')}
  """
}

// Stage 6, the .rpm packages: the same check on a bare Fedora or EL. gui is
// false on a distribution older than the GUI's floor.
void checkRustNightlyLinuxRpm(String name, boolean gui) {
  List dirs = unstashNightlyLinuxPackages(name, gui)
  sh """#!/bin/bash
    set -euo pipefail
    # dnf skips a Recommends that needs an upgrade of an installed package.
    dnf install -y -q cmake >/dev/null
    .CI/scripts/linux-packages-check.sh ${dirs.join(' ')}
  """
}

List unstashNightlyLinuxPackages(String name, boolean gui) {
  List names = gui ? [name, "${name}-gui"] : [name]
  for (n in names) {
    unstash "nightly-packages-${n}"
  }
  return names.collect { nightlyLinuxPackagesDir(it) }
}

// Stage 5, macOS: lipo the two per-architecture install trees into one universal
// tree (.CI/scripts/mac-universal.sh). That tree ships as the CLI zip; with
// the GUI stages unstashed on top it is lipo'd again, folded into OMEdit.app and
// shipped as a .dmg (the unix tree inside the bundle only runs from there).
void packageRustNightlyMacUniversal(List omcStashes, List guiStashes) {
  standardSetup()
  for (s in omcStashes) {
    unstash s
  }
  List trees = [nightlyInstallDir('mac-x86_64'), nightlyInstallDir('mac-aarch64')]
  applyNightlySignatures(trees, 'shared')
  String cli = 'install/mac-universal-cli'
  macUniversalTree(cli)
  stashRustNightlyZip('mac-universal', 'mac/binaries', zipRustNightly(cli, 'OpenModelica-CLI', 'macos-universal'))
  if (!guiStashes) {
    return
  }
  for (s in guiStashes) {
    unstash s
  }
  applyNightlySignatures(trees, 'shared')
  String out = 'install/mac-universal'
  macUniversalTree(out)
  addNightlyUsersGuide(out)
  sh ".CI/scripts/mac-app-bundle.sh ${out} install/OMEdit.app ${qtMacPrefix()}"
  String dmg = "OpenModelica-${nightlyTag()}-macos-universal.dmg"
  sh ".CI/scripts/mac-dmg.sh install/OMEdit.app ${dmg} OpenModelica"
  uploadRustNightlyInstallers('mac/binaries', [dmg])
  sh "rm -rf install/mac-app && mkdir install/mac-app && mv install/OMEdit.app install/mac-app/"
  stashRustNightlyZip('mac-universal-gui', 'mac/binaries', zipRustNightly('install/mac-app', 'OpenModelica', 'macos-universal'))
}

void macUniversalTree(String out) {
  sh ".CI/scripts/mac-universal.sh ${out} ${nightlyInstallDir('mac-x86_64')} ${nightlyInstallDir('mac-aarch64')}"
  // Both architectures really in the shipped launcher, not just in the tree.
  sh """#!/bin/bash
    set -eu
    lipo=\$(command -v llvm-lipo || command -v lipo || ls /usr/bin/llvm-lipo-* | sort -V | tail -1)
    info=\$("\$lipo" -info ${out}/bin/omc)
    echo "\$info"
    case "\$info" in
      *x86_64*arm64* | *arm64*x86_64*) ;;
      *) echo "ERROR: bin/omc is not universal" >&2; exit 1 ;;
    esac
  """
}

String nightlyUsersGuideDir() { return 'install/usersguide' }

// The User's Guide, generated with the linux64 omc of stage 2. The full
// distributions ship it (addNightlyUsersGuide), and its HTML and PDF are
// uploaded on their own too.
void buildRustNightlyUsersGuide() {
  standardSetup()
  unstash 'nightly-omc-linux64'
  sh "ln -s ${nightlyInstallDir('linux64')} build"
  sh 'rm -rf scripting-api && build/bin/omgendoc --scripting-api scripting-api'
  installTestLibraries()
  generateUsersGuide()
  String d = nightlyUsersGuideDir()
  String ug = "${d}/share/doc/OpenModelica/UsersGuide"
  // The DOCDIR of the full build, not the one of the guide's own project.
  sh """
    rm -rf ${d}
    cmake -DCMAKE_INSTALL_DOCDIR=share/doc/OpenModelica build_usersguide
    cmake --install build_usersguide --prefix ${d}
    test -f ${ug}/html/index.html
    test -f ${ug}/OpenModelicaUsersGuide.pdf
  """
  stash name: 'nightly-usersguide', includes: "${d}/**"
  String html = "OpenModelicaUsersGuide-${nightlyTag()}.html.tar.xz"
  String pdf = "OpenModelicaUsersGuide-${nightlyTag()}.pdf"
  sh "tar --transform 's/^html/OpenModelicaUsersGuide/' -cJf ${html} -C ${ug} html"
  sh "cp ${ug}/OpenModelicaUsersGuide.pdf ${pdf}"
  // The guide of master, where the main pipeline published it before. The
  // maintenance branches publish theirs from the main pipeline.
  if (env.BRANCH_NAME == 'master') {
    sh "cp build_usersguide/build/epub/OpenModelicaUsersGuide.epub OpenModelicaUsersGuide-${nightlyTag()}.epub"
    publishUsersGuide(nightlyTag())
  } else if (isPR()) {
    uploadRustNightly(html)
    uploadRustNightly(pdf)
  }
}

// Copy the User's Guide over an install tree. Its stage may fail, and a nightly
// without the guide is still worth shipping.
void addNightlyUsersGuide(String tree) {
  try {
    unstash 'nightly-usersguide'
  } catch (e) {
    echo "No User's Guide to ship: ${e}"
    return
  }
  sh "cp -a ${nightlyUsersGuideDir()}/. ${tree}/"
}

// Stage 5, the source tarball (.CI/scripts/source-tarball.sh): it builds without
// network access. A configure of the native build with the GUI clients, into an
// empty OM_DOWNLOADS_DIR, fetches what such a build downloads; nothing is built.
void packageRustNightlySource() {
  standardSetup()
  String downloads = 'source-downloads'
  sh """
    rm -rf ${downloads}
    cmake -S . -B build_cmake -DCMAKE_BUILD_TYPE=Release -DOM_USE_CCACHE=OFF \
      -DOM_OMC_ENABLE_RUST=ON -DOM_ENABLE_GUI_CLIENTS=ON \
      -DCMAKE_PREFIX_PATH=${qtLinuxPrefix()} -DOM_DOWNLOADS_DIR=\$PWD/${downloads}
    rm -rf build_cmake
  """
  String doc = 'install/source-doc'
  addNightlyUsersGuide(doc)
  String tarball = "OpenModelica-${nightlyTag()}-source.tar.xz"
  sh ".CI/scripts/source-tarball.sh ${tarball} ${downloads} \$(test -d ${doc} && echo ${doc})"
  uploadRustNightly(tarball)
}

// The name of the Rust builds of a branch in their file names: latest for
// master, rust-X.Y for maintenance/vX.Y below 2.0, X.Y from 2.0 on. A pull
// request has the name of the branch it targets.
String nightlyTag() {
  String t = tagName()
  return t ==~ /1\.[0-9]+/ ? "rust-${t}" : t
}

// The directory of the Rust builds of master and the maintenance branches:
// nightlyTag(). null for the other branches and the pull requests.
String nightlyDir() {
  return env.BRANCH_NAME == 'master' || env.BRANCH_NAME.startsWith('maintenance/') ? nightlyTag() : null
}

// build.openmodelica.org/omc/builds/<platform>/<nightlyDir()>/, or
// omc/rust/pr-testing/ for a pull request.
void uploadRustNightlyBuild(String platform, List files) {
  if (isPR()) {
    for (f in files) {
      uploadRustNightly(f)
    }
  } else if (nightlyDir()) {
    uploadToBuildServer("omc/builds/${platform}/${nightlyDir()}", files)
  } else {
    echo "${env.BRANCH_NAME} is not published: not uploading ${files.join(' ')}"
  }
}

// The installers of the nightly in omc/builds/<platform>/<nightlyDir()>/ under
// the name of their version, and a hard link of each under its usual name, as
// for the zips. The older versions stay until nightly-retention.py of
// LINUX_BUILDS (apt-build) deletes them.
void uploadRustNightlyInstallers(String platform, List files) {
  if (isPR() || !nightlyDir()) {
    uploadRustNightlyBuild(platform, files)
    return
  }
  String path = "${buildServerRoot()}/omc/builds/${platform}/${nightlyDir()}"
  withCredentials([sshUserPrivateKey(credentialsId: 'Hudson-SSH-Key', keyFileVariable: 'identity')]) {
    def remote = buildServerRemote(env.identity)
    sshCommand remote: remote, command: "mkdir -p ${path}/.upload"
    for (f in files) {
      String name = f.tokenize('/').last()
      String versioned = name.replace("-${nightlyTag()}-", "-${nightlyDescribe()}-")
      sshPut remote: remote, from: f, into: "${path}/.upload/"
      sshCommand remote: remote, command: "mv -f ${path}/.upload/${name} ${path}/${versioned} && ln -f ${path}/${versioned} ${path}/.${name}.tmp && mv -f ${path}/.${name}.tmp ${path}/${name}"
    }
  }
}

// build.openmodelica.org/omc/rust/<nightlyDir()>/ (the source tarball), or
// omc/rust/pr-testing/ for a pull request. `rust-builds` is the publisher
// config rooted at omc/rust/.
void uploadRustNightly(String file) {
  String dir = isPR() ? 'pr-testing' : nightlyDir()
  if (!dir) {
    echo "${env.BRANCH_NAME} is not published: not uploading ${file}"
    return
  }
  String prefix = file.contains('/') ? file.substring(0, file.lastIndexOf('/')) : ''
  sshPublisher(publishers: [sshPublisherDesc(configName: 'rust-builds',
    transfers: [sshTransfer(sourceFiles: file, removePrefix: prefix, remoteDirectory: dir)])])
}

String buildServerRoot() { return '/var/www/build.openmodelica.org' }

Map buildServerRemote(String identity) {
  return [name: 'build', host: 'build.openmodelica.org', allowAnyHosts: true, user: 'hudson', identityFile: identity]
}

// Copies files into dir, relative to the web root of build.openmodelica.org.
// keep: do not replace the files that are already there.
void uploadToBuildServer(String dir, List files, boolean keep = false) {
  String path = "${buildServerRoot()}/${dir}"
  withCredentials([sshUserPrivateKey(credentialsId: 'Hudson-SSH-Key', keyFileVariable: 'identity')]) {
    def remote = buildServerRemote(env.identity)
    sshCommand remote: remote, command: "mkdir -p ${path}"
    List there = keep ? sshCommand(remote: remote, command: "ls -A ${path}").tokenize("\n") : []
    for (f in files) {
      String name = f.tokenize('/').last()
      if (there.contains(name)) {
        echo "Already in ${dir}: ${name}"
      } else {
        sshPut remote: remote, from: f, into: "${path}/"
      }
    }
  }
}

// One partest shard against the Rust-built omc (unstashed) for one simCodeTarget.
// The test libraries are installed with that omc. An empty simCodeTarget leaves
// the compiler default.
void partestRust(String simCodeTarget, partition, partitionmodulo) {
  standardSetup()
  unstash 'omc-rust'
  // OMSimulator + libomcruntime aren't produced by the Rust omc build; pull the
  // prebuilt binaries from the clang job (file sets are disjoint from build/**'s
  // rust omc, so this adds to the tree without overwriting it). Needed by the
  // OMSimulator tests and the -lomcruntime bootstrapping tests respectively.
  unstash 'omsimulator'
  unstash 'omcruntime'
  installTestLibraries()
  extractReferenceFiles()
  sh 'build/bin/omc-diff -v1.4'
  boolean isWasmTarget = ['wasm-jit', 'wasm'].contains(simCodeTarget)
  String simCodeTargetArg = simCodeTarget ? " -simCodeTarget=${simCodeTarget}" : ''
  // Properties of the Rust omc itself, so excluded for every target.
  // cpp/hpcom: the Rust omc is built without the C++ runtime. metamodelica:
  // MetaModelica code generation only works against the C runtime.
  // 63bit/antlr: the port's Integer is i32 and its parser is winnow, not ANTLR
  // stackoverflow: Rust aborts on stack overflow, MMC unwinds out of the SEGV handler
  // wasm: off everywhere else - these tests select the wasm-jit/wasm target
  // themselves, which only this build has.
  // rustOmc: off everywhere else - these tests need a feature of the Rust omc.
  // hdf5: the CMake build this stage uses links the system HDF5, so MAT v7.3
  // works. gbode: disabled in the Rust simulation runtime. ofScripting and
  // nfScripting: see ofScriptingArgs().
  String suites = '-cpp,-hpcom,-metamodelica,-63bit,-antlr,-stackoverflow,+wasm,+rustOmc,+hdf5,-gbode,+ofScripting,-nfScripting'
  // cSources/fmuCSources inspect generated C, which a wasm target does not write.
  // nativeSharedLib links a native shared library, which a wasm target cannot load.
  // realTime passes -rt, which only a simulation executable accepts.
  if (isWasmTarget) {
    suites += ',-cSources,-fmuCSources,-nativeSharedLib,-realTime'
  }
  // wasmtime reserves ~4 GiB of address space per wasm memory, and shrinking that
  // reservation to fit an RLIMIT_AS costs the bounds-check-free fast path.
  String asLimit = isWasmTarget
                   ? '# wasm: address space is not limited, only the cgroup is'
                   : 'ulimit -v 6291456 # Max 6GB per process'
  try {
    sh """#!/bin/bash
      set -o pipefail
      ulimit -t 1500
      ${asLimit}
      .CI/scripts/cgroup-memory.sh check
      cd testsuite/partest
      set -x
      ./runtests.pl -j${numPhysicalCPU()} -partition=${partition}/${partitionmodulo} -nocolour -with-xml -suites=${suites}${simCodeTargetArg} ${ofScriptingArgs()} 2>&1 | tee runtests-${partition}.log
      CODE=\${PIPESTATUS[0]}
      set +x
      ../../.CI/scripts/cgroup-memory.sh report
      # 0/7 == the run completed (7 means some tests failed); only fail the step on
      # anything else, so the results below are still published.
      test \$CODE = 0 -o \$CODE = 7 || exit 1
    """
  } finally {
    // In finally so a hard shard failure still publishes what ran.
    junit testResults: 'testsuite/partest/result.xml', allowEmptyResults: true, skipPublishingChecks: true
  }
}

// Cargo workspace unit tests as their own stage (parallel with partest), in the
// fast dev/cranelift profile. The generated .rs are unstashed from stage 1, so
// nextest compiles them directly — no codegen rebuild. nextest's `ci` profile
// writes a per-test JUnit report (.config/nextest.toml). The `openmodelica`
// launcher is excluded: its build.rs links the prebuilt cdylib, which this stage
// does not build.
void ctestRust() {
  standardSetup()
  unstash 'rust-generated-src'
  // Assembled in rustWorkDir(), not the workspace, so the crates hit sccache (see
  // rustWorkDir()). The whole crate tree, not the rust_src_sync manifest: that one
  // omits test fixtures. Then the stage-1 generated .rs (without them the manifest
  // load fails), the builtin .mo openmodelica_wasi include_str!s from ../../../
  // and the C runtime flag tables openmodelica_util's build.rs reads (as
  // rust_src_sync.cmake does). The tree reproduces OMCompiler/, since the compiler
  // and simulation-runtime workspaces path-reference each other across it.
  def tree = "${rustWorkDir()}/rust-src"
  def work = "${tree}/Compiler/OpenModelica.rs"
  def simrt = "${tree}/SimulationRuntime/rust"
  def cutil = "${tree}/SimulationRuntime/c/util"
  sh """
    rm -rf ${tree} && mkdir -p ${work} ${simrt} ${cutil} ${tree}/Compiler/FrontEnd ${tree}/Compiler/NFFrontEnd
    tar -C OMCompiler/Compiler/OpenModelica.rs --exclude=./target -cf - . | tar -C ${work} -xf -
    tar -C OMCompiler/SimulationRuntime/rust --exclude=./target -cf - . | tar -C ${simrt} -xf -
    cp -a rust-generated-src/. ${work}/
    for d in FrontEnd NFFrontEnd; do
      cp OMCompiler/Compiler/\$d/*Builtin*.mo ${tree}/Compiler/\$d/
    done
    cp OMCompiler/SimulationRuntime/c/util/simulation_options.[ch] OMCompiler/SimulationRuntime/c/util/omc_error.c ${cutil}/
  """
  // Env vars required by the openmodelica_wasi_libc and openmodelica_wasm_jit
  // build.rs (wasm cross-compile artifacts from CMake build).
  def wasmEnv = [
    "OMC_WASI_PIC_SYSROOT=${env.WORKSPACE}/build_cmake/rust-wasi-pic-sysroot",
    "OMC_SUNDIALS_WASM_DIR=${env.WORKSPACE}/build_cmake/rust-sundials-wasm",
    "OMC_WASI_P1_ADAPTER=${env.WORKSPACE}/build_cmake/downloads/wasi_snapshot_preview1.reactor.wasm",
    "OMC_EXTERNAL_C_SOURCES=${env.WORKSPACE}/OMCompiler/SimulationRuntime/ModelicaExternalC/C-Sources",
    // The runtime headers openmodelica_simulation_runtime's ABI test compiles;
    // without them it would skip rather than fail (cf. tests/abi_layout.rs).
    "OMC_SIMRT_INCLUDE_DIRS=${env.WORKSPACE}/OMCompiler/SimulationRuntime/c|${env.WORKSPACE}/OMCompiler/3rdParty/gc/include",
  ]
  try {
    withSccache(wasmEnv) {
      sh "cd ${work} && cargo nextest run --workspace --exclude openmodelica --profile ci --no-fail-fast"
    }
  } finally {
    // junit only reads inside the workspace.
    sh "cp ${work}/target/nextest/ci/junit.xml nextest-junit.xml || true"
    junit testResults: 'nextest-junit.xml', allowEmptyResults: true
  }
}

// Build the whole tree with the GUI clients and run the OMEdit testsuite. The
// OMEdit tests are CTest tests registered with absolute build-tree paths, so
// they run in the stage that builds them.
void buildGUIAndRunOMEditTestsuite() {
  withSccache {
    buildOMC([
      // RelWithDebInfo, not Release: OMEdit's crash report shells out to gdb
      // (CrashReport/GDBBacktrace.cpp - the in-process backtrace.c is _WIN32-only),
      // and without -g that backtrace has no line numbers.
      "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
      "-DOM_COMPILER_CACHE=sccache",
      "-DCMAKE_INSTALL_PREFIX=build",
      "-DCMAKE_C_COMPILER=clang",
      "-DCMAKE_CXX_COMPILER=clang++",
      "-DOM_DOWNLOADS_DIR=/cache/thirdparty",
      "-DOM_OMEDIT_ENABLE_TESTS=ON"], 'cmake', false)
  }

  // The build runs lupdate (OM_UPDATE_TRANSLATIONS) on OMEdit, OMNotebook, OMPlot and OMShell and
  // rewrites their *.ts files in the source tree. Any difference means the checked-in
  // translations were out of date.
  sh label: 'CheckTranslationsUpToDate', script: '''
    if ! git diff --exit-code --stat -- 'OMEdit/*.ts' 'OMNotebook/*.ts' 'OMPlot/*.ts' 'OMShell/*.ts'; then
      echo "ERROR: The translation files (*.ts) are out of date." >&2
      echo "Build OpenModelica with CMake (lupdate runs automatically) and commit the updated *.ts files." >&2
      exit 1
    fi
  '''

  // The tests browse the MSL, so they need the test libraries and a writable HOME.
  makeLibsAndCache()
  try {
    // These GUI tests are flaky, so each is retried up to 5 times.
    sh label: 'RunOMEditTestsuite', script: """
    # The test binaries live in the build tree, not in build/bin, so they cannot
    # deduce the installation dir from their own path; and omc needs a writable
    # HOME holding the test libraries.
    export OPENMODELICAHOME="\$PWD/build"
    export HOME="\$PWD/libraries"
    xvfb-run ctest --test-dir build_cmake/OMEdit/Testsuite \
                   --repeat until-pass:5 \
                   --output-on-failure \
                   --output-junit "\$PWD/omedit-testsuite.xml"
    """
  } finally {
    junit testResults: 'omedit-testsuite.xml', allowEmptyResults: true
  }
}

void cloneOMDev() {
bat ("""
set HOME=C:\\dev\\
REM taskkill /F /IM omc.exe /T || ECHO.>NUL
REM taskkill /F /IM perl.exe /T || ECHO.>NUL
echo Current directory: %CD%
echo OMDEV: %OMDEV%
If Defined LOCALAPPDATA (echo LOCALAPPDATA: %LOCALAPPDATA%) Else (Set "LOCALAPPDATA=C:\\Users\\OpenModelica\\AppData\\Local")
if not exist "%OMDEV%" (
  echo Checkout %OMDEV%
  cd c:\\
  git clone https://gitlab.liu.se/OpenModelica/OMDevUCRT.git OMDevUCRT
  cd %OMDEV%
  git checkout master
  call SETUP_OMDEV.bat
) else (
  cd %OMDEV%
  git fetch origin
  git reset --hard origin/master
  git pull
  call SETUP_OMDEV.bat
)
""")
}

def getVersion() {
  if (isWindows()) {
  return (bat (script: 'set OMDEV=C:\\OMDevUCRT && set MSYSTEM=UCRT64 && set MSYS2_PATH_TYPE=inherit && %OMDEV%\\tools\\msys\\usr\\bin\\sh --login -i -c "build/bin/omc --version | grep -o \"v[0-9]\\+[.][0-9]\\+[.][0-9]\\+[^ ]*\""', returnStdout: true)).replaceAll("\\s","")
  } else {
  return (sh (script: 'build/bin/omc --version | grep -o "v[0-9]\\+[.][0-9]\\+[.][0-9]\\+[^ ]*"', returnStdout: true)).replaceAll("\\s","")
  }
}

void compliance() {
  if (isWindows()) {
    // do nothing for now
  } else {
  standardSetup()
  // installTestLibraries() rather than makeLibsAndCache(): the suite needs only
  // ModelicaCompliance, and a CMake install tree has no Makefile to drive.
  unstash 'omc-rust'
  installTestLibraries()
  sh 'HOME=$PWD/libraries/ build/bin/omc -g=MetaModelica build/share/doc/omc/testmodels/ComplianceSuite.mos'
  sh "mv ${env.COMPLIANCEPREFIX}.html ${env.COMPLIANCEPREFIX}-current.html"
  sh "test -f ${env.COMPLIANCEPREFIX}.xml"
  // Only publish openmodelica-current.html if we are running master
  sh "cp -p ${env.COMPLIANCEPREFIX}-current.html ${env.COMPLIANCEPREFIX}${cacheBranch()=='master' ? '' : ('-' + cacheBranchEscape())}-${getVersion()}.html"
  sh "test ! '${cacheBranch()}' = 'master' || rm -f ${env.COMPLIANCEPREFIX}-current.html"
  stash name: "${env.COMPLIANCEPREFIX}", includes: "${env.COMPLIANCEPREFIX}-*.html"
  archiveArtifacts "${env.COMPLIANCEPREFIX}*${getVersion()}.html, ${env.COMPLIANCEPREFIX}.failures"
  // get rid of freaking %
  sh "sed -i.bak 's/%/\\&#37;/g' ${env.COMPLIANCEPREFIX}.ignore.xml && sed -i.bak 's/[^[:print:]]/ /g' ${env.COMPLIANCEPREFIX}.ignore.xml"
  junit "${env.COMPLIANCEPREFIX}.ignore.xml"
  }
}

def cacheBranch() {
  return "${env.CHANGE_TARGET ?: env.GIT_BRANCH}"
}

// Send the default failure-notification email, but only for master builds.
void notifyOnFailure() {
  if (cacheBranch() == "master") {
    emailext subject: '$DEFAULT_SUBJECT',
    body: '$DEFAULT_CONTENT',
    replyTo: '$DEFAULT_REPLYTO',
    to: '$DEFAULT_TO'
  }
}

def cacheBranchEscape() {
  def name = (cacheBranch()).replace('maintenance/v','')
  name = name.replace('/','-')
  return name
}

def tagName() {
  def name = env.TAG_NAME ?: cacheBranchEscape()
  return name == "master" ? "latest" : name
}

def makeCommand() {
  // OSX uses gmake as the GNU make program
  return env.GMAKE ?: "make"
}

private def shouldWeBuildWindows() {
  if (isPR()) {
    if (pullRequest.labels.contains("CI/Build MSYS2-UCRT64")) {
      return true
    }
  }
  return params.BUILD_WINDOWS
}

private def shouldWeBuildAlpine() {
  if (isPR()) {
    if (pullRequest.labels.contains("CI/Build Alpine")) {
      return true
    }
  }
  return params.BUILD_ALPINE
}

private def shouldWeBuildEnterpriseLinux() {
  if (isPR()) {
    if (pullRequest.labels.contains("CI/Build Enterprise Linux")) {
      return true
    }
  }
  return params.BUILD_ENTERPRISE_LINUX
}

private def shouldWeBuildFedora() {
  if (isPR()) {
    if (pullRequest.labels.contains("CI/Build Fedora")) {
      return true
    }
  }
  return params.BUILD_FEDORA
}

private def shouldWeEnableMacOSCMakeBuild() {
  if (isPR()) {
    if (pullRequest.labels.contains("CI/CMake/Enable/macOS")) {
      return true
    }
  }
  return params.ENABLE_MACOS_CMAKE_BUILD
}

// wasm-opt -Oz on the web bundle is slow and only shrinks the shipped artifact;
// skip it on PRs, keep it for the release build that publishes to the playground.
def rustWasmOptCMakeFlag() {
  return isPR() ? "-DRUST_OMC_WASM_OPT=OFF" : "-DRUST_OMC_WASM_OPT=ON"
}

// True if the pull request changes a file that matches none of the patterns.
private boolean changesOtherFiles(List skipFilesList) {
  for (commitFile in pullRequest.files) {
    def results = skipFilesList.findAll {element -> commitFile.filename.matches(element)}
    if (results.size() == 0) {
      return true
    }
  }
  return false
}

private def shouldWeRunTests() {
  if (isPR()) {
    return changesOtherFiles([".*[.]md",
                              "OMEdit/.*",
                              "OMNotebook/.*",
                              "OMPlot/.*",
                              "OMShell/.*"])
  }
  return true
}

// The GUI clients built for the web and against the Rust omc. Also for
// GUI-only pull requests, which skip the tests.
private def shouldWeBuildRustGUI() {
  if (isPR()) {
    return changesOtherFiles([".*[.]md"])
  }
  return true
}

private def isPR() {
  return env.CHANGE_ID ? true : false
}

// The branch builds that publish the web build under tagName().
private boolean isPublishedBranch() {
  if (isPR()) {
    return false
  }
  return env.TAG_NAME || env.BRANCH_NAME == 'master' || env.BRANCH_NAME.startsWith('maintenance/')
}

// A branch pushed by accident would publish the User's Guide under its name.
void checkBranch() {
  if (isPR() || isPublishedBranch() || env.BRANCH_NAME == 'omlib-staging') {
    return
  }
  error "Branch ${env.BRANCH_NAME} is not master, maintenance/*, a tag or omlib-staging. Open a pull request instead."
}

/**
 * Evaluate all the shouldWe... / isPR build flags used to gate pipeline stages,
 * printing each one, and return them as a map. Centralising this in one
 * function (instead of the Jenkinsfile calling+printing each individually)
 * keeps the CPS-compiled pipeline script itself small.
 */
Map evaluateBuildFlags() {
  def flags = [:]
  flags.isPR = isPR()
  print "isPR: ${flags.isPR}"
  flags.shouldWeBuildAlpine = shouldWeBuildAlpine()
  print "shouldWeBuildAlpine: ${flags.shouldWeBuildAlpine}"
  flags.shouldWeBuildEnterpriseLinux = shouldWeBuildEnterpriseLinux()
  print "shouldWeBuildEnterpriseLinux: ${flags.shouldWeBuildEnterpriseLinux}"
  flags.shouldWeBuildFedora = shouldWeBuildFedora()
  print "shouldWeBuildFedora: ${flags.shouldWeBuildFedora}"
  flags.shouldWeEnableMacOSCMakeBuild = shouldWeEnableMacOSCMakeBuild()
  print "shouldWeEnableMacOSCMakeBuild: ${flags.shouldWeEnableMacOSCMakeBuild}"
  flags.shouldWeBuildWindows = shouldWeBuildWindows()
  print "shouldWeBuildWindows: ${flags.shouldWeBuildWindows}"
  flags.shouldWeRunTests = shouldWeRunTests()
  print "shouldWeRunTests: ${flags.shouldWeRunTests}"
  flags.shouldWeBuildRustGUI = shouldWeBuildRustGUI()
  print "shouldWeBuildRustGUI: ${flags.shouldWeBuildRustGUI}"
  flags.isPublishedBranch = isPublishedBranch()
  print "isPublishedBranch: ${flags.isPublishedBranch}"
  return flags
}

// ----------------------------------------------------------------------------
// Whole-stage step bodies. These live here rather than inline in the
// Jenkinsfile so the declarative pipeline's single generated CPS method stays
// under Groovy's 64kB method-size limit.
// ----------------------------------------------------------------------------

// The noble CMake build of omc. Its install tree is what the testsuite-gcc
// stages run against (ctestStashed), so keep the flags in sync with what
// those tests need. Built with -DOM_ENABLE_COVERAGE=ON so those stages'
// coverage numbers (see coverageReportStage()) come from the same run that
// tests the PR, rather than a separate instrumented build.
void buildGccOMC() {
  // The instrumented objects carry the absolute path gcov writes their .gcda to, so
  // caching them is only safe because a hit needs the identical workspace path (see
  // withSccache); coverageReportStage would not find counters written anywhere else.
  withSccache {
    buildOMC([
      "-DCMAKE_BUILD_TYPE=Release",
      "-DOM_COMPILER_CACHE=sccache",
      "-DCMAKE_INSTALL_PREFIX=build",
      "-DOM_DOWNLOADS_DIR=/cache/thirdparty",
      "-DOM_ENABLE_COVERAGE=ON"])
  }

  // The compiler translated to C for MSVC, for crossBuildOMCWindows().
  sh label: 'Translate the compiler for MSVC',
     script: "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target generate-msvc-c-sources"
  stash name: 'omc-msvc-c-sources',
        includes: 'build_cmake/OMCompiler/Compiler/msvc-c-sources/*.c,' +
                  'build_cmake/OMCompiler/Compiler/msvc-c-sources/*.h,' +
                  'build_cmake/OMCompiler/Compiler/msvc-c-sources/*.cpp'

  // Susan's *.mo and Autoconf.mo travel along because the bootstrapping tests
  // load the compiler sources by path (see ctestStashed).
  stash name: 'omc-gcc',
        includes: 'build/**,' +
                  'build_cmake/OMCompiler/Compiler/generated-mo/**,' +
                  'OMCompiler/Compiler/Util/Autoconf.mo'

  // Coverage counters (*.gcda), written by the instrumented binaries as the
  // testsuite runs, land next to the *.gcno files below, at whatever absolute
  // path this build happened to compile at (baked in by the compiler). The
  // testsuite-gcc stages run on other agents/workspaces that don't have
  // that path, so they redirect their counters elsewhere with GCOV_PREFIX
  // (see ctestStashed) instead of writing there directly; this string is
  // what lets coverageReportStage() find them again afterwards to merge in
  // the *.gcno tree. See section 9 of README.cmake.md for what is instrumented.
  writeFile file: 'coverage-build-root.txt', text: env.WORKSPACE
  stash name: 'omc-gcc-coverage-root', includes: 'coverage-build-root.txt'
  stash name: 'omc-gcc-gcno', includes: 'build_cmake/**/*.gcno'
  // Sources that only exist because this stage built them: Susan's generated
  // *.mo and the two *.mo generated into the source tree. The report stage
  // starts from a clean checkout and only configures, so nothing regenerates
  // them there - and gcovr needs to read every source it covers to annotate
  // it, failing the whole report otherwise. They are also what lets the
  // template mapping (OpenModelicaCoverageTemplates.py) find the generated
  // functions to attribute back to *.tpl.
  stash name: 'omc-gcc-coverage-sources',
        includes: 'build_cmake/OMCompiler/Compiler/generated-mo/**/*.mo,' +
                  'OMCompiler/Compiler/Script/OpenModelicaScriptingAPI.mo,' +
                  'OMCompiler/Compiler/Util/Autoconf.mo'
}

void buildClangOMC() {
  withSccache {
    buildOMC([
      "-DCMAKE_BUILD_TYPE=Release",
      "-DOM_COMPILER_CACHE=sccache",
      "-DCMAKE_INSTALL_PREFIX=build",
      "-DOM_DOWNLOADS_DIR=/cache/thirdparty",
      "-DCMAKE_C_COMPILER=clang",
      "-DCMAKE_CXX_COMPILER=clang++"], 'cmake', false)
  }
  sh 'find build/lib/*/omc/ -name "*.so" -exec strip {} ";"'
  // Find unused imports
  sh label: 'Find unused imports', script: 'cd OMCompiler/Compiler/boot && ./find-unused-import.sh ../*/*.mo'
  getVersion()
  // Resolve symbolic links to make Jenkins happy
  sh 'cp -Lr build build.new && rm -rf build && mv build.new build'
  // Susan's *.mo and Autoconf.mo travel along because the bootstrapping and
  // MatlabTranslator tests load the compiler sources by path (generatedMoDir()).
  stash name: 'omc-clang',
        includes: 'build/**,' +
                  'build_cmake/OMCompiler/Compiler/generated-mo/**,' +
                  'OMCompiler/Compiler/Util/Autoconf.mo'
  // The Rust omc build (GUI off, no full C++ runtime) lacks OMSimulator and
  // libomcruntime, which the rust testsuite shard needs. Hand the prebuilt
  // binaries over so partestRust doesn't have to rebuild them. Kept narrow so
  // unstashing on top of the rust build/** doesn't clobber the rust omc.
  stash name: 'omsimulator',
        includes: 'build/bin/OMSimulator*,' +
                  'build/lib/**/libOMSimulator*,' +
                  'build/lib/**/OMSimulator/**,' +
                  'build/include/omc/OMSimulator/**,' +
                  'build/share/OMSimulator/**'
  stash name: 'omcruntime', includes: 'build/lib/**/libomcruntime*'
}

void checks() {
  standardSetup()
  // It's really bad if we mess up the repo and can no longer build properly
  sh '! git submodule foreach --recursive git diff 2>&1 | grep CRLF'
  // TODO: trailing-whitespace-error tab-error
  // The scripts behind the source-check targets (cmake/omc_source_checks.cmake)
  // need no configured build dir.
  sh 'bash cmake/source_checks.sh bom-error .'
  sh 'bash cmake/source_checks.sh utf8-error .'
  sh 'bash cmake/source_checks.sh thumbsdb-error .'
  sh 'bash cmake/spellcheck.sh . aspell'
}

// The suites the gcc testsuite shards run. The CMake build links the system
// HDF5 (MAT v7.3). Partitioning is computed over these; see -partition-suites
// in testsuite/partest/runtests.pl.
String sharedTestSuites() {
  return '+hdf5'
}

// The clang shards run --simCodeTarget=C+Rust, which does not change the C++
// runtime, so its tests run in the gcc shards only. fmuCSources expects the
// sources of a C FMU. The Rust runtime has gbode disabled. The clang shards
// evaluate scripts with the old frontend, see ofScriptingArgs().
String rustRuntimeTestSuites() {
  return "${sharedTestSuites()},-cpp,-fmuCSources,-gbode,+ofScripting,-nfScripting"
}

// The C+Rust and wasm-jit lanes evaluate scripts with the old frontend
// (#17473): they run the ofScripting tests in place of the nfScripting ones,
// whose expected output is the new frontend's. The gcc lanes use the new
// frontend, the default.
String ofScriptingArgs() {
  return '-omcflags=-d=-nfScripting'
}

// A partest shard against a stashed CMake install tree (see buildClangOMC).
void partestStashed(stashName, partition, partitionmodulo, String simCodeTarget = '', String suites = sharedTestSuites(), String extraArgs = '') {
  standardSetup()
  unstash stashName
  makeLibsAndCache()
  String simCodeTargetArg = simCodeTarget ? " -simCodeTarget=${simCodeTarget}" : ''
  partest(partition, partitionmodulo, true,
          "-suites=${suites} -partition-suites=${suites}${simCodeTargetArg} ${extraArgs}")
}

// A CTest-driven testsuite shard against a stashed CMake install tree (see
// buildGccOMC). Test dependencies are built the same
// way as before; only how the tests themselves are discovered and run
// changes: CTestTestfile.cmake is (re-)generated fresh here rather than
// configuring the whole project (this stage only unstashes an installed omc,
// not a configured build tree), and the generated file holds just this shard,
// which runtests.pl selects. See testsuite/CTest/Readme.md.
//
// The install tree carries the coverage-instrumented runtime/omc from
// buildGccOMC(), so this shard's share of the testsuite also produces
// coverage counters (*.gcda). They can't be written to the build tree they
// were compiled in - this stage never has one, only the install tree - so
// GCOV_PREFIX redirects them under the workspace instead, and
// coverageReportStage() merges them back onto the original *.gcno tree
// afterwards. See section 9 of README.cmake.md.
void ctestStashed(stashName, partition, partitionmodulo) {
  standardSetup()
  unstash stashName
  makeLibsAndCache()
  // omc-diff: installed into build/bin by the CMake build, see makeLibsAndCache().
  sh 'build/bin/omc-diff -v1.4'

  def ws = sh(script: 'pwd', returnStdout: true).trim()
  withEnv(["OMCOMPILERGENERATEDSOURCES=${generatedMoDir()}",
           "GCOV_PREFIX=${ws}/gcda-out"]) {
    sh """
    cmake -DTESTSUITE_DIR=${ws}/testsuite -DOUTPUT_DIR=${ws}/build-testsuite-ctest \\
          -DTESTSUITE_SUITES=${sharedTestSuites()} \\
          -DTESTSUITE_PARTITION=${partition}/${partitionmodulo} \\
          -DTESTSUITE_PARTITION_SUITES=${sharedTestSuites()} \\
          -P testsuite/CTest/Partest/GenerateCTestFile.cmake
    """
    // hdf5: the CMake build links the system HDF5, which gives it MAT v7.3.
    // (baked into the generated CTestTestfile.cmake above)
    sh ("""#!/bin/bash -x
    ulimit -t 1500
    # On top of the cgroup limit, to catch a single runaway process early
    ulimit -v 6291456 # Max 6GB per process

    .CI/scripts/cgroup-memory.sh check
    ctest --test-dir build-testsuite-ctest \\
          -j${numPhysicalCPU()} --output-on-failure --output-junit ctest-result.xml || true
    .CI/scripts/cgroup-memory.sh report
    test -f build-testsuite-ctest/ctest-result.xml
    """)
  }
  junit 'build-testsuite-ctest/ctest-result.xml'

  // GCOV_PREFIX is prepended verbatim to the original build's absolute
  // compile path, so the counters land at gcda-out/<coverage-build-root>/...
  // (coverageReportStage() re-derives that same coverage-build-root string
  // from the stash buildGccOMC() left, to find them again). Stash only
  // the counters themselves (not the rest of gcda-out) to keep it small.
  sh "find gcda-out -name '*.gcda' | wc -l"
  stash name: "gcda-${partition}", includes: 'gcda-out/**/*.gcda', allowEmpty: true
}

// Merges the coverage counters (*.gcda) the shardCount testsuite-gcc
// shards produced (ctestStashed) back onto the *.gcno tree from the
// original instrumented build (buildGccOMC), then writes the combined
// report. gcov-tool only merges two directories at a time, so shards are
// folded in pairwise. This never rebuilds anything - the coverage-report
// CMake target only invokes gcovr - so a fresh, otherwise-empty configure
// (matching -DOM_ENABLE_COVERAGE=ON) is enough to get that target back
// without a configured build tree having to be stashed/unstashed. See
// section 9 of README.cmake.md.
//
// Known gap: the *.gcno files embed the build's absolute source paths. Every
// agent checks out to ws/OpenModelica, but that is relative to each node's own
// root, so when this stage runs on a different node than the build the paths
// may not match and gcovr's HTML report may fail to annotate some source files
// with their text. The line/function/branch numbers - and the Cobertura XML -
// are unaffected; they come from the *.gcno structure and the counters alone.
void coverageReportStage(int shardCount) {
  standardSetup()
  unstash 'omc-gcc-coverage-root'
  def coverageBuildRoot = readFile('coverage-build-root.txt').trim()
  unstash 'omc-gcc-gcno'
  unstash 'omc-gcc-coverage-sources'

  def mergeDirs = []
  for (int i = 1; i <= shardCount; i++) {
    dir("shard-${i}") {
      unstash "gcda-${i}"
    }
    mergeDirs << "shard-${i}/gcda-out${coverageBuildRoot}/build_cmake"
  }

  // The compiler bakes the absolute path of the build into the *.gcno files,
  // and that is the only path under which the data is recognised afterwards:
  // gcov looks for the sources there and gcovr's --filter (absolute, built
  // from CMAKE_SOURCE_DIR) has to match it. 'ws/OpenModelica' resolves
  // against each agent's own root, so landing on another agent than the build
  // did - the normal case - leaves gcovr filtering everything out and
  // reporting 0%. Bind-mount the workspace a second time at the path the
  // build used and work through that; it is the same directory, so what is
  // written there is in the workspace as usual, for archiveArtifacts and
  // recordCoverage below.
  def extraMounts = coverageBuildRoot == env.WORKSPACE ? ''
                                                       : "-v ${env.WORKSPACE}:${coverageBuildRoot}"

  // gcov and gcov-tool have to be the ones that match the compiler the data
  // was produced with, which is this image's; the testsuite caches are of no
  // use here because this stage runs no tests.
  insideTestImage(buildDepsImage('ubuntu-24.04'), extraMounts) {
    sh """#!/bin/bash -xe
    # Fails the stage right here if the mount above did not take effect,
    # rather than further down with an empty report.
    test -e "${coverageBuildRoot}/OMCompiler/Compiler/CMakeLists.txt"
    cd "${coverageBuildRoot}"

    merged=${mergeDirs[0]}
    for src in ${mergeDirs.drop(1).join(' ')}; do
      gcov-tool merge "\$merged" "\$src" -o merged-next
      rm -rf merged-tmp
      mv merged-next merged-tmp
      merged=merged-tmp
    done
    # Overlay the merged counters onto the *.gcno tree unstashed above.
    cp -a "\$merged/." build_cmake/
    """

    // Configure only: nothing needs (re)building for the coverage-report
    // target, and the flags otherwise just have to be enough to reach it
    // (matching buildGccOMC() keeps this from silently drifting out of
    // sync with what was actually instrumented).
    sh """#!/bin/bash -xe
    cd "${coverageBuildRoot}"
    cmake -S . -B build_cmake -DCMAKE_BUILD_TYPE=Release -DOM_USE_CCACHE=OFF \\
          -DCMAKE_INSTALL_PREFIX=build -DOM_ENABLE_COVERAGE=ON
    cmake --build build_cmake --target coverage-report
    """
  }

  // The browsable HTML, kept per build.
  archiveArtifacts artifacts: 'build_cmake/coverage/**', allowEmptyArchive: false

  // Pick the build recordCoverage below compares against (Git Forensics
  // plugin). For a PR that is the build of the target branch (master) at the
  // commit the PR is based on, so the deltas show what the PR changes and not
  // what master did since. On master itself it is the previous build. Without
  // this, the Coverage plugin falls back to the previous build of the same job,
  // i.e. the PR's own previous run. Commits older than maxCommits have no build
  // left anyway (buildDiscarder keeps 14 days); rather than comparing against
  // an unrelated master build, the delta is then left out.
  discoverGitReferenceBuild(maxCommits: 500)

  // Publish to Jenkins itself (Coverage plugin), which keeps the numbers per
  // build and draws the trend. With the reference build above it also shows
  // the delta of the whole project, the coverage of the modified lines and the
  // indirect coverage changes: lines the PR did not touch whose coverage
  // changed, e.g. because tests were added or removed.
  recordCoverage(tools: [[parser: 'COBERTURA',
                          pattern: 'build_cmake/coverage/coverage.xml']],
                 id: 'omc-coverage',
                 name: 'C/C++ runtime and compiler',
                 sourceCodeRetention: 'LAST_BUILD')
}

// The 'testsuite-windows' stage (see buildOMC()'s Windows branch for
// where 'omc-windows' is stashed). Split out of sanityCheck() so a
// failure here is reported as a distinct testsuite failure rather than a
// build failure, and so this stage can grow -- more tests, more Windows
// compute -- without ever touching the build step.
void testWindowsSmoke() {
  standardSetup()
  unstash 'omc-windows'
  withEnv (["OMDEV=C:\\OMDevUCRT",
            "PATH=${env.OMDEV}\\tools\\msys\\usr\\bin;${env.OMDEV}\\tools\\msys\\ucrt64;C:\\Program Files\\TortoiseSVN\\bin;c:\\bin\\jdk\\bin;c:\\bin\\nsis\\;${env.PATH};c:\\bin\\git\\bin;"]) {
    cloneOMDev()
    installWindowsSmokeLibrary('build')
    runWindowsTestsuite('build')
  }
}

// The C omc cross-compiled to Windows (MSVC) with the Rust nightly's win64
// toolchain. A cross build cannot run bomc, so it compiles the C that
// 'noble-gcc' translated for MSVC.
void crossBuildOMCWindows() {
  Map t = nightlyTarget('win64')
  standardSetup()
  unstash 'omc-msvc-c-sources'
  sh 'mv build_cmake/OMCompiler/Compiler/msvc-c-sources omc-c-sources && rm -rf build_cmake'
  List flags = ['-DCMAKE_BUILD_TYPE=Release',
                "-DCMAKE_TOOLCHAIN_FILE=${t.toolchain}",
                "-DRUST_OMC_TARGET=${t.triple}",
                "-DOM_OMC_PREBUILT_C_SOURCES=${env.WORKSPACE}/omc-c-sources",
                '-DOM_ENABLE_GUI_CLIENTS=ON',
                '-DOM_OMC_ENABLE_CPP_RUNTIME=ON',
                '-DOM_USE_CCACHE=OFF',
                '-DCMAKE_C_COMPILER_LAUNCHER=sccache',
                '-DCMAKE_CXX_COMPILER_LAUNCHER=sccache',
                '-DOM_DOWNLOADS_DIR=/cache/thirdparty',
                "-DCMAKE_INSTALL_PREFIX=${env.WORKSPACE}/${nightlyInstallDir(t.name)}"] + t.configure + t.qt
  sh "cmake -S . -B build_cmake ${flags.join(' ')}"
  withSccache {
    sh "cmake --build build_cmake --parallel ${numPhysicalCPU()} --target install"
  }
  nightlyCheckArtifacts(t)
  testWindowsSmokeWine(nightlyInstallDir(t.name))
}

// The Windows smoke set against the MSVC omc in installDir, under wine, with
// the compilers of the Linux host (testsuite/wine). The omc and omc-diff for
// the build host are the Rust ones of 'omc-rust', which arrive in build/,
// where rtest then has to find the omc under test.
void testWindowsSmokeWine(String installDir) {
  unstash 'omc-rust'
  sh label: 'Install Modelica for the Windows smoke set',
     script: 'cd libraries && ../build/bin/omc install-windows-smoke.mos'
  sh label: 'Put the MSVC omc where rtest looks',
     script: "mv build/bin/omc-diff ${installDir}/bin/ && rm -rf build && ln -s ${installDir} build"
  sh label: 'Windows testsuite under wine',
     script: "bash testsuite/runWindowsTests.sh --wine -j${numPhysicalCPU()}"
}

void crossBuildFMU() {
  def deps = docker.image(buildDepsImage('ubuntu-24.04'))
  deps.pull()
  def dockergid = sh (script: 'stat -c %g /var/run/docker.sock', returnStdout: true).trim()
  deps.inside("-v /var/run/docker.sock:/var/run/docker.sock --group-add '${dockergid}' " +
              "--mount type=volume,source=omlibrary-cache,target=/cache/omlibrary " +
              "--mount type=volume,source=runtest-gcc-cache,target=/cache/runtest") {
    standardSetup()
    unstash 'omc-gcc'
    makeLibsAndCache()
    writeFile file: 'testsuite/special/FmuExportCrossCompile/VERSION', text: getVersion()
    sh 'make -C testsuite/special/FmuExportCrossCompile/ dockerpull'
    sh 'make -C testsuite/special/FmuExportCrossCompile/ test'
    sh 'make -C testsuite/special/FMPy/ fmpy-fmus'
    stash name: 'cross-fmu', includes: 'testsuite/special/FmuExportCrossCompile/*.fmu, testsuite/special/FMPy/Makefile'
    stash name: 'fmpy-fmu', includes: 'testsuite/special/FMPy/*.fmu'
    archiveArtifacts "testsuite/special/FmuExportCrossCompile/*.fmu"
  }
}

void buildUsersGuide() {
  standardSetup()
  unstash 'omc-gcc'
  unstash 'scripting-api'
  makeLibsAndCache()
  generateUsersGuide()
  sh "tar --transform 's/^html/OpenModelicaUsersGuide/' -cJf OpenModelicaUsersGuide-${tagName()}.html.tar.xz -C build_usersguide/build html"
  sh "mv build_usersguide/build/latex/OpenModelicaUsersGuide.pdf OpenModelicaUsersGuide-${tagName()}.pdf"
  sh "mv build_usersguide/build/epub/OpenModelicaUsersGuide.epub OpenModelicaUsersGuide-${tagName()}.epub"
  archiveArtifacts "OpenModelicaUsersGuide-${tagName()}*.*"
  stash name: 'usersguide', includes: "OpenModelicaUsersGuide-${tagName()}*.*"
}

// The User's Guide (HTML, PDF, EPUB) in build_usersguide/, generated by running
// the OpenModelica installed in build/, with the libraries installTestLibraries()
// installed and the omgendoc scripting API chapter in scripting-api/.
void generateUsersGuide() {
  // The guide links to the playground published by uploadWeb under the same name.
  withEnv(["OM_PLAYGROUND_URL=https://playground.openmodelica.org/${isPublishedBranch() ? tagName() : 'latest'}/"]) {
    sh '''
    # omc invoked while building the docs needs a writable HOME holding the
    # libraries, otherwise it tries to write to //.openmodelica and fails to
    # load Modelica (same as the compliance stage).
    export HOME=$PWD/libraries
    # The front page says when the guide was generated (docutils' date
    # directive), not the start of the year of the nightly.
    unset SOURCE_DATE_EPOCH
    test ! -d $PWD/build/lib/omlibrary
    cp -a libraries/.openmodelica/libraries $PWD/build/lib/omlibrary
    # The guide is generated by running the OpenModelica in build/, so it is
    # configured against that install tree instead of being built as part of it.
    # Everything is written below build_usersguide/, never into the checkout.
    cmake -S doc/UsersGuide -B build_usersguide -DOM_USERSGUIDE_OMHOME=$PWD/build \
          -DOM_USERSGUIDE_SCRIPTING_API=$PWD/scripting-api \
          -DOM_USERSGUIDE_PLAYGROUND=$OM_PLAYGROUND_URL
    for target in usersguide usersguide-pdf usersguide-epub; do
      if ! cmake --build build_usersguide --target $target; then
        killall omc || true
        exit 1
      fi
    done
    '''
  }
}

void testUnitC() {
  withSccache {
    sh label: 'cmake version', script: "cmake --version"
    sh label: 'Configure the C unit tests', script: "cmake -S ./ -B ./build_cmake -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOM_COMPILER_CACHE=sccache"
    sh label: 'Build the C unit tests', script: "cmake --build ./build_cmake --parallel ${numPhysicalCPU()} --target ctestsuite-depends"
    sh label: 'Run the C unit tests', script: "cmake --build ./build_cmake --parallel ${numPhysicalCPU()} --target test"
  }
  sh label: 'Check that the C unit tests wrote junit.xml', script: "test -f ./build_cmake/junit.xml"
}

// The short test suites, run back to back in one node. testUnitC() goes first
// so CMake configures a tree that only git clean has touched.
void testMisc() {
  echo "Running on: ${env.NODE_NAME}"
  standardSetup()
  testUnitC()
  unstash 'omc-clang'
  partest(1, 1, false, '-j1 -parmodexp')
  makeLibsAndCache()
  // The translator loads the compiler sources by path, Susan's *.mo included.
  withEnv(["OMCOMPILERGENERATEDSOURCES=${generatedMoDir()}"]) {
    sh label: 'Matlab translator', script: 'make -C testsuite/special/MatlabTranslator/ test'
  }
  sh label: 'Icon generator', script: 'make -C testsuite/openmodelica/icon-generator test'
}

void fmpyLinux() {
  echo "${env.NODE_NAME}"
  unstash 'cross-fmu'
  unstash 'fmpy-fmu'
  // fmpy compile joins the jobserver only with make >= 4.4 (fifo style).
  sh """
  export HOME="\$PWD"
  export CC=clang
  cd testsuite/special/FMPy/
  make -j${numPhysicalCPU()} -O test
  """
}

void uploadCompliance() {
  unstash 'compliance'
  echo "${env.NODE_NAME}"
  sshPublisher(publishers: [sshPublisherDesc(configName: 'ModelicaComplianceReports', transfers: [sshTransfer(sourceFiles: 'compliance-*html')])])
}

void uploadDoc() {
  unstash 'usersguide'
  echo "${env.NODE_NAME}"
  publishUsersGuide(tagName())
}

// OpenModelicaUsersGuide-<name>.{html.tar.xz,pdf,epub} in the workspace, and the
// HTML unpacked into <name>/.
void publishUsersGuide(String name) {
  sh "rm -rf ${name} OpenModelicaUsersGuide && tar xJf OpenModelicaUsersGuide-${name}.html.tar.xz && mv OpenModelicaUsersGuide ${name}"
  sshPublisher(publishers: [sshPublisherDesc(configName: 'OpenModelicaUsersGuide', transfers: [sshTransfer(sourceFiles: "OpenModelicaUsersGuide-${name}*,${name}/**")])])
}

// Merge the Qt pages into the main web tree (both unstash to the same path).
void uploadWeb() {
  unstash 'web-partial'
  unstash 'web-qt'
  echo "${env.NODE_NAME}"
  def webZip = "OpenModelicaCompiler-web-${tagName()}.zip"
  sh "rm -rf ${webZip} ${tagName()} README.html && cp -r install_web/share/omc/web ${tagName()} && (cd ${tagName()} && zip -r -9 ../${webZip} .)"
  def sources = "OpenModelicaCompiler-web-${tagName()}*,${tagName()}/**"
  // The root is shared by all versions, so only master writes it.
  if (env.BRANCH_NAME == 'master') {
    sh "cp OMCompiler/Compiler/OpenModelica.rs/wasm/playground/README.html README.html"
    sources = "README.html,${sources}"
  }
  sshPublisher(publishers: [sshPublisherDesc(configName: 'playground', transfers: [sshTransfer(sourceFiles: sources)])])
}

void pushToMaster() {
  standardSetup()
  githubNotify status: 'SUCCESS', description: 'The staged library changes are working', context: 'continuous-integration/jenkins/pr-merge'
  githubNotify status: 'SUCCESS', description: 'Skipping CLA checks on omlib-staging', context: 'license/CLA'
  sshagent (credentials: ['Hudson-SSH-Key']) {
    sh 'ssh-keyscan github.com >> ~/.ssh/known_hosts'
    sh 'git push git@github.com:OpenModelica/OpenModelica.git omlib-staging:master || (echo "Trying to update the repository if that is the problem" ; git pull --rebase && git push --force  git@github.com:OpenModelica/OpenModelica.git omlib-staging:omlib-staging && false)'
  }
}

return this
