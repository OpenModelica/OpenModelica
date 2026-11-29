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

#include "InstanceDepthTest.h"
#include "Util.h"
#include "MainWindow.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Modeling/ModelWidgetContainer.h"
#include "Modeling/Model.h"
#include "Modeling/Commands.h"
#include "OMC/OMCProxy.h"
#include "Util/Utilities.h"

OMEDITTEST_MAIN(InstanceDepthTest)

static QString benchModel()
{
  return qEnvironmentVariable("OMEDIT_BENCH_MODEL", "Modelica.Electrical.Analog.Examples.ChuaCircuit");
}

static void countElements(ModelInstance::Model *pModel, int depth, QVector<int> &expanded, QVector<int> &unexpanded)
{
  foreach (auto pElement, pModel->getElements()) {
    if (pElement->isExtend()) {
      if (pElement->getModel()) {
        countElements(pElement->getModel(), depth, expanded, unexpanded);
      }
    } else if (pElement->isComponent()) {
      if (expanded.size() <= depth) {
        expanded.resize(depth + 1);
        unexpanded.resize(depth + 1);
      }
      if (pElement->getModel() && pElement->getModel()->isUnexpanded()) {
        unexpanded[depth]++;
      } else if (pElement->getModel()) {
        expanded[depth]++;
        countElements(pElement->getModel(), depth + 1, expanded, unexpanded);
      }
    }
  }
}

static void collectComponents(ModelInstance::Model *pModel, QVector<ModelInstance::Element*> &components)
{
  foreach (auto pElement, pModel->getElements()) {
    if (pElement->isExtend() && pElement->getModel()) {
      collectComponents(pElement->getModel(), components);
    } else if (pElement->isComponent() && pElement->getModel()) {
      components.append(pElement);
    }
  }
}

void InstanceDepthTest::initTestCase()
{
  MainWindow::instance()->setNewApiProfiling(true);
  MainWindow::instance()->setNewApiDepth(qEnvironmentVariable("OMEDIT_BENCH_DEPTH", "1").toInt());
  MainWindow::instance()->setNewApiNoJson(qEnvironmentVariable("OMEDIT_BENCH_NOJSON", "0").toInt() != 0);
  MainWindow::instance()->getOMCProxy()->setOMEditDebugFlag();

  QVector<QPair<QString, QString> > libraries;
  if (!qEnvironmentVariable("OMEDIT_BENCH_FILE").isEmpty()) {
    MainWindow::instance()->getLibraryWidget()->openFile(qEnvironmentVariable("OMEDIT_BENCH_FILE"));
  }
  foreach (const QString &library, qEnvironmentVariable("OMEDIT_BENCH_LIBS", "Modelica").split(',')) {
    libraries.append(qMakePair(library, QString("default")));
  }
  MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->addModelicaLibraries(libraries);
}

void InstanceDepthTest::openDiagram()
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  LibraryTreeItem *pLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(benchModel());
  QVERIFY2(pLibraryTreeItem, "Failed to find the model.");
  QVERIFY(Util::expandLibraryTreeItemParentHierarchy(pLibraryTreeItem));

  QElapsedTimer timer;
  timer.start();
  QModelIndex modelIndex = pLibraryTreeModel->libraryTreeItemIndex(pLibraryTreeItem);
  QModelIndex proxyIndex = MainWindow::instance()->getLibraryWidget()->getLibraryTreeProxyModel()->mapFromSource(modelIndex);
  MainWindow::instance()->getLibraryWidget()->getLibraryTreeView()->libraryTreeItemDoubleClicked(proxyIndex);
  const double open = timer.elapsed() / 1000.0;

  QVERIFY(pLibraryTreeItem->getModelWidget());
  ModelInstance::Model *pModel = pLibraryTreeItem->getModelWidget()->getModelInstance();
  QVERIFY(pModel);
  QVector<int> expanded, unexpanded;
  countElements(pModel, 0, expanded, unexpanded);

  QFile profile(Utilities::tempDirectory() + "instanceApiProfiling.txt");
  QVERIFY(profile.open(QIODevice::ReadOnly));
  printf("BENCH model %s depth %d\n", qPrintable(benchModel()), MainWindow::instance()->getNewApiDepth());
  // The last four lines are the ones of the diagram, the others are of the icons in the library browser.
  const QStringList lines = QString::fromUtf8(profile.readAll()).split('\n', Qt::SkipEmptyParts);
  foreach (const QString &line, lines.mid(qMax(0, lines.size() - 4))) {
    printf("BENCH %s\n", qPrintable(line));
  }
  printf("BENCH open diagram, wall clock %.3f secs\n", open);
  for (int i = 0; i < expanded.size(); ++i) {
    printf("BENCH component level %d: %d with their class, %d left out\n", i + 1, expanded[i], unexpanded[i]);
  }
  fflush(stdout);
  QVERIFY(expanded.value(0) > 0);
}

