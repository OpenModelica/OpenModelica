def common
pipeline {
  agent none
  options {
    skipDefaultCheckout()
    newContainerPerStage()
    buildDiscarder(logRotator(numToKeepStr: "100", artifactNumToKeepStr: "2"))
  }
  environment {
    LC_ALL = 'C.UTF-8'
  }
  // stages are ordered according to execution time; highest time first
  // nodes are selected based on a priority (in Jenkins config)
  stages {
    stage('Environment') {
      agent {
        node {
          label 'linux'
          customWorkspace 'ws/OpenModelica'
        }
      }
      options {
        retry(count: 2, conditions: [nonresumable()])
      }
      steps {
        script {
          if (changeRequest()) {
            def buildNumber = env.BUILD_NUMBER as int
            if (buildNumber > 1) milestone(buildNumber - 1)
            milestone(buildNumber)
          }
          // common.checkoutSCM(), which is not loaded yet
          echo "Checking out on ${env.NODE_NAME} in ${env.WORKSPACE}"
          int attempt = 0
          retry(2) {
            if (attempt++ > 0) {
              sh script: 'git submodule absorbgitdirs && git submodule deinit --all -f', returnStatus: true
            }
            checkout(scm).each { k, v -> env.setProperty(k, v) }
          }
          writeFile file: "${env.WORKSPACE}@tmp/common.groovy", text: readTrusted('.CI/common.groovy')
          common = load("${env.WORKSPACE}@tmp/common.groovy")
        }
      }
    }
    stage('cpp-test') {
      agent {
        node {
          label 'linux'
          customWorkspace 'ws/OpenModelica'
        }
      }
      environment {
        RUNTESTDB = "/cache/runtest/"
        LIBRARIES = "/cache/omlibrary"
      }
      options {
        retry(count: 2, conditions: [nonresumable()])
      }
      steps {
        script { common.checkoutSCM() }
        script {
          common.insideTestImage(common.buildDepsImage('ubuntu-26.04-rust'),
                                 "--mount type=volume,source=runtest-cpp-test-cache,target=/cache/runtest " +
                                 "--mount type=volume,source=omlibrary-cache,target=/cache/omlibrary " +
                                 "--mount type=volume,source=rust-cargo-registry,target=/opt/rust/cargo/registry " +
                                 "--mount type=volume,source=om-thirdparty-downloads,target=/cache/thirdparty") {
            common.buildRustOMCForTests()
            common.makeLibsAndCache()
            common.partest(1, 1, true, '-cppruntime')
          }
        }
      }
    }
  }
}
