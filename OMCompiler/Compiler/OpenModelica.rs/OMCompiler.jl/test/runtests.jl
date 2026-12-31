import OMCompiler
import OMBackend
using Test

"""
    RouteCase(source, tspan, checks)

A model's source, its time span, and `checks`: (variable, value at the end of the run).
"""
struct RouteCase
  source::String
  tspan::Tuple{Float64, Float64}
  checks::Vector{Tuple{String, Float64}}
end

#= Small models with analytic values: a state, an event, an algebraic loop, an array, a function. =#
const ROUTE_CASES::Vector{Pair{String, RouteCase}} = [
  "Decay" => RouteCase("model Decay Real x(start = 1, fixed = true); equation der(x) = -x; end Decay;",
                       (0.0, 1.0), [("x", exp(-1.0))]),
  #= h(0) = 1, falls freely: the first impact at sqrt(2 / 9.81) = 0.4515 s, then bounces with e = 0.7. =#
  "Ball" => RouteCase("""model Ball
                           parameter Real e = 0.7;
                           Real h(start = 1, fixed = true);
                           Real v(start = 0, fixed = true);
                         equation
                           der(h) = v;
                           der(v) = -9.81;
                           when h <= 0 then
                             reinit(v, -e * pre(v));
                           end when;
                         end Ball;""",
                      (0.0, 0.6), [("v", -0.7 * -9.81 * sqrt(2 / 9.81) - 9.81 * (0.6 - sqrt(2 / 9.81)))]),
  "Loop" => RouteCase("model Loop Real x; Real y; equation x + y = 2 + time; x - y = sin(time); end Loop;",
                      (0.0, 1.0), [("x", (3 + sin(1.0)) / 2), ("y", (3 - sin(1.0)) / 2)]),
  "Rates" => RouteCase("""model Rates
                            parameter Real k[3] = {1, 2, 3};
                            Real x[3](each start = 1, each fixed = true);
                          equation
                            der(x) = -k .* x;
                          end Rates;""",
                       (0.0, 1.0), [("x[1]", exp(-1.0)), ("x[2]", exp(-2.0)), ("x[3]", exp(-3.0))]),
  "Square" => RouteCase("""package Square
                             function sq
                               input Real u;
                               output Real y;
                             algorithm
                               y := u * u;
                             end sq;
                             model M
                               Real x(start = 0, fixed = true);
                             equation
                               der(x) = sq(time);
                             end M;
                           end Square;""",
                        (0.0, 1.0), [("x", 1 / 3)]),
  #= a function's protected record with modifiers: its fields' bindings (r.a = p, r.b = 2), der(x) = -2 x =#
  "RecordLocal" => RouteCase("""package RecordLocal
                                  record R
                                    Real a;
                                    Real b;
                                  end R;
                                  function f
                                    input Real p;
                                    output Real y;
                                  protected
                                    R r(a = p, b = 2);
                                  algorithm
                                    y := r.a * r.b;
                                    annotation(Inline = false);
                                  end f;
                                  model M
                                    Real x(start = 1, fixed = true);
                                  equation
                                    der(x) = -f(x);
                                  end M;
                                end RecordLocal;""",
                             (0.0, 1.0), [("x", exp(-2.0))]),
]

#= Forms omc's flat model has and OMFrontend.jl's has not, or has in another shape: the lowering brings them to
   OMJLIR's. =#