static void saveImage(GraphicsView *pGraphicsView, const QString &fileName)
{
  // The scene is drawn, not the view: the size and the zoom of a view that is not shown mean nothing.
  const qreal scale = 4;
  const QRectF rect = pGraphicsView->scene()->itemsBoundingRect();
  QImage image(rect.isEmpty() ? QSize(1, 1) : (rect.size() * scale).toSize(), QImage::Format_ARGB32_Premultiplied);
  image.fill(QColor(Qt::white));
  if (!rect.isEmpty()) {
    QPainter painter(&image);
    painter.setRenderHint(QPainter::Antialiasing);
    pGraphicsView->scene()->render(&painter, QRectF(QPointF(0, 0), rect.size() * scale), rect);
  }
  image.mirrored(false, true).save(fileName);
}

static void saveImages(ModelWidget *pModelWidget, const QString &tag)
{
  const QString base = QString("%1/%2_%3").arg(qEnvironmentVariable("OMEDIT_BENCH_IMAGES"), benchModel(), tag);
  saveImage(pModelWidget->getIconGraphicsView(), base + "_icon.png");
  saveImage(pModelWidget->getDiagramGraphicsView(), base + "_diagram.png");
}

static QStringList modelComponentNames(ModelInstance::Model *pModel, int max)
{
  QStringList names;
  QVector<ModelInstance::Element*> components;
  collectComponents(pModel, components);
  foreach (auto pElement, components) {
    if (names.size() < max && !pElement->getModel()->isConnector() && !pElement->getModel()->isType() && !pElement->getModel()->isRecord()) {
      names.append(pElement->getName());
    }
  }
  return names;
}

