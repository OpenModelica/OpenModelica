.. _openmodelcia-compiler :

OpenModelica Compiler
=====================

The OpenModelica Compiler (OMC) consists of a frontend, backend, code generation and the
runtimes.


#. **Lexical Analysis**

   Keywords, operators and identifiers are extracted from the model.

#. **Parsing**

   An abstract syntax tree represented in Meta-Modelica is created from the operators and
   identifiers.

#. **Semantic Analysis**

   The abstract syntax tree gets tested for semantic errors.

#. **Intermediate Representation**

   Translation of the abstract syntax tree to an intermediate representation called SCode
   in MetaModelica.
   This is further processed by the frontend producing DAE intermediate representation
   code.

#. **Symbolic Optimization Backend**

   The intermediate representation gets optimized and preprocessed.

#. **Code Generation**

   Executable code gets generated from the low level intermediate representation.

For more details see :cite:`openmodelica.org:fritzson:mic:2020`.
A full list of compiler flags can be found in :ref:`openmodelica-compiler-flags`.


.. _frontend-modules :

Frontend Modules
----------------

The frontend makes a flat model from a Modelica class: a list of variables, equations, algorithms
and functions, without inheritance, modifiers or connections. The steps are:

#. **Instantiation**

   - Find the classes that the model uses, and build the tree of its components.
   - Apply modifiers and redeclarations.
   - Instantiate the expressions: find the component or function that each name refers to.

#. **Typing**

   - Find the types and the dimensions of components and expressions.
   - Select the function for overloaded operators, and vectorize function calls.
   - Check types, variability and the restrictions of the language.

#. **Flattening**

   - Collect the variables, equations and algorithms of all components.
   - Replace the ``connect`` equations by equations for the variables of the connectors.

#. **Evaluation and simplification**

   - Evaluate constants and structural parameters, and select the branches that depend on them.
   - Simplify expressions and equations.
   - Collect the functions and the package constants that the model uses.

#. **Scalarization**

   - Replace array variables and equations by their elements. This step is not used with
     ``-d=-nfScalarize``.

#. **Verification**

   - Check the flat model, for example the assignments in when-equations.

:code:`instantiateModel(M)` returns the flat model, and :code:`checkModel(M)` runs the frontend and counts
the equations and variables. With the compiler debug flag :ref:`execstat <omcflag-debug-execstat>`, omc
shows the time of each step.

.. _backend-modules :

Backend Modules
---------------

#. **Pre-Optimization**

   - Partitioning
   - Alias removal

#. **Causalization**

   - Matching
   - Sorting
   - Index reduction

#. **Post-Optimization**

   - Tearing
   - Jacobian

.. _backend-modules-backend-info :

Backend DAE Info
~~~~~~~~~~~~~~~~

With compiler debug flag :ref:`backenddaeinfo <omcflag-debug-backenddaeinfo>` it is
possible to get additional information from the Backend modules.

  - Number of equations / variables
  - Number of states
  - Information about initialization and simulation system

    - Equation types
    - Equation system details (linear and non-linear)

The output of `backenddaeinfo` can be expanded by using additional compiler debug flags
:ref:`stateselection <omcflag-debug-stateselection>` and
:ref:`discreteinfo <omcflag-debug-discreteinfo>`.

**Example**

.. omc-mos::

  loadFile(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/BouncingBall.mo")
  setCommandLineOptions("-d=backenddaeinfo,stateselection,discreteinfo")
  translateModel(BouncingBall)

.. _code-generation :

Code generation
---------------

From the low level intermediate representation of the backend, omc generates code and makes a
simulation executable from it. The compiler flag :ref:`--simCodeTarget<omcflag-simCodeTarget>`
selects the code generator. The default is C. Some code generators write C or C++ code, which a
C compiler toolchain compiles; others make machine code or WebAssembly in omc and need no C
compiler.

:ref:`code-generators-and-c-compilers` lists the code generators and the C compiler toolchains.

.. _simulation-runtimes :

Simulation Runtimes
-------------------

The generated code is linked with the simulation runtime of the code generator: the C runtime,
the Rust runtime or the C++ runtime (see :ref:`code-generators`).

.. _c-runtime :

C Runtime
~~~~~~~~~

In :ref:`solving` the methods implemented in the C runtime are described.
In :ref:`cruntime-simflags` the runtime flags are documented.

.. _cpp-runtime :

C++ Runtime
~~~~~~~~~~~

The C++ runtime is used with :code:`--simCodeTarget=Cpp`. It has its own solvers and its own
command line options. The solver is selected with the argument ``method`` of :code:`simulate`, and the other
options with the argument ``simflags``:

.. code-block:: modelica

  setCommandLineOptions("--simCodeTarget=Cpp");
  simulate(M, method = "ida", simflags = "--non-lin-solver=kinsol --log-settings=solver=info");

.. list-table:: Solvers of the C++ runtime
  :header-rows: 1
  :widths: 25 20 55

  * - Option
    - Value
    - Description
  * - ``--solver`` (``method``)
    - ``dassl``
    - DASSL (DASKR). The default, also for ``method = "auto"``.
  * -
    - ``cvode``
    - CVODE of SUNDIALS
  * -
    - ``ida``
    - IDA of SUNDIALS
  * - ``--non-lin-solver``
    - ``newton``
    - Newton method. The default. If the simulation fails, it starts again with ``kinsol``.
  * -
    - ``kinsol``
    - KINSOL of SUNDIALS. If the simulation fails, it starts again with ``newton``.
  * - ``--lin-solver``
    - ``dgesvSolver``
    - LAPACK ``dgesv``, with total pivoting if that fails. The default.
  * -
    - ``linearSolver``
    - The same for systems with a dense matrix, and KLU for sparse ones

.. list-table:: Other options of the C++ runtime
  :header-rows: 1
  :widths: 35 65

  * - Option
    - Description
  * - ``--override NAME=VALUE,...``
    - Start values of variables and values of parameters
  * - ``--log-settings CATEGORY=LEVEL,...``
    - Messages. The categories are ``all``, ``init``, ``nls``, ``ls``, ``solver``, ``output``, ``events``,
      ``model`` and ``other``, the levels ``error``, ``warning``, ``info`` and ``debug``.
  * - ``--output-type VALUE``
    - The points in the result file: ``all`` (output points and events), ``step`` (only output points) or ``none``
  * - ``--emit-results VALUE``
    - The variables in the result file: ``public``, ``protected``, ``hidden``, ``all`` or ``none``
  * - ``--input-path DIR``, ``--output-path DIR``
    - The directories of the input files and of the result file
  * - ``--alarm SECONDS``
    - The maximum time for the simulation. The default is 360 s.
  * - ``--nls-continue``
    - Continue if a nonlinear system has no solution with the necessary precision

:code:`./M --help` shows all options of a simulation executable ``M``.

These flags of the C runtime also work: ``-alarm``, ``-emit_protected``, ``-ignoreHideResult``, ``-inputPath``, ``-listVariables``,
``-logFormat``, ``-ls``, ``-lv``, ``-nls``, ``-numberOfIntervals``, ``-outputFormat``, ``-outputPath``, ``-override``, ``-port``,
``-r``, ``-s``, ``-startTime``, ``-stepSize``, ``-stopTime``, ``-tolerance``, ``-variableFilter`` and ``-w``. The values are those of
the C++ runtime.

References
~~~~~~~~~~
.. bibliography:: openmodelica.bib extrarefs.bib
  :filter: docname in docnames