const FORM_CASES::Vector{Pair{String, RouteCase}} = [
  #= a structural parameter in a clock's constructor: omc keeps the reference, `Clock(factor, 1000)`. Ticks every 0.1 s. =#
  "Tick" => RouteCase("""model Tick
                           parameter Integer factor = 100 annotation(Evaluate = true);
                           Real x(start = 0, fixed = true);
                           Real xs;
                         equation
                           der(x) = 1;
                           xs = sample(x, Clock(factor, 1000));
                         end Tick;""",
                      (0.0, 0.95), [("xs", 0.9)]),
  #= a function's `cos({u, 2 * u})`, omc's `let v = {time, 2 * time} in {cos(v[i]) for i in 1:2}` =#
  "Let" => RouteCase("""package Let
                          function cosines
                            input Real u;
                            output Real y[2];
                          algorithm
                            y := cos({u, 2 * u});
                          end cosines;
                          model M
                            Real x(start = 0, fixed = true);
                            Real s[2];
                          equation
                            s = cosines(time);
                            der(x) = s[1] + s[2];
                          end M;
                        end Let;""",
                     (0.0, 1.0), [("x", sin(1.0) + sin(2.0) / 2)]),
  #= a partial function application, `function line(k = 2)`: der(x) = 2 * (2 * time) =#
  "Quad" => RouteCase("""package Quad
                           partial function F input Real u; output Real y; end F;
                           function line extends F; input Real k; algorithm y := k * u; end line;
                           function twice input F f; input Real u; output Real y; algorithm y := f(f(u)); end twice;
                           model M
                             Real x(start = 0, fixed = true);
                           equation
                             der(x) = twice(function line(k = 2), time);
                           end M;
                         end Quad;""",
                      (0.0, 1.0), [("x", 2.0)]),
  #= an array among a tuple assignment's targets, its elements omc's variables: der(x) = 2 * time + 3 * time =#
  "Pair" => RouteCase("""package Pair
                           function split
                             input Real u;
                             output Real a[2];
                             output Real s;
                           algorithm
                             a := {u, 2 * u};
                             s := 3 * u;
                           end split;
                           model M
                             Real a[2];
                             Real s;
                             Real x(start = 0, fixed = true);
                           algorithm
                             (a, s) := split(time);
                           equation
                             der(x) = a[2] + s;
                           end M;
                         end Pair;""",
                      (0.0, 1.0), [("x", 2.5)]),
  #= inStream of three connectors: omc's `$OMC$inStreamDiv` and `$OMC$PositiveMax`. s.h = (1 * 1 + 3 * 3) / (1 + 3) =#
  "Mix" => RouteCase("""package Mix
                          connector Port Real p; flow Real m; stream Real h; end Port;
                          model Source
                            parameter Real h0;
                            parameter Real m0;
                            Port port;
                          equation
                            port.m = -m0;
                            port.h = h0;
                          end Source;
                          model Sink
                            Port port;
                            Real h;
                          equation
                            port.p = 1;
                            port.h = 0;
                            h = inStream(port.h);
                          end Sink;
                          model M
                            Source a(h0 = 1, m0 = 1);
                            Source b(h0 = 3, m0 = 3);
                            Sink s;
                            Real x(start = 0, fixed = true);
                          equation
                            connect(a.port, s.port);
                            connect(b.port, s.port);
                            der(x) = s.h;
                          end M;
                        end Mix;""",
                     (0.0, 1.0), [("x", 2.5)]),
]

"""
Whether the translated model `name` has OMBackend's array code: only that code is exported as an `Executable`
(OMBackend's error for the scalar code says so; another error of the export is one).
"""
function hasArrayCode(name::String)::Bool
  try
    OMBackend.exportModel(joinpath(mktempdir(), "package"), name, OMBackend.Executable())
    return true
  catch e
    occursin("needs the array code", sprint(showerror, e)) || rethrow()
    return false
  end
end

if isempty(get(ENV, "OPENMODELICAHOME", ""))
  #= CI must run them: a run without omc is not a pass there. =#
  get(ENV, "CI", "") == "true" && error("OPENMODELICAHOME is not set: the OMCompiler tests need omc's install tree")
  @warn "OPENMODELICAHOME is not set; skipping the OMCompiler tests"
  @testset "OMCompiler (skipped: no OPENMODELICAHOME)" begin
    @test_skip false
  end
