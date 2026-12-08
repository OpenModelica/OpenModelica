#= /*
* This file is part of OpenModelica.
*
* Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
* c/o Linköpings universitet, Department of Computer and Information Science,
* SE-58183 Linköping, Sweden.
*
* All rights reserved.
*
* THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
* THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
* ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
* RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
* VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
*
* The OpenModelica software and the OSMC (Open Source Modelica Consortium)
* Public License (OSMC-PL) are obtained from OSMC, either from the above
* address, from the URLs:
* http://www.openmodelica.org or
* https://github.com/OpenModelica/ or
* http://www.ida.liu.se/projects/OpenModelica,
* and in the OpenModelica distribution.
*
* GNU AGPL version 3 is obtained from:
* https://www.gnu.org/licenses/licenses.html#GPL
*
* This program is distributed WITHOUT ANY WARRANTY; without
* even the implied warranty of MERCHANTABILITY or FITNESS
* FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
* IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
*
* See the full OSMC Public License conditions for more details.
*
*/ =#

"""
    ModelicaError

omc's messages for a model it could not load or instantiate (`getErrorString()`), one per message.
"""
struct ModelicaError <: Exception
  messages::Vector{String}
end

function Base.showerror(io::IO, e::ModelicaError)
  print(io, "ModelicaError: ", join(e.messages, "\n"))
  return nothing
end

"""
    FlatModel

A class instantiated by omc's frontend (`instantiate`): `name` (the class), `model` (the `NFFlatModel` node),
`functions` (the `NFFunction` nodes of the functions it calls) and `scalarized` (whether omc scalarized its arrays,
`instantiate`'s `scalarize`). The REPL and `print` show omc's flat Modelica.
"""
struct FlatModel
  name::String
  model::Node
  functions::Vector{Node}
  scalarized::Bool
end

"The text of an omc string literal (`\"...\"` with `\\\"` escapes) as evaluate returns it."
function unquote(reply::AbstractString)::String
  local s::String = String(strip(reply))
  return length(s) >= 2 && startswith(s, '"') && endswith(s, '"') ? unescape_string(s[2:end - 1]) : s
end

"omc's pending messages (`getErrorString()`), one per line, empty lines dropped."
function errorMessages()::Vector{String}
  return String[String(strip(l)) for l in split(unquote(evaluate("getErrorString()")), '\n') if !isempty(strip(l))]
end

"A Modelica text or a path as an omc string literal."
quoted(s::AbstractString)::String = string('"', replace(s, "\\" => "\\\\", "\"" => "\\\""), '"')

"Evaluate `command`, which returns `true` on success; a `ModelicaError` with omc's messages otherwise."
function evaluateOrThrow(command::String, what::String)::Nothing
  strip(evaluate(command)) == "true" && return nothing
  local messages::Vector{String} = errorMessages()
  throw(ModelicaError(isempty(messages) ? ["could not load $what"] : messages))
end

"Load a library: a `.mo` file, a package directory, or `Name` / `Name version` (`loadModel`)."
function loadLibrary(library::String)::Nothing
  if isdir(library)
    evaluateOrThrow("loadFile(" * quoted(joinpath(library, "package.mo")) * ")", library)
  elseif endswith(library, ".mo")
    evaluateOrThrow("loadFile(" * quoted(library) * ")", library)
  else
    local parts::Vector{String} = String.(split(library))
    (length(parts) in (1, 2) && occursin(r"^[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*$", parts[1])) ||
      throw(ArgumentError("not a library name, `Name` or `Name version`, a .mo file or a directory: $library"))
    local versions::String = length(parts) == 2 ? ", {" * quoted(parts[2]) * "}" : ""
    evaluateOrThrow("loadModel(" * parts[1] * versions * ")", library)
  end
  return nothing
end

"The top-level classes of omc's reply to `parseString`/`parseFile` (`{A, B}`)."
function classNames(reply::String)::Vector{String}
  local s::String = String(strip(reply))
  (startswith(s, '{') && endswith(s, '}')) || return String[]
  return String[String(strip(n)) for n in split(s[2:end - 1], ',') if !isempty(strip(n))]
end

