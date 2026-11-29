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

/*
 * @author Adeel Asghar <adeel.asghar@liu.se>
 */

#ifndef UTIL_H
#define UTIL_H

#include <QtGlobal>
#include <QtTest/QtTest>

#include "OMEditApplication.h"

#ifndef GC_THREADS
#define GC_THREADS
#endif
#ifdef OMC_RUST_ABI
#include "omc_rust_embedding.h"
#else
extern "C" {
#include "meta/meta_modelica.h"
}
#endif

#define OMEDITTEST_MAIN(TestObject) \
static int execution_failed() \
{ \
  fflush(NULL); \
  fprintf(stderr, "Execution failed!\n"); \
  fflush(NULL); \
  exit(1); \
} \
QT_BEGIN_NAMESPACE \
QT_END_NAMESPACE \
int main(int argc, char *argv[]) \
{ \
  MMC_INIT(); \
  MMC_TRY_TOP() \
  Q_INIT_RESOURCE(resource_omedit); \
  OMEditApplication app(argc, argv, threadData, true); \
  app.setAttribute(Qt::AA_Use96Dpi, true); \
  QTEST_DISABLE_KEYPAD_NAVIGATION \
  TestObject tc; \
  QTEST_SET_MAIN_SOURCE_PATH \
  return QTest::qExec(&tc,argc, argv); \
  MMC_CATCH_TOP(execution_failed()); \
}

#define OMEDITTEST_SKIP(description) \
QSKIP(description)

class LibraryTreeItem;
namespace Util {

 bool expandLibraryTreeItemParentHierarchy(const LibraryTreeItem *pLibraryTreeItem);

} // namespace Util

#endif // UTIL_H
