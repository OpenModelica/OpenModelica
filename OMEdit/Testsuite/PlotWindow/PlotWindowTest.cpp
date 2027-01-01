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

#include "PlotWindowTest.h"
#include "Util.h"
#include "Plotting/PlotWindowContainer.h"
#include "OMPlot.h"

#include <QClipboard>
#include <QComboBox>
#include <QFileDialog>
#include <QMessageBox>
#include <QMimeData>
#include <QPainter>
#include <QShortcut>
#include <QSvgRenderer>
#include <QTemporaryDir>
#include <QTimer>
#include <QToolButton>

#include "qwt_scale_widget.h"

/* Qt reads it when the application is created */
static const bool scaleFactorIsSet = qputenv("QT_SCALE_FACTOR", "1.5");

OMEDITTEST_MAIN(PlotWindowTest)

static bool clipboardHasImage()
{
  return QApplication::clipboard()->mimeData()->hasImage();
}

QToolButton* PlotWindowTest::toolButton(const QString &text) const
{
  for (QToolButton *pToolButton : mpPlotWindow->findChildren<QToolButton*>()) {
    if (pToolButton->text() == text) {
      return pToolButton;
    }
  }
  return nullptr;
}

/*!
 * \brief PlotWindowTest::saveAs
 * Saves the plot with the Save dialog and closes the error message if that fails.
 * \param fileName
 */
void PlotWindowTest::saveAs(const QString &fileName)
{
  QTimer::singleShot(0, this, [fileName]() {
    QFileDialog *pFileDialog = qobject_cast<QFileDialog*>(QApplication::activeModalWidget());
    QVERIFY(pFileDialog);
    pFileDialog->selectFile(fileName);
    QMetaObject::invokeMethod(pFileDialog, "accept");
    QTimer::singleShot(0, qApp, []() {
      if (QMessageBox *pMessageBox = qobject_cast<QMessageBox*>(QApplication::activeModalWidget())) {
        pMessageBox->close();
      }
    });
  });
  mpPlotWindow->exportDocument();
}

void PlotWindowTest::initTestCase()
{
  QApplication::setAttribute(Qt::AA_DontUseNativeDialogs);
}

void PlotWindowTest::init()
{
  PlotWindowContainer *pPlotWindowContainer = new PlotWindowContainer;
  mpWindow.reset(new QMainWindow);
  mpWindow->setCentralWidget(pPlotWindowContainer);
  mpWindow->resize(800, 600);
  mpWindow->show();
  mpWindow->activateWindow();
  QVERIFY(QTest::qWaitForWindowActive(mpWindow.data()));
  mpPlotWindow = pPlotWindowContainer->addPlotWindow();
  QVERIFY(mpPlotWindow);
  QApplication::clipboard()->clear();
}

void PlotWindowTest::copyWithCtrlC()
{
  auto copy = [this]() {
    QApplication::clipboard()->clear();
    QTest::keyClick(mpWindow->windowHandle(), Qt::Key_C, Qt::ControlModifier);
    return clipboardHasImage();
  };
  QTest::mouseClick(mpPlotWindow->getPlot()->axisWidget(QwtPlot::yLeft), Qt::LeftButton);
  QVERIFY(copy());
  QTest::mouseClick(toolButton(OMPlot::PlotWindow::tr("Fit in View")), Qt::LeftButton);
  QVERIFY(copy());
  mpPlotWindow->findChild<QComboBox*>()->setFocus();
  QVERIFY(copy());
  QTest::mouseClick(mpPlotWindow->getPlot()->canvas(), Qt::LeftButton);
  QVERIFY(copy());
}

/*!
 * \brief PlotWindowTest::copyShortcutOfWindowIsUsed
 * OMNotebook copies the selected cells with Ctrl+C, also when the focus is in the plot of a cell.
 */
void PlotWindowTest::copyShortcutOfWindowIsUsed()
{
  QShortcut shortcut(QKeySequence::Copy, mpWindow.data());
  QSignalSpy activatedSpy(&shortcut, &QShortcut::activated);
  QTest::mouseClick(mpPlotWindow->getPlot()->canvas(), Qt::LeftButton);
  QTest::keyClick(mpWindow->windowHandle(), Qt::Key_C, Qt::ControlModifier);
  QCOMPARE(activatedSpy.count(), 1);
  QVERIFY(!clipboardHasImage());
}

void PlotWindowTest::copyWithShiftClick()
{
  QToolButton *pSaveButton = toolButton(OMPlot::PlotWindow::tr("Save"));
  QVERIFY(pSaveButton);
  QTest::keyPress(mpWindow->windowHandle(), Qt::Key_Shift);
  QCOMPARE(pSaveButton->text(), OMPlot::PlotWindow::tr("Copy to Clipboard"));
  QTest::mouseClick(pSaveButton, Qt::LeftButton, Qt::ShiftModifier);
  QVERIFY(clipboardHasImage());
  QTest::keyRelease(mpWindow->windowHandle(), Qt::Key_Shift, Qt::ShiftModifier);
  QCOMPARE(pSaveButton->text(), OMPlot::PlotWindow::tr("Save"));
}

void PlotWindowTest::copyHasScreenResolution()
{
  QVERIFY(scaleFactorIsSet);
  QCOMPARE(mpPlotWindow->devicePixelRatioF(), 1.5);
  mpPlotWindow->copyToClipboard();
  QCOMPARE(QApplication::clipboard()->image().size(), mpPlotWindow->getPlot()->size() * 1.5);
}

void PlotWindowTest::saveWithoutSuffixIsPng()
{
  QTemporaryDir directory;
  saveAs(directory.filePath("plot"));
  QVERIFY(!QImage(directory.filePath("plot.png")).isNull());
}

/*!
 * \brief PlotWindowTest::saveSvgInDarkModeHasBackground
 * The text is light in dark mode, so it cannot be read without the background.
 */
void PlotWindowTest::saveSvgInDarkModeHasBackground()
{
  QTemporaryDir directory;
  const QString fileName = directory.filePath("plot.svg");
  qApp->setProperty("omeditDarkMode", true);
  saveAs(fileName);
  qApp->setProperty("omeditDarkMode", false);
  QImage image(100, 100, QImage::Format_ARGB32);
  image.fill(Qt::transparent);
  QPainter painter(&image);
  QSvgRenderer(fileName).render(&painter);
  painter.end();
  QCOMPARE(qAlpha(image.pixel(0, 0)), 255);
}
