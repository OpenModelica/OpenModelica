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

#ifndef PLOTWINDOWCONTAINER_H
#define PLOTWINDOWCONTAINER_H

#if !defined(WITHOUT_ANIMATION)
#include "Animation/AnimationWindow.h"
#endif

#include "Util/Utilities.h"
#include "OMPlot.h"

#include <QSet>

class AnimationWindow;
class DiagramWindow;
class VariablesTreeItem;
class ModelWidget;

class PlotWindowContainer : public QMdiArea
{
  Q_OBJECT
public:
  PlotWindowContainer(QWidget *pParent = 0);
  QString getUniqueName(QString name = QString("Plot"), int number = 1);
  OMPlot::PlotWindow* getCurrentWindow();
  QMdiSubWindow* getPlotSubWindowFromMdi();
  OMPlot::PlotWindow* getInteractiveWindow(QString targetWindow);
#if !defined(WITHOUT_ANIMATION)
  AnimationWindow* getCurrentAnimationWindow();
  AnimationWindow* getAnimationWindow(const QString &fileName);
#endif
  QMdiSubWindow* getDiagramSubWindowFromMdi();
  DiagramWindow* getDiagramWindow() {return mpDiagramWindow;}
  bool isPlotWindow(QObject *pObject);
  bool isAnimationWindow(QObject *pObject);
  bool isDiagramWindow(QObject *pObject);
  QString getNextName(const QString &name, QWidget *pWindow, const QSet<QString> &usedNames = QSet<QString>());
  bool isUniqueName(QString name);
  bool eventFilter(QObject *pObject, QEvent *pEvent);
  void removePlotCurves(OMPlot::PlotWindow *pPlotWindow);
  void showDiagramWindow(ModelWidget *pModelWidget = 0, bool initializeVisualization = false);
private:
  void addRenameTabToSubWindowSystemMenu(QMdiSubWindow *pMdiSubWindow);
  DiagramWindow *mpDiagramWindow;
  bool mLastPlotWindowMaximized;
public slots:
  OMPlot::PlotWindow* addPlotWindow();
  void addParametricPlotWindow();
  void addArrayPlotWindow();
  void addArrayParametricPlotWindow();
  OMPlot::PlotWindow* addInteractivePlotWindow(QString owner = QString(), int port = 0);
  void addAnimationWindow();
  void addDiagramWindow(ModelWidget *pModelWidget = 0);
  void clearPlotWindow();
  void removeInteractivePlotWindow();
  void renamePlotWindow();
  void exportVariables();
  void updatePlotWindows(QString variable);
  void saveFigureInModel();
};

#endif // PLOTWINDOWCONTAINER_H