"The single top-level class of `file` or `string`; an `ArgumentError` for none or several."
function onlyClass(file::String, string::String)::String
  local names::Vector{String} = classNames(isempty(string) ? evaluate("parseFile(" * quoted(file) * ")") :
                                           evaluate("parseString(" * quoted(string) * ")"))
  length(names) == 1 || throw(ArgumentError("name the class to instantiate: found $(length(names)) top-level classes"))
  return names[1]
end

"Whether omc's debug flag `flag` is set in `options` (`getCommandLineOptions()`: the flags that differ from their defaults)."
function debugFlag(options::String, flag::String, default::Bool)::Bool
  occursin(Regex("\\bno" * flag * "\\b"), options) && return false
  return occursin(Regex("\\b" * flag * "\\b"), options) || default
end

"""
    withArraysKept(f)

`f()` with omc's arrays kept: its debug flags `nfScalarize` off and `vectorizeBindings` on, the two omc's new
backend sets (NFInst.mo, `resetGlobalFlags`). With `vectorizeBindings` a binding of a component array's element is
given for the array (`each R = R` over two components: `{R, R}`). An instantiation without `nfScalarize` also switches
`nfExpandOperations` and `nfExpandFuncArgs` off and leaves them off: the four flags are set back to what they were.
"""
function withArraysKept(f::Function)
  local options::String = evaluate("getCommandLineOptions()")
  local restore::String = join((string(debugFlag(options, flag, default) ? "" : "-", flag)
                                for (flag, default) in (("nfScalarize", true), ("vectorizeBindings", false),
                                                        ("nfExpandOperations", true), ("nfExpandFuncArgs", false))), ",")
  evaluate("setCommandLineOptions(\"-d=-nfScalarize,vectorizeBindings\")")
  try
    return f()
  finally
    evaluate("setCommandLineOptions(\"-d=" * restore * "\")")
  end
end

"""
    instantiate(model = ""; file = "", string = "", libraries = String[], scalarize = true) -> FlatModel

Instantiate the Modelica class `model` with omc's frontend. The class is in `file` (a `.mo` file), in `string`
(Modelica text), or with neither in a library already loaded. `model` can be left out when the file or string has one
top-level class. `libraries`: each a `.mo` file, a package directory, or `"Modelica"` / `"Modelica 4.1.0"` (omc's
`loadModel`). Calls `init()` first if omc is not loaded. A model omc cannot instantiate raises a `ModelicaError` with
omc's messages.

`scalarize = true` (as `OMFrontend.instantiate`'s): omc scalarizes the arrays, `Real x[3]` is three variables.
`false`: omc keeps them (its debug flags `nfScalarize` off and `vectorizeBindings` on for this instantiation, as
for omc's new backend), `x` is one variable and `der(x) = -k .* x` one equation; `translate` then gives OMBackend's
array code with `x` as an array.
"""
function instantiate(model::String = ""; file::String = "", string::String = "",
                     libraries::Vector{String} = String[], scalarize::Bool = true)::FlatModel
  isempty(file) || isempty(string) || throw(ArgumentError("pass `file` or `string`, not both"))
  isempty(file) || isfile(file) || throw(ArgumentError("no such file: $file"))
  isempty(FPTR) && init()
  errorMessages()
  for library::String in libraries
    loadLibrary(library)
  end
  isempty(file) || evaluateOrThrow("loadFile(" * quoted(file) * ")", file)
  isempty(string) || evaluateOrThrow("loadString(" * quoted(string) * ")", "the string")
  local name::String = isempty(model) ? onlyClass(file, string) : model
  local fns::Ref{Ptr{Cvoid}} = Ref{Ptr{Cvoid}}(C_NULL)
  local call::Function = () -> ccall(fp(:omjl_instantiate), Ptr{Cvoid}, (Cstring, Ref{Ptr{Cvoid}}), name, fns)
  local p::Ptr{Cvoid} = scalarize ? call() : withArraysKept(call)
  if p == C_NULL
    local messages::Vector{String} = errorMessages()
    local last::String = lasterror()
    isempty(last) || pushfirst!(messages, last)
    throw(ModelicaError(isempty(messages) ? ["could not instantiate $name"] : messages))
  end
  local flat::Node = convertvalue(p)
  local functions::Vector{Node} = Node[f for f in something(convertvalue(fns[]), Node[])]
  #= omc's name of the class, the name translate gives the model (LowerFlatModel), not the text passed. =#
  return FlatModel(apply("Path.toString", flat.name), flat, functions, scalarize)
