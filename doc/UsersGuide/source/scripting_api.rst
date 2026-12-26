:tocdepth: 2

.. _scripting-api :

Scripting API
~~~~~~~~~~~~~

The scripting commands of OpenModelica are useful for loading and saving
classes, simulating models, reading and storing data, plotting of results,
and various other tasks.

Running Scripting Commands
##########################

There are several ways to run scripting commands:

-  From the command line: ``omc script.mos`` runs the commands in the file ``script.mos`` and prints the value of
   each command. To run a script from another script, use ``runScript("script.mos")``.
-  In OMShell, in a cell of :ref:`OMNotebook <omnotebook>`, or in the *OpenModelica Compiler CLI* of OMEdit.
-  From :ref:`Python <ompython>`, :ref:`Julia <omjulia>`, :ref:`MATLAB <ommatlab>` or
   :ref:`other programs <omc-zeromq>`.

This script loads a library, simulates a model, and reads the results:

.. code-block :: modelica

  loadModel(Modelica);
  getErrorString();
  simulate(Modelica.Electrical.Analog.Examples.Rectifier, stopTime=0.1);
  getErrorString();
  val(Losses, 0.1);
  readSimulationResult("Modelica.Electrical.Analog.Examples.Rectifier_res.mat", {time, Losses}, 0);

-  ``loadModel`` loads an installed library (see :ref:`packagemanagement`). Use ``loadFile("MyModel.mo")`` to load a
   file.
-  ``getErrorString`` returns the messages since the last call, and an empty string if there are none. Call it after
   each command that can fail.
-  ``simulate`` writes the results to a file in the current directory, and returns a record with its name and the
   messages of the simulation. ``val`` returns the value of a variable at a point in time. ``readSimulationResultVars``
   returns the names of all variables in a result file, ``readSimulationResult`` returns their values, and ``plot`` and
   ``plotAll`` show them.

Flags
#####

Three kinds of flags have an effect on a simulation:

-  *Compiler flags*, also called translation flags, control how the compiler translates a model. They are given to
   ``omc`` on the command line, or to ``setCommandLineOptions`` in a script. Separate several flags with spaces::

     setCommandLineOptions("-d=initialization --tearingMethod=minimalTearing");

   The flags stay active until ``clearCommandLineOptions()`` is called. ``-d=NAME`` activates a debug flag and
   ``-d=-NAME`` deactivates it. ``omc --help`` shows how to list all compiler flags.
-  *Simulation flags* control the simulation, for example the solver and the log messages. They are given to
   ``simulate``, or to the simulation executable. See :ref:`cruntime-simflags` for all flags::

     simulate(MyModel, simflags="-lv=LOG_STATS -s=ida");

-  *C compiler flags* are used to compile the generated C code::

     simulate(MyModel, cflags="-O2");

Types of the Arguments
######################

The arguments passed to a scripting function should follow syntactic and
typing rules for Modelica and for the scripting function in question. In
the following tables we briefly indicate the types or character of the
formal parameters to the functions by the following notation:

-  String typed argument, e.g. "hello", "myfile.mo".

-  TypeName - class, package or function name, e.g. MyClass,
       Modelica.Math.

-  VariableName - variable name, e.g. ``v1``, ``v2``, ``vars1[2].x``, etc.

-  Integer or Real typed argument, e.g. 35, 3.14, xintvariable.

-  options - optional parameters with named formal parameter passing.

OpenModelica Scripting Commands
###############################

The following are brief descriptions of the scripting commands available
in the OpenModelica environment. See also https://build.openmodelica.org/Documentation/OpenModelica.Scripting.html.
All commands are shown in alphabetical order:

.. include :: interface.inc

.. _omc-zeromq :

Using the Scripting API from Other Programs
###########################################

:ref:`OMPython <ompython>` and :ref:`OMJulia <omjulia>` start omc as a server and send scripting commands to it with
`ZeroMQ <https://zeromq.org>`_. A program in any language that has a ZeroMQ library can do the same:

#. Start the server with ``omc --interactive=zmq -z=SUFFIX``. Use a different suffix for each server, for example a UUID.
   The server uses a free port of the local host, or the one given by ``--interactivePort=PORT``.
#. Wait until the server has written its address, for example ``tcp://127.0.0.1:40721``, to the port file. This is the
   file ``openmodelica.USER.port.SUFFIX`` (on Windows ``openmodelica.port.SUFFIX``) in the directory for temporary files.
   The server deletes the file when it stops.
#. Connect a request socket (``REQ``) to the address.
#. Send a request, which is a text with one or more scripting commands, and receive the reply. The reply is the text that
   ``omc`` prints for these commands in a script. If a command fails, ``getErrorString()`` returns the messages. For a
   syntax error the reply itself is the message.
#. Send ``quit()`` to stop the server.

After ``setCommandLineOptions("--interactiveDumpFormat=json")`` the replies are JSON values.

A client in Python with the package ``pyzmq``:

.. code-block:: python

  import glob, subprocess, tempfile, time, uuid
  import zmq

  suffix = str(uuid.uuid4())
  omc = subprocess.Popen(["omc", "--interactive=zmq", "-z=" + suffix])
  while not (files := glob.glob(tempfile.gettempdir() + "/openmodelica*.port." + suffix)):
      time.sleep(0.1)

  socket = zmq.Context().socket(zmq.REQ)
  with open(files[0]) as f:
      socket.connect(f.read())

  def ask(command):
      socket.send_string(command)
      return socket.recv_string().strip()

  print(ask('loadString("model M Real x = time; end M;")'))  # true
  print(ask("getClassNames()"))                              # {M}
  print(ask("getErrorString()"))                             # ""
  ask("quit()")

