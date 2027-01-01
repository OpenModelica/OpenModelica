/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2027, Open Source Modelica Consortium (OSMC),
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

#include "VariablesBrowserTest.h"
#include "Util.h"
#include "MainWindow.h"
#include "OMC/OMCProxy.h"
#include "Plotting/VariablesWidget.h"
#include "OMPlot.h"
#include "PlotWindow.h"
#include "PlotCurve.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Modeling/MessagesWidget.h"
#include "Simulation/SimulationOutputWidget.h"
#include "Options/OptionsDialog.h"

#include <QScopeGuard>
#include <QtMath>

OMEDITTEST_MAIN(VariablesBrowserTest)

void VariablesBrowserTest::arrayVariables()
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  QTemporaryDir workingDirectory;
  QVERIFY(workingDirectory.isValid());
  pOMCProxy->changeDirectory(workingDirectory.path());

  const QString model = "model ArrayVariablesTest\n"
                        "  parameter Integer N = 3;\n"
                        "  Real x[N](each start = 1, each fixed = true) \"Array of states\";\n"
                        "  Real y \"Scalar\";\n"
                        "equation\n"
                        "  for i in 1:N loop\n"
                        "    der(x[i]) = -i*x[i];\n"
                        "  end for;\n"
                        "  y = sum(x);\n"
                        "end ArrayVariablesTest;\n";
  QVERIFY(pOMCProxy->loadString(model, "ArrayVariablesTest.mo"));
  QVERIFY(pOMCProxy->setCommandLineOptions("--newBackend --simCodeScalarize=false"));
  pOMCProxy->sendCommand("simulate(ArrayVariablesTest, stopTime=0.1)");
  const QString simulationResult = pOMCProxy->getResult();
  pOMCProxy->sendCommand("clearCommandLineOptions()");
  QVERIFY2(QFile::exists(workingDirectory.filePath("ArrayVariablesTest_res.mat")), qPrintable(simulationResult + pOMCProxy->getErrorString()));

  // make sure the test covers the array variable case
  pOMCProxy->sendCommand(QString("readInitFile(\"%1\")").arg(workingDirectory.filePath("ArrayVariablesTest_init.bin")));
  QVERIFY(pOMCProxy->getResult().contains("dimensions="));

  SimulationOptions simulationOptions;
  simulationOptions.setClassName("ArrayVariablesTest");
  simulationOptions.setWorkingDirectory(workingDirectory.path());
  simulationOptions.setIsValid(true);
  VariablesWidget *pVariablesWidget = MainWindow::instance()->getVariablesWidget();
  pVariablesWidget->insertVariablesItemsToTree("ArrayVariablesTest_res.mat", workingDirectory.path(), QStringList(), simulationOptions);
  VariablesTreeModel *pVariablesTreeModel = pVariablesWidget->getVariablesTreeModel();

  foreach (QString variable, QStringList() << "y" << "x[1]" << "x[3]") {
    VariablesTreeItem *pVariablesTreeItem = pVariablesTreeModel->findVariablesTreeItem("ArrayVariablesTest_res.mat." + variable, pVariablesTreeModel->getRootVariablesTreeItem());
    QVERIFY2(pVariablesTreeItem, qPrintable("Variable " + variable + " is not in the Variables Browser."));
    QVERIFY(pVariablesTreeItem->getExistInResultFile());
  }
  VariablesTreeItem *pVariablesTreeItem = pVariablesTreeModel->findVariablesTreeItem("ArrayVariablesTest_res.mat.x[2]", pVariablesTreeModel->getRootVariablesTreeItem());
  QVERIFY(pVariablesTreeItem);
  QCOMPARE(pVariablesTreeItem->getDescription(), QString("Array of states"));
  QVERIFY(!pVariablesTreeItem->isEditable());
}

