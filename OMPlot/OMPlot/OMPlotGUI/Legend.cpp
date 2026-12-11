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

#include "Legend.h"
#include "OMPlot.h"
#include "PlotCurve.h"

#include "qwt_text.h"
#include "qwt_legend_label.h"
#include "qwt_graphic.h"

#include <QAction>
#include <QEvent>
#include <QMouseEvent>
#include <QMenu>
#include <QToolTip>

using namespace OMPlot;

Legend::Legend(Plot *pParent)
{
  mpPlot = pParent;
  mpPlotCurve = 0;

  mpToggleSignAction = new QAction(tr("Toggle Sign"), this);
  mpToggleSignAction->setCheckable(true);
  connect(mpToggleSignAction, &QAction::triggered, this, &Legend::toggleSign);

  mpToggleAxisAction = new QAction(tr("Right Y-Axis"), this);
  mpToggleAxisAction->setCheckable(true);
  connect(mpToggleAxisAction, &QAction::triggered, this, &Legend::switchAxis);

  mpSetupAction = new QAction(tr("Setup"), this);
  connect(mpSetupAction, &QAction::triggered, this, &Legend::showSetupDialog);

  setContextMenuPolicy(Qt::CustomContextMenu);
  connect(this, &Legend::customContextMenuRequested, this, &Legend::legendMenu);
  /* Ticket #3984
   * In order to show tooltip for each legend item we need to install event filter for contentsWidget()
   * contentsWidget() contains a list of legend item
   * Since the tooltip is shown on mouse over so we need to enable mouse tracking for it.
   */
  contentsWidget()->installEventFilter(this);
  contentsWidget()->setMouseTracking(true);
}

/*!
 * \brief Legend::eventFilter
 * Handles the mousemove event for contentsWidget().
 * \param object
 * \param event
 * \return
 */
bool Legend::eventFilter(QObject *object, QEvent *event)
{
  QWidget *pContentsWidget = qobject_cast<QWidget*>(object);
  if (pContentsWidget == contentsWidget() && event->type() == QEvent::MouseMove) {
    QMouseEvent *pMouseEvent = static_cast<QMouseEvent*>(event);
    PlotCurve *pPlotCurve;
#if QWT_VERSION >= 0x060100
    QwtPlotItem *pQwtPlotItem = qvariant_cast<QwtPlotItem*>(itemInfo(childAt(pMouseEvent->pos())));
    pPlotCurve = dynamic_cast<PlotCurve*>(pQwtPlotItem);
#else
    pPlotCurve = dynamic_cast<PlotCurve*>(find(childAt(pMouseEvent->pos())));
#endif
    if (pPlotCurve) {
      QString toolTip = tr("Name: <b>%1</b><br />Filename: <b>%2</b>").arg(pPlotCurve->title().text()).arg(pPlotCurve->getFileName());
      QToolTip::showText(pMouseEvent->globalPosition().toPoint(), toolTip, this);
    } else {
      QToolTip::hideText();
    }
  }
  return QwtLegend::eventFilter(object, event);
}

/*!
 * \brief Legend::toggleSign
 * Toggle the sign of the PlotCurve item clicked in the legend.
 * \param checked
 */
void Legend::toggleSign(bool checked)
{
  if (mpPlotCurve) {
    mpPlot->getParentPlotWindow()->toggleSign(mpPlotCurve, checked);
    mpPlot->getParentPlotWindow()->updatePlot();
    mpPlotCurve = 0;
  }
}

/*!
 * \brief Legend::switchAxis
 * Switch the Y-Axis of the PlotCurve item clicked in the legend.
 * \param checked
 */
void Legend::switchAxis(bool checked)
{
  if (mpPlotCurve) {
    mpPlotCurve->setYAxisRight(checked);
    mpPlotCurve = 0;
    mpPlot->getParentPlotWindow()->updatePlot();
  }
  return;
}

/*!
 * \brief Legend::showSetupDialog
 * Show the setup dialog for the PlotCurve item clicked in the legend.
 */
void Legend::showSetupDialog()
{
  if (mpPlotCurve) {
    auto name = mpPlotCurve->getNameStructure();
    // Clear the curve before showing the setup dialog, because this Legend
    // might be destroyed when the setup dialog applies the settings so doing
    // anything after showing the dialog is unsafe.
    mpPlotCurve = 0;
    mpPlot->getParentPlotWindow()->showSetupDialog(std::move(name));
  }
}