Simulation Parameter Sweep
##########################

Following example shows how to update the parameters and re-run the simulation without compiling the model.

.. code-block :: modelica

  loadFile("BouncingBall.mo");
  getErrorString();
  // build the model once
  buildModel(BouncingBall);
  getErrorString();
  for i in 1:3 loop
    // We update the parameter e start value from 0.7 to "0.7 + i".
    value := 0.7 + i;
    // call the generated simulation code to produce a result file BouncingBall%i%_res.mat
    system("./BouncingBall -override=e="+String(value)+" -r=BouncingBall" + String(i) + "_res.mat");
    getErrorString();
  end for;

We used the `BouncingBall.mo <https://github.com/OpenModelica/OMCompiler/blob/master/Examples/BouncingBall.mo>`__ in the example above.
The above example produces three result files each containing different start value for *e* i.e., 1.7, 2.7, 3.7.

Examples
########

The following is an interactive session with the OpenModelica
environment including some of the abovementioned commands and examples.
Run the examples below using OMShell or OMNotebook.

We type in a very small model in the command window:

.. omc-loadstring ::

  model Test "Testing OpenModelica Scripts"
    Real x, y;
  equation
    x = 5.0+time; y = 6.0;
  end Test;

We give the command to flatten a model:

.. omc-mos ::
  :parsed:

  instantiateModel(Test)

A range expression is typed in:

.. omc-mos ::

  a:=1:10

It is multiplied by 2:

.. omc-mos ::

  a*2

The variables are cleared:

.. omc-mos ::

  clearVariables()

We print the loaded class test from its internal representation:

.. omc-mos ::
  :parsed:

  list(Test)

We get the name and other properties of a class:

.. omc-mos ::

  getClassNames()
  getClassComment(Test)
  isPartial(Test)
  isPackage(Test)
  isModel(Test)
  checkModel(Test)

The common combination of a simulation followed by getting a value and
doing a plot:

.. omc-mos ::

  simulate(Test, stopTime=3.0)
  val(x , 2.0)

.. omc-plot :: testmodel

  y

.. omc-plot :: testmodel-plotall
  :plotall:

Interactive Function Calls, Reading, and Writing
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

We enter an assignment of a vector expression, created by the range
construction expression 1:12, to be stored in the variable x. The type
and the value of the expression is returned.

.. omc-mos ::

  x := 1:12

The function bubblesort is called to sort this vector in descending
order. The sorted result is returned together with its type. Note that
the result vector is of type Real[:], instantiated as Real[12], since
this is the declared type of the function result. The input Integer
vector was automatically converted to a Real vector according to the
Modelica type coercion rules.

.. omc-mos ::

  loadFile(getInstallationDirectoryPath() + "/share/doc/omc/testmodels/bubblesort.mo")
  bubblesort(x)

Now we want to try another small application, a simplex algorithm for
optimization. First read in a small matrix containing coefficients that
define a simplex problem to be solved:

.. omc-mos ::
  :combine-lines: 8

  a := {
    {-1,-1,-1, 0, 0, 0, 0, 0, 0},
    {-1, 1, 0, 1, 0, 0, 0, 0, 5},
    { 1, 4, 0, 0, 1, 0, 0, 0, 45},
    { 2, 1, 0, 0, 0, 1, 0, 0, 27},
    { 3,-4, 0, 0, 0, 0, 1, 0, 24},
    { 0, 0, 1, 0, 0, 0, 0, 1, 4}
  }

.. omc-loadstring ::

  function pivot1
    input Real b[:,:];
    input Integer p;
    input Integer q;
    output Real a[size(b,1),size(b,2)];
  protected
    Integer M;
    Integer N;
  algorithm
    a := b;
    N := size(a,1)-1;
    M := size(a,2)-1;
    for j in 1:N loop
      for k in 1:M loop
        if j<>p and k<>q then
         a[j,k] := a[j,k]-0.3*j;
        end if;
      end for;
    end for;
    a[p,q] := 0.05;
  end pivot1;

  function misc_simplex1
    input Real matr[:,:];
    output Real x[size(matr,2)-1];
    output Real z;
    output  Integer q;
    output  Integer p;
  protected
    Real a[size(matr,1),size(matr,2)];
    Integer M;
    Integer N;
  algorithm
    N := size(a,1)-1;
    M := size(a,2)-1;
    a := matr;
    p:=0;q:=0;
    a := pivot1(a,p+1,q+1);
    while not (q==(M) or p==(N)) loop
      q := 0;
      while not (q == (M) or a[0+1,q+1]>1) loop
        q:=q+1;
      end while;
      p := 0;
      while not (p == (N) or a[p+1,q+1]>0.1) loop
        p:=p+1;
      end while;
      if (q < M) and (p < N) and(p>0) and (q>0) then
        a := pivot1(a,p,q);
      end if;
    if(p<=0) and (q<=0) then
       a := pivot1(a,p+1,q+1);
    end if;
    if(p<=0) and (q>0) then
       a := pivot1(a,p+1,q);
    end if;
    if(p>0) and (q<=0) then
       a := pivot1(a,p,q+1);
    end if;
    end while;
    z := a[1,M];
    x := {a[1,i] for i in 1:size(x,1)};
    for i in 1:10 loop
     for j in 1:M loop
      x[j] := x[j]+x[j]*0.01;
     end for;
    end for;
  end misc_simplex1;

Then call the simplex algorithm implemented as the Modelica function
simplex1. This function returns four results, which are represented as a
tuple of four return values:

.. omc-mos ::

  misc_simplex1(a)
