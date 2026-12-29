##############################
Optimization with OpenModelica
##############################

The following facilities for model-based optimization are provided with
OpenModelica:

-  :ref:`builtin-dynamic-optimization` using dynamic optimization is the recommended way
   of performing dynamic optimization with OpenModelica.

-  For static (design) optimization and parameter studies, use
   :ref:`OMSens <omsens>`, or run the simulations from a script with
   :ref:`ompython` or :ref:`omjulia` together with an external optimizer.

.. include:: OM_DOWithAnnotations.rst

****************************************************************
Built-in Dynamic Optimization using Optimica language extensions
****************************************************************

*Note: this is a very short preliminary description which soon will be
considerably improved.*

OpenModelica provides builtin dynamic optimization of models by using
the powerful symbolic machinery of the OpenModelica compiler for more
efficient and automatic solution of dynamic optimization problems.

The builtin dynamic optimization allows users to define optimal control
problems (OCP) using the Modelica language for the model and the
optimization language extension called Optimica (currently partially
supported) for the optimization part of the problem. This is used to
solve the underlying dynamic optimization model formulation using
collocation methods, using a single execution instead of multiple
simulations as in a parameter sweep.

For more detailed information regarding background and methods, see
:cite:`openmodelica.org:bernhard:modelica:2012,openmodelica.org:Ruge:modelica:2014`

Compiling the Modelica code
===========================

Before starting the optimization the model should be symbolically
instantiated by the compiler in order to get a single flat system of
equations. The model variables should also be scalarized. The compiler
frontend performs this, including syntax checking, semantics and type
checking, simplification and constant evaluation etc. are applied. Then
the complete flattened model can be used for initialization, simulation
and last but not least for model-based dynamic optimization.

The OpenModelica command optimize(ModelName) from OMShell or OMNotebook
runs immediately the optimization. The generated result file can be
read in and visualized with OMEdit or within OMNotebook.

An Example
==========

In this section, a simple optimal control problem will be solved. When
formulating the optimization problems, models are expressed in the
Modelica language and optimization specifications. The optimization
language specification allows users to formulate dynamic optimization
problems to be solved by a numerical algorithm. It includes several
constructs including a new specialized class optimization, a constraint
section, startTime, finalTime etc. See the optimal control problem for
batch reactor model below.

Create a new file named :ref:`BatchReactor.mo` and save it in you working
directory. Notice that this model contains both the dynamic system to be
optimized and the optimization specification.

Once we have formulated the undelying optimal control problems, we can
run the optimization by using OMShell, OMNotebook, OMEdit using
command line terminals similar to the options described below:

.. omc-mos ::

  setCommandLineOptions("-g=Optimica");

.. omc-loadstring ::
  :caption: BatchReactor.mo
  :name: BatchReactor.mo

  model BatchReactor
    Real x1(start =1, fixed=true, min=0, max=1);
    Real x2(start =0, fixed=true, min=0, max=1);
    input Real u(min=0, max=5);
  equation
    der(x1) = -(u+u^2/2)*x1;
    der(x2) = u*x1;
  end BatchReactor;

.. omc-loadstring ::

  optimization nmpcBatchReactor(objective=-x2)
    extends BatchReactor;
  end nmpcBatchReactor;

.. omc-mos ::

  optimize(nmpcBatchReactor, numberOfIntervals=16, stopTime=1, tolerance=1e-8)

The control and state trajectories of the optimization results:

.. omc-plot :: nmpc
  :caption: Optimization results for Batch Reactor model - input and state variables.

  u
  x1
  x2

Initial Guess and Scaling
=========================

The optimizer starts from an initial guess of all trajectories. By default
this is a simulation in which the inputs keep their ``start`` values. If the
model cannot be simulated with these inputs until the stop time, the
optimization ends with an error message. Then give the inputs other ``start``
values, or use ``-ipopt_init=const`` for a guess with constant trajectories.

The ``nominal`` attributes scale the optimization problem. Set them for the
inputs, the states and the objective if their values are far from 1:

.. code-block :: modelica

  input Real force(min = 0, start = 250, nominal = 500);
  Real energy(nominal = 1e5) "to be minimized";

Different Options for the Optimizer IPOPT
=========================================

.. table :: New meanings of the usual simualtion options for Ipopt.

  +-----------------------+-------------------------+-------------------------+
  | numberOfIntervals     |                         | collocation intervals   |
  +-----------------------+-------------------------+-------------------------+
  | startTime, stopTime   |                         | time horizon            |
  +-----------------------+-------------------------+-------------------------+
  | tolerance = 1e-8      | e.g. 1e-8               | solver tolerance        |
  +-----------------------+-------------------------+-------------------------+
  | simflags              | all run/debug options   |                         |
  +-----------------------+-------------------------+-------------------------+

|

.. table :: New simulation options for Ipopt.

  +---------------------+------------------+-----------------------------------------+
  | -lv                 | LOG\_IPOPT       | console output                          |
  +---------------------+------------------+-----------------------------------------+
  | -ipopt\_hesse       | CONST,BFGS,NUM   | hessian approximation                   |
  +---------------------+------------------+-----------------------------------------+
  | -ipopt\_max\_iter   | number e.g. 10   | maximal number of iteration for ipopt   |
  +---------------------+------------------+-----------------------------------------+
  | externalInput.csv   |                  | input guess                             |
  +---------------------+------------------+-----------------------------------------+

.. omc-reset ::

.. bibliography:: openmodelica.bib extrarefs.bib
  :filter: docname in docnames
