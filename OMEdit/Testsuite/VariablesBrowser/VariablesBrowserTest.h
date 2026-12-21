/*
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
 */

#ifndef VARIABLESBROWSERTEST_H
#define VARIABLESBROWSERTEST_H

#include <QObject>

/*!
 * \brief The VariablesBrowserTest class
 * Tests the Variables Browser.
 */
class VariablesBrowserTest: public QObject
{
  Q_OBJECT
private slots:
  /*!
   * \brief arrayVariables
   * Simulates a model with --simCodeScalarize=false so that model_init.bin contains
   * array variables and checks that the array elements are in the Variables Browser.
   * See issue #16811.
   */
  void arrayVariables();
  /*!
   * \brief valueLabels
   * Checks that the curves of a Boolean and an enumeration name their values, taken
   * from a .mat or an .arrow result file. See issue #14952.
   */
  void valueLabels();
  /*!
   * \brief resultFileUnits
   * Checks that the units and display units come from the .mat result file, also
   * without a model_init.bin. See issue #14952.
   */
  void resultFileUnits();
  /*!
   * \brief overrideFile
   * Checks that the changed values go to model_override.txt and not to model_init.bin,
   * and that the Variables Browser shows them. See issue #3962.
   */
  void overrideFile();
  /*!
   * \brief reSimulate
   * Changes a parameter in the Variables Browser and re-simulates, twice, and checks
   * that the result has both changed values, given to the simulation with -overrideFile.
   * Also for wasm-jit, which reads the variables from the init file of the model.
   */
  void reSimulate_data();
  void reSimulate();
  void cleanupTestCase();
private:
  bool waitForSimulation(const QString &className);
};

#endif // VARIABLESBROWSERTEST_H
