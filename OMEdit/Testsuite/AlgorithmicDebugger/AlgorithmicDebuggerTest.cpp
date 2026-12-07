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

#include "AlgorithmicDebuggerTest.h"
#include "Util.h"
#include "MainWindow.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Debugger/GDB/CommandFactory.h"
#include "Debugger/GDB/GDBAdapter.h"
#include "Debugger/Breakpoints/BreakpointMarker.h"
#include "Debugger/Breakpoints/BreakpointsWidget.h"
#include "Debugger/StackFrames/StackFramesWidget.h"
#include "Debugger/Locals/LocalsWidget.h"

#include <QStandardPaths>

OMEDITTEST_MAIN(AlgorithmicDebuggerTest)

namespace {
const int breakpointLine = 9;

LocalsTreeItem *findLocal(const QString &name)
{
  LocalsTreeModel *pLocalsTreeModel = MainWindow::instance()->getLocalsWidget()->getLocalsTreeModel();
  for (LocalsTreeItem *pLocalsTreeItem : pLocalsTreeModel->getRootLocalsTreeItem()->getChildren()) {
    if (pLocalsTreeItem->getDisplayName() == name) {
      return pLocalsTreeItem;
    }
  }
  return nullptr;
}
}

void AlgorithmicDebuggerTest::initTestCase()
{
  if (QStandardPaths::findExecutable("gdb").isEmpty()) {
    QSKIP("gdb is not installed.");
  }
  MainWindow::instance()->getLibraryWidget()->openFile(QFINDTESTDATA("AlgorithmicDebuggerTest.mo"));
}

void AlgorithmicDebuggerTest::stopAtBreakpoint()
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  LibraryTreeItem *pPackage = pLibraryTreeModel->findLibraryTreeItem("AlgorithmicDebuggerTest");
  LibraryTreeItem *pModel = pLibraryTreeModel->findLibraryTreeItem("AlgorithmicDebuggerTest.M");
  QVERIFY(pPackage && pModel);
  BreakpointsTreeModel *pBreakpointsTreeModel = MainWindow::instance()->getBreakpointsWidget()->getBreakpointsTreeModel();
  BreakpointMarker *pBreakpointMarker = new BreakpointMarker(pPackage->getFileName(), breakpointLine, pBreakpointsTreeModel);
  pBreakpointsTreeModel->insertBreakpoint(pBreakpointMarker, pPackage, pBreakpointsTreeModel->getRootBreakpointTreeItem());

  QSignalSpy suspended(GDBAdapter::instance(), &GDBAdapter::inferiorSuspended);
  MainWindow::instance()->simulateWithAlgorithmicDebugger(pModel);
  QVERIFY2(suspended.wait(300000), "gdb did not stop at the breakpoint.");

  QTreeWidget *pStackFrames = MainWindow::instance()->getStackFramesWidget()->getStackFramesTreeWidget();
  QTRY_VERIFY_WITH_TIMEOUT(pStackFrames->topLevelItemCount() > 0, 30000);
  StackFrameItem *pTopFrame = static_cast<StackFrameItem*>(pStackFrames->topLevelItem(0));
  QCOMPARE(QFileInfo(pTopFrame->getFileName()).fileName(), QStringLiteral("AlgorithmicDebuggerTest.mo"));
  QCOMPARE(pTopFrame->getLine(), QString::number(breakpointLine));

  QTRY_VERIFY_WITH_TIMEOUT(findLocal("z") && findLocal("z")->getDisplayValue() == "2", 30000);

  QSignalSpy finished(GDBAdapter::instance(), &GDBAdapter::GDBProcessFinished);
  GDBAdapter::instance()->postCommand(CommandFactory::GDBExit());
  QVERIFY(finished.wait(30000));
}

void AlgorithmicDebuggerTest::cleanupTestCase()
{
  MainWindow::instance()->close();
}