void VariablesBrowserTest::valueLabels()
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  QTemporaryDir workingDirectory;
  QVERIFY(workingDirectory.isValid());
  pOMCProxy->changeDirectory(workingDirectory.path());

  const QString model = "model ValueLabelsTest\n"
                        "  type Mode = enumeration(Off, Heat, Cool);\n"
                        "  Mode m;\n"
                        "  Boolean b;\n"
                        "  Integer i;\n"
                        "  Real x;\n"
                        "equation\n"
                        "  m = if time < 0.5 then Mode.Off else Mode.Cool;\n"
                        "  b = time > 0.5;\n"
                        "  i = if b then 2 else 1;\n"
                        "  x = time;\n"
                        "end ValueLabelsTest;\n";
  QVERIFY(pOMCProxy->loadString(model, "ValueLabelsTest.mo"));
  const QStringList modeLabels = QStringList() << "Off" << "Heat" << "Cool";
  const QStringList booleanLabels = QStringList() << "false" << "true";

  // a .mat or .arrow result file names the values itself
  foreach (const QString &format, QStringList() << "arrow" << "mat") {
    const QString resultFile = workingDirectory.filePath("ValueLabelsTest_res." + format);
    pOMCProxy->sendCommand("simulate(ValueLabelsTest, stopTime=1, outputFormat=\"" + format + "\")");
    const QString simulationResult = pOMCProxy->getResult();
    QVERIFY2(QFile::exists(resultFile), qPrintable(simulationResult + pOMCProxy->getErrorString()));
    OMPlot::PlotWindow plotWindow;
    plotWindow.setPlotType(OMPlot::PlotWindow::PLOT);
    plotWindow.initializeFile(resultFile);
    plotWindow.setVariablesList(QStringList() << "m" << "b" << "x");
    plotWindow.plot();
    QHash<QString, OMPlot::PlotCurve*> curves;
    foreach (OMPlot::PlotCurve *pPlotCurve, plotWindow.getPlot()->getPlotCurvesList()) {
      curves.insert(pPlotCurve->getYVariable(), pPlotCurve);
    }
    QVERIFY2(curves.contains("m") && curves.contains("b") && curves.contains("x"), qPrintable(format));
    QCOMPARE(curves.value("m")->getValueLabels(), modeLabels);
    QCOMPARE(curves.value("m")->getValueLabelBase(), 1);
    QCOMPARE(curves.value("b")->getValueLabels(), booleanLabels);
    QCOMPARE(curves.value("b")->getValueLabelBase(), 0);
    QVERIFY(!curves.value("x")->hasValueLabels());
    QCOMPARE(curves.value("m")->valueText(3), QString("Cool"));
    QVERIFY(!plotWindow.getStackCurves());
  }

  // only Booleans, Integers and enumerations go in lanes, unless the toolbar says otherwise
  OMPlot::PlotWindow discretePlotWindow;
  discretePlotWindow.setPlotType(OMPlot::PlotWindow::PLOT);
  discretePlotWindow.initializeFile(workingDirectory.filePath("ValueLabelsTest_res.mat"));
  discretePlotWindow.setVariablesList(QStringList() << "m" << "b" << "i");
  discretePlotWindow.plot();
  QVERIFY(discretePlotWindow.getStackCurves());
  discretePlotWindow.updatePlot();
  foreach (OMPlot::PlotCurve *pPlotCurve, discretePlotWindow.getPlot()->getPlotCurvesList()) {
    QVERIFY(pPlotCurve->isDiscrete());
    QVERIFY(pPlotCurve->isStacked());
  }
  discretePlotWindow.setStackCurves(false);
  QVERIFY(!discretePlotWindow.getStackCurves());
  foreach (OMPlot::PlotCurve *pPlotCurve, discretePlotWindow.getPlot()->getPlotCurvesList()) {
    QVERIFY(!pPlotCurve->isStacked());
  }

  // plot(..., stack=true) stacks any curves, as OMPlot's --stack=true passes it
  for (bool stack : {true, false}) {
    OMPlot::PlotWindow argumentsPlotWindow;
    argumentsPlotWindow.initializePlot(QStringList() << "" << workingDirectory.filePath("ValueLabelsTest_res.mat") << "" << "simple" << "plot"
                                       << "false" << "false" << "time" << "" << "0" << "0" << "0" << "0" << "1" << "1" << "top" << ""
                                       << "true" << "" << "" << "0" << "0" << (stack ? "true" : "false") << "b" << "x");
    QCOMPARE(argumentsPlotWindow.getStackCurves(), stack);
    QCOMPARE(argumentsPlotWindow.getPlot()->getPlotCurvesList().size(), 2);
    foreach (OMPlot::PlotCurve *pPlotCurve, argumentsPlotWindow.getPlot()->getPlotCurvesList()) {
      QCOMPARE(pPlotCurve->isStacked(), stack);
    }
  }

  // a parametric plot never stacks, not even when asked to
  OMPlot::PlotWindow parametricPlotWindow;
  parametricPlotWindow.initializePlot(QStringList() << "" << workingDirectory.filePath("ValueLabelsTest_res.mat") << "" << "simple" << "plotParametric"
                                      << "false" << "false" << "time" << "" << "0" << "0" << "0" << "0" << "1" << "1" << "top" << ""
                                      << "true" << "" << "" << "0" << "0" << "true" << "b" << "i");
  QVERIFY(!parametricPlotWindow.canStackCurves());
  parametricPlotWindow.setStackCurves(true);
  QVERIFY(!parametricPlotWindow.getStackCurves());
  QCOMPARE(parametricPlotWindow.getPlot()->getPlotCurvesList().size(), 1);
  QVERIFY(!parametricPlotWindow.getPlot()->getPlotCurvesList().first()->isStacked());
}