else
  OMCompiler.init()

  @testset "OMCompiler" begin
    @testset "omc's values" begin
      @test OMCompiler.evaluate("1 + 1") == "2\n"
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate(string = """
        model M
          parameter Real k = 2;
          Real x(start = 1);
        equation
          der(x) = -k * x;
        end M;""")
      @test fm.name == "M"
      @test OMCompiler.typename(fm.model) === :NFFlatModel
      @test isempty(fm.functions)
      @test length(fm.model.variables) == 2
      @test [OMCompiler.apply("ComponentRef.toString", v.name) for v in fm.model.variables] == ["k", "x"]
      @test fm.model.variables[1].attributes.variability == OMCompiler.EnumLiteral(:Variability, :PARAMETER, 3)

      local eq::OMCompiler.Node = only(fm.model.equations)
      @test OMCompiler.ctor(eq) === :EQUALITY
      @test OMCompiler.ctor(eq.lhs) === :CALL
      #= omc prints *, / and ^ unspaced since https://github.com/OpenModelica/OpenModelica/pull/17879 (2026-11-06). =#
      @test OMCompiler.apply("Equation.toString", eq) == "der(x) = -k*x"
      @test OMCompiler.nodeid(eq) == OMCompiler.nodeid(only(fm.model.equations))

      local ty::OMCompiler.Node = only(OMCompiler.instantiate("E"; string = """
        model E
          type T = enumeration(a, b);
          T t = T.a;
        end E;""").model.variables).ty
      @test OMCompiler.ctor(ty) === :ENUMERATION
      @test OMCompiler.apply("Path.toString", ty.typePath) == "T"
    end

    @testset "FlatModel and errors" begin
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate(string = first(ROUTE_CASES)[2].source)
      @test sprint(show, fm) == "OMCompiler.FlatModel(\"Decay\")"
      local text::String = sprint(show, MIME"text/plain"(), fm)
      @test startswith(text, "class Decay") && occursin("der(x) = -x;", text) && endswith(strip(text), "end Decay;")
      @test string(fm) == text
      local file::String = joinpath(mktempdir(), "Decay.mo")
      write(file, first(ROUTE_CASES)[2].source)
      @test OMCompiler.instantiate(file = file).name == "Decay"
      local unknown::Any = try OMCompiler.instantiate("NoSuchModel") catch e; e end
      @test unknown isa OMCompiler.ModelicaError && !isempty(unknown.messages)
      local wrong::Any = try OMCompiler.instantiate(string = "model W Real x; equation x = y; end W;") catch e; e end
      @test wrong isa OMCompiler.ModelicaError && any(m -> occursin("Variable y not found", m), wrong.messages)
      @test_throws ArgumentError OMCompiler.instantiate(string = "model A end A; model B end B;")
      @test_throws ArgumentError OMCompiler.instantiate(file = "no/such/file.mo")
      @test_throws ArgumentError OMCompiler.instantiate("Decay"; libraries = ["Modelica); deleteFile(\"x\""])
    end

    #= The omc route: omc's flat model, its arrays scalarized by omc or kept (`arrays`) -> OMJLIR (LowerFlatModel) ->
       OMBackend, its array code (scalarize = false, the default) and its scalar code. The scalar code alone of a
       model with its arrays kept: an ArgumentError (instantiate it scalarized). =#
    @testset "simulate $name, arrays $arrays, scalarize = $scalarize" for (name::String, case::RouteCase) in ROUTE_CASES,
                                                                          arrays::String in ("scalarized", "kept"),
                                                                          scalarize::Bool in (false, true)
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate(startswith(case.source, "package") ? name * ".M" : "";
                                                              string = case.source, scalarize = arrays == "scalarized")
      if arrays == "kept" && scalarize
        @test_throws ArgumentError OMCompiler.simulate(fm; tspan = case.tspan, scalarize)
      else
        local sol = OMCompiler.simulate(fm; tspan = case.tspan, scalarize, reltol = 1e-8, abstol = 1e-10)
        #= the code asked for: the array code takes each of these models =#
        @test hasArrayCode(fm.name) == !scalarize
        @test string(sol.retcode) == "Success"
        for (variable::String, expected::Float64) in case.checks
          local values::Vector{Float64} = OMBackend.variableValues(sol, variable)
          @test isapprox(values[end], expected; rtol = 1e-5, atol = 1e-8)
        end
      end
    end

    @testset "omc's form $name, scalarize = $scalarize" for (name::String, case::RouteCase) in FORM_CASES,
                                                             scalarize::Bool in (false, true)
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate(startswith(case.source, "package") ? name * ".M" : "";
                                                              string = case.source)
      local sol = OMCompiler.simulate(fm; tspan = case.tspan, scalarize, reltol = 1e-8, abstol = 1e-10)
      @test hasArrayCode(fm.name) == !scalarize
      @test string(sol.retcode) == "Success"
      for (variable::String, expected::Float64) in case.checks
        @test isapprox(OMBackend.variableValues(sol, variable)[end], expected; rtol = 1e-5, atol = 1e-8)
      end
    end

    #= omc keeps the arrays (instantiate's scalarize = false): x one variable, der(x) = -k .* x one equation; omc's
       flags as before afterwards (the instantiation leaves nfExpandOperations off). =#
    #= A panic in omc while a value is read (here: its memory ceiling) is a Julia error, not an abort of the process. =#
    @testset "a failure while reading a value" begin
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate(string = first(ROUTE_CASES)[2].source)
      @test OMCompiler.evaluate("GC_set_max_heap_size(1)") == "true\n"
      sleep(0.5) #= omc samples its memory every 0.1 s =#
      @test_throws "Out of memory" fm.model.variables
      @test OMCompiler.evaluate("GC_set_max_heap_size(0)") == "true\n"
      @test length(fm.model.variables) == 1
    end

    @testset "arrays kept by omc" begin
      local source::String = ROUTE_CASES[4][2].source
      local options::String = OMCompiler.evaluate("getCommandLineOptions()")
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate(string = source, scalarize = false)
      @test !fm.scalarized
      @test [OMCompiler.apply("ComponentRef.toString", v.name) for v in fm.model.variables] == ["k", "x"]
      @test OMCompiler.apply("Equation.toString", only(fm.model.equations)) == "der(x) = -k.*x"
      @test occursin("Real[3] x", sprint(show, MIME"text/plain"(), fm))
      @test OMCompiler.evaluate("getCommandLineOptions()") == options
      local scalarized::OMCompiler.FlatModel = OMCompiler.instantiate(string = source)
      @test scalarized.scalarized && length(scalarized.model.variables) == 6
      @test occursin("Real x[3]", sprint(show, MIME"text/plain"(), scalarized))
      @test !OMCompiler.debugFlag("{\"-d=nonfExpandOperations\", \"--std=3.6\"}", "nfExpandOperations", true)
      @test OMCompiler.debugFlag("{\"--std=3.6\"}", "nfExpandOperations", true)
      @test OMCompiler.debugFlag("{\"-d=nfExpandFuncArgs\"}", "nfExpandFuncArgs", false)
      @test !OMCompiler.debugFlag("{\"--std=3.6\"}", "nfExpandFuncArgs", false)
      @test !OMCompiler.debugFlag("{\"-d=failtrace,nonfScalarize\"}", "nfScalarize", true)
      #= omc's flags set to something else before: the form asked for, and the flags as they were afterwards.
         Scalarization off: the default instantiate scalarizes all the same =#
      OMCompiler.setDebugFlags("-nfScalarize,nfExpandFuncArgs")
      try
        local changed::String = OMCompiler.evaluate("getCommandLineOptions()")
        @test occursin("nonfScalarize", changed) && occursin("nfExpandFuncArgs", changed)
        local forced::OMCompiler.FlatModel = OMCompiler.instantiate(string = source)
        @test forced.scalarized && length(forced.model.variables) == 6
        @test OMCompiler.evaluate("getCommandLineOptions()") == changed
        @test length(OMCompiler.instantiate(string = source, scalarize = false).model.variables) == 2
        @test OMCompiler.evaluate("getCommandLineOptions()") == changed
      finally
        OMCompiler.setDebugFlags("nfScalarize,-nfExpandFuncArgs,nfExpandOperations")
      end
      @test OMCompiler.evaluate("getCommandLineOptions()") == options
      @test_throws ErrorException OMCompiler.setDebugFlags("noSuchDebugFlagOfOmc")
      #= a model omc cannot instantiate, with the arrays kept: omc's messages, the flags as before =#
      local wrong::Any = try
        OMCompiler.instantiate(string = "model W Real x[2]; equation x = y; end W;", scalarize = false)
      catch e
        e
      end
      @test wrong isa OMCompiler.ModelicaError && any(m -> occursin("Variable y not found", m), wrong.messages)
      @test OMCompiler.evaluate("getCommandLineOptions()") == options
      #= an each-binding over a component array is given for the array (vectorizeBindings), and an array variable's
         stateSelect, which omc writes as fill(StateSelect.prefer, 3), is read =#
      local cells::OMCompiler.FlatModel = OMCompiler.instantiate("Cells.M"; scalarize = false, string = """
        package Cells
          model Cell
            input Real u[3];
            Real x[3](each start = 0, each fixed = true, each stateSelect = StateSelect.prefer);
          equation
            der(x) = u - x;
          end Cell;
          model M
            Real r[3] = {1, 2, 3} * time;
            Cell c[2](each u = r);
          end M;
        end Cells;""")
      local bindings::Dict{String, String} = Dict{String, String}(
        OMCompiler.apply("ComponentRef.toString", v.name) => OMCompiler.apply("Expression.toString", v.binding.bindingExp)
        for v in cells.model.variables if OMCompiler.ctor(v.binding) in (:TYPED_BINDING, :FLAT_BINDING))
      @test get(bindings, "c.u", "") in ("{r, r}", "fill(r, 2)")
      local lowered = OMCompiler.LowerFlatModel.lowerFlatModel(cells.model, cells.functions)
      @test only(v for v in lowered.variables if string(v.name) == "c.x").attributes.stateSelect == OMBackend.OMJLIR.PREFER
      #= elements with different literals have no form in OMJLIR (one StateSelect a variable): none, with a warning =#
      local mixed::OMCompiler.FlatModel = OMCompiler.instantiate(scalarize = false, string = """
        model Mixed
          Real x[2](each start = 1, each fixed = true, stateSelect = {StateSelect.prefer, StateSelect.avoid});
        equation
          der(x) = -x;
        end Mixed;""")
      local mixedLowered = @test_logs (:warn, r"nor an array of one literal") match_mode = :any OMCompiler.LowerFlatModel.lowerFlatModel(mixed.model, mixed.functions)
      @test only(v for v in mixedLowered.variables if string(v.name) == "x").attributes.stateSelect === nothing
      @test OMCompiler.evaluate("getCommandLineOptions()") == options
      #= omc's instantiateModel fails on the kept arrays' stateSelect: an error from flatModelica, a line from show =#
      @test_throws OMCompiler.ModelicaError OMCompiler.flatModelica(cells)
      @test startswith(sprint(show, MIME"text/plain"(), cells), "OMCompiler.FlatModel(\"Cells.M\"): omc prints no flat")
      #= the each-modifiers over the component array, fill(fill(0.0, 3), 2) and fill(r, 2) in omc's flat model: the
         array code (OMBackend 2.2 takes the element [i, j] of fill(vector, n)). der(x) = k t - x, x(0) = 0:
         x(1) = k / e =#
      local sol = OMCompiler.simulate(cells; reltol = 1e-8, abstol = 1e-10)
      @test hasArrayCode(cells.name)
      @test isapprox(OMBackend.variableValues(sol, "c[2].x[3]")[end], 3 * exp(-1.0); rtol = 1e-6)
      #= parameters set by a simulation with the arrays kept: the array code sets every parameter =#
      local rates::OMCompiler.FlatModel = OMCompiler.instantiate(string = source, scalarize = false)
      local set = OMCompiler.simulate(rates; parameters = Dict(Symbol("k[2]") => 4.0), reltol = 1e-8, abstol = 1e-10)
      @test hasArrayCode(rates.name)
      @test isapprox(OMBackend.variableValues(set, "x[2]")[end], exp(-4.0); rtol = 1e-6)
      @test isapprox(OMBackend.variableValues(set, "x[3]")[end], exp(-3.0); rtol = 1e-6)
      #= translated with tunable parameters: the scalar code, the arrays scalarized by OMBackend =#
      local tuned = OMCompiler.simulate(rates; tunableParameters = ["k[2]"], parameters = Dict(Symbol("k[2]") => 5.0),
                                        reltol = 1e-8, abstol = 1e-10)
      @test !hasArrayCode(rates.name)
      @test isapprox(OMBackend.variableValues(tuned, "x[2]")[end], exp(-5.0); rtol = 1e-6)
      #= no route of OMBackend with the arrays kept (switched off): an error with its reasons for a model with its
         arrays kept, the scalar route for one omc scalarized =#
      withenv("OMBACKEND_ARRAY_INDEX_REDUCTION" => "false", "OMBACKEND_BACKEND_SCALARIZATION" => "false") do
        @test_throws "with its arrays kept (array index reduction: switched off" OMCompiler.translate(rates)
        local scalarRoute = OMCompiler.simulate(OMCompiler.instantiate(string = source); reltol = 1e-8, abstol = 1e-10)
        @test !hasArrayCode("Rates")
        @test isapprox(OMBackend.variableValues(scalarRoute, "x[3]")[end], exp(-3.0); rtol = 1e-6)
      end
    end

    #= A library in a directory: the C source an external function includes, in the library's IncludeDirectory, and the
       path of a resource at run time; both by a modelica:// URI, which omc resolves. twice(1.5) = 3, dx = 3 t. =#
    @testset "modelica:// URIs" begin
      local library::String = joinpath(realpath(mktempdir()), "UriLib")
      mkpath(joinpath(library, "Resources", "C-Sources"))
      write(joinpath(library, "Resources", "C-Sources", "uriTwice.c"), "double uriTwice(double u) { return 2 * u; }\n")
      write(joinpath(library, "Resources", "data.txt"), "1\n")
      write(joinpath(library, "package.mo"), """
        package UriLib
          function twice
            input Real u;
            output Real y;
            external "C" y = uriTwice(u) annotation(Include = "#include <uriTwice.c>",
                                                    IncludeDirectory = "modelica://UriLib/Resources/C-Sources");
          end twice;
          model M
            Real x(start = 0, fixed = true);
          equation
            der(x) = twice(1.5 * time);
          end M;
        end UriLib;""")
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate("UriLib.M"; libraries = [library])
      @test OMBackend.resolveModelicaURI("modelica://UriLib/Resources/data.txt") == joinpath(library, "Resources", "data.txt")
      @test_throws "is the package loaded" OMBackend.resolveModelicaURI("modelica://NotLoaded/Resources")
      @test isempty(OMCompiler.errorMessages())
      local sol = OMCompiler.simulate(fm; tspan = (0, 1), reltol = 1e-8, abstol = 1e-10)
      @test isapprox(OMBackend.variableValues(sol, "x")[end], 1.5; rtol = 1e-6)
    end

    #= A tunable parameter: set by a simulation of the same build, x(1) = exp(-k). A model in a package: OMBackend
       gives its reasons by the Modelica name. =#
    @testset "tunable parameters" begin
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate("Tuning.Tune"; string = """
        package Tuning
          model Tune
            parameter Real k = 1;
            Real x(start = 1, fixed = true);
          equation
            der(x) = -k * x;
          end Tune;
        end Tuning;""")
      @test fm.name == "Tuning.Tune"
      local sol = OMCompiler.simulate(fm; tspan = (0, 1), tunableParameters = ["k"], reltol = 1e-8, abstol = 1e-10)
      @test OMBackend.isTunable(fm.name, ["k"])
      #= translated with tunable parameters: the scalar code, OMBackend's reason recorded =#
      @test !hasArrayCode(fm.name)
      @test occursin("withTunableParameters", OMBackend.scalarizedFallbackReason(fm.name))
      @test isapprox(OMBackend.variableValues(sol, "x")[end], exp(-1.0); rtol = 1e-6)
      local sol2 = OMBackend.simulate(fm.name; parameters = Dict(:k => 2.0), reltol = 1e-8, abstol = 1e-10)
      @test isapprox(OMBackend.variableValues(sol2, "x")[end], exp(-2.0); rtol = 1e-6)
      #= `parameters` without `tunableParameters`: the array code, which sets every parameter =#
      local sol3 = OMCompiler.simulate(fm; tspan = (0, 1), parameters = Dict(:k => 3.0), reltol = 1e-8, abstol = 1e-10)
      @test hasArrayCode(fm.name)
      @test isapprox(OMBackend.variableValues(sol3, "x")[end], exp(-3.0); rtol = 1e-6)
      #= with the scalar code asked for: compiled tunable =#
      local sol4 = OMCompiler.simulate(fm; tspan = (0, 1), scalarize = true, parameters = Dict(:k => 4.0), reltol = 1e-8,
                                       abstol = 1e-10)
      @test !hasArrayCode(fm.name) && OMBackend.isTunable(fm.name, ["k"])
      @test isapprox(OMBackend.variableValues(sol4, "x")[end], exp(-4.0); rtol = 1e-6)
    end

    #= OMBackend's exports of a model translated here: an Executable from the array code only, a Julia file from both. =#
    @testset "exportModel" begin
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate(string = first(ROUTE_CASES)[2].source)
      OMCompiler.translate(fm)
      local package::String = joinpath(mktempdir(), "DecayExecutable")
      @test OMBackend.exportModel(package, fm.name, OMBackend.Executable()) == package
      @test isfile(joinpath(package, "Project.toml")) && isfile(joinpath(package, "src", "Decay.jl"))
      local source::String = joinpath(mktempdir(), "Decay.jl")
      @test filesize(OMBackend.exportModel(source, fm.name)) > 0
      OMCompiler.translate(fm; scalarize = true)
      @test_throws "needs the array code" OMBackend.exportModel(joinpath(mktempdir(), "p"), fm.name, OMBackend.Executable())
      @test filesize(OMBackend.exportModel(source, fm.name)) > 0
    end

    #= A zeroDerivative input that changes (OMBackend's test/Models/ZeroFlow.mo ValveOpening): the Jacobian takes the
       partial by k numerically. Lowered as noDerivative it is 0 and the solve takes 334717 steps instead of 60.
       The scalar code: the array code does not read the annotation (21 steps either way). =#
    @testset "zeroDerivative input" begin
      local fm::OMCompiler.FlatModel = OMCompiler.instantiate("Valve.M"; string = """
        package Valve
          function dp
            input Real m;
            input Real k;
            output Real y;
          protected
            Real r = m / k;
          algorithm
            y := if m > 0 then r ^ 2 else -r ^ 2;
            annotation(Inline = false, derivative(zeroDerivative = k) = dpDer);
          end dp;
          function dpDer
            input Real m;
            input Real k;
            input Real der_m;
            output Real der_y;
          algorithm
            der_y := 2 * abs(m) / k ^ 2 * der_m;
          end dpDer;
          model M
            Real x(start = 0.1, fixed = true);
            Real m(start = 0.3);
            Real k;
          equation
            der(x) = -m;
            k = 1 + m ^ 2;
            x = dp(m, k);
          end M;
        end Valve;""")
      local sol = OMCompiler.simulate(fm; tspan = (0, 0.5), scalarize = true, reltol = 1e-8, abstol = 1e-8)
      @test string(sol.retcode) == "Success"
      @test length(sol.t) < 1000
    end
  end
end