end

"""
    flatModelica(fm::FlatModel) -> String

omc's flat Modelica of `fm` (`instantiateModel`; omc instantiates the class again, its arrays scalarized or kept as
`fm`'s). A `ModelicaError` with omc's messages where omc prints none: with the arrays kept, `instantiateModel` fails
on an array variable with a `stateSelect` (an internal error of omc's `NFConvertDAE.getStateSelectName`).
"""
function flatModelica(fm::FlatModel)::String
  errorMessages()
  local call::Function = () -> evaluate("instantiateModel(" * fm.name * ")")
  local text::String = unquote(fm.scalarized ? call() : withArraysKept(call))
  isempty(strip(text)) || return text
  local messages::Vector{String} = errorMessages()
  throw(ModelicaError(isempty(messages) ? ["omc printed no flat Modelica of $(fm.name)"] : messages))
end

Base.print(io::IO, fm::FlatModel) = print(io, flatModelica(fm))

function Base.show(io::IO, fm::FlatModel)
  print(io, "OMCompiler.FlatModel(\"", fm.name, "\")")
  return nothing
end

"The flat Modelica; where omc prints none, the short form and omc's messages (a REPL display does not throw)."
function Base.show(io::IO, mime::MIME"text/plain", fm::FlatModel)
  local text::String = try
    flatModelica(fm)
  catch e
    e isa ModelicaError || rethrow()
    string(sprint(show, fm), ": omc prints no flat Modelica of it (", join(e.messages, "; "), ")")
  end
  print(io, text)
  return nothing
end

"""
    translate(fm::FlatModel; scalarize = false, tunableParameters = String[], kwargs...)

Lower `fm` to OMBackend's OMJLIR (`LowerFlatModel`) and translate it in OMBackend; `kwargs` are
`OMBackend.translate`'s (`mode`, `observedFilter`, ...). The model is then simulated by name
(`OMBackend.simulate(fm.name; tspan)`, or `simulate(fm; tspan)`).

`scalarize = false` (the default, as OM.jl's): OMBackend's array code where it takes the model (index reduction in
array form, which rolls repeated components into arrays; `OMBackend.exportModel`'s `Executable` needs this code),
else the scalar code. `OMBackend.scalarizedFallbackReason(fm.name)` gives the reason for the scalar code.
`scalarize = true`: the scalar code.

A model instantiated with its arrays kept (`instantiate`'s `scalarize = false`) has them as arrays in the array
code. For its scalar code OMBackend scalarizes them; an error with OMBackend's reasons where it cannot: instantiate
such a model with `scalarize = true`.

`tunableParameters`: Modelica names of parameters kept as parameters of the compiled model (as `OM.translate`), so a
simulation sets them without a new translation: `OMBackend.simulate(fm.name; parameters = Dict(:k => 2.0))`. The
array code has no tunable parameters: such a model gets the scalar code.
"""
function translate(fm::FlatModel; scalarize::Bool = false, tunableParameters::Vector{String} = String[], kwargs...)
  isempty(tunableParameters) && return _translate(fm, scalarize; kwargs...)
  #= OMBackend's passes read the tunable set too (parameterElimination keeps them): the whole translation in
     its scope. =#
  return OMBackend.withTunableParameters(tunableParameters) do
    _translate(fm, scalarize; kwargs...)
  end
end

"`translate` in the scope of its tunable parameters: the array code unless `scalarize`, else the scalar code."
function _translate(fm::FlatModel, scalarize::Bool; kwargs...)
  delete!(OMBackend.ARRAY_PATH_REASONS, OMBackend.canonicalName(fm.name))
  local result::Union{Nothing, Tuple{String, Expr}} =
    scalarize ? nothing : _translateArrayCode(fm; observedFilter = get(kwargs, :observedFilter, nothing))
  result === nothing || return result
  fm.scalarized || return _translateScalarizedByBackend(fm; kwargs...)
  local ir::OMBackend.OMJLIR.Model = OMBackend.Passes.runPasses!(LowerFlatModel.lowerFlatModel(fm.model, fm.functions))
  return OMBackend.translate(ir; kwargs...)
end

