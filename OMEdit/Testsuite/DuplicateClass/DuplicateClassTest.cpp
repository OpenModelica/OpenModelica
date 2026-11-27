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

#include "DuplicateClassTest.h"
#include "Util.h"
#include "MainWindow.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Modeling/ModelicaClassDialog.h"

#include <QFile>

static const char* packageName = "MainLib";
static const char* usesPackageName = "BaseLib";
static const char* className = "MainLib.MainModel";
static const char* topLevelClassName = "DuplicateClassTopLevel";

OMEDITTEST_MAIN(DuplicateClassTest)

void DuplicateClassTest::initTestCase()
{
  // Open copies since OMEdit saves the changed packages on close.
  QVERIFY(mTemporaryDir.isValid());
  foreach (const QString &name, QStringList() << usesPackageName << packageName) {
    const QString fileName = mTemporaryDir.filePath(name + ".mo");
    QVERIFY(QFile::copy(QFINDTESTDATA(name + ".mo"), fileName));
    MainWindow::instance()->getLibraryWidget()->openFile(fileName);
    if (!MainWindow::instance()->getOMCProxy()->existClass(name)) {
      QFAIL(QString("Failed to load file %1").arg(fileName).toStdString().c_str());
    }
  }
}

void DuplicateClassTest::topLevelUses()
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(className);
  QVERIFY(pLibraryTreeItem);
  DuplicateClassDialog *pDuplicateClassDialog = new DuplicateClassDialog(pLibraryTreeItem, MainWindow::instance());
  pDuplicateClassDialog->getNameTextBox()->setText(topLevelClassName);
  pDuplicateClassDialog->getPathTextBox()->clear();
  pDuplicateClassDialog->getOkButton()->click();

  QVERIFY(pOMCProxy->existClass(topLevelClassName));
  QMap<QString, QString> uses;
  foreach (const QList<QString> &library, pOMCProxy->getUses(topLevelClassName)) {
    QVERIFY(library.size() > 1);
    uses.insert(library.at(0), library.at(1));
  }
  QCOMPARE(uses.size(), 2);
  QCOMPARE(uses.value(packageName), QString("2.0.0"));
  QCOMPARE(uses.value(usesPackageName), QString("1.0.0"));
}

void DuplicateClassTest::cleanupTestCase()
{
  // Unload the classes without asking to save them.
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  foreach (const QString &name, QStringList() << topLevelClassName << packageName << usesPackageName) {
    LibraryTreeItem *pLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(name);
    if (pLibraryTreeItem) {
      pLibraryTreeModel->unloadClass(pLibraryTreeItem, false);
    }
  }
  MainWindow::instance()->close();
}
