Introduction
============

.. highlight:: modelica

The OpenModelica system described in this document has both short-term
and long-term goals:

-  The short-term goal is to develop an efficient interactive
   computational environment for the Modelica language, as well as a
   rather complete implementation of the language. It turns out that
   with support of appropriate tools and libraries, Modelica is very
   well suited as a computational language for development and
   execution of both low level and high level numerical algorithms,
   e.g. for control system design, solving nonlinear equation
   systems, or to develop optimization algorithms that are applied
   to complex applications.

-  The long-term goal is to have a complete reference implementation
   of the Modelica language, including simulation of equation based
   models and additional facilities in the programming environment,
   as well as convenient facilities for research and experimentation
   in language design or other research activities. However, our
   goal is not to reach the level of performance and quality
   provided by current commercial Modelica environments that can
   handle large models requiring advanced analysis and optimization
   by the Modelica compiler.

The long-term *research* related goals and issues of the OpenModelica
open source implementation of a Modelica environment include but are not
limited to the following:

-  Development of a *complete formal specification* of Modelica,
   including both static and dynamic semantics. Such a specification
   can be used to assist current and future Modelica implementers by
   providing a semantic reference, as a kind of reference
   implementation.

-  *Language design*, e.g. to further *extend the scope* of the
   language, e.g. for use in diagnosis, structural analysis, system
   identification, etc., as well as modeling problems that require
   extensions such as partial differential equations, enlarged scope
   for discrete modeling and simulation, etc.

-  *Language design* to *improve abstract properties* such as
   expressiveness, orthogonality, declarativity, reuse,
   configurability, architectural properties, etc.

-  *Improved implementation techniques*, e.g. to enhance the performance
   of compiled Modelica code by generating code for parallel
   hardware.

-  *Improved debugging* support for equation based languages such as
   Modelica, to make them even easier to use.

-  *Easy-to-use* specialized high-level (graphical) *user interfaces*
   for certain application domains.

-  *Visualization* and animation techniques for interpretation and
   presentation of results.

-  *Application usage* and model library development by researchers in
   various application areas.

The OpenModelica environment provides a test bench for language design
ideas that, if successful, can be submitted to the Modelica Association
for consideration regarding possible inclusion in the official Modelica
standard.

The current version of the OpenModelica environment allows most of the
expression, algorithm, and function parts of Modelica to be executed
interactively, as well as equation models and Modelica functions to be
compiled into efficient C code. The generated C code is combined with a
library of utility functions, a run-time library, and a numerical DAE
solver.

System Overview
---------------

The OpenModelica environment consists of several interconnected
subsystems, as depicted in :numref:`systemoverview`.

.. figure :: media/systemoverview.png
  :name: systemoverview
  :width: 100%

  The architecture of the OpenModelica environment.
  Arrows denote data and control flow.
  The interactive session handler receives commands and shows results from evaluating commands and expressions that are translated and executed.
  Several subsystems provide different forms of browsing and textual editing of Modelica code.
  The debugger currently provides debugging of an algorithmic subset of Modelica.

The following subsystems are currently integrated in the OpenModelica
environment:

-  *An interactive session handler*, that parses and interprets commands
   and Modelica expressions for evaluation, simulation, plotting,
   etc. The session handler also contains simple history facilities,
   and completion of file names and certain identifiers in commands.

-  *A Modelica compiler subsystem*, translating Modelica to C code, with
   a symbol table containing definitions of classes, functions, and
   variables. Such definitions can be predefined, user-defined, or
   obtained from libraries. The compiler also includes a Modelica
   interpreter for interactive usage and constant expression
   evaluation. The subsystem also includes facilities for building
   simulation executables linked with selected numerical ODE or DAE
   solvers.

-  *An execution and run-time module*. This module currently executes
   compiled binary code from translated expressions and functions,
   as well as simulation code from equation based models, linked
   with numerical solvers. In the near future event handling
   facilities will be included for the discrete and hybrid parts of
   the Modelica language.

-  *OMNotebook DrModelica model editor*. This subsystem provides a
   lightweight notebook editor, compared to the more advanced
   Mathematica notebooks available in MathModelica. This basic
   functionality still allows essentially the whole DrModelica
   tutorial to be handled. Hierarchical text documents with chapters
   and sections can be represented and edited, including basic
   formatting. Cells can contain ordinary text or Modelica models
   and expressions, which can be evaluated and simulated. However,
   no mathematical typesetting facilities are yet available in the
   cells of this notebook editor.

-  *Graphical model editor/browser OMEdit*. This is a graphical
   connection editor, for component based model design by connecting
   instances of Modelica classes, and browsing Modelica model
   libraries for reading and picking component models. The graphical
   model editor also includes a textual editor for editing model
   class definitions, and a window for interactive Modelica command
   evaluation.