"""
The scalar code of `fm`, instantiated with its arrays kept: scalarized by OMBackend and through its passes
(`OMBackend.backendScalarizedModel`, internal: the third route of its OMFrontend extension), then translated. An
error with OMBackend's reasons where that does not take the model.
"""
function _translateScalarizedByBackend(fm::FlatModel; kwargs...)
  local name::String = OMBackend.canonicalName(fm.name)
  local model::Union{Nothing, OMBackend.OMJLIR.Model} = OMBackend.backendScalarizedModel(name) do
    LowerFlatModel.lowerFlatModel(fm.model, fm.functions)
  end
  local failure::String = "no route takes it"
  if model !== nothing
    try
      local result = OMBackend.translate(model; kwargs...)
      #= translate builds the model, or leaves it to simulate; a build that failed is found here, as in OMBackend's
         OMFrontend extension (`_translateKept`), not as an error of the simulation =#
      (haskey(OMBackend.IMTKGen.BUILT, name) || name in OMBackend.IMTKGen.BUILT_AT_SIMULATE) && return result
      failure = "the model scalarized by OMBackend does not build"
    catch err
      err isa InterruptException && rethrow()
      failure = "the model scalarized by OMBackend does not translate: " * first(sprint(showerror, err), 200)
    end
    OMBackend.forgetModel(name)
  end
  error("OMBackend cannot translate $(fm.name) with its arrays kept ($(OMBackend.scalarizedFallbackReason(name)); " *
        "$failure). Instantiate it with scalarize = true.")
end

"""
OMBackend's array code of `fm`: its index reduced in array form (`OMBackend.reducedArrayModel`), then the array code
generated (`OMBackend.generateReducedArrayPreserveDETargetCode`). `nothing` where either declines the model; OMBackend
logs and records the reason (`OMBackend.scalarizedFallbackReason`). The first two routes of OMBackend's OMFrontend
extension (`_translateArraysKept`). The functions are OMBackend's internals, the same in 2.0.2 and 2.1.0.
"""
function _translateArrayCode(fm::FlatModel;
                             observedFilter::Union{Nothing, Vector{String}, Vector{Regex}})::Union{Nothing, Tuple{String, Expr}}
  local name::String = OMBackend.canonicalName(fm.name)
  delete!(OMBackend.ARRAY_PRESERVE_DE_MODELS, name)
  #= lowered inside the step, so that what the lowering does not take declines the array code =#
  local reduced::Union{Nothing, OMBackend.OMJLIR.Model} = OMBackend.reducedArrayModel(name) do
    LowerFlatModel.lowerFlatModel(fm.model, fm.functions)
  end
  reduced === nothing && return nothing
  return OMBackend.generateReducedArrayPreserveDETargetCode(name, reduced; observedFilter)
end

"""
    simulate(fm::FlatModel; tspan = (0.0, 1.0), tunableParameters = String[], kwargs...)

Translate `fm` (`translate`, with `tunableParameters`) and simulate it with `OMBackend.simulate`. `kwargs` go to
the function they belong to: `scalarize` to `translate`; `warnMissingStartValues`, `eliminateNonDynamic`,
`observedFilter` and `checkSimCode` to `OMBackend.translate`; `mode` to both; the rest (`reltol`, `solver`,
`parameters`, ...) to `OMBackend.simulate`. The names in `parameters` are compiled tunable too.
Returns OMBackend's solution: `OMBackend.variableValues(sol, "x")`.
"""
function simulate(fm::FlatModel; tspan::Tuple{<:Real, <:Real} = (0.0, 1.0),
                  tunableParameters::Vector{String} = String[], kwargs...)
  local translateOnly::NTuple{5, Symbol} =
    (:scalarize, :warnMissingStartValues, :eliminateNonDynamic, :observedFilter, :checkSimCode)
  local translateKwargs = (; (k => v for (k, v) in kwargs if k === :mode || k in translateOnly)...)
  local simulateKwargs = (; (k => v for (k, v) in kwargs if !(k in translateOnly))...)
  #= OMBackend.simulate sets only parameters compiled tunable: those of `parameters` are. =#
  local tunable::Vector{String} = haskey(kwargs, :parameters) ?
    unique!(vcat(tunableParameters, String[string(k) for k in keys(kwargs[:parameters])])) : tunableParameters
  translate(fm; tunableParameters = tunable, translateKwargs...)
  return OMBackend.simulate(fm.name; tspan = (Float64(tspan[1]), Float64(tspan[2])), simulateKwargs...)
end
