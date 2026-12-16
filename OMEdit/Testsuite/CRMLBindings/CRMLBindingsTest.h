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

#ifndef CRMLBINDINGSTEST_H
#define CRMLBINDINGSTEST_H

#include <QObject>

#include "CRML/Bindings/BindingModel.h"

/*!
 * \brief The CRMLBindingsTest class
 * Tests the CRML bindings on the cooling system example of MODRIO D2.1.1: discovery, the resolution
 * algorithm of 3.4.5, the generated verification model and its simulation.
 */
class CRMLBindingsTest: public QObject
{
  Q_OBJECT
private:
  CRMLBindings::CrmlExternals mExternals;
  CRMLBindings::ArchitectureModel mArchitecture;
  CRMLBindings::ArchitectureModel mAllocatedArchitecture;
  CRMLBindings::ModelIndex mIndex;
  CRMLBindings::VerificationConfiguration discoveredConfiguration(const CRMLBindings::ArchitectureModel &architecture) const;
private slots:
  void initTestCase();
  void discovery();
  void discoveryFromAllocations();
  void sysmlArchitecture();
  void resolution();
  void missingObserver();
  void ambiguousInstances();
  void typeMismatch();
  void configurationRoundTrip();
  void setTargetKinds();
  void generateAndSimulate();
  void editorEndToEnd();
};

#endif // CRMLBINDINGSTEST_H
