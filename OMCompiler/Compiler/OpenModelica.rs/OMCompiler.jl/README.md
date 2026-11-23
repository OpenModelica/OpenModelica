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
# Temporary: OMBackend is not in the General registry yet; it is in the OpenModelica registry.
Pkg.Registry.add(Pkg.RegistrySpec(url = "https://github.com/OpenModelica/OpenModelicaRegistry.git"))
Pkg.develop(path = "OMCompiler/Compiler/OpenModelica.rs/OMCompiler.jl")
```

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
tunable, as in `OM.translate`: a simulation of the same build sets them.

```julia
OMCompiler.translate(fm; tunableParameters = ["spring.c"])
OMBackend.simulate(fm.name; tspan = (0.0, 1.0), parameters = Dict(:spring_c => 2e4))
```

The flat model is a `Node`, a handle to omc's own value, read field by field:

```julia
fm.model.variables[1].name           # an NFComponentRef node
OMCompiler.apply("ComponentRef.toString", fm.model.variables[1].name)
```

## Tests

`Pkg.test("OMCompiler")` with `OPENMODELICAHOME` set to an install tree of the Rust port (and,
for now, the OpenModelica registry added as above).