void VariablesBrowserTest::resultFileUnits()
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  QTemporaryDir workingDirectory;
  QVERIFY(workingDirectory.isValid());
  pOMCProxy->changeDirectory(workingDirectory.path());

  const QString model = "model ResultFileUnitsTest\n"
                        "  parameter Real w(unit = \"rad/s\", displayUnit = \"rpm\") = 10;\n"
                        "  Real T(unit = \"K\", displayUnit = \"degC\", start = 300, fixed = true);\n"
                        "  Real v(unit = \"m/s\");\n"
                        "equation\n"
                        "  der(T) = 1;\n"
                        "  v = w*time;\n"
                        "end ResultFileUnitsTest;\n";
  QVERIFY(pOMCProxy->loadString(model, "ResultFileUnitsTest.mo"));
  pOMCProxy->sendCommand("simulate(ResultFileUnitsTest, stopTime=1)");
  const QString simulationResult = pOMCProxy->getResult();
  QVERIFY2(QFile::exists(workingDirectory.filePath("ResultFileUnitsTest_res.mat")), qPrintable(simulationResult + pOMCProxy->getErrorString()));
  QVERIFY(QFile::remove(workingDirectory.filePath("ResultFileUnitsTest_init.bin")));

  // as MainWindow::openResultFile does
  const QStringList variables = pOMCProxy->readSimulationResultVars(workingDirectory.filePath("ResultFileUnitsTest_res.mat"));
  VariablesWidget *pVariablesWidget = MainWindow::instance()->getVariablesWidget();
  pVariablesWidget->insertVariablesItemsToTree("ResultFileUnitsTest_res.mat", workingDirectory.path(), variables, SimulationOptions());
  VariablesTreeModel *pVariablesTreeModel = pVariablesWidget->getVariablesTreeModel();
  const QList<QStringList> units = {{"w", "rad/s", "rpm"}, {"T", "K", "degC"}, {"v", "m/s", "m/s"}};
  foreach (const QStringList &unit, units) {
    VariablesTreeItem *pVariablesTreeItem = pVariablesTreeModel->findVariablesTreeItem("ResultFileUnitsTest_res.mat." + unit.at(0), pVariablesTreeModel->getRootVariablesTreeItem());
    QVERIFY2(pVariablesTreeItem, qPrintable("Variable " + unit.at(0) + " is not in the Variables Browser."));
    QCOMPARE(pVariablesTreeItem->getUnit(), unit.at(1));
    QCOMPARE(pVariablesTreeItem->getDisplayUnit(), unit.at(2));
  }
}