void Legend::legendMenu(const QPoint& pos)
{
#if QWT_VERSION >= 0x060100
  QwtPlotItem *pQwtPlotItem = qvariant_cast<QwtPlotItem*>(itemInfo(childAt(pos)));
  mpPlotCurve = dynamic_cast<PlotCurve*>(pQwtPlotItem);
#else
  mpPlotCurve = dynamic_cast<PlotCurve*>(find(childAt(pos)));
#endif
  if (mpPlotCurve) {
    /* context menu */
    QMenu menu(mpPlot);
    bool state = mpToggleSignAction->blockSignals(true);
    mpToggleSignAction->setChecked(mpPlotCurve->getToggleSign());
    mpToggleSignAction->blockSignals(state);
    state = mpToggleAxisAction->blockSignals(true);
    mpToggleAxisAction->setChecked(mpPlotCurve->isYAxisRight());
    mpToggleAxisAction->blockSignals(state);
    menu.addAction(mpToggleSignAction);
    menu.addAction(mpToggleAxisAction);
    menu.addSeparator();
    menu.addAction(mpSetupAction);
    menu.exec(mapToGlobal(pos));
  }
}

/*!
 * \brief Legend::createWidget
 * Reimplementation of QwtLegend::createWidget()
 * We need to setMouseTracking on each legend item so that we can show tooltip on hover.
 * \sa Legend::eventFilter
 * \param data
 * \return
 */
QWidget* Legend::createWidget(const QwtLegendData &data) const
{
  QWidget *pWidget = QwtLegend::createWidget(data);
  pWidget->setFont(mpPlot->getParentPlotWindow()->getLegendFont());
  pWidget->setMouseTracking(true);
  return pWidget;
}

/*!
 * \brief updateLegendLabelIcon
 * Renders the icon of the legend label at the device pixel ratio of the label.
 * QwtLegendLabel renders it at QGuiApplication::devicePixelRatio(), the highest ratio of all screens.
 * When the label is on a screen with another ratio the icon is scaled without smoothing and
 * the one device pixel wide curve line can disappear.
 * \param pWidget
 */
static void updateLegendLabelIcon(QWidget *pWidget)
{
  QwtLegendLabel *pLegendLabel = qobject_cast<QwtLegendLabel*>(pWidget);
  if (pLegendLabel) {
    pLegendLabel->setIcon(pLegendLabel->data().icon().toPixmap(pLegendLabel->devicePixelRatioF()));
  }
}

/*!
 * \brief Legend::updateWidget
 * Reimplementation of QwtLegend::updateWidget()
 * \param pWidget
 * \param data
 */
void Legend::updateWidget(QWidget *pWidget, const QwtLegendData &data)
{
  QwtLegend::updateWidget(pWidget, data);
  updateLegendLabelIcon(pWidget);
}

/*!
 * \brief Legend::event
 * Reimplementation of QWidget::event()
 * Renders the icons again when the device pixel ratio of the legend changes.
 * \param event
 * \return
 */
bool Legend::event(QEvent *event)
{
  switch (event->type()) {
    case QEvent::ScreenChangeInternal:
#if QT_VERSION >= QT_VERSION_CHECK(6, 6, 0)
    case QEvent::DevicePixelRatioChange:
#endif
      foreach (QwtLegendLabel *pLegendLabel, contentsWidget()->findChildren<QwtLegendLabel*>()) {
        updateLegendLabelIcon(pLegendLabel);
      }
      break;
    default:
      break;
  }
  return QwtLegend::event(event);
}

/*!
 * \brief Legend::mousePressEvent
 * Reimplementation of QWidget::mousePressEvent()
 * Show/hide the PlotCurve item clicked in the legend.
 * \param event
 */
void Legend::mousePressEvent(QMouseEvent *event)
{
  if (event->button() == Qt::RightButton) {
    QwtLegend::mousePressEvent(event);
    return;
  }
  QwtLegend::mousePressEvent(event);
#if QWT_VERSION >= 0x060100
  QwtPlotItem *pQwtPlotItem = qvariant_cast<QwtPlotItem*>(itemInfo(childAt(event->pos())));
  mpPlotCurve = dynamic_cast<PlotCurve*>(pQwtPlotItem);
#else
  mpPlotCurve = dynamic_cast<PlotCurve*>(find(childAt(event->pos())));
#endif
  if (mpPlotCurve) {
    mpPlotCurve->toggleVisibility(!mpPlotCurve->isVisible());
  }

}

/*!
 * \brief Legend::mouseDoubleClickEvent
 * Reimplementation of QWidget::mouseDoubleClickEvent()
 * Show the PlotCurve item double clicked in the legend and hide all other.
 * \param event
 */
void Legend::mouseDoubleClickEvent(QMouseEvent *event)
{
  QwtLegend::mouseDoubleClickEvent(event);
#if QWT_VERSION >= 0x060100
  QwtPlotItem *pQwtPlotItem = qvariant_cast<QwtPlotItem*>(itemInfo(childAt(event->pos())));
  mpPlotCurve = dynamic_cast<PlotCurve*>(pQwtPlotItem);
#else
  mpPlotCurve = dynamic_cast<PlotCurve*>(find(childAt(event->pos())));
#endif
  if (mpPlotCurve) {
    foreach (PlotCurve *pPlotCurve, mpPlot->getPlotCurvesList()) {
      if (pPlotCurve == mpPlotCurve) {
        pPlotCurve->toggleVisibility(true);
      } else {
        pPlotCurve->toggleVisibility(false);
      }
    }
  }
}
