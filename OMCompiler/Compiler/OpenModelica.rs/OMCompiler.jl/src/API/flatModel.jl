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

"omc's debug flags that say how its frontend hands arrays over, or that an instantiation changes, with their defaults (Flags.mo)."
const ARRAY_FLAGS = (("nfScalarize", true), ("vectorizeBindings", false), ("nfExpandOperations", true),
                     ("nfExpandFuncArgs", false))

"Set omc's debug flags `flags` (`a,-b`); an error with omc's messages where omc does not take them."
function setDebugFlags(flags::String)::Nothing
  strip(evaluate("setCommandLineOptions(\"-d=" * flags * "\")")) == "true" && return nothing
  error("omc did not take the debug flags $flags: " * join(errorMessages(), "; "))
end

"""
    withArrays(f, scalarized)

`f()` (an instantiation with the loading before it) with omc's frontend scalarizing the arrays (`scalarized`) or
keeping them, whatever its flags are; they are set back afterwards. Scalarized: the debug flag `nfScalarize` on (omc's default: nothing is changed then). Kept:
`nfScalarize` off and `vectorizeBindings` on, the two omc's new backend sets (NFInst.mo, `resetGlobalFlags`); with
`vectorizeBindings` a binding of a component array's element is given for the array (`each R = R` over two
components: `{R, R}`). An instantiation without `nfScalarize` also switches `nfExpandOperations` and
`nfExpandFuncArgs` off and leaves them off: the four flags are set back to what they were.
"""
function withArrays(f::Function, scalarized::Bool)
  local options::String = evaluate("getCommandLineOptions()")
  local before::Vector{Tuple{String, Bool}} =
    Tuple{String, Bool}[(flag, debugFlag(options, flag, default)) for (flag, default) in ARRAY_FLAGS]
  (scalarized && before[1][2]) && return f()
  setDebugFlags(scalarized ? "nfScalarize" : "-nfScalarize,vectorizeBindings")
  try
    return f()
  finally
    evaluate("setCommandLineOptions(\"-d=" * join((string(on ? "" : "-", flag) for (flag, on) in before), ",") * "\")")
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
`false`: omc keeps them (its debug flags `nfScalarize` off and `vectorizeBindings` on, as for omc's new backend),
`x` is one variable and `der(x) = -k .* x` one equation; `translate` then gives OMBackend's array code with `x` as an
array. Either way whatever these flags of omc are set to: they are set for this instantiation and set back
(`withArrays`).
"""
function instantiate(model::String = ""; file::String = "", string::String = "",
                     libraries::Vector{String} = String[], scalarize::Bool = true)::FlatModel
  isempty(file) || isempty(string) || throw(ArgumentError("pass `file` or `string`, not both"))
  isempty(file) || isfile(file) || throw(ArgumentError("no such file: $file"))
  isempty(FPTR) && init()
  #= the loading too: with its scalarization off omc changes its flags at a loadString as at an instantiation =#
  return withArrays(scalarize) do
    errorMessages()
    for library::String in libraries
      loadLibrary(library)
    end
    isempty(file) || evaluateOrThrow("loadFile(" * quoted(file) * ")", file)
    isempty(string) || evaluateOrThrow("loadString(" * quoted(string) * ")", "the string")
    local name::String = isempty(model) ? onlyClass(file, string) : model
    local fns::Ref{Ptr{Cvoid}} = Ref{Ptr{Cvoid}}(C_NULL)
    local p::Ptr{Cvoid} = ccall(fp(:omjl_instantiate), Ptr{Cvoid}, (Cstring, Ref{Ptr{Cvoid}}), name, fns)
    if p == C_NULL
      local messages::Vector{String} = errorMessages()
      local last::String = lasterror()
      isempty(last) || pushfirst!(messages, last)
      throw(ModelicaError(isempty(messages) ? ["could not instantiate $name"] : messages))
    end
    local flat::Node = convertvalue(p)
    local functions::Vector{Node} = Node[f for f in something(convertvalue(fns[]), Node[])]
    #= omc's name of the class, the name translate gives the model (LowerFlatModel), not the text passed. =#
    FlatModel(apply("Path.toString", flat.name), flat, functions, scalarize)
  end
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
  local text::String = unquote(withArrays(call, fm.scalarized))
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

Lower `fm` to OMBackend's OMJLIR (`LowerFlatModel`) and translate it with `OMBackend.translate(lower, name)`;
`kwargs` are that function's (`mode`, `observedFilter`, ...). The model is then simulated by name
(`OMBackend.simulate(fm.name; tspan)`, or `simulate(fm; tspan)`).

`scalarize = false` (the default, as OM.jl's): OMBackend's routes with the arrays kept. Its array code where it
takes the model (index reduction in array form, which rolls repeated components into arrays;
`OMBackend.exportModel`'s `Executable` needs this code), else its scalar code.
`OMBackend.scalarizedFallbackReason(fm.name)` gives the reason for the scalar code.
`scalarize = true`: the scalar code, of a model omc scalarized (`instantiate`'s default).

A model instantiated with its arrays kept (`instantiate`'s `scalarize = false`) has them as arrays in the array
code. Where no route of OMBackend takes it, an error with OMBackend's reasons; its scalar code alone
(`scalarize = true`) is an `ArgumentError`: instantiate such a model with `scalarize = true`.

`tunableParameters`: Modelica names of parameters kept as parameters of the compiled scalar code (as
`OM.translate`), so a simulation sets them without a new translation:
`OMBackend.simulate(fm.name; parameters = Dict(:k => 2.0))`. A model translated with them gets the scalar code.
The array code needs none: a simulation sets every parameter it has (`OMBackend.isTunable`).
"""
function translate(fm::FlatModel; scalarize::Bool = false, tunableParameters::Vector{String} = String[], kwargs...)
  (scalarize && !fm.scalarized) &&
    throw(ArgumentError("$(fm.name) is instantiated with its arrays kept: for the scalar code alone instantiate it " *
                        "with scalarize = true"))
  isempty(tunableParameters) && return _translate(fm, scalarize; kwargs...)
  #= OMBackend's passes read the tunable set too (parameterElimination keeps them): the whole translation in
     its scope. =#
  return OMBackend.withTunableParameters(tunableParameters) do
    _translate(fm, scalarize; kwargs...)
  end
end

"""
`translate` in the scope of its tunable parameters. OMBackend's routes with the arrays kept unless `scalarize`: the
array code, else the scalar code of the model scalarized by OMBackend. Where none takes a model omc scalarized, and
with `scalarize`, the scalar route.
"""
function _translate(fm::FlatModel, scalarize::Bool; kwargs...)
  #= OMBackend lowers once for each route that reads the model as lowered =#
  local lower::Function = () -> LowerFlatModel.lowerFlatModel(fm.model, fm.functions)
  if !scalarize
    local result::Union{Nothing, Tuple{String, Expr}} = OMBackend.translate(lower, fm.name; scalarize = false, kwargs...)
    result === nothing || return result
    fm.scalarized ||
      error("OMBackend cannot translate $(fm.name) with its arrays kept " *
            "($(OMBackend.scalarizedFallbackReason(OMBackend.canonicalName(fm.name)))). Instantiate it with scalarize = true.")
  end
  return OMBackend.translate(lower, fm.name; scalarize = true, kwargs...)
end

"""
    simulate(fm::FlatModel; tspan = (0.0, 1.0), tunableParameters = String[], kwargs...)

Translate `fm` (`translate`, with `tunableParameters`) and simulate it with `OMBackend.simulate`. `kwargs` go to
the function they belong to: `scalarize` to `translate`; `warnMissingStartValues`, `eliminateNonDynamic`,
`observedFilter` and `checkSimCode` to `OMBackend.translate`; `mode` to both; the rest (`reltol`, `solver`,
`parameters`, ...) to `OMBackend.simulate`. `parameters`: the array code sets them as it is; where the model has
the scalar code, it is translated with their names tunable.
Returns OMBackend's solution: `OMBackend.variableValues(sol, "x")`.
"""
function simulate(fm::FlatModel; tspan::Tuple{<:Real, <:Real} = (0.0, 1.0),
                  tunableParameters::Vector{String} = String[], kwargs...)
  local translateOnly::NTuple{5, Symbol} =
    (:scalarize, :warnMissingStartValues, :eliminateNonDynamic, :observedFilter, :checkSimCode)
  local translateKwargs = (; (k => v for (k, v) in kwargs if k === :mode || k in translateOnly)...)
  local simulateKwargs = (; (k => v for (k, v) in kwargs if !(k in translateOnly))...)
  #= the names `parameters` sets (a dictionary or pairs) =#
  local set::Vector{String} = haskey(kwargs, :parameters) ? String[string(k) for (k, _) in kwargs[:parameters]] : String[]
  local tunable::Vector{String} = unique!(vcat(tunableParameters, set))
  #= OMBackend's scalar code sets only parameters compiled tunable, its array code every parameter, and a
     translation with tunable parameters gets no array code: the names of `parameters` tunable where the scalar code
     is asked for, or is what the model gets =#
  if isempty(set) || !isempty(tunableParameters) || get(kwargs, :scalarize, false)
    translate(fm; tunableParameters = tunable, translateKwargs...)
  else
    translate(fm; translateKwargs...)
    OMBackend.isTunable(fm.name, set) || translate(fm; tunableParameters = tunable, translateKwargs...)
  end
  return OMBackend.simulate(fm.name; tspan = (Float64(tspan[1]), Float64(tspan[2])), simulateKwargs...)
end

"""
    OMBackend.resolveModelicaURI(uri) -> String

The file of a `modelica://Package.Sub/path` URI, where omc loaded the library from (its `uriToFilename`); an error with
omc's message for a library that is not loaded. OMBackend asks for an external C function's IncludeDirectory (Buildings'
`getTimeSpan.c`) and at run time for `loadResource`. For an `AbstractString`: where OMFrontend is loaded too, its own
method for a `String` stays.
"""
function OMBackend.resolveModelicaURI(uri::AbstractString)::String
  isempty(FPTR) && error("OMCompiler: $uri: omc is not started (OMCompiler.init)")
  local path::String = unquote(evaluate("uriToFilename(" * quoted(uri) * ")"))
  isempty(path) || return path
  error("OMCompiler: ", join(errorMessages(), "\n"))
end