void InstanceDepthTest::exportImages()
{
  if (qEnvironmentVariable("OMEDIT_BENCH_IMAGES").isEmpty()) {
    return;
  }
  LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(benchModel());
  QVERIFY(pLibraryTreeItem && pLibraryTreeItem->getModelWidget());
  ModelWidget *pModelWidget = pLibraryTreeItem->getModelWidget();
  const int max = qEnvironmentVariable("OMEDIT_BENCH_IMAGES_MAX", "6").toInt();

  saveImages(pModelWidget, "root");
  foreach (const QString &name, modelComponentNames(pModelWidget->getModelInstance(), max)) {
    ModelInstance::Element *pElement = pModelWidget->getModelInstance()->lookupElement(name);
    QVERIFY(pElement && pElement->getModel());
    pModelWidget->showElement(pElement->getModel(), true);
    saveImages(pModelWidget, name);
    foreach (const QString &child, modelComponentNames(pElement->getModel(), 2)) {
      ModelInstance::Element *pChild = pElement->getModel()->lookupElement(child);
      QVERIFY(pChild && pChild->getModel());
      pModelWidget->showElement(pChild->getModel(), true);
      saveImages(pModelWidget, name + "." + child);
      QMetaObject::invokeMethod(pModelWidget, "backElement");
    }
    QMetaObject::invokeMethod(pModelWidget, "exitElement");
    QVERIFY(!pModelWidget->isElementMode());
  }

  // OMEDIT_BENCH_TOGGLE is <modifier>=<value>, set while the component OMEDIT_BENCH_TOGGLE_IN is shown.
  const QString toggle = qEnvironmentVariable("OMEDIT_BENCH_TOGGLE");
  if (toggle.isEmpty()) {
    return;
  }
  const QString in = qEnvironmentVariable("OMEDIT_BENCH_TOGGLE_IN");
  if (!in.isEmpty()) {
    pModelWidget->showElement(pModelWidget->getModelInstance()->lookupElement(in)->getModel(), true);
  }
  ModelInfo oldModelInfo = pModelWidget->createModelInfo();
  QVERIFY(MainWindow::instance()->getOMCProxy()->setElementModifierValue(benchModel(), toggle.section('=', 0, 0), "=" + toggle.section('=', 1)));
  ModelInfo newModelInfo = pModelWidget->createModelInfo();
  pModelWidget->getUndoStack()->push(new OMCUndoCommand(pModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, "toggle"));
  pModelWidget->updateModelText();
  printf("BENCH after toggle: element mode %d\n", pModelWidget->isElementMode() ? 1 : 0);
  fflush(stdout);
  saveImages(pModelWidget, "toggled_view");
  if (pModelWidget->isElementMode()) {
    QMetaObject::invokeMethod(pModelWidget, "exitElement");
  }
  saveImages(pModelWidget, "toggled_root");
  foreach (const QString &name, modelComponentNames(pModelWidget->getModelInstance(), max)) {
    ModelInstance::Element *pElement = pModelWidget->getModelInstance()->lookupElement(name);
    QVERIFY(pElement && pElement->getModel());
    pModelWidget->showElement(pElement->getModel(), true);
    saveImages(pModelWidget, "toggled_" + name);
    QMetaObject::invokeMethod(pModelWidget, "exitElement");
  }
}

void InstanceDepthTest::showElement()
{
  LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(benchModel());
  QVERIFY(pLibraryTreeItem && pLibraryTreeItem->getModelWidget());
  ModelWidget *pModelWidget = pLibraryTreeItem->getModelWidget();
  // Open the first component that has classes left out and check that they are loaded then.
  QVector<ModelInstance::Element*> components;
  collectComponents(pModelWidget->getModelInstance(), components);
  foreach (auto pElement, components) {
    QVector<int> expanded, unexpanded;
    countElements(pElement->getModel(), 0, expanded, unexpanded);
    if (unexpanded.value(0) == 0) {
      continue;
    }
    QElapsedTimer timer;
    timer.start();
    pModelWidget->showElement(pElement->getModel(), true);
    const double open = timer.elapsed() / 1000.0;
    QVector<int> expandedAfter, unexpandedAfter;
    countElements(pElement->getModel(), 0, expandedAfter, unexpandedAfter);
    printf("BENCH show element %s: %d classes loaded on demand in %.3f secs\n", qPrintable(pElement->getName()), unexpanded.value(0), open);
    fflush(stdout);
    QVector<ModelInstance::Element*> children;
    collectComponents(pElement->getModel(), children);
    foreach (auto pChild, children) {
      if (pChild->getModel()->isUnexpanded()) {
        printf("BENCH not loaded: %s of class %s\n", qPrintable(pChild->getQualifiedName()), qPrintable(pChild->getModel()->getName()));
      }
    }
    fflush(stdout);
    QCOMPARE(unexpandedAfter.value(0), 0);
    QCOMPARE(expandedAfter.value(0), expanded.value(0) + unexpanded.value(0));
    return;
  }
}

void InstanceDepthTest::cleanupTestCase()
{
  MainWindow::instance()->close();
}