void VariablesBrowserTest::overrideFile()
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  QTemporaryDir workingDirectory;
  QVERIFY(workingDirectory.isValid());
  pOMCProxy->changeDirectory(workingDirectory.path());

  const QString model = "model OverrideFileTest\n"
                        "  parameter Real p = 1;\n"
                        "  parameter Real q = 2;\n"
                        "  parameter String s = \"default\";\n"
                        "  Real x(start = 0, fixed = true);\n"
                        "equation\n"
                        "  der(x) = p + q;\n"
                        "end OverrideFileTest;\n";
  QVERIFY(pOMCProxy->loadString(model, "OverrideFileTest.mo"));
  pOMCProxy->sendCommand("simulate(OverrideFileTest, stopTime=1)");
  const QString simulationResult = pOMCProxy->getResult();
  QVERIFY2(QFile::exists(workingDirectory.filePath("OverrideFileTest_res.mat")), qPrintable(simulationResult + pOMCProxy->getErrorString()));
  QFile initFile(workingDirectory.filePath("OverrideFileTest_init.bin"));
  QVERIFY(initFile.open(QIODevice::ReadOnly));
  const QByteArray initBin = initFile.readAll();
  initFile.close();

  SimulationOptions simulationOptions;
  simulationOptions.setClassName("OverrideFileTest");
  simulationOptions.setWorkingDirectory(workingDirectory.path());
  simulationOptions.setIsValid(true);
  VariablesWidget *pVariablesWidget = MainWindow::instance()->getVariablesWidget();
  VariablesTreeModel *pVariablesTreeModel = pVariablesWidget->getVariablesTreeModel();
  auto findItem = [&](const QString &name) {
    return pVariablesTreeModel->findVariablesTreeItem("OverrideFileTest_res.mat" + name, pVariablesTreeModel->getRootVariablesTreeItem());
  };
  auto changeValue = [&](const QString &name, const QString &value) {
    VariablesTreeItem *pVariablesTreeItem = findItem("." + name);
    QVERIFY(pVariablesTreeItem && pVariablesTreeItem->isEditable());
    pVariablesTreeItem->setData(1, value, Qt::EditRole);
    pVariablesWidget->writeOverrideFile(findItem(""), &simulationOptions, false);
  };
  const QString overrideFileName = workingDirectory.filePath("OverrideFileTest_override.txt");
  auto readOverrideFile = [&]() {
    QFile overrideFile(overrideFileName);
    return overrideFile.open(QIODevice::ReadOnly) ? overrideFile.readAll() : QByteArray();
  };

  pVariablesWidget->insertVariablesItemsToTree("OverrideFileTest_res.mat", workingDirectory.path(), QStringList(), simulationOptions);
  changeValue("p", "3");
  changeValue("s", "a,b \"c\"");
  QCOMPARE(readOverrideFile(), QByteArray("p=3\ns=\"a,b \\\"c\\\"\"\n"));
  QCOMPARE(simulationOptions.getSimulationFlags(), QStringList("-overrideFile=" + overrideFileName));
  QCOMPARE(simulationOptions.getAdditionalSimulationFlags(), "-overrideFile=" + overrideFileName);
  QVERIFY(initFile.open(QIODevice::ReadOnly));
  QCOMPARE(initFile.readAll(), initBin);
  initFile.close();

  pOMCProxy->sendCommand(QString("simulate(OverrideFileTest, stopTime=1, simflags=\"-overrideFile=%1\")").arg(overrideFileName));
  pOMCProxy->sendCommand("val(x, 1)");
  QCOMPARE(pOMCProxy->getResult().trimmed().toDouble(), 5.0);

  pVariablesWidget->insertVariablesItemsToTree("OverrideFileTest_res.mat", workingDirectory.path(), QStringList(), simulationOptions);
  foreach (const QStringList &value, QList<QStringList>({{"p", "3"}, {"q", "2.0"}, {"s", "a,b \"c\""}})) {
    VariablesTreeItem *pVariablesTreeItem = findItem("." + value.at(0));
    QVERIFY(pVariablesTreeItem);
    QCOMPARE(pVariablesTreeItem->data(1, Qt::DisplayRole).toString(), value.at(1));
  }

  // Another result of the same model has its own values.
  const QString otherResult = "OverrideFileTestOther.mat";
  QVERIFY(QFile::copy(workingDirectory.filePath("OverrideFileTest_res.mat"), workingDirectory.filePath(otherResult)));
  SimulationOptions otherOptions;
  otherOptions.setClassName("OverrideFileTest");
  otherOptions.setResultFileName(otherResult);
  otherOptions.setWorkingDirectory(workingDirectory.path());
  otherOptions.setIsValid(true);
  pVariablesWidget->insertVariablesItemsToTree(otherResult, workingDirectory.path(), QStringList(), otherOptions);
  VariablesTreeItem *pRootVariablesTreeItem = pVariablesTreeModel->getRootVariablesTreeItem();
  VariablesTreeItem *pVariablesTreeItem = pVariablesTreeModel->findVariablesTreeItem(otherResult + ".q", pRootVariablesTreeItem);
  QVERIFY(pVariablesTreeItem && pVariablesTreeItem->isEditable());
  pVariablesTreeItem->setData(1, "7", Qt::EditRole);
  pVariablesWidget->writeOverrideFile(pVariablesTreeModel->findVariablesTreeItem(otherResult, pRootVariablesTreeItem), &otherOptions, false);
  QFile otherOverrideFile(workingDirectory.filePath("OverrideFileTest_override2.txt"));
  QCOMPARE(otherOptions.getSimulationFlags(), QStringList("-overrideFile=" + otherOverrideFile.fileName()));
  QVERIFY(otherOverrideFile.open(QIODevice::ReadOnly));
  QCOMPARE(otherOverrideFile.readAll(), QByteArray("q=7\n"));
  QCOMPARE(readOverrideFile(), QByteArray("p=3\ns=\"a,b \\\"c\\\"\"\n"));

  // A relative file name is relative to the directory where OMEdit runs the simulation.
  const QString relativeResult = "OverrideFileTestRelative.mat";
  QVERIFY(QFile::copy(workingDirectory.filePath("OverrideFileTest_res.mat"), workingDirectory.filePath(relativeResult)));
  const QString relativeName = "OverrideFileTestRelative.txt";
  QFile relativeFile(QDir(OptionsDialog::instance()->getGeneralSettingsPage()->getWorkingDirectory()).filePath(relativeName));
  QVERIFY(relativeFile.open(QIODevice::WriteOnly | QIODevice::Truncate));
  relativeFile.write("q=9\n");
  relativeFile.close();
  otherOptions.setResultFileName(relativeResult);
  otherOptions.setSimulationFlags(QStringList("-overrideFile=" + relativeName));
  pVariablesWidget->insertVariablesItemsToTree(relativeResult, workingDirectory.path(), QStringList(), otherOptions);
  relativeFile.remove();
  pVariablesTreeItem = pVariablesTreeModel->findVariablesTreeItem(relativeResult + ".q", pRootVariablesTreeItem);
  QVERIFY(pVariablesTreeItem);
  QCOMPARE(pVariablesTreeItem->data(1, Qt::DisplayRole).toString(), QString("9"));
}

