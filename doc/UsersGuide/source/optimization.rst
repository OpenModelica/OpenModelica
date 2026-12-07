##############################
Optimization with OpenModelica
##############################

The following facilities for model-based optimization are provided with
OpenModelica:

-  :ref:`builtin-dynamic-optimization` using dynamic optimization is the recommended way
   of performing dynamic optimization with OpenModelica.

-  :ref:`dynamic-optimization-casadi`. Use this if you want to employ the CasADi tool for
   dynamic optimization.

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

.. _dynamic-optimization-casadi :

*************************************************
Dynamic Optimization with OpenModelica and CasADi
*************************************************

OpenModelica coupling with CasADi supports dynamic optimization of
models by OpenModelica exporting the optimization problem to CasADi
which performs the optimization. In order to convey the dynamic system
model information between Modelica and CasADi, we use an XML-based model
exchange format for differential-algebraic equations (DAE). OpenModelica
supports export of models written in Modelica and the Optimization
language extension using this XML format, while CasADi supports import
of models represented in this format. This allows users to define
optimal control problems (OCP) using Modelica and Optimization language
specifications, and solve the underlying model formulation using a range
of optimization methods, including direct collocation and direct
multiple shooting.

Compiling the Modelica code
===========================

Before exporting a model to XML, the model should be symbolically
instantiated by the compiler in order to get a single flat system of
equations. The model variables should also be scalarized. The compiler
frontend performs this, including syntax checking, semantics and type
checking, simplification and constant evaluation etc. are applied. Then
the complete flattened model is exported to XML code. The exported XML
document can then be imported to CasADi for model-based dynamic
optimization.

The OpenModelica command translateModelXML(ModelName) from OMShell or
OMNotebook exports the XML. The export XML command is also
integrated with OMEdit. Select XML > Export XML the XML document is
generated in the current directory of omc. You can use the cd() command
to see the current location. After the command execution is complete you
will see that a file ModelName.xml has been exported.

Assuming that the model is defined in the modelName.mo, the model can
also be exported to an XML code using the following steps from the
terminal window:

-  Go to the path where your model file found
-  Run command omc -g=Optimica --simCodeTarget=XML Model.mo

An example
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

.. omc-mos ::
  :parsed:

  list(BatchReactor)

One we have formulated the underlying optimal control problems, we can
export the XML by using OMShell, OMNotebook, OMEdit or command
line terminals which are described in Section :ref:`xml-import-to-casadi`.

To export XML, we set the simulation target to XML:

.. omc-mos ::

  translateModelXML(BatchReactor)

This will generate an XML file named :ref:`batchreactorxml` (:numref:`batchreactorxml`)
that contains a symbolic representation of the optimal control problem
and can be inspected in a standard XML editor.

.. literalinclude :: ../tmp/BatchReactor.xml
  :name: batchreactorxml
  :caption: BatchReactor.xml
  :language: xml

.. _xml-import-to-casadi :

XML Import to CasADi via OpenModelica Python Script
===================================================

The symbolic optimal control problem representation (or just model
description) contained in BatchReactor.xml can be imported into CasADi
in the form of the SymbolicOCP class via OpenModelica python script.

The SymbolicOCP class contains symbolic representation of the optimal
control problem designed to be general and allow manipulation. For a
more detailed description of this class and its functionalities, we
refer to the API documentation of CasADi.

The following step compiles the model to an XML format, imports to
CasADi and solves an optimization problem in windows PowerShell:

1. Create a new file named BatchReactor.mo and save it in you working
   directory.

    E.g. C:\\OpenModelica1.9.2\\share\\casadi\\testmodel

2. Perform compilation and generate the XML file

   a. Go to your working directory

    E.g. cd C:\\OpenModelica1.9.2\\share\\casadi\\testmodel

a. Go to omc path from working directory and run the following command

    E.g. ..\\..\\..\\bin\\omc +s -g=Optimica --simCodeTarget=XML
    BatchReactor.mo

3. Run defaultStart.py python script from OpenModelica optimization
directory

E.g. Python.exe ..\\share\\casadi\\scripts defaultStart.py
BatchReactor.xml

The control and state trajectories of the optimization results are shown
below:

.. |casadi-input| image:: media/casadi-input.png
  :width: 40%
.. |casadi-state| image:: media/casadi-state.png
  :width: 40%

|casadi-input| |casadi-state|

.. omc-reset ::

.. bibliography:: openmodelica.bib extrarefs.bib
  :filter: docname in docnames
