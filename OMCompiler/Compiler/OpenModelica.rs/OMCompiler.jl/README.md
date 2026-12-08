# OMCompiler.jl

Experimental. Loads the Rust port of omc (`libOpenModelicaCompiler`) into Julia, runs its
frontend and reads the flat model straight from omc's values. `translate` and `simulate` lower
the flat model to the OMJLIR of [OMBackend.jl](https://github.com/OpenModelica/OMBackend.jl)
(`src/Lowering/LowerFlatModel.jl`) and run it there. OMBackend.jl is a dependency.

## Building

The library is only built by the Rust port of omc:

```sh
cmake -S . -B build_cmake -DCMAKE_BUILD_TYPE=Release -DOM_ENABLE_GUI_CLIENTS=OFF -DOM_OMC_ENABLE_RUST=ON
cmake --build build_cmake --target install --parallel <N>
```

Use the library from the install tree (`build_cmake/install_cmake`): omc locates its
builtin files relative to the library.

## Installation

Julia 1.13.

```julia
import Pkg
Pkg.develop(path = "OMCompiler/Compiler/OpenModelica.rs/OMCompiler.jl")
```

`import OMCompiler` loads OMBackend and its dependencies (ModelingToolkit, OrdinaryDiffEq). The first
load after installing precompiles about 150 packages (about 3.5 minutes). OMBackend 2.2 is needed:
`translate` calls its `translate(lower, name; scalarize)`.

## Use

```julia
import OMCompiler, OMBackend
OMCompiler.init(omhome = "build_cmake/install_cmake")   # or ENV["OPENMODELICAHOME"]
fm = OMCompiler.instantiate("Modelica.Mechanics.Rotational.Examples.First"; libraries = ["Modelica 4.1.0"])
sol = OMCompiler.simulate(fm; tspan = (0.0, 1.0))
OMBackend.variableValues(sol, "inertia3.w")
```

`instantiate(model; file, string, libraries)` returns a `FlatModel`; the REPL shows omc's flat
Modelica. A model omc cannot instantiate raises a `ModelicaError` with omc's messages.
`OMCompiler.translate(fm)` only translates; the model is then simulated by name with
`OMBackend.simulate`. `tunableParameters` (in `translate` and `simulate`) keeps parameters
tunable in the scalar code, as in `OM.translate`: a simulation of the same build sets them.
`simulate(fm; parameters)` sets parameters: the array code sets every parameter as it is; where the
model has the scalar code, it is translated with their names tunable.

```julia
OMCompiler.translate(fm; tunableParameters = ["spring.c"])
OMBackend.simulate(fm.name; tspan = (0.0, 1.0), parameters = Dict(:spring_c => 2e4))
```

`translate` and `simulate` take `scalarize`, as in OM.jl. `false` (the default): OMBackend's array
code where it takes the model, else its scalar code; `OMBackend.scalarizedFallbackReason(fm.name)`
gives the reason. `true`: the scalar code, of a model omc scalarized. A model translated with
`tunableParameters` gets the scalar code.

`instantiate` takes `scalarize` too, as `OMFrontend.instantiate`. `true` (the default): omc
scalarizes the arrays, `Real x[1000]` is 1000 variables. `false`: omc keeps them, `x` is one
variable, and in the array code one array:

```julia
fm = OMCompiler.instantiate("Chain"; file = "Chain.mo", scalarize = false)
sol = OMCompiler.simulate(fm)
```

`OMBackend.exportModel` writes a translated model as a Julia file, or, from the array code, as the
package of an executable:

```julia
OMCompiler.translate(fm)
OMBackend.exportModel("First.jl", fm.name)
OMBackend.exportModel("FirstExecutable", fm.name, OMBackend.Executable())
```

The flat model is a `Node`, a handle to omc's own value, read field by field:

```julia
fm.model.variables[1].name           # an NFComponentRef node
OMCompiler.apply("ComponentRef.toString", fm.model.variables[1].name)
```

## Tests

`Pkg.test("OMCompiler")` with `OPENMODELICAHOME` set to an install tree of the Rust port. Without
it the suite warns and reports one skipped test; with `CI=true` it fails.

## Limits

The lowering (`src/Lowering/LowerFlatModel.jl`) is OMBackend's omc lowering of 1.1.0, with the
`zeroDerivative` inputs of function derivatives added. Not ported from OMBackend's OMFrontend lowering
(2.0.1, 2.0.2):

- inverse annotations (`inverse(u = f_inv(y, ...))`): the lowered functions have none, so OMBackend
  does not solve an equation by a function's inverse;
- parameter equations in the equation section (a record parameter bound by an external function,
  `fixed = false`): OMBackend's OMFrontend lowering moves them to the initial equations, this one does not.

A for-equation in a when-equation and `y[:]` targets need no port: omc's frontend hands the lowering a
form it handles (one small model each simulates correctly). Larger models with these shapes
(Buildings) are untested. Tested with OMBackend 2.2.0: the 8 models `test/runtests.jl` simulates and
12 MSL 4.1.0 examples (Rotational.Examples.First, CoupledClutches, Filter, ...).

By default omc scalarizes the model: the array code is then made from scalar equations, in which
OMBackend rolls repeated components into arrays. With the arrays kept (`instantiate`'s
`scalarize = false`: omc's `-d=-nfScalarize,vectorizeBindings`, the flags of its new backend) the
12 MSL examples validate too, all on the array code. A model with the arrays kept that no route of
OMBackend takes is an error that names OMBackend's reasons; instantiated with omc scalarizing
(`instantiate`'s default) such a model translates. The scalar code alone of a model with the arrays
kept (`translate(fm; scalarize = true)`) is an `ArgumentError`. An array variable whose elements
have different `stateSelect` literals loses them with the arrays kept (a warning): OMBackend's
model has one per variable.
omc prints no flat Modelica of a model with the arrays kept that has an array variable with a
`stateSelect` (an internal error of `instantiateModel`); `translate` is not affected.

`translate` calls OMBackend's public functions only; the lowering builds OMBackend's OMJLIR, which
is not public (`[compat]` names one minor version). An exported executable package has not been
built with juliac here.