void VariablesBrowserTest::reSimulate_data()
{
  QTest::addColumn<QString>("targetLanguage");
  QTest::addColumn<QString>("className");
  QTest::newRow("C") << "C" << "ReSimulateTest";
  QTest::newRow("wasm-jit") << "wasm-jit" << "ReSimulateWasmJitTest";
}

void VariablesBrowserTest::reSimulate()
{
  QFETCH(QString, targetLanguage);
  QFETCH(QString, className);
  ComboBox *pTargetLanguageComboBox = OptionsDialog::instance()->getSimulationPage()->getTargetLanguageComboBox();
  const int targetIndex = pTargetLanguageComboBox->findText(targetLanguage);
  QVERIFY(targetIndex >= 0);
  const auto restoreTarget = qScopeGuard([pTargetLanguageComboBox, index = pTargetLanguageComboBox->currentIndex()] {
    pTargetLanguageComboBox->setCurrentIndex(index);
  });
  pTargetLanguageComboBox->setCurrentIndex(targetIndex);

  QTemporaryDir modelDirectory;
  QVERIFY(modelDirectory.isValid());
  const QString fileName = modelDirectory.filePath(className + ".mo");
  QFile file(fileName);
  QVERIFY(file.open(QIODevice::WriteOnly));
  file.write(QString("model %1\n"
                     "  parameter Real k = 1;\n"
                     "  parameter Real c = 0;\n"
                     "  Real x(start = 1, fixed = true);\n"
                     "equation\n"
                     "  der(x) = -k*x + c;\n"
                     "end %1;\n").arg(className).toUtf8());
  file.close();
  MainWindow::instance()->getLibraryWidget()->openFile(fileName);
  LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(className);
  QVERIFY(pLibraryTreeItem);

  MessagesWidget::instance()->closeSimulationOutputWidgets(className);
  MainWindow::instance()->simulate(pLibraryTreeItem);
  QVERIFY(waitForSimulation(className));

  VariablesWidget *pVariablesWidget = MainWindow::instance()->getVariablesWidget();
  VariablesTreeModel *pVariablesTreeModel = pVariablesWidget->getVariablesTreeModel();
  const QString resultFile = className + "_res.mat";
  const QList<QPair<QString, QString>> changes = {{"k", "2"}, {"c", "1"}};
  for (const QPair<QString, QString> &change : changes) {
    VariablesTreeItem *pResultItem = pVariablesTreeModel->findVariablesTreeItem(resultFile, pVariablesTreeModel->getRootVariablesTreeItem());
    QVERIFY(pResultItem);
    VariablesTreeItem *pVariablesTreeItem = pVariablesTreeModel->findVariablesTreeItem(resultFile + "." + change.first, pResultItem);
    QVERIFY2(pVariablesTreeItem, qPrintable("Variable " + change.first + " is not in the Variables Browser."));
    QVERIFY(pVariablesTreeItem->isEditable());
    pVariablesTreeModel->setData(pVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem, 1), change.second, Qt::EditRole);
    MessagesWidget::instance()->closeSimulationOutputWidgets(className);
    pVariablesWidget->reSimulate(pResultItem->getSimulationOptions(), pResultItem, false);
    QVERIFY(waitForSimulation(className));
  }

  // the browser shows the values the last simulation used
  VariablesTreeItem *pKTreeItem = pVariablesTreeModel->findVariablesTreeItem(resultFile + ".k", pVariablesTreeModel->getRootVariablesTreeItem());
  QVERIFY(pKTreeItem);
  QCOMPARE(pKTreeItem->data(1, Qt::DisplayRole).toDouble(), 2.0);

  // der(x) = -2*x + 1, x(0) = 1
  const SimulationOptions simulationOptions = MessagesWidget::instance()->getSimulationOutputWidget(className)->getSimulationOptions();
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  pOMCProxy->sendCommand(QString("val(x, 1.0, \"%1/%2\")").arg(simulationOptions.getWorkingDirectory(), simulationOptions.getFullResultFileName()));
  bool ok;
  const double x = pOMCProxy->getResult().toDouble(&ok);
  QVERIFY2(ok, qPrintable(pOMCProxy->getResult() + pOMCProxy->getErrorString()));
  QVERIFY2(qAbs(x - (0.5 + 0.5*qExp(-2.0))) < 1e-3, qPrintable(QString::number(x)));
}

bool VariablesBrowserTest::waitForSimulation(const QString &className)
{
  QCoreApplication::processEvents();
  SimulationOutputWidget *pSimulationOutputWidget = MessagesWidget::instance()->getSimulationOutputWidget(className);
  if (!pSimulationOutputWidget) {
    qWarning() << "Translation of" << className << "failed.";
    return false;
  }
  // A wasm-jit run is in-process: it has finished when simulate returns.
  if (pSimulationOutputWidget->getSimulationOptions().getTargetLanguage() == "wasm-jit") {
    QCoreApplication::processEvents();
    return true;
  }
  QSignalSpy simulationSignalSpy(pSimulationOutputWidget, SIGNAL(simulationFinished()));
  if (!simulationSignalSpy.wait(300000)) {
    qWarning() << "Simulation of" << className << "not finished in time.";
    return false;
  }
  // the result file is loaded into the Variables Browser after the signal
  QCoreApplication::processEvents();
  return true;
}

void VariablesBrowserTest::cleanupTestCase()
{
  MainWindow::instance()->close();
}