-  *Dynamic Optimization subsystem*. This is dynamic optimization using
   collocation methods, for Modelica models extended with
   optimization specifications with goal functions and additional
   constraints. This subsystem is integrated with in the
   OpenModelica compiler.

-  *Modelica equation model debugger*. The equation model debugger shows
   the location of an error in the model equation source code. It
   keeps track of the symbolic transformations done by the compiler
   on the way from equations to low-level generated C code, and also
   explains which transformations have been done.

-  *Modelica algorithmic code debugger*. The algorithmic code Modelica
   debugger provides debugging for an algorithmic subset of
   Modelica, excluding equation-based models and some other
   features. This is a conventional full-feature debugger in OMEdit,
   which shows the source code during stepping, sets breakpoints,
   etc. Various back-trace and inspection commands are available.

Interactive Session with Examples
---------------------------------

The following is an interactive session using the interactive session
handler in the OpenModelica environment, called OMShell - the
OpenModelica Shell. Most of these examples are also available in the
:ref:`omnotebook` UsersGuideExamples.onb as well as the testmodels in:

.. omc-mos ::

  getInstallationDirectoryPath() + "/share/doc/omc/testmodels/"

The following commands were run using OpenModelica version:

.. omc-mos::

  getVersion()

Starting the Interactive Session
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

Under Windows, go to the Start Menu and run OpenModelica->OpenModelica Shell
which responds with an interaction window.

Under Linux, run ``OMShell-terminal`` to start the interactive session at the prompt.

We enter an assignment of a vector expression, created by the range
construction expression 1:12, to be stored in the variable x. The value
of the expression is returned.

.. omc-mos::

   x := 1:12

Using the Interactive Mode
~~~~~~~~~~~~~~~~~~~~~~~~~~

When running OMC in interactive mode (for instance using OMShell) one
can make load classes and execute commands.
Here we give a few example sessions.

Example Session 1
^^^^^^^^^^^^^^^^^

.. omc-mos::

  model A Integer t = 1.5; end A; //The type is Integer but 1.5 is of Real Type
  instantiateModel(A)

Example Session 2
^^^^^^^^^^^^^^^^^

If you do not see the error-message when running the example, use the command :code:`getErrorString()`.

.. omc-loadstring ::

  model C
    Integer a;
    Real b;
  equation
    der(a) = b; // der(a) is illegal since a is not a Real number
    der(b) = 12.0;
  end C;

.. omc-mos ::

  instantiateModel(C)

Trying the Bubblesort Function
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

Load the function bubblesort, either by using the pull-down menu
File->Load Model, or by explicitly giving the command:

.. omc-mos::

  loadFile(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/bubblesort.mo")

The function bubblesort is called below to sort the vector x in
descending order. The sorted result is returned together with its type.
Note that the result vector is of type Real[:], instantiated as
Real[12], since this is the declared type of the function result. The
input Integer vector was automatically converted to a Real vector
according to the Modelica type coercion rules. The function is
automatically compiled when called if this has not been done before.

.. omc-mos::

  bubblesort(x)

Another call:

.. omc-mos::

  bubblesort({4,6,2,5,8})

Trying the system and cd Commands
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

It is also possible to give operating system commands via the system
utility function. A command is provided as a string argument. The
example below shows the system utility applied to the UNIX command cat,
which here outputs the contents of the file bubblesort.mo to the output
stream when running omc from the command-line.

.. omc-mos::

  system("cat '"+getInstallationDirectoryPath()+"/share/doc/omc/testmodels/bubblesort.mo' > bubblesort.mo")

.. literalinclude :: ../tmp/bubblesort.mo
  :language: modelica

Note: The output emitted into stdout by system commands is put into
log-files when running the graphical clients, not into the visible GUI
windows. Thus the text emitted by the above cat command would not be
returned, which is why it is redirected to another file.

A better way to read the content of files would be the readFile command:

.. omc-mos::
  :parsed:

  readFile("bubblesort.mo")

The system command only returns a success code (0 = success).

.. omc-mos::

  system("dir")
  system("Non-existing command")

Another built-in command is cd, the *change current directory* command.
The resulting current directory is returned as a string.

.. omc-mos::

  dir:=cd()
  cd("source")
  cd(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/")
  cd(dir)

Modelica Library and DCMotor Model
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

We load a model, here the whole Modelica standard library, which also
can be done through the File->Load Modelica Library menu item:

.. omc-mos::

  loadModel(Modelica, {"4.1.0"})

We also load a file containing the dcmotor model:

.. omc-mos::

  loadFile(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/dcmotor.mo")

It is simulated:

.. omc-mos::

  simulate(dcmotor, startTime=0.0, stopTime=10.0)

We list the source code of the model:

.. omc-mos::
  :parsed:

  list(dcmotor)

We test code instantiation of the model to flat code:

.. omc-mos::
  :parsed:

  instantiateModel(dcmotor)

We plot part of the simulated result. The rotational velocity and the
rotation have different units, so they get a plot each in one figure:

.. omc-plot :: dcmotor
  :figure:
  :caption: Rotation and rotational velocity of the DC motor

  Figure(title = "DC motor", plots = {
    Plot(title = "Rotational velocity", curves = {Curve(y = "load.w")}),
    Plot(title = "Rotation", curves = {Curve(y = "load.phi")})})

The val() function
~~~~~~~~~~~~~~~~~~

The val(\ *variableName*,\ *time*) scription function can be used to
retrieve the interpolated value of a simulation result variable at a
certain point in the simulation time, see usage in the BouncingBall
simulation below.

BouncingBall and Switch Models
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

We load and simulate the BouncingBall example containing when-equations
and if-expressions (the Modelica keywords have been bold-faced by hand
for better readability):

.. omc-mos ::

  loadFile(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/BouncingBall.mo")

.. omc-mos ::
  :parsed:

  list(BouncingBall)

Instead of just giving a simulate and plot command, we perform a
runScript command on a .mos (Modelica script) file sim\_BouncingBall.mos
that contains these commands:

.. omc-mos ::
  :clear:
  :combine-lines: 5,6
  :erroratend:

  writeFile("sim_BouncingBall.mos", "
    loadFile(getInstallationDirectoryPath() + \"/share/doc/omc/testmodels/BouncingBall.mo\");
    simulate(BouncingBall, stopTime=3.0);
    /* plot({h,flying}); */
  ")
  runScript("sim_BouncingBall.mos")


.. omc-loadstring ::

  model Switch
    Real v;
    Real i;
    Real i1;
    Real itot;
    Boolean open;
  equation
    itot = i + i1;
    if open then
      v = 0;
    else
      i = 0;
    end if;
    1 - i1 = 0;
    1 - v - i = 0;
    open = time >= 0.5;
  end Switch;


.. omc-mos ::

  simulate(Switch, startTime=0, stopTime=1)

Retrieve the value of itot at time=0 using the
val(variableName, time) function:

.. omc-mos ::

  val(itot,0)

Plot itot and open:

.. omc-plot :: switch
  :caption: Plot when the switch opens

  itot
  open

We note that the variable open switches from false (0) to true (1),
causing itot to increase from 1.0 to 2.0.

Clear All Models
~~~~~~~~~~~~~~~~

Now, first clear all loaded libraries and models:

.. omc-mos ::

  clear()

List the loaded models - nothing left:

.. omc-mos ::

  list()

.. _intro-vanderpol :

VanDerPol Model and Parametric Plot
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

We load another model, the VanDerPol model (or via the menu File->Load
Model):

.. omc-mos ::

  loadFile(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/VanDerPol.mo")

It is simulated:

.. omc-mos ::

  simulate(VanDerPol, stopTime=80)

It is plotted:

.. omc-plot :: VanDerPol
  :caption: VanDerPol plotParametric(x,y)
  :parametric:

  x
  y

Perform code instantiation to flat form of the VanDerPol model:

.. omc-mos ::
  :parsed:

  instantiateModel(VanDerPol)

Using Japanese or Chinese Characters
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

Japenese, Chinese, and other kinds of UniCode characters can be used
within quoted (single quote) identifiers, see for example the variable
name to the right in the plot below:

.. image :: media/bb-japanese.png

Scripting with For-Loops, While-Loops, and If-Statements
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

A simple summing integer loop (using multi-line input without evaluation
at each line into OMShell requires copy-paste as one operation from
another document):

.. omc-mos ::
  :combine-lines: 1,4,5

  k := 0;
  for i in 1:1000 loop
    k := k + i;
  end for;
  k

A nested loop summing reals and integers:

.. omc-mos ::
  :combine-lines: 1,2,9

  g := 0.0;
  h := 5;
  for i in {23.0,77.12,88.23} loop
    for j in i:0.5:(i+1) loop
      g := g + j;
      g := g + h / 2;
    end for;
    h := h + g;
  end for;

By putting two (or more) variables or assignment statements separated by
semicolon(s), ending with a variable, one can observe more than one
variable value:

.. omc-mos ::

  h; g

A for-loop with vector traversal and concatenation of string elements:

.. omc-mos ::
  :combine-lines: 1,2,3,6,7

  i:="";
  lst := {"Here ", "are ","some ","strings."};
  s := "";
  for i in lst loop
    s := s + i;
  end for;
  s

Normal while-loop with concatenation of 10 "abc " strings:

.. omc-mos ::
  :combine-lines: 1,2,6,7

  s:="";
  i:=1;
  while i<=10 loop
    s:="abc "+s;
    i:=i+1;
  end while;
  s

A simple if-statement. By putting the variable last, after the
semicolon, its value is returned after evaluation:

.. omc-mos ::

  if 5>2 then a := 77; end if; a

An if-then-else statement with elseif:

.. omc-mos ::
  :combine-lines: 7

  if false then
    a := 5;
  elseif a > 50 then
    b:= "test"; a:= 100;
  else
    a:=34;
  end if;

Take a look at the variables a and b:

.. omc-mos ::

  a;b

Variables, Functions, and Types of Variables
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

Assign a vector to a variable:

.. omc-mos ::

  a:=1:5

Type in a function:

.. omc-loadstring ::

  function mySqr
    input Real x;
    output Real y;
  algorithm
    y:=x*x;
  end mySqr;

Call the function:

.. omc-mos ::

  b:=mySqr(2)

Look at the value of variable a:

.. omc-mos ::

  a

Look at the type of a:

.. omc-mos ::

  typeOf(a)

Retrieve the type of b:

.. omc-mos ::

  typeOf(b)

What is the type of mySqr? Cannot currently be handled.

.. omc-mos ::

  typeOf(mySqr)

List the available variables:

.. omc-mos ::

  listVariables()

Clear again:

.. omc-mos ::

  clear()

Getting Information about Error Cause
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

Call the function getErrorString() in order to get more information
about the error cause after a simulation failure:

.. omc-mos ::

  getErrorString()

.. _alternative-output-formats :

Alternative Simulation Output Formats
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

There are several output format possibilities, with mat being the
default. plt and mat are the only formats that allow you to use the
val() or plot() functions after a simulation. Compared to the speed of
plt, mat is roughly 5 times for small files, and scales better for
larger files due to being a binary format. The csv format is roughly
twice as fast as plt on data-heavy simulations. The plt format allocates
all output data in RAM during simulation, which means that simulations
may fail due applications only being able to address 4GB of memory on
32-bit platforms. Empty does no output at all and should be by far the
fastest. The csv and plt formats are suitable when using an external
scripts or tools like gnuplot to generate plots or process data. The mat
format can be post-processed in `MATLAB <http://www.mathworks.com/products/matlab>`_
or `Octave <http://www.gnu.org/software/octave/>`_.

>>> simulate(... , outputFormat="mat")
>>> simulate(... , outputFormat="csv")
>>> simulate(... , outputFormat="plt")
>>> simulate(... , outputFormat="empty")

It is also possible to specify which variables should be present in the
result-file. This is done by using `POSIX Extended Regular Expressions <http://en.wikipedia.org/wiki/Regular_expression>`_.
The given expression must match the full variable name
(^ and $ symbols are automatically added to the given regular
expression).

// Default, match everything

>>> simulate(... , variableFilter=".*")

// match indices of variable myVar that only contain the numbers using
combinations

// of the letters 1 through 3

>>> simulate(... , variableFilter="myVar\\\[[1-3]*\\\]")

// match x or y or z

>>> simulate(... , variableFilter="x|y|z")

Using External Functions
~~~~~~~~~~~~~~~~~~~~~~~~

See Chapter :ref:`interop-c` for more information about calling functions in other
programming languages.

Using Parallel Simulation via OpenMP Multi-Core Support
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

Faster simulations on multi-core computers can be obtained by using a
new OpenModelica feature that automatically partitions the system of
equations and schedules the parts for execution on different cores using
shared-memory OpenMP based execution. The speedup obtained is dependent
on the model structure, whether the system of equations can be
partitioned well. This version in the current OpenModelica release is an
experimental version without load balancing. The following command, not
yet available from the OpenModelica GUI, will run a parallel simulation
on a model:

>>> omc -d=openmp model.mo

Loading Specific Library Version
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

There exist many different versiosn of Modelica libraries which are not
compatible. It is possible to keep multiple versions of the same library
stored in the directory given by calling getModelicaPath(). By calling
loadModel(Modelica,{"4.1.0"}), OpenModelica will search for a directory
called "Modelica 4.1.0" or a file called "Modelica 4.1.0.mo". It is possible
to give several library versions to search for, giving preference for a
pre-release version of a library if it is installed. If the searched
version is "default", the priority is: no version name (Modelica), main
release version (Modelica 4.1.0), pre-release version (Modelica 4.1.0-beta.1)
and unordered versions (Modelica Special Release).

The loadModel command will also look at the uses annotation of the
top-level class after it has been loaded. Given the following package,
Complex 4.1.0 and ModelicaServices 4.1.0 will also be loaded into the AST
automatically.

.. omc-loadstring ::

  package Modelica
    annotation(uses(Complex(version="4.1.0"),
    ModelicaServices(version="4.1.0")));
  end Modelica;

.. omc-mos ::

  clear()

Packages will also be loaded if a model has a uses-annotation:

.. omc-loadstring ::

  model M
    annotation(uses(Modelica(version="4.1.0")));
  end M;

.. omc-mos ::
  :parsed:

  instantiateModel(M)

Packages will also be loaded by looking at the first identifier in the path:

.. omc-mos ::
  :parsed:
  :clear:

  instantiateModel(Modelica.Electrical.Analog.Basic.Ground)

Calling the Model Query and Manipulation API
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

OpenModelica has an external API (application programming interface)
which returns information about models and/or allows manipulation of
models. Calls to these functions can be done interactively as below, but
more typically by program clients to the OpenModelica Compiler (OMC)
server. Current examples of such clients are OMNotebook, the OMEdit
graphic model editor, etc. This API is untyped for performance reasons,
i.e., no type checking and minimal error checking is done on the calls.
The results of a call is returned as a text string in Modelica syntax
form, which the client has to parse. An example parser in C++ is
available in the OMNotebook source code.

Below we show a few calls on the previously simulated BouncingBall
model. The full documentation on this API is in :ref:`scripting-api`.
First we load and list the model again to show its structure:

.. omc-mos ::
  :clear:
  :parsed:

  loadFile(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/BouncingBall.mo");
  list(BouncingBall)

Different kinds of calls with returned results:

.. omc-mos ::
  :erroratend:

  getClassRestriction(BouncingBall)
  getClassInformation(BouncingBall)
  isFunction(BouncingBall)
  existClass(BouncingBall)
  getComponents(BouncingBall)
  getConnectionCount(BouncingBall)
  getInheritanceCount(BouncingBall)
  getComponentModifierValue(BouncingBall,e)
  getComponentModifierNames(BouncingBall,"e")
  getClassRestriction(BouncingBall)
  getVersion() // Version of the currently running OMC

Quit OpenModelica
~~~~~~~~~~~~~~~~~

Leave and quit OpenModelica:

>>> quit()

Summary of Commands for the Interactive Session Handler
-------------------------------------------------------

The following is the complete list of commands currently available in
the interactive session hander.

simulate(\ *modelname*) Translate a model named *modelname* and simulate
it.

| simulate(\ *modelname*\ [,startTime=<*Real*\ >][,stopTime=<*Real*\ >][,numberOfIntervals
| =<*Integer*\ >][,outputInterval=<*Real*\ >][,method=<*String*\ >]
| [,tolerance=<*Real*\ >][,fixedStepSize=<*Real*\ >]
| [,outputFormat=<*String*\ >]) Translate and simulate a model, with
  optional start time, stop time, and optional number of simulation
  intervals or steps for which the simulation results will be computed.
  More intervals will give higher time resolution, but occupy more space
  and take longer to compute. The default number of intervals is 500. It
  is possible to choose solving method, default is “auto”, “cvode”, “dassl”,
  “ida”, gbode and “euler” are also available. Output format “mat” is default. “plt”
  and “mat” (MATLAB) are the only ones that work with the val() command,
  “csv” (comma separated values) and “empty” (no output) are also
  available (see section :ref:`alternative-output-formats`).

plot(\ *vars*) Plot the variables given as a vector or a scalar, e.g.
plot({x1,x2}) or plot(x1).

plotParametric(\ *var1*, *var2*) Plot var2 relative to var1 from the
most recently simulated model, e.g. plotParametric(x,y).

cd() Return the current directory.

cd(\ *dir*) Change directory to the directory given as string.

clear() Clear all loaded definitions.

clearVariables() Clear all defined variables.

instantiateModel(\ *modelname*)Performs code instantiation of a
model/class and return a string containing the flat class definition.

list() Return a string containing all loaded class definitions.

list(\ *modelname*) Return a string containing the class definition of
the named class.

listVariables() Return a vector of the names of the currently defined
variables.

loadModel(\ *classname*) Load model or package of name *classname* from
the path indicated by the environment variable OPENMODELICALIBRARY.

loadFile(\ *str*) Load Modelica file (.mo) with name given as string
argument *str*.

readFile(\ *str*) Load file given as string *str* and return a string
containing the file content.

runScript(\ *str*) Execute script file with file name given as string
argument *str*.

system(\ *str*) Execute *str* as a system(shell) command in the
operating system; return integer success value. Output into stdout from
a shell command is put into the console window.

typeOf(\ *variable*) Return the type of the *variable* as a string.

saveModel(\ *str*,\ *modelname*) Save the model/class with name
*modelname* in the file given by the string argument *str*.

val(\ *variable,timePoint*) Return the (interpolated) value of the
*variable* at time *timePoint*.

help() Print this helptext (returned as a string).

quit() Leave and quit the OpenModelica environment

.. _multiple-installations :

Installing Several OpenModelica Versions on Windows
---------------------------------------------------

Different OpenModelica versions can be installed side by side on Windows, for example the latest
release and a nightly build. Each version has its own installation directory, its own folder in the
Start Menu and its own entry in the list of installed programs, so start the OMEdit of the version you
want to work with from its Start Menu folder. The libraries installed with the
:ref:`package manager <packagemanagement>` are shared by all versions.

The installer asks for which users OpenModelica is installed. Administrators can install it for all
users, by default in :code:`C:\\Program Files`. Everyone can install it only for themselves, by default
in :code:`%LOCALAPPDATA%\\Programs`.

When a version is installed, the installer looks at what is already there:

- the same version is uninstalled first,
- a release from before side by side installations were possible can be uninstalled or kept. If it
  is kept, uninstalling it later removes the :code:`OPENMODELICAHOME` environment variable and the
  association of the :code:`.mo` files, also if they belong to another version,
- another nightly build can be uninstalled or kept when a nightly build is installed,
- any other version is kept.

The component *Default installation* of the installer, which is selected by default, makes the
installed version the default one: the :code:`.mo` and :code:`.onb` files are opened with it and the
environment variable :code:`OPENMODELICAHOME` points to it. When the default version is uninstalled,
one of the remaining versions takes over.

OpenModelica itself does not need :code:`OPENMODELICAHOME`: omc and OMEdit use the installation
they are started from. The variable is used by the clients which have to find OpenModelica, such as
:ref:`OMPython <ompython>`, :ref:`OMJulia <omjulia>` and :ref:`OMMatlab <ommatlab>`. To let them use
another version than the default one, the installer also sets one environment variable for each
installed version, :code:`OPENMODELICAHOME_<version>`, where every character of the version that is
not a letter or a digit is replaced by an underscore:

.. list-table::
   :header-rows: 1

   * - Version
     - Environment variable
   * - 1.27.0
     - :code:`OPENMODELICAHOME_1_27_0`
   * - 1.28.0-dev-1962-g6e348e217c
     - :code:`OPENMODELICAHOME_1_28_0_dev_1962_g6e348e217c`

OMPython, OMJulia and OMMatlab accept the version to use, see their chapters. They look for
OpenModelica in this order: the installation or omc given explicitly, the version given explicitly,
:code:`OPENMODELICAHOME`, the newest version found in the :code:`OPENMODELICAHOME_<version>`
variables, and omc in the :code:`PATH`.

The installer can be run without user interaction with the options:

- :code:`/S` silent installation. The same version and a release from before side by side
  installations were possible are uninstalled, anything else is kept.
- :code:`/AllUsers` or :code:`/CurrentUser` install for all users or only for the current user. The
  default is all users if the installer has administrator rights.
- :code:`/REMOVENIGHTLIES` together with :code:`/S`: uninstall the other nightly builds when a nightly build is installed.
- :code:`/DEFAULT=0` do not make the installed version the default one.
- :code:`/D=<directory>` the installation directory; it has to be the last option and is not quoted.

.. _code-generators-and-c-compilers :

Code Generators and C Compilers
-------------------------------

To simulate a model, omc generates code for it and makes a simulation executable from that code.
Two flags of omc control this:

- :ref:`--simCodeTarget <omcflag-simCodeTarget>` selects the code generator. In OMEdit, it is
  *Target Language* in *Tools > Options > Simulation* (see :ref:`omedit-options-simulation`).
- :ref:`--target <omcflag-target>` selects the C compiler toolchain. Only the code generators that
  need a C compiler use it. In OMEdit, it is *Target Build*.

In a script, set them before the simulation:

.. code-block:: modelica

  setCommandLineOptions("--simCodeTarget=cranelift");

.. _code-generators :

Code Generators
~~~~~~~~~~~~~~~

.. list-table::
   :header-rows: 1
   :widths: 14 36 22 14 14

   * - :code:`--simCodeTarget`
     - Use it for
     - omc generates
     - Simulation runtime
     - Needs a C compiler
   * - :code:`C` (the default)
     - Code that is compiled on another platform, mostly source code FMUs
     - C code
     - C
     - Yes
   * - :code:`cranelift`
     - Fast code generation: the shortest time from a changed model to its result
     - Machine code, with Cranelift
     - C
     - No
   * - :code:`llvm`
     - Fast code: the shortest simulation time. For code that runs many times, e.g. in an FMU or
       in a parameter sweep
     - Machine code, with LLVM
     - C
     - No
   * - :code:`wasm-jit`
     - A simulation in a sandbox, and :ref:`OpenModelica in the web browser <webbrowser>`
     - WebAssembly, which omc compiles and runs
     - Rust
     - No
   * - :code:`C+Rust`
     - The Rust simulation runtime without WebAssembly
     - The same C code as :code:`C`
     - Rust
     - Yes
   * - :code:`C.new`
     - The code of :code:`cranelift` and :code:`llvm` as C code
     - C code
     - C
     - Yes
   * - :code:`Cpp`
     - The C++ simulation runtime
     - C++ code
     - C++
     - Yes, a C++ compiler

:code:`cranelift`, :code:`llvm` and :code:`wasm-jit` make the executable code in omc. A simulation
with them needs no C compiler and no make. :code:`cranelift` and :code:`llvm` link the model with
the linker lld, which is a part of OpenModelica.

External C code is the exception:

- A model that calls an external function with an :code:`Include` annotation needs a C compiler
  with every code generator. omc compiles the C code of the annotation with it.
- With :code:`wasm-jit`, a model that calls an external function from a static library also needs
  a C compiler.

The external functions of the Modelica Standard Library need no C compiler: they are a part of the
simulation runtime.

To export an FMU (:code:`buildModelFMU`, or *File > Export > FMU* in OMEdit):

- :code:`cranelift` and :code:`llvm` build the binaries of the FMU without a C compiler, also for
  other platforms than the one that omc runs on (see :ref:`fmitlm-export-options`). The FMU has no
  source code. The C code of :code:`Include` annotations is compiled with the C compiler of the
  model for the platform that omc runs on. For another platform, it is compiled with the cross
  compiler of the platform in PATH: :code:`x86_64-linux-gnu`, :code:`aarch64-linux-gnu`,
  :code:`x86_64-windows-msvc`, :code:`aarch64-windows-msvc`, :code:`x86_64-apple-darwin`,
  :code:`aarch64-apple-darwin` or :code:`x86_64-freebsd`, followed by :code:`-cc`, :code:`-gcc` or :code:`-clang`.
- :code:`wasm-jit` needs no C compiler. The FMU contains only WebAssembly, thus all external
  functions of the model must be available as WebAssembly. If an external function is only
  available as native code, export the FMU with :code:`cranelift` or :code:`llvm`.
- :code:`C`, :code:`C+Rust` and :code:`Cpp` build the FMU with the C compiler toolchain, and
  :code:`C` and :code:`C+Rust` also use CMake. A source code FMU needs :code:`C`.

The value :code:`None` generates no code.

.. _c-compiler-toolchains :

C Compiler Toolchains
~~~~~~~~~~~~~~~~~~~~~

The code generators that need a C compiler build the model with make and the C compiler of the
toolchain that :code:`--target` selects:

.. list-table::
   :header-rows: 1

   * - :code:`--target`
     - Linux and macOS
     - Windows
   * - :code:`clang`
     - clang and make (the default)
     - clang and make of MinGW (MSYS2 or llvm-mingw)
   * - :code:`msvc`
     - Not available
     - Visual Studio (the default)
   * - :code:`wsl`
     - Not available
     - clang and make in the Windows Subsystem for Linux. The simulation also runs there.

FMU export also needs CMake.

- Linux: the :code:`.deb` and :code:`.rpm` packages of OpenModelica install clang and make.
  For another installation, install them with the package manager of the distribution, together
  with cmake for FMU export. In Ubuntu:

  .. code-block:: bash

    sudo apt install clang make cmake

- macOS: install the Xcode command-line tools, which have clang and make:

  .. code-block:: bash

    xcode-select --install

- Windows: see :ref:`windows-c-compilers`.

The C compiler is :code:`clang`, and :code:`cl` with :code:`--target=msvc`. To use another one, set
it with :code:`setCompiler`, or with *C Compiler* in OMEdit. For the code generator :code:`Cpp`,
:code:`setCXXCompiler` or *CXX Compiler* sets the C++ compiler.

.. _windows-c-compilers :

C Compilers on Windows
----------------------

OpenModelica for Windows has no C compiler. The code generators :code:`cranelift`, :code:`llvm` and
:code:`wasm-jit` simulate and export FMUs without one, see :ref:`code-generators`. The other code
generators need one of the toolchains below. Select it with the flag
:ref:`--target <omcflag-target>` of omc, e.g. :code:`setCommandLineOptions("--target=clang")` in a
script, or in OMEdit with *Target Build* in *Tools > Options > Simulation* (see
:ref:`omedit-options-simulation`). When the selected toolchain is not installed, the simulation
stops with a message that lists the ways this installation of OpenModelica can build the model.

.. list-table::
   :header-rows: 1

   * - omc flag
     - OMEdit *Target Build*
     - Needs
   * - :code:`--target=msvc` (the default)
     - *Visual Studio (msvc)*
     - :ref:`Visual Studio or the Build Tools for Visual Studio <windows-c-compiler-msvc>`
   * - :code:`--target=clang`
     - *MinGW (MSYS2, llvm-mingw)*
     - :ref:`MSYS2 or llvm-mingw <windows-c-compiler-clang>`
   * - :code:`--target=wsl`
     - *WSL (Linux)*
     - :ref:`WSL and the Linux runtime for WSL <windows-c-compiler-wsl>`

With the code generator :code:`C`, an FMU is built with CMake and the compiler of the selected
toolchain. With :code:`--target=wsl`, it is built in WSL and has binaries for Linux.

.. _windows-c-compiler-msvc :

Visual Studio (msvc)
~~~~~~~~~~~~~~~~~~~~

1. Download Visual Studio Community or the Build Tools for Visual Studio from
   https://visualstudio.microsoft.com/downloads/.
2. In the Visual Studio Installer, select the workload *Desktop development with C++*. For FMU
   export, keep its component *C++ CMake tools for Windows*, which is selected by default:
   OpenModelica uses the cmake of Visual Studio.

OpenModelica finds Visual Studio with :code:`vswhere` and sets up its environment. When :code:`cl`
and :code:`nmake` are on the :code:`PATH` already, e.g. in a *Developer Command Prompt for Visual
Studio*, it uses them.

The C compiler is :code:`cl`, or the one set with *C Compiler* in OMEdit or with :code:`setCompiler`.
To compile with :code:`clang-cl`, add clang to Visual Studio in the Visual Studio Installer and set
the C compiler to :code:`clang-cl`. For the C++ runtime, set *CXX Compiler* or
:code:`setCXXCompiler` as well.

The C++ runtime (:code:`--simCodeTarget=Cpp`) works only with this target, and it needs Visual
Studio 2022 version 17.14 or newer.

.. _windows-c-compiler-clang :

MinGW (clang)
~~~~~~~~~~~~~

The simulation runtime of OpenModelica uses the Universal C Runtime (UCRT). MinGW toolchains that
use the UCRT can link it. Install one of them:

- MSYS2 from https://www.msys2.org, in the default directory :code:`C:\\msys64`. In the *MSYS2
  UCRT64* shell, install clang, make and cmake:

  .. code-block:: bash

    pacman -S mingw-w64-ucrt-x86_64-clang mingw-w64-ucrt-x86_64-make mingw-w64-ucrt-x86_64-cmake

  Or in the *MSYS2 CLANG64* shell:

  .. code-block:: bash

    pacman -S mingw-w64-clang-x86_64-clang mingw-w64-clang-x86_64-make mingw-w64-clang-x86_64-cmake

- llvm-mingw from https://github.com/mstorsjo/llvm-mingw/releases. Unzip the archive for the UCRT,
  :code:`llvm-mingw-<version>-ucrt-x86_64.zip`, and add its :code:`bin` directory to the
  :code:`PATH`.

The C compiler is clang, or the one set with *C Compiler* in OMEdit or with :code:`setCompiler`.
OpenModelica looks for it in this order:

1. :code:`clang64\\bin` and :code:`ucrt64\\bin` of :code:`%OMDEV%\\tools\\msys` and of :code:`C:\\msys64`,
2. the :code:`PATH`. A clang on the :code:`PATH` that compiles for MSVC, such as that of Visual Studio
   or of the LLVM installer, is skipped.

When there is no clang, gcc is used. :code:`mingw32-make` and, for FMU export, :code:`cmake` come
from the same directory or from the :code:`PATH`. Toolchains that use :code:`msvcrt.dll` instead of
the UCRT, such as MSYS2 MINGW64, cannot link the simulation runtime. With them, the compilation stops
with an error.

.. _windows-c-compiler-wsl :

WSL (wsl)
~~~~~~~~~

The model is compiled and simulated in Linux, in the Windows Subsystem for Linux (WSL), with the
Linux runtime of OpenModelica. This needs:

1. The Linux runtime for WSL. In the installer, it is the component *Linux runtime for WSL*, which
   is not selected by default.
2. WSL with Ubuntu 22.04 or a newer Linux distribution. In PowerShell:

   .. code-block:: powershell

     wsl --install Ubuntu

3. make, the C compiler and, for FMU export, cmake in the distribution. In Ubuntu:

   .. code-block:: bash

     sudo apt install make clang cmake

The external C libraries of Modelica libraries must have Linux binaries
(:code:`Resources/Library/linux64`).

Running the compiler from command line
--------------------------------------

The OpenModelica compiler can also be used from command line, in Windows cmd.exe or a Unix shell.
The following examples assume omc is on the PATH; if it is not, you can run :code:`C:\\OpenModelica 1.16.0\\build\\bin\\omc.exe` or similar (depending on where you installed OpenModelica).

Example Session 1 - obtaining information about command line parameters
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

.. command-output :: omc --help
  :ellipsis: 6,-2

Example Session 2 - create an TestModel.mo file and run omc on it
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

.. literalinclude:: TestModel.mo
  :language: modelica

.. command-output :: omc TestModel.mo

Example Session 3 - create a mos-script and run omc on it
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

.. literalinclude:: TestScript.mos
  :language: modelica

.. command-output :: omc TestScript.mos

In order to obtain more information from the compiler one can use the
command line options **--showErrorMessages -d=failtrace** when running
the compiler:

.. command-output :: omc --showErrorMessages -d=failtrace TestScript.mos
  :ellipsis: 4,-4
