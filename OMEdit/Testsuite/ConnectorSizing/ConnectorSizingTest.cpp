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

#include "ConnectorSizingTest.h"
#include "Util.h"
#include "MainWindow.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Modeling/ModelWidgetContainer.h"
#include "Element/Element.h"
#include "Annotations/LineAnnotation.h"

#include <QFile>

static const char* packageName = "ConnectorSizingTest";
static const char* className = "ConnectorSizingTest.M";

OMEDITTEST_MAIN(ConnectorSizingTest)

static GraphicsView* openDiagram()
{
  LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(className);
  if (!pLibraryTreeItem) {
    return nullptr;
  }
  MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
  if (!pLibraryTreeItem->getModelWidget()) {
    return nullptr;
  }
  return pLibraryTreeItem->getModelWidget()->getDiagramGraphicsView();
}

static LineAnnotation* createConnection(GraphicsView *pGraphicsView, Element *pStartElement, Element *pEndElement)
{
  LineAnnotation *pLineAnnotation = new LineAnnotation(LineAnnotation::ConnectionType, pStartElement, pGraphicsView);
  pLineAnnotation->setEndElement(pEndElement);
  pLineAnnotation->addPoint(pStartElement->mapToScene(pStartElement->boundingRect().center()));
  pLineAnnotation->addPoint(pEndElement->mapToScene(pEndElement->boundingRect().center()));
  pLineAnnotation->setStartElementName(pGraphicsView->getConnectorName(pStartElement));
  pLineAnnotation->setEndElementName(pGraphicsView->getConnectorName(pEndElement));
  return pLineAnnotation;
}

static bool connectPorts(GraphicsView *pGraphicsView, const QString &startElementName, const QString &endElementName)
{
  ModelWidget *pModelWidget = pGraphicsView->getModelWidget();
  Element *pStartElement = pModelWidget->getConnectorElement(pGraphicsView->getElementObject(startElementName), "ports");
  Element *pEndElement = pModelWidget->getConnectorElement(pGraphicsView->getElementObject(endElementName), "ports");
  if (!pStartElement || !pEndElement) {
    return false;
  }
  return pGraphicsView->addConnectionHelper(createConnection(pGraphicsView, pStartElement, pEndElement));
}

void ConnectorSizingTest::initTestCase()
{
  QVector<QPair<QString, QString> > libraries;
  libraries.append(qMakePair(QString("Modelica"), QString("default")));
  MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->addModelicaLibraries(libraries);
  // Open a copy since OMEdit saves the changed package on close.
  QVERIFY(mTemporaryDir.isValid());
  const QString fileName = mTemporaryDir.filePath("ConnectorSizingTest.mo");
  QVERIFY(QFile::copy(QFINDTESTDATA("ConnectorSizingTest.mo"), fileName));
  MainWindow::instance()->getLibraryWidget()->openFile(fileName);
  if (!MainWindow::instance()->getOMCProxy()->existClass(packageName)) {
    QFAIL(QString("Failed to load file %1").arg(fileName).toStdString().c_str());
  }
}

void ConnectorSizingTest::addConnections()
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  GraphicsView *pGraphicsView = openDiagram();
  QVERIFY(pGraphicsView);

  QVERIFY(connectPorts(pGraphicsView, "boundary", "volume"));
  QCOMPARE(pOMCProxy->getElementModifierValue(className, "boundary.nPorts"), QString("1"));
  QCOMPARE(pOMCProxy->getElementModifierValue(className, "volume.nPorts"), QString("1"));

  QVERIFY(connectPorts(pGraphicsView, "boundary1", "volume"));
  QCOMPARE(pOMCProxy->getElementModifierValue(className, "boundary1.nPorts"), QString("1"));
  QCOMPARE(pOMCProxy->getElementModifierValue(className, "volume.nPorts"), QString("2"));

  const QString classText = pOMCProxy->list(className);
  QVERIFY(classText.contains("connect(boundary.ports[1], volume.ports[1])"));
  QVERIFY(classText.contains("connect(boundary1.ports[1], volume.ports[2])"));
}

void ConnectorSizingTest::invalidConnection()
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  GraphicsView *pGraphicsView = openDiagram();
  QVERIFY(pGraphicsView);
  Element *pStartElement = pGraphicsView->getModelWidget()->getConnectorElement(pGraphicsView->getElementObject("boundary"), "ports");
  Element *pEndElement = pGraphicsView->getElementObject("bus");
  QVERIFY(pStartElement && pEndElement);

  const QString nPorts = pOMCProxy->getElementModifierValue(className, "boundary.nPorts");
  const int connectionCount = pOMCProxy->getConnectionCount(className);
  const int viewConnectionCount = pGraphicsView->getConnectionsList().size();
  LineAnnotation *pLineAnnotation = createConnection(pGraphicsView, pStartElement, pEndElement);
  // in is a keyword, so omc refuses the connection.
  pLineAnnotation->setEndElementName("bus.in");
  QVERIFY(!pGraphicsView->addConnectionHelper(pLineAnnotation));
  QVERIFY(!pGraphicsView->getConnectionsList().contains(pLineAnnotation));
  QCOMPARE(pGraphicsView->getConnectionsList().size(), viewConnectionCount);
  QCOMPARE(pOMCProxy->getConnectionCount(className), connectionCount);
  QCOMPARE(pOMCProxy->getElementModifierValue(className, "boundary.nPorts"), nPorts);
  delete pLineAnnotation;
}

void ConnectorSizingTest::cleanupTestCase()
{
  // Unload the changed package without asking to save it.
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  LibraryTreeItem *pLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(packageName);
  if (pLibraryTreeItem) {
    pLibraryTreeModel->unloadClass(pLibraryTreeItem, false);
  }
  MainWindow::instance()->close();
}
