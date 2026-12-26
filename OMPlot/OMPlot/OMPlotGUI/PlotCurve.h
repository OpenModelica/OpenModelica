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

#ifndef PLOTCURVE_H
#define PLOTCURVE_H

#include "PlotWindow.h"

#include "qwt_plot_directpainter.h"
#include "qwt_plot_marker.h"

namespace OMPlot
{
class PlotCurve : public QwtPlotCurve
{
private:
  QString mNameStructure;
  QString mFileName;
  QString mAbsoluteFilePath;
  QString mXVariable;
  QString mYVariable;
  bool mCustomColor;
  QString mXUnit;
  QString mXDisplayUnit;
  QString mXUnitPrefix;
  int mXExponent = 0;
  QString mYUnit;
  QString mYDisplayUnit;
  QString mYUnitPrefix;
  int mYExponent = 0;
  qreal mWidth;
  int mStyle;
  bool mToggleSign;
  QString mCustomTitle;
  // The names of a Boolean's or an enumeration's values: value k is mValueLabels[k - mValueLabelBase].
  QStringList mValueLabels;
  int mValueLabelBase = 0;
  // A Boolean, Integer or enumeration, plotted in lanes when all curves are.
  bool mDiscrete = false;
  // Stacked, the curve is drawn at mStackOffset + (value - mStackLow) * mStackScale.
  bool mStacked = false;
  double mStackOffset = 0;
  double mStackLow = 0;
  double mStackScale = 1;
  double mStackHeight = 0;

  Plot *mpParentPlot;
  QwtPlotDirectPainter *mpPlotDirectPainter;
  QwtPlotMarker *mpPointMarker;
  bool mPointMarkerDetached = false;
public:
  PlotCurve(const QString &fileName, const QString &absoluteFilePath, const QString &xVariableName, const QString &xUnit, const QString &xDisplayUnit,
            const QString &yVariableName, const QString &yUnit, const QString &yDisplayUnit, Plot *pParent);
  ~PlotCurve() override;

  QwtArray<double> mXAxisVector;
  QwtArray<double> mYAxisVector;
  QwtArray<double> mTimeVector; ///< The time of each point of a parametric curve, or empty.

  void setTitleLocal();
  Qt::PenStyle getPenStyle(int style) const;
  QwtPlotCurve::CurveStyle getCurveStyle(int style) const;
  void setXUnit(QString xUnit) {mXUnit = xUnit;}
  QString getXUnit() const {return mXUnit;}
  void setXDisplayUnit(QString xDisplayUnit) {mXDisplayUnit = xDisplayUnit;}
  QString getXDisplayUnit() const {return mXDisplayUnit;}
  QString getXUnitPrefix() const {return mXUnitPrefix;}
  void setYUnit(QString yUnit) {mYUnit = yUnit;}
  QString getYUnit() const {return mYUnit;}
  void setYDisplayUnit(QString yDisplayUnit) {mYDisplayUnit = yDisplayUnit;}
  QString getYDisplayUnit() const {return mYDisplayUnit;}
  QString getYUnitPrefix() const {return mYUnitPrefix;}
  void setCurveWidth(qreal width);
  qreal getCurveWidth() {return mWidth;}
  void setCurveStyle(int style);
  int getCurveStyle() {return mStyle;}
  bool getToggleSign() const {return mToggleSign;}
  void setToggleSign(bool toggleSign) {mToggleSign = toggleSign;}
  QString getCustomTitle() const {return mCustomTitle;}
  void setCustomTitle(const QString &customTitle) {mCustomTitle = customTitle;}
  void setValueLabels(const QStringList &labels, int base) {mValueLabels = labels; mValueLabelBase = base;}
  const QStringList &getValueLabels() const {return mValueLabels;}
  int getValueLabelBase() const {return mValueLabelBase;}
  bool hasValueLabels() const {return !mValueLabels.isEmpty();}
  void setDiscrete(bool discrete) {mDiscrete = discrete;}
  bool isDiscrete() const {return mDiscrete || hasValueLabels();}
  QString valueText(double value) const;
  void setStack(double offset, double low, double scale, double height);
  double getStackOffset() const {return mStackOffset;}
  double getStackHeight() const {return mStackHeight;}
  void applyStack();
  void clearStack() {mStacked = false;}
  bool isStacked() const {return mStacked;}
  double stackedValue(double value) const {return mStacked ? mStackOffset + (value - mStackLow) * mStackScale : value;}
  double unstackedValue(double value) const;
  void addXAxisValue(double value);
  void updateXAxisValue(int index, double value);
  QPair<QVector<double>*, QVector<double>*> getAxisVectors();
  void clearXAxisVector();
  void addYAxisValue(double value);
  void updateYAxisValue(int index, double value);
  void clearYAxisVector();
  void setYAxisRight(bool right);
  bool isYAxisRight() const {return QwtPlotCurve::yAxis() == QwtAxis::Position::YRight;}
  int getXAxisSize() const;
  int getYAxisSize() const;
  void setFileName(QString fileName);
  QString getFileName() const;
  QString getAbsoluteFilePath() const;
  void setNameStructure(QString variableName);
  QString getNameStructure() {return mNameStructure;}
  void setXVariable(QString xVariable);
  QString getXVariable();
  void setYVariable(QString yVariable);
  QString getYVariable();
  void setCustomColor(bool value);
  bool hasCustomColor();
  void toggleVisibility(bool visibility);
  void resetPrefixUnit(bool resetValues);
  void plotData(bool toggleSign = false);
  QwtPlotDirectPainter* getPlotDirectPainter() {return mpPlotDirectPainter;}
  QwtPlotMarker* getPointMarker() const {return mpPointMarker;}
  // hides QwtPlotItem::detach(): the point marker is detached together with the curve
  void detach();
#if QWT_VERSION < 0x060000
  virtual void updateLegend(QwtLegend *legend) const;
#endif
  virtual int closestPoint(const QPointF &pos, double *dist = NULL) const override;

  // QwtPlotItem interface
public:
  virtual QRectF boundingRect() const override;
protected:
  virtual void drawSeries(QPainter *painter, const QwtScaleMap &xMap, const QwtScaleMap &yMap, const QRectF &canvasRect, int from, int to) const override;
};
}

#endif // PLOTCURVE_H
