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

#ifndef INSTANCEDEPTHTEST_H
#define INSTANCEDEPTHTEST_H

#include <QObject>

/*!
 * \brief The InstanceDepthTest class
 * Opens a diagram with --instanceAPIDepth and prints the instance API profile.
 * OMEDIT_BENCH_LIBS, OMEDIT_BENCH_FILE, OMEDIT_BENCH_MODEL and OMEDIT_BENCH_DEPTH select what is opened.
 * OMEDIT_BENCH_IMAGES is a directory that gets the images of the diagrams, to compare the depths.
 */
class InstanceDepthTest: public QObject
{
  Q_OBJECT

private slots:
  void initTestCase();
  void openDiagram();
  void exportImages();
  void showElement();
  void cleanupTestCase();
};

#endif // INSTANCEDEPTHTEST_H
