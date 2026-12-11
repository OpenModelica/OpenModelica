# How to contribute to the OpenModelica Compiler

Note that your contributions are assumed to follow the [contributor license agreement](https://openmodelica.org/osmc-pl/osmc-pl-1.8.txt) (which means the [Open Source Modelica Consortium](https://openmodelica.org) holds the copyright).

## Working with the repository

OpenModelica.git is a superproject with several submodules. Clone it with:

```bash
git clone --recurse-submodules https://github.com/OpenModelica/OpenModelica.git
cd OpenModelica
```

To push your changes, fork OpenModelica on GitHub and add your fork as a remote:

```bash
git remote add fork git@github.com:<MyGitHubUserName>/OpenModelica.git
git push fork <my-branch>
```

If you change a submodule, e.g. OMSimulator, fork that repository as well and add the
remote inside the submodule directory.

If you are a developer and want to update your local git repository to the latest
developments use:

```bash
# After cloning
cd OpenModelica
git checkout master
git pull
git submodule update --force --init --recursive
```

To checkout a specific version of OpenModelica, say tag `v1.27.1` do:

```bash
git clone --recurse-submodules https://github.com/OpenModelica/OpenModelica.git
cd OpenModelica
git checkout v1.27.1
git submodule update --force --init --recursive
```

If you have issues building you can try to clean and reset the repository using:

```bash
git clean -fdx
git submodule foreach --recursive git clean -fdx
git reset --hard
git submodule foreach --recursive git reset --hard
git submodule update --init --recursive
```

To check your working copy status and the hashes of the submodules, use:

```bash
git status
git submodule status --recursive
```

## Pull requests

Contributions are primarily in the form of pull requests (PRs).
To learn more about [collaboration, see the GitHub documentation on pull requests](https://docs.github.com/en/pull-requests).
Fork the OpenModelica repositories into your user account, create a
topic branch (not master) which you make your changes in and push to
your own fork. The reason for the topic branch is to isolate your changes.
If you want to fix two different things, create two different branches
to make the changes easier to review.

Rebase your commits on top of master as often as possible. Do not introduce
merge commits in your pull requests unless necessary. There are many
alternatives available, but fetch and rebase works well on a topic branch.

```bash
git pull --rebase
git pull && git rebase
git fetch origin && git rebase origin/master
```

Commits that are pushed to this repository should pass the [test suite](testsuite/),
and our CI server [@OpenModelica-Jenkins](https://test.openmodelica.org/jenkins/) makes sure this is true.

Pull requests are automatically checked:

* against the testsuite by Jenkins CI
* for contribution agreement signature

When creating the PR, if needed, add labels: "CI/Build MSYS2-UCRT64" or "CI/Build OSX" to test the build on Windows and macOS.
One of our developers will review and merge the PR.

All commits should adhere to the following simple guidelines (the Jenkins job checks some of these restrictions, and will not pass your submission):

* Use `UTF-8` as file encoding.
* No trailing whitespace in text-files.
* No binary files added (object files, etc). Images are fine for icons in the graphical clients. Note that images should use vector graphics (SVG) as far as it is possible to do so.
* No automatically generated code or build artifacts added. This includes documentation such as Doxygen.
* No adding+deleting the same file or line (debug lines/etc). Do an interactive rebase to squash the commits into one.
* If you have many added+deleted files/etc - squash all commits into a single commit instead.
* For the test suite: Any added or modified reference file needs to use [filterSimulationResults](https://openmodelica.org/doc/OpenModelicaUsersGuide/latest/scripting_api.html#filtersimulationresults) to create a file with a minimal number of trajectories and output points in order to reduce the file size. It is often possible to reduce a file from 20MB to 10kB without significant losses.
* Use short lines in commit messages in order for github and git tools to display properly in terminal / web GUI.

## Git hooks

`common/` ships two hooks that check the last two guidelines above for you. The
removed `configure` script used to install them; install them by hand with:

```bash
cd OpenModelica
ln -s "$PWD/common/pre-commit.sh" "$(git rev-parse --git-dir)/hooks/pre-commit"
ln -s "$PWD/common/commit-msg.sh" "$(git rev-parse --git-dir)/hooks/commit-msg"
```

`pre-commit.sh` strips trailing whitespace from the lines you are committing, and
`commit-msg.sh` enforces the 50/72 commit-message layout. Bypass either with
`git commit --no-verify`.

`pre-commit.sh` also formats the Rust and TOML files of the Rust omc
(`OMCompiler/Compiler/OpenModelica.rs` and `OMCompiler/SimulationRuntime/rust`)
that you are committing, with rustfmt and taplo. Other files are not touched,
and without the two tools the hook only prints a warning. A GitHub workflow
checks the same files in every pull request. The rules, the reasons for them and
the tool setup are in the
[Rust omc README](OMCompiler/Compiler/OpenModelica.rs/README.md#formatting-and-style).

## Working with the OpenModelica/OMCompiler/3rdParty submodule

If you need to make changes to OMCompiler-3rdParty the procedure is as follows:

* push to a branch in OMCompiler-3rdParty (ask us for access via OpenModelica mailing list)
* make a PR to OpenModelica glue project with OpenModelica/OMCompiler/3rdParty submodule pointing at your commit from the pushed branch in OMCompiler-3rdParty

After Jenkins checks that all is OK a developer will:

* **reset** (or restart, or **merge**, if there were other commits added to OMCompiler-3rdParty since you started) the OMCompiler-3rdParty master branch so the new HEAD contains the HEAD commit of the branch
* merge the PR in the OpenModelica glue project
* delete the branch in the OMCompiler-3rdParty
