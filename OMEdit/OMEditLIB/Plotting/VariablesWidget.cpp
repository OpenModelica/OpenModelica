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

#include "VariablesWidget.h"
#include "MainWindow.h"
#include "OMC/OMCProxy.h"
#include "Modeling/ModelWidgetContainer.h"
#include "Modeling/ItemDelegate.h"
#include "Options/OptionsDialog.h"
#include "Modeling/MessagesWidget.h"
#include "util/read_matlab4.h"
#include "Plotting/PlotWindowContainer.h"
#include "Plotting/DiagramWindow.h"
#include "Simulation/SimulationDialog.h"
#include "Simulation/SimulationOutputWidget.h"
#include "TransformationalDebugger/TransformationsWidget.h"
#include "PlotCurve.h"
#include "Util/NavigationManager.h"

#include <QObject>
#include <QDockWidget>
#include <QMessageBox>
#include <QMenu>
#include <QJsonArray>
#include <QJsonDocument>
#include <QRegularExpression>
#include <QToolBar>
#include <algorithm>

using namespace OMPlot;

namespace VariableItemData {
  enum VariableItemData {
    FILEPATH=0,
    FILENAME,
    NAME,
    DISPLAYNAME,
    TYPE,
    VALUE,
    UNIT,
    DISPLAYUNIT,
    DISPLAYUNITS,
    DESCRIPTION,
    TOOLTIP,
    ISMAINARRAY,
    USES,
    INITIAL_USES,
    DEFINED_IN,
    INFOFILE,
    EXISTINRESULTFILE
  };
}

/*!
 * \class VariablesTreeItem
 * \brief Contains the information about the result variable.
 */
/*!
 * \brief VariablesTreeItem::VariablesTreeItem
 * \param variableItemData see VariableItemData::VariableItemData
 * \param pParent
 * \param isRootItem
 */
VariablesTreeItem::VariablesTreeItem(const QVector<QVariant> &variableItemData, VariablesTreeItem *pParent, bool isRootItem)
{
  mpParentVariablesTreeItem = pParent;
  mIsRootItem = isRootItem;
  setVariableItemData(variableItemData);
  mValueChanged = false;
  mChecked = false;
  mEditable = false;
  mVariability = "";
}

VariablesTreeItem::~VariablesTreeItem()
{
  qDeleteAll(mChildren);
  mChildren.clear();
  mChildrenHash.clear();
}

/*!
 * \brief VariablesTreeItem::setVariableItemData
 * Sets the values using the variable item data vector.
 * \param variableItemData
 */
void VariablesTreeItem::setVariableItemData(const QVector<QVariant> &variableItemData)
{
  mFilePath = variableItemData[VariableItemData::FILEPATH].toString();
  mFileName = variableItemData[VariableItemData::FILENAME].toString();
  mVariableName = variableItemData[VariableItemData::NAME].toString();
  mDisplayVariableName = variableItemData[VariableItemData::DISPLAYNAME].toString();
  mType = variableItemData[VariableItemData::TYPE].toString();
  mValue = variableItemData[VariableItemData::VALUE].toString();
  mUnit = variableItemData[VariableItemData::UNIT].toString();
  mDisplayUnit = variableItemData[VariableItemData::DISPLAYUNIT].toString();
  mPreviousUnit = variableItemData[VariableItemData::DISPLAYUNIT].toString();
  mDisplayUnits = variableItemData[VariableItemData::DISPLAYUNITS].toStringList();
  mDescription = variableItemData[VariableItemData::DESCRIPTION].toString();
  mToolTip = variableItemData[VariableItemData::TOOLTIP].toString();
  mIsMainArray = variableItemData[VariableItemData::ISMAINARRAY].toBool();
  mUses = variableItemData[VariableItemData::USES].toStringList();
  mInitialUses = variableItemData[VariableItemData::INITIAL_USES].toStringList();
  mDefinedIn.clear();
  foreach(QVariant var, variableItemData[VariableItemData::DEFINED_IN].toList()) {
    mDefinedIn << var.value<IntStringPair>();
  }
  mInfoFileName = variableItemData[VariableItemData::INFOFILE].toString();
  mExistInResultFile = variableItemData[VariableItemData::EXISTINRESULTFILE].toBool();
}

/*!
 * \brief VariablesTreeItem::getPlotVariable
 * Returns the plot variable name.
 * \return
 */
QString VariablesTreeItem::getPlotVariable()
{
  return QString(mVariableName).remove(0, mFileName.length() + 1);
}

/*!
 * \brief VariablesTreeItem::isString
 * Returns true if variable type is String.
 * \return
 */
bool VariablesTreeItem::isString() const
{
  return mType.compare(QStringLiteral("String")) == 0;
}

/*!
 * \brief VariablesTreeItem::isMainArrayProtected
 * Checks if the array variable is protected.\n
 * For protected arrays we need to check the first index to see if it is protected or not.
 * \return
 */
bool VariablesTreeItem::isMainArrayProtected() const
{
  if (mChildren.size() > 0) {
    return mChildren.at(0)->getExistInResultFile();
  } else {
    return false;
  }
}

QIcon VariablesTreeItem::getVariableTreeItemIcon(QString name) const
{
  if (name.endsWith(".mat") || name.endsWith(".arrow"))
    return QIcon(":/Resources/icons/mat.svg");
  else if (name.endsWith(".plt"))
    return QIcon(":/Resources/icons/plt.svg");
  else if (name.endsWith(".csv"))
    return QIcon(":/Resources/icons/csv.svg");
  else
    return QIcon(":/Resources/icons/interaction.svg");
}

void VariablesTreeItem::insertChild(int position, VariablesTreeItem *pVariablesTreeItem)
{
  mChildren.insert(position, pVariablesTreeItem);
  mChildrenHash.insert(pVariablesTreeItem->getVariableName(), pVariablesTreeItem);
}

VariablesTreeItem* VariablesTreeItem::child(int row)
{
  return mChildren.value(row);
}

void VariablesTreeItem::removeChild(VariablesTreeItem *pVariablesTreeItem)
{
  mChildren.removeOne(pVariablesTreeItem);
  mChildrenHash.remove(pVariablesTreeItem->getVariableName());
  delete pVariablesTreeItem;
}

int VariablesTreeItem::columnCount() const
{
  return 5;
}

/*!
 * \brief VariablesTreeItem::setData
 * Updates the item data.
 * \param column
 * \param value
 * \param role
 * \return
 */
bool VariablesTreeItem::setData(int column, const QVariant &value, int role)
{
  if (column == 0 && role == Qt::CheckStateRole) {
    if (value.toInt() == Qt::Checked) {
      setChecked(true);
    } else if (value.toInt() == Qt::Unchecked) {
      setChecked(false);
    }
    return true;
  } else if (column == 1 && role == Qt::EditRole) {
    if (mValue.compare(value.toString()) != 0) {
      mValueChanged = true;
      mValue = value.toString();
    }
    return true;
  } else if (column == 3 && role == Qt::EditRole) {
    if (mDisplayUnit.compare(value.toString()) != 0) {
      mPreviousUnit = mDisplayUnit;
      mDisplayUnit = value.toString();
    }
    return true;
  }
  return false;
}

QVariant VariablesTreeItem::data(int column, int role) const
{
  switch (column) {
    case 0:
      switch (role) {
        case Qt::DisplayRole:
          return mDisplayVariableName;
        case Qt::DecorationRole:
          return mIsRootItem ? getVariableTreeItemIcon(mVariableName) : QIcon();
        case Qt::ToolTipRole:
          return mToolTip;
        case Qt::CheckStateRole:
          /* Show checkbox for,
           * nodes without children i.e., leaf nodes and exist in the result file
           * nodes that are array
           */
          if (parent()->parent() && ((mChildren.size() == 0 && mExistInResultFile) || (mIsMainArray && isMainArrayProtected()))) {
            return isChecked() ? Qt::Checked : Qt::Unchecked;
           } else {
            return QVariant();
          }
        default:
          return QVariant();
      }
    case 1:
      switch (role) {
        case Qt::DisplayRole:
        case Qt::ToolTipRole:
        case Qt::EditRole:
          return mValue;
        case Qt::FontRole:
          if (isParameter()) {
            QFont font;
            font.setItalic(true);
            return font;
          } else {
            return QVariant();
          }
        default:
          return QVariant();
      }
    case 2:
      switch (role) {
        case Qt::DisplayRole:
        case Qt::ToolTipRole:
          return OMPlot::Plot::convertUnitToSymbol(mUnit);
        default:
          return QVariant();
      }
    case 3:
      switch (role) {
        case Qt::DisplayRole:
        case Qt::ToolTipRole:
          return OMPlot::Plot::convertUnitToSymbol(mDisplayUnit);
        default:
          return QVariant();
      }
    case 4:
      switch (role) {
        case Qt::DisplayRole:
        case Qt::ToolTipRole:
          /* Show the description of child in case of array variables
           * See #14980
           */
          if (mIsMainArray && !mChildren.isEmpty()) {
            return mChildren.at(0)->getDescription();
          } else {
            return mDescription;
          }
        default:
          return QVariant();
      }
    default:
      return QVariant();
  }
}

int VariablesTreeItem::row() const
{
  if (mpParentVariablesTreeItem)
    return mpParentVariablesTreeItem->mChildren.indexOf(const_cast<VariablesTreeItem*>(this));

  return 0;
}

VariablesTreeItem* VariablesTreeItem::rootParent()
{
  // since we have global mpRootVariablesTreeItem so we return one level down from this function in order to get the top level item.
  VariablesTreeItem *pVariablesTreeItem, *pVariablesTreeItem1;
  pVariablesTreeItem = this;
  pVariablesTreeItem1 = this;
  while (pVariablesTreeItem->mpParentVariablesTreeItem) {
    pVariablesTreeItem1 = pVariablesTreeItem;
    pVariablesTreeItem = pVariablesTreeItem->mpParentVariablesTreeItem;
  }
  return pVariablesTreeItem1;
}

/*!
 * \brief VariablesTreeItem::getValue
 * Returns the value in the desired unit or
 * an empty value in case of conversion error.
 * \param fromUnit
 * \param toUnit
 * \return
 */
QVariant VariablesTreeItem::getValue(QString fromUnit, QString toUnit)
{
  QString value = "";
  if (fromUnit.compare(toUnit) == 0) {
    value = mValue;
  } else {
    OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits(fromUnit, toUnit);
    if (convertUnit.unitsCompatible) {
      bool ok = false;
      qreal realValue = mValue.toDouble(&ok);
      if (ok) {
        realValue = Utilities::convertUnit(realValue, convertUnit.offset, convertUnit.scaleFactor);
        value = StringHandler::number(realValue);
      }
    }
  }
  return value;
}

VariablesTreeModel::VariablesTreeModel(VariablesTreeView *pVariablesTreeView)
  : QAbstractItemModel(pVariablesTreeView)
{
  mpVariablesTreeView = pVariablesTreeView;
  QVector<QVariant> headers;
  headers << "" << "" << Helper::variables << Helper::variables << "" << tr("Value") << tr("Unit") << tr("Display Unit")
          << QStringList() << Helper::description << "" << false << QStringList() << QStringList() << QStringList() << "dummy.json" << false;
  mpRootVariablesTreeItem = new VariablesTreeItem(headers, 0, true);
  mpActiveVariablesTreeItem = 0;
}

int VariablesTreeModel::columnCount(const QModelIndex &parent) const
{
  if (parent.isValid())
    return static_cast<VariablesTreeItem*>(parent.internalPointer())->columnCount();
  else
    return mpRootVariablesTreeItem->columnCount();
}

int VariablesTreeModel::rowCount(const QModelIndex &parent) const
{
  VariablesTreeItem *pParentVariablesTreeItem;
  if (parent.column() > 0) {
    return 0;
  }

  if (!parent.isValid()) {
    pParentVariablesTreeItem = mpRootVariablesTreeItem;
  } else {
    pParentVariablesTreeItem = static_cast<VariablesTreeItem*>(parent.internalPointer());
  }
  return pParentVariablesTreeItem ? pParentVariablesTreeItem->mChildren.size() : 0;
}

QVariant VariablesTreeModel::headerData(int section, Qt::Orientation orientation, int role) const
{
  if (orientation == Qt::Horizontal && role == Qt::DisplayRole)
    return mpRootVariablesTreeItem->data(section);
  return QVariant();
}

QModelIndex VariablesTreeModel::index(int row, int column, const QModelIndex &parent) const
{
  if (!hasIndex(row, column, parent)) {
    return QModelIndex();
  }

  VariablesTreeItem *pParentVariablesTreeItem;
  if (!parent.isValid()) {
    pParentVariablesTreeItem = mpRootVariablesTreeItem;
  } else {
    pParentVariablesTreeItem = static_cast<VariablesTreeItem*>(parent.internalPointer());
  }

  if (row < 0 || row >= pParentVariablesTreeItem->mChildren.size()) {
    return QModelIndex();
  }

  return createIndex(row, column, pParentVariablesTreeItem->child(row));
}

QModelIndex VariablesTreeModel::parent(const QModelIndex &index) const
{
  if (!index.isValid())
    return QModelIndex();

  VariablesTreeItem *pChildVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  VariablesTreeItem *pParentVariablesTreeItem = pChildVariablesTreeItem->parent();
  if (pParentVariablesTreeItem == mpRootVariablesTreeItem)
    return QModelIndex();

  return createIndex(pParentVariablesTreeItem->row(), 0, pParentVariablesTreeItem);
}

/*!
 * \brief VariablesTreeModel::setData
 * Updates the model data.
 * \param index
 * \param value
 * \param role
 * \return
 */
bool VariablesTreeModel::setData(const QModelIndex &index, const QVariant &value, int role)
{
  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  if (!pVariablesTreeItem) {
    return false;
  }
  QString displayUnit = pVariablesTreeItem->getDisplayUnit();
  bool result = pVariablesTreeItem->setData(index.column(), value, role);
  if (index.column() == 0 && role == Qt::CheckStateRole) {
    if (!signalsBlocked()) {
      PlottingPage *pPlottingPage = OptionsDialog::instance()->getPlottingPage();
      int keyDown = static_cast<int>(QApplication::keyboardModifiers());
      emit itemChecked(index, pPlottingPage->getCurveThickness(), pPlottingPage->getCurvePattern(), keyDown);
    }
  } else if (index.column() == 1) { // value
    if (!signalsBlocked()) {
      VariablesTreeItem *pVariablesRootTreeItem = pVariablesTreeItem->rootParent();
      if (pVariablesRootTreeItem->getSimulationOptions().isInteractiveSimulation()) {
        emit valueEntered(index);
      }
    }
  } else if (index.column() == 3) { // display unit
    if (!signalsBlocked() && displayUnit.compare(value.toString()) != 0) {
      emit unitChanged(index);
    }
  }
  updateVariablesTreeItem(pVariablesTreeItem, index.column());
  return result;
}

QVariant VariablesTreeModel::data(const QModelIndex &index, int role) const
{
  if (!index.isValid())
    return QVariant();

  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  return pVariablesTreeItem->data(index.column(), role);
}

Qt::ItemFlags VariablesTreeModel::flags(const QModelIndex &index) const
{
  if (!index.isValid()) {
    return Qt::ItemFlags();
  }

  Qt::ItemFlags flags = Qt::ItemIsEnabled | Qt::ItemIsSelectable;
  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  if ((index.column() == 0 && pVariablesTreeItem && pVariablesTreeItem->parent() != mpRootVariablesTreeItem)
      && ((pVariablesTreeItem->mChildren.size() == 0 && pVariablesTreeItem->getExistInResultFile())
          || (pVariablesTreeItem->isMainArray() && pVariablesTreeItem->isMainArrayProtected()))) {
    flags |= Qt::ItemIsUserCheckable;
    // Disable string type since is not stored in the result file and we can't plot them
    if (pVariablesTreeItem->isString()) {
      flags &= ~Qt::ItemIsEnabled;
    }
  } else if (index.column() == 1 && pVariablesTreeItem && pVariablesTreeItem->mChildren.size() == 0 && pVariablesTreeItem->isEditable()) {
    flags |= Qt::ItemIsEditable;
  } else if (index.column() == 3) {
    flags |= Qt::ItemIsEditable;
  }

  return flags;
}

/*!
 * \brief VariablesTreeModel::findVariablesTreeItem
 * Finds the VariablesTreeItem based on the name and case sensitivity in pVariablesTreeItem and its children.
 * \param name
 * \param pVariablesTreeItem
 * \param caseSensitivity
 * \return
 */
VariablesTreeItem* VariablesTreeModel::findVariablesTreeItem(const QString &name, VariablesTreeItem *pVariablesTreeItem, Qt::CaseSensitivity caseSensitivity) const
{
  if (pVariablesTreeItem->getVariableName().compare(name, caseSensitivity) == 0) {
    return pVariablesTreeItem;
  }

  if (VariablesTreeItem *pFoundVariablesTreeItem = findVariablesTreeItemOneLevel(name, pVariablesTreeItem, caseSensitivity)) {
    return pFoundVariablesTreeItem;
  }

  for (VariablesTreeItem* child : pVariablesTreeItem->mChildren) {
    if (VariablesTreeItem *pFoundVariablesTreeItem = findVariablesTreeItem(name, child, caseSensitivity)) {
      return pFoundVariablesTreeItem;
    }
  }

  return nullptr;
}

/*!
 * \brief VariablesTreeModel::findVariablesTreeItemOneLevel
 * Finds the VariablesTreeItem based on the name and case sensitivity only in the children of pVariablesTreeItem
 * \param name
 * \param pVariablesTreeItem
 * \param caseSensitivity
 * \return
 */
VariablesTreeItem* VariablesTreeModel::findVariablesTreeItemOneLevel(const QString &name, VariablesTreeItem *pVariablesTreeItem, Qt::CaseSensitivity caseSensitivity) const
{
  if (!pVariablesTreeItem) {
    pVariablesTreeItem = mpRootVariablesTreeItem;
  }

  if (caseSensitivity == Qt::CaseSensitive) {
    auto it = pVariablesTreeItem->mChildrenHash.find(name);
    return it != pVariablesTreeItem->mChildrenHash.end() ? it.value() : nullptr;
  } else {
    // QHash doesn’t support case-insensitive keys directly,
    // so fallback to linear search for insensitive mode:
    for (VariablesTreeItem* child : mpRootVariablesTreeItem->mChildren) {
      if (child->getVariableName().compare(name, Qt::CaseInsensitive) == 0) {
        return child;
      }
    }
    return nullptr;
  }
}

/*!
 * \brief VariablesTreeModel::findVariablesTreeItemFromClassNameTopLevel
 * Finds the VariablesTreeItem based on the className and case sensitivity only in the top level
 * \param className
 * \return
 */
VariablesTreeItem *VariablesTreeModel::findVariablesTreeItemFromClassNameTopLevel(const QString &className) const
{
  for (VariablesTreeItem* child : mpRootVariablesTreeItem->mChildren) {
    if (child->getSimulationOptions().getClassName().compare(className) == 0) {
      return child;
    }
  }
  return nullptr;
}

/*!
 * \brief VariablesTreeModel::updateVariablesTreeItem
 * Triggers a view update for the VariablesTreeItem in the Variable Browser.
 * \param pVariablesTreeItem
 */
void VariablesTreeModel::updateVariablesTreeItem(VariablesTreeItem *pVariablesTreeItem, int column)
{
  QModelIndex index = variablesTreeItemIndex(pVariablesTreeItem, column);
  // makesure we don't block signals when updating the model
  bool state = blockSignals(false);
  emit dataChanged(index, index);
  blockSignals(state);
}

QModelIndex VariablesTreeModel::variablesTreeItemIndex(VariablesTreeItem *pVariablesTreeItem, int column) const
{
  if (!pVariablesTreeItem || pVariablesTreeItem == mpRootVariablesTreeItem) {
    return QModelIndex();
  }

  return createIndex(pVariablesTreeItem->row(), column, pVariablesTreeItem);
}

/*!
 * \brief takeOverrideFile
 * Removes the -overrideFile flags from the list.
 * \param pFlags
 * \return The file of the last one.
 */
static QString takeOverrideFile(QStringList *pFlags)
{
  const QString prefix = QStringLiteral("-overrideFile");
  QString fileName;
  int i = 0;
  while (i < pFlags->size()) {
    const QString flag = pFlags->at(i);
    if (flag.startsWith(prefix + "=")) {
      fileName = flag.mid(prefix.size() + 1);
      pFlags->removeAt(i);
    } else if (flag.compare(prefix) == 0) {
      pFlags->removeAt(i);
      if (i < pFlags->size()) {
        fileName = pFlags->takeAt(i);
      }
    } else {
      i++;
    }
  }
  return fileName;
}

/*!
 * \brief readOverrideFile
 * Reads the name=value pairs of an -overrideFile as the simulation runtime does.
 * \param fileName - relative to the working directory, where the simulation runs.
 * \return
 */
static QMap<QString, QString> readOverrideFile(const QString &fileName)
{
  QMap<QString, QString> overrides;
  if (fileName.isEmpty()) {
    return overrides;
  }
  QFile file(QDir(OptionsDialog::instance()->getGeneralSettingsPage()->getWorkingDirectory()).filePath(fileName));
  if (!file.open(QIODevice::ReadOnly)) {
    return overrides;
  }
  const QStringList lines = QString::fromUtf8(file.readAll()).split('\n');
  file.close();
  foreach (const QString &line, lines) {
    if (line.trimmed().startsWith("//")) {
      continue;
    }
    // Commas also separate the pairs, except in subscripts and in a value in double quotes.
    int depth = 0, start = 0;
    bool quoted = false;
    for (int i = 0; i <= line.size(); i++) {
      const QChar c = i < line.size() ? line.at(i) : QChar(',');
      if (quoted) {
        if (c == '\\') {
          i++;
        } else if (c == '"') {
          quoted = false;
        }
      } else if (c == '"') {
        quoted = true;
      } else if (c == '[') {
        depth++;
      } else if (c == ']') {
        depth--;
      } else if (c == ',' && depth == 0) {
        const QString pair = line.mid(start, i - start);
        const int equal = pair.indexOf('=');
        if (equal > 0) {
          overrides.insert(pair.left(equal).trimmed(), pair.mid(equal + 1).trimmed());
        }
        start = i + 1;
      }
    }
  }
  return overrides;
}

/*!
 * \brief jsonText
 * A start value of -listVariables as text; the elements of an array separated by spaces.
 */
static QString jsonText(const QJsonValue &value, bool integer)
{
  switch (value.type()) {
    case QJsonValue::Bool:
      return value.toBool() ? QStringLiteral("true") : QStringLiteral("false");
    case QJsonValue::Double: {
      if (integer) {
        return QString::number(static_cast<qint64>(value.toDouble()));
      }
      // As omc writes a Real: 2.0, not 2.
      QString text = QString::number(value.toDouble(), 'g', QLocale::FloatingPointShortest);
      if (!text.contains(QRegularExpression("[.eni]"))) {
        text.append(".0");
      }
      return text;
    }
    case QJsonValue::String:
      return value.toString();
    case QJsonValue::Array: {
      QStringList elements;
      for (const QJsonValue &element : value.toArray()) {
        elements.append(jsonText(element, integer));
      }
      return elements.join(' ');
    }
    default:
      return QString();
  }
}

/*!
 * \brief VariablesTreeModel::listVariables
 * Asks the simulation executable for the variables of the model, with the
 * start values of the run's -override flags. The wasm-jit target has no
 * executable; omc reads its init file.
 * \param executable - the path of the simulation executable, for wasm-jit of the model's file name prefix.
 * \param simulationOptions
 * \param error - the reason if the variables could not be read.
 * \return the output of -listVariables.
 */
QJsonObject VariablesTreeModel::listVariables(const QString &executable, const SimulationOptions &simulationOptions, QString *error)
{
  QStringList flags;
  for (const QString &flag : simulationOptions.getSimulationFlags()) {
    if (flag.startsWith(QStringLiteral("-override=")) || flag.startsWith(QStringLiteral("-overrideFile="))) {
      flags.append(flag);
    }
  }
  QByteArray output;
  if (simulationOptions.getTargetLanguage().compare(QStringLiteral("wasm-jit")) == 0) {
    // omc splits simflags on whitespace outside quotes.
    for (QString &flag : flags) {
      if (flag.contains(QRegularExpression("\\s"))) {
        flag = QString("'%1'").arg(flag);
      }
    }
    OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
    pOMCProxy->sendCommand(QString("readInitFile(\"%1_init.bin\", json = true, simflags = \"%2\")")
                           .arg(executable, flags.join(' ').replace('"', "\\\"")));
    output = StringHandler::unparse(pOMCProxy->getResult()).toUtf8();
  } else {
    flags = QStringList() << "-listVariables" << QString("-inputPath=%1").arg(QFileInfo(executable).absolutePath()) << flags;
#if QT_CONFIG(process)
    QString program = executable;
    QStringList args = flags;
    QProcess process;
    process.setWorkingDirectory(OptionsDialog::instance()->getGeneralSettingsPage()->getWorkingDirectory());
    bool wsl = false;
#if defined(_WIN32)
    wsl = OptionsDialog::instance()->getSimulationPage()->getTargetBuildComboBox()->currentData().toString() == "wsl";
    if (wsl) {
      // As SimulationOutputWidget::runSimulationExecutable runs the Linux executable.
      args = QStringList() << "--cd" << QDir::toNativeSeparators(QString(Helper::OpenModelicaHome) + "/share/omc/scripts")
                           << "--exec" << "sh" << "wsl-run.sh"
                           << QDir::toNativeSeparators(OptionsDialog::instance()->getGeneralSettingsPage()->getWorkingDirectory())
                           << executable << flags;
      program = "wsl.exe";
    } else {
      QString environmentWarning;
      QProcessEnvironment processEnvironment = StringHandler::modelicaSimulationProcessEnvironment(program + ".bat", &environmentWarning);
      program.append(".exe");
      process.setProcessEnvironment(processEnvironment);
    }
#endif
    if (!wsl && !QFileInfo::exists(program)) {
      *error = GUIMessages::getMessage(GUIMessages::FILE_NOT_FOUND).arg(program);
      return QJsonObject();
    }
    process.start(program, args);
    if (!process.waitForFinished(60000) || process.exitStatus() != QProcess::NormalExit || process.exitCode() != 0) {
      *error = QString("%1 %2: %3%4").arg(program, args.join(' '), process.errorString(), QString::fromUtf8(process.readAllStandardOutput()));
      process.kill();
      return QJsonObject();
    }
    output = process.readAllStandardOutput();
#else
    *error = tr("Cannot run %1").arg(executable);
    return QJsonObject();
#endif
  }
  QJsonParseError parseError;
  const QJsonDocument document = QJsonDocument::fromJson(output, &parseError);
  if (!document.isObject()) {
    *error = QString("%1: %2").arg(parseError.errorString(), QString::fromUtf8(output.left(1000)));
    return QJsonObject();
  }
  return document.object();
}

/*!
 * \brief VariablesTreeModel::readVariables
 * Reads the variables of -listVariables.
 * \param variables - the output of -listVariables.
 * \param simulationOptions
 * \param variablesList - the variables are appended to it if it is empty.
 */
void VariablesTreeModel::readVariables(const QJsonObject &variables, SimulationOptions simulationOptions, QStringList *variablesList)
{
  // if the variables list is empty then add the scalar variables to the list
  bool addVariablesToList = variablesList->isEmpty();
  bool protectedVariables = simulationOptions.getProtectedVariables();
  bool ignoreHideResult = simulationOptions.getIgnoreHideResult();
  for (const QJsonValue &value : variables.value(QStringLiteral("variables")).toArray()) {
    const QJsonObject variable = value.toObject();
    const QJsonValue hideResult = variable.value(QStringLiteral("hideResult"));
    ScalarVariable scalarVariable;
    scalarVariable.name = variable.value(QStringLiteral("name")).toString();
    scalarVariable.description = variable.value(QStringLiteral("description")).toString();
    scalarVariable.isValueChangeable = variable.value(QStringLiteral("isValueChangeable")).toBool();
    scalarVariable.variability = variable.value(QStringLiteral("variability")).toString();
    scalarVariable.hideResultIsTrue = hideResult.isBool() && hideResult.toBool();
    scalarVariable.hideResultIsFalse = hideResult.isBool() && !hideResult.toBool();
    scalarVariable.isProtected = variable.value(QStringLiteral("isProtected")).toBool();
    scalarVariable.isEncrypted = variable.value(QStringLiteral("isEncrypted")).toBool();
    scalarVariable.type = variable.value(QStringLiteral("type")).toString();
    scalarVariable.start = jsonText(variable.value(QStringLiteral("start")), scalarVariable.type != QLatin1String("Real"));
    scalarVariable.unit = variable.value(QStringLiteral("unit")).toString();
    scalarVariable.displayUnit = variable.value(QStringLiteral("displayUnit")).toString();
    /* Skip variables,
     *   1. If ignoreHideResult is not set and hideResult is true.
     *   2. If emit protected flag is false and variable is protected OR if variable belongs to an encrytped model.
     *      If hideResult is false for protected variable then we show it, but not the obfuscated name of an encrypted one.
     */
    if ((ignoreHideResult || !scalarVariable.hideResultIsTrue)
        && ((protectedVariables && !scalarVariable.isEncrypted) || (!scalarVariable.isProtected || (!ignoreHideResult && scalarVariable.hideResultIsFalse && !scalarVariable.isEncrypted)))) {
      // The elements of an array variable are taken from the result file, see insertVariablesItems.
      if (variable.contains(QStringLiteral("dimensions"))) {
        mArrayVariablesHash.insert(removeSubscripts(scalarVariable.name), scalarVariable);
        continue;
      }
      mScalarVariablesHash.insert(scalarVariable.name, scalarVariable);
      if (addVariablesToList) {
        variablesList->append(scalarVariable.name);
      }
    }
  }
}

/*!
 * \brief VariablesTreeModel::removeVariableTreeItem
 * Removes the VariablesTreeItem.
 * \param variable
 * \param closeInteractivePlotWindow
 * \return
 */
bool VariablesTreeModel::removeVariableTreeItem(QString variable, bool closeInteractivePlotWindow)
{
  VariablesTreeItem *pVariablesTreeItem = findVariablesTreeItem(variable, mpRootVariablesTreeItem);
  if (pVariablesTreeItem) {
    MainWindow::instance()->getSimulationDialog()->removeInteractiveSimulation(pVariablesTreeItem->getSimulationOptions().isInteractiveSimulation(),
                                                                               pVariablesTreeItem->getFileName(), closeInteractivePlotWindow);
    removeVariableTreeItem(pVariablesTreeItem);
    return true;
  }
  return false;
}

void VariablesTreeModel::removeVariableTreeItem(VariablesTreeItem *pVariablesTreeItem)
{
  // now remove the item
  VariablesTreeItem *pParentVariablesTreeItem = pVariablesTreeItem->parent();
  if (pParentVariablesTreeItem) {
    /* Reset the active VariablesTreeItem so the contorls are disabled when initializeVisualization is called.
     * The can controls can be enabled if diagramWindow is active and we have a corresponding VariablesTreeItem for it.
     */
    if (pVariablesTreeItem == mpActiveVariablesTreeItem) {
      mpActiveVariablesTreeItem = 0;
    }
    int row = pVariablesTreeItem->row();
    beginRemoveRows(variablesTreeItemIndex(pParentVariablesTreeItem), row, row);
    pParentVariablesTreeItem->removeChild(pVariablesTreeItem);
    endRemoveRows();
    mpVariablesTreeView->getVariablesWidget()->initializeVisualization();
  }
  mpVariablesTreeView->getVariablesWidget()->findVariables();
}

/*!
 * \brief sortVariablesTreeItemChildren
 * Recursively sorts a tree item's children by the natural sort of their display
 * name. The comparator calls the non-virtual VariablesTreeItem::data, so unlike
 * QSortFilterProxyModel::lessThan there is no virtual call_indirect (which traps
 * under Asyncify on wasm).
 * \param pVariablesTreeItem
 */
static void sortVariablesTreeItemChildren(VariablesTreeItem *pVariablesTreeItem)
{
  std::sort(pVariablesTreeItem->mChildren.begin(), pVariablesTreeItem->mChildren.end(),
            [](VariablesTreeItem *pLeft, VariablesTreeItem *pRight) {
              return StringHandler::naturalSort(pLeft->data(0, Qt::DisplayRole).toString(),
                                                pRight->data(0, Qt::DisplayRole).toString());
            });
  for (VariablesTreeItem *pChild : pVariablesTreeItem->mChildren) {
    sortVariablesTreeItemChildren(pChild);
  }
}

/*!
 * \brief VariablesTreeModel::sortVariablesTreeItems
 * Sorts the variable tree in place (each node's children by natural sort),
 * preserving persistent indexes. Used on wasm instead of the proxy sort.
 */
void VariablesTreeModel::sortVariablesTreeItems()
{
  emit layoutAboutToBeChanged();
  const QModelIndexList oldIndexes = persistentIndexList();
  QVector<VariablesTreeItem*> items;
  items.reserve(oldIndexes.size());
  for (const QModelIndex &index : oldIndexes) {
    items << static_cast<VariablesTreeItem*>(index.internalPointer());
  }
  sortVariablesTreeItemChildren(mpRootVariablesTreeItem);
  for (int i = 0; i < oldIndexes.size(); ++i) {
    VariablesTreeItem *pItem = items.at(i);
    if (pItem) {
      changePersistentIndex(oldIndexes.at(i), createIndex(pItem->row(), oldIndexes.at(i).column(), pItem));
    }
  }
  emit layoutChanged();
}

/*!
 * \brief VariablesTreeModel::insertVariablesItems
 * Inserts the variables in the Variable Browser.
 * \param fileName
 * \param filePath
 * \param variablesList
 * \param simulationOptions
 * \return
 */
bool VariablesTreeModel::insertVariablesItems(QString fileName, QString filePath, QStringList variablesList, SimulationOptions simulationOptions)
{
  QString toolTip;
  if (simulationOptions.isInteractiveSimulation()) {
    toolTip = tr("Interactive Simulation\nPort: %1").arg(simulationOptions.getInteractiveSimulationPortNumber());
  } else {
    toolTip = tr("Simulation Result File: %1\n%2: %3/%4").arg(fileName).arg(Helper::fileLocation).arg(filePath).arg(fileName);
  }
  QRegularExpression resultTypeRegExp("(\\.mat|\\.plt|\\.csv|\\.arrow|_res.mat|_res.plt|_res.csv|_res.arrow)");
  QString text(QString(fileName).remove(resultTypeRegExp));
  QVector<QVariant> variabledata;
  variabledata << filePath << fileName << fileName << text << "" << "" << "" << "" << QStringList() << "" << toolTip << false << QStringList() << QStringList() << QStringList() << "dummy.json" << false;

  bool existingTopVariableTreeItem;
  VariablesTreeItem *pTopVariablesTreeItem = findVariablesTreeItemOneLevel(variabledata.at(VariableItemData::NAME).toString(), mpRootVariablesTreeItem);
  if (pTopVariablesTreeItem) {
    pTopVariablesTreeItem->setVariableItemData(variabledata);
    pTopVariablesTreeItem->setSimulationOptions(simulationOptions);
    existingTopVariableTreeItem = true;
  } else {
    pTopVariablesTreeItem = new VariablesTreeItem(variabledata, mpRootVariablesTreeItem, true);
    pTopVariablesTreeItem->setSimulationOptions(simulationOptions);
    int row = rowCount();
    QModelIndex index = variablesTreeItemIndex(mpRootVariablesTreeItem);
    beginInsertRows(index, row, row);
    mpRootVariablesTreeItem->insertChild(row, pTopVariablesTreeItem);
    endInsertRows();
    existingTopVariableTreeItem = false;
  }
  // set the newly inserted VariablesTreeItem active
  mpActiveVariablesTreeItem = pTopVariablesTreeItem;
  /* read the variables from the simulation executable */
  mScalarVariablesHash.clear();
  mArrayVariablesHash.clear();
  const QString infoFileName = QString("%1_info.json").arg(simulationOptions.isValid() ? simulationOptions.getOutputFileName() : text);
  bool readingVariablesFromModel = false;
  // Only a model that OMEdit simulated or loaded is run, not a program next to an opened result file.
  if (simulationOptions.isValid() && !simulationOptions.isInteractiveSimulation()) {
    QString error;
    const QString executable = QString("%1/%2").arg(simulationOptions.getWorkingDirectory(), simulationOptions.getOutputFileName());
    const QJsonObject variables = listVariables(executable, simulationOptions, &error);
    if (error.isEmpty()) {
      readingVariablesFromModel = variablesList.isEmpty();
      readVariables(variables, simulationOptions, &variablesList);
    } else if (variablesList.isEmpty()) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Failed to get the variables of the model; the Variable Browser may be incomplete: %1").arg(error),
                                                            Helper::scriptingKind, Helper::errorLevel));
    }
  }
  QStringList simulationFlags = simulationOptions.getSimulationFlags();
  const QMap<QString, QString> overrides = readOverrideFile(takeOverrideFile(&simulationFlags));
  for (auto it = overrides.constBegin(); it != overrides.constEnd(); ++it) {
    auto scalarVariable = mScalarVariablesHash.find(it.key());
    if (scalarVariable != mScalarVariablesHash.end()) {
      scalarVariable->start = it.value().startsWith('"') ? StringHandler::unparse(it.value()) : it.value();
    }
  }

  QMap<QString,QSet<QString>> usedInitialVars;
  QMap<QString,QSet<QString>> usedVars;
  QMap<QString,QList<IntStringPair>> definedIn;

  JsonDocument jsonDocument;
  if (jsonDocument.parse(QString("%1%2%3").arg(filePath, QDir::separator(), infoFileName))) {
    QVariantMap result = jsonDocument.result.toMap();
    QVariantList eqs = result["equations"].toList();
    for (int i=0; i<eqs.size(); i++) {
      QVariantMap veq = eqs[i].toMap();
      bool isInitial = (veq.find("section") != veq.end() && veq["section"] == QString("initial"));

      if (veq.find("defines") != veq.end()) {
        QStringList defines = Utilities::variantListToStringList(veq["defines"].toList());
        foreach (QString v1, defines) {
          if (!definedIn.contains(v1)) {
            definedIn[v1] = QList<IntStringPair>();
          }
          definedIn[v1] << IntStringPair(veq["eqIndex"].toInt(), veq.find("section") != veq.end() ? veq["section"].toString() : QString("unknown"));
          if (veq.find("uses") != veq.end()) {
            QStringList uses = Utilities::variantListToStringList(veq["uses"].toList());
            foreach (QString v2, uses) {
              if (isInitial) {
                usedInitialVars[v1].insert(v2);
              } else {
                usedVars[v1].insert(v2);
              }
            }
          }
        }
      }
    }
  } else {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, jsonDocument.errorString, Helper::scriptingKind, Helper::errorLevel));
    MainWindow::instance()->printStandardOutAndErrorFilesMessages();
  }
  /* open the result file, for the final values */
  omc::ResultFile matReader;
  if (fileName.endsWith(".mat") || fileName.endsWith(".arrow")) {
    try {
      matReader.open(QString(filePath + "/" + fileName).toStdString());
    } catch (const omc::ResultError &e) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, GUIMessages::getMessage(GUIMessages::ERROR_OPENING_FILE).arg(filePath + "/" + fileName)
                                                            .arg(QString(e.what())), Helper::scriptingKind, Helper::errorLevel));
    }
  }
  // create hash based VariableNode
  VariableNode *pTopVariableNode = new VariableNode(variabledata);
  // remove time from variables list
  variablesList.removeOne("time");
  /* Fixes issue #7551
   * Add the $cpuTime variable to the list if cpu time flag is set.
   * The variables of the model (-listVariables) do not contain $cpuTime, which is in model_res.mat file.
   */
  if (simulationOptions.isValid() && simulationOptions.getCPUTime()) {
    variablesList.append("$cpuTime");
  }
  /* Issue #7632 Variable Browser show non-existing variable
   * Show the non-existing variables as we want to use them for resimulation e.g., string variables.
   * But don't make them checkable so user can't plot them.
   */
  QSet<QString> variableSetFromResultFile;
  if (readingVariablesFromModel && !simulationOptions.isInteractiveSimulation()) {
    QStringList lst = MainWindow::instance()->getOMCProxy()->readSimulationResultVars(QString("%1%2%3").arg(filePath, QDir::separator(), fileName));
    /* QStringList::contains() does a linear search → O(n).
     * QSet::contains() does a hash lookup → O(1).
     * So convert the list to set outside the loop.
     */
    variableSetFromResultFile = QSet<QString>(lst.begin(), lst.end());
    /* The result file has the scalar elements x[1], x[2], ... of an ArrayVariable x. */
    if (!mArrayVariablesHash.isEmpty()) {
      foreach (QString variable, lst) {
        if (!mScalarVariablesHash.contains(variable) && mArrayVariablesHash.contains(removeSubscripts(variable))) {
          variablesList.append(variable);
        }
      }
    }
  }

#if !defined(__EMSCRIPTEN__)
  OpcUaClient *pOpcUaClient = simulationOptions.isInteractiveSimulation()
      ? MainWindow::instance()->getSimulationDialog()->getOpcUaClient(simulationOptions.getInteractiveSimulationPortNumber())
      : nullptr;
#endif
  QStringList parts;
  // Shared state between makeData and postCreate — both need changeAble and variability
  // but getVariableInformation fills them inside makeData and postCreate reads them.
  struct NodeExtras { bool changeAble = false; QString variability; };
  NodeExtras extras;
  const int prefixLen = pTopVariablesTreeItem->getVariableName().length() + 1;

  foreach (QString plotVariable, variablesList) {
    if (plotVariable.startsWith("der(")) {
      QString str = plotVariable;
      str.chop((str.lastIndexOf("der(")/4)+1);
      parts = StringHandler::makeVariablePartsWithInd(str.mid(str.lastIndexOf("der(") + 4));
    } else if (plotVariable.startsWith("previous(")) {
      QString str = plotVariable;
      str.chop((str.lastIndexOf("previous(")/9)+1);
      parts = StringHandler::makeVariablePartsWithInd(str.mid(str.lastIndexOf("previous(") + 9));
    } else {
      parts = StringHandler::makeVariablePartsWithInd(plotVariable);
    }

    // reset extras
    extras.changeAble = false;
    extras.variability.clear();
    Utilities::buildVariableNodeTree(pTopVariableNode, fileName % ".", plotVariable, parts,
                                     [&](const QString &fullName, const QString &displayName, bool isMainArray) -> QVector<QVariant> {
      /* Strip the file prefix to get the bare variable name for XML lookup */
      QString variableToFind = fullName.mid(prefixLen);
      /* Get variable information from mat/xml */
      QString type, value, unit, displayUnit, description;
      getVariableInformation(&matReader, variableToFind, &type, &value, &extras.changeAble, &extras.variability, &unit, &displayUnit, &description);
#if !defined(__EMSCRIPTEN__)
      /* A running simulation accepts only the writes its OPC UA server allows */
      if (pOpcUaClient) {
        Variable *pVariable = pOpcUaClient->getVariables()->value(variableToFind);
        extras.changeAble = pVariable && pVariable->isWritable();
      }
#endif

      QVector<QVariant> variableData;
      variableData << filePath << fileName << fullName << displayName;
      /* type and value */
      variableData << type << value;
      /* unit */
      variableData << unit;
      /* displayUnit */
      variableData << displayUnit;
      /* displayUnits */
      if (type.compare(QStringLiteral("String")) != 0 && !unit.isEmpty()) {
        QStringList displayUnits;
        displayUnits << unit;
        /* use unit as displayUnit if there is none, or if the value can't be converted to it */
        variableData[VariableItemData::DISPLAYUNIT] = unit;
        if (!displayUnit.isEmpty()) {
          /* convert value to displayUnit */
          OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits(unit, displayUnit);
          if (convertUnit.unitsCompatible) {
            displayUnits << displayUnit;
            variableData[VariableItemData::DISPLAYUNIT] = displayUnit;
            bool ok = true;
            qreal realValue = value.toDouble(&ok);
            if (ok) {
              realValue = Utilities::convertUnit(realValue, convertUnit.offset, convertUnit.scaleFactor);
              variableData[VariableItemData::VALUE] = StringHandler::number(realValue);
            }
          }
        }
        Utilities::addDefaultDisplayUnit(unit, displayUnits);
        variableData << displayUnits;
      } else {
        variableData << QStringList();
      }
      /* description */
      variableData << description;
      /* tooltip */
      if (simulationOptions.isInteractiveSimulation()) {
        variableData << tr("Variable: %1\nVariability: %2").arg(variableToFind, extras.variability);
      } else {
        variableData << tr("File: %1/%2\nVariable: %3\nVariability: %4").arg(filePath, fileName, variableToFind, extras.variability);
      }
      /* isMainArray */
      variableData << isMainArray;
      /* uses, initialUses, definedIn */
      QString findVariableNoFileName = fullName.right(fullName.size() - fileName.size() - 1);
      if (usedVars.find(findVariableNoFileName) != usedVars.end()) {
        QStringList lst = QStringList(usedVars[findVariableNoFileName].values());
        lst << findVariableNoFileName;
        variableData << lst;
      } else {
        variableData << QStringList(findVariableNoFileName);
      }
      if (usedInitialVars.find(findVariableNoFileName) != usedInitialVars.end()) {
        QStringList lst = QStringList(usedInitialVars[findVariableNoFileName].values());
        lst << findVariableNoFileName;
        variableData << lst;
      } else {
        variableData << QStringList(findVariableNoFileName);
      }
      QVariantList variantDefinedIn;
      if (definedIn.find(findVariableNoFileName) != definedIn.end()) {
        foreach (IntStringPair pair, definedIn[findVariableNoFileName]) {
          variantDefinedIn << QVariant::fromValue(pair);
        }
      } else {
        variantDefinedIn << QVariant::fromValue(IntStringPair(0, QString("")));
      }
      variableData << QVariant::fromValue(variantDefinedIn);
      /* infoFileName */
      variableData << infoFileName;
      /* existsInResultFile */
      bool variableExistsInResultFile = true;
      if (readingVariablesFromModel && !variableSetFromResultFile.contains(variableToFind)) {
        variableExistsInResultFile = false;
      }
      variableData << variableExistsInResultFile;

      return variableData;
    },
    [&](VariableNode *pNode) {
      pNode->mEditable = extras.changeAble;
      pNode->mVariability = extras.variability;
    });
  }
  // remove VariablesTreeItems only when result already exists
  if (existingTopVariableTreeItem) {
    filterVariableTreeItem(pTopVariableNode, pTopVariablesTreeItem);
  }
  // insert variables to VariablesTreeModel
  insertVariablesItems(pTopVariableNode, pTopVariablesTreeItem);
  // Delete VariableNode
  delete pTopVariableNode;
  /* Ticket #3016.
   * If you only have one model the message "You must select a class to re-simulate" is annoying.
   * A default behavior of selecting the (single) model would be good.
   * The following line selects the result tree top level item.
   */
  QModelIndex idx = variablesTreeItemIndex(pTopVariablesTreeItem);
  idx = mpVariablesTreeView->getVariablesWidget()->getVariableTreeProxyModel()->mapFromSource(idx);
  mpVariablesTreeView->expand(idx);
  mpVariablesTreeView->setCurrentIndex(idx);
  mpVariablesTreeView->setFocus(Qt::ActiveWindowFocusReason);

  return existingTopVariableTreeItem;
}

void VariablesTreeModel::unCheckVariables(VariablesTreeItem *pVariablesTreeItem)
{
  QVector<VariablesTreeItem*> items = pVariablesTreeItem->mChildren;
  for (int i = 0 ; i < items.size() ; i++) {
    items[i]->setData(0, Qt::Unchecked, Qt::CheckStateRole);
    unCheckVariables(items[i]);
  }
}

void VariablesTreeModel::plotAllVariables(VariablesTreeItem *pVariablesTreeItem, PlotWindow *pPlotWindow)
{
  QVector<VariablesTreeItem*> variablesTreeItems = pVariablesTreeItem->mChildren;
  if (variablesTreeItems.size() == 0) {
    QModelIndex index = variablesTreeItemIndex(pVariablesTreeItem);
    OMPlot::PlotCurve *pPlotCurve = 0;
    foreach (OMPlot::PlotCurve *curve, pPlotWindow->getPlot()->getPlotCurvesList()) {
      if (curve->getNameStructure().compare(pVariablesTreeItem->getVariableName()) == 0) {
        pPlotCurve = curve;
        break;
      }
    }
    setData(index, Qt::Checked, Qt::CheckStateRole);
    mpVariablesTreeView->getVariablesWidget()->plotVariables(index, pPlotWindow->getCurveWidth(), pPlotWindow->getCurveStyle(), Qt::NoModifier, pPlotCurve);
  } else {
    for (int i = 0 ; i < variablesTreeItems.size() ; i++) {
      plotAllVariables(variablesTreeItems[i], pPlotWindow);
    }
  }
}

void VariablesTreeModel::filterVariableTreeItem(VariableNode *pParentVariableNode, VariablesTreeItem *pParentVariablesTreeItem)
{
  foreach (VariablesTreeItem *pVariablesTreeItem, pParentVariablesTreeItem->mChildren) {
    VariableNode *pVariableNode = pParentVariableNode->mChildren.value(pVariablesTreeItem->getVariableName(), 0);
    // if we fail to find the variable node then remove that pVariablesTreeItem
    if (!pVariableNode) {
      removeVariableTreeItem(pVariablesTreeItem);
    } else {
      filterVariableTreeItem(pVariableNode, pVariablesTreeItem);
    }
  }
}

/*!
 * \brief VariablesTreeModel::insertVariablesItems
 * Creates VariablesTreeItem using VariableNode and adds them to the VariablesTreeView.
 * \param pParentVariableNode
 * \param pParentVariablesTreeItem
 */
void VariablesTreeModel::insertVariablesItems(VariableNode *pParentVariableNode, VariablesTreeItem *pParentVariablesTreeItem)
{
  if (pParentVariableNode && !pParentVariableNode->mChildren.isEmpty()) {
    QHash<QString, VariableNode*>::const_iterator iterator = pParentVariableNode->mChildren.constBegin();
    QVector<VariableNode*> variableNodes;
    while (iterator != pParentVariableNode->mChildren.constEnd()) {
      VariableNode *pVariableNode = iterator.value();
      VariablesTreeItem *pVariablesTreeItem = findVariablesTreeItemOneLevel(pVariableNode->mVariableNodeData.at(VariableItemData::NAME).toString(), pParentVariablesTreeItem);
      // if we find the exisitng VariablesTreeItem then we update it otherwise we add it to variableNodes vector
      if (pVariablesTreeItem) {
        pVariablesTreeItem->setVariableItemData(pVariableNode->mVariableNodeData);
        pVariablesTreeItem->setEditable(pVariableNode->mEditable);
        pVariablesTreeItem->setVariability(pVariableNode->mVariability);
      } else {
        variableNodes.append(pVariableNode);
      }
      ++iterator;
    }
    // Insert the new variableNodes.
    if (!variableNodes.isEmpty()) {
      QModelIndex index = variablesTreeItemIndex(pParentVariablesTreeItem);
      int row = rowCount(index);
      beginInsertRows(index, row, row + variableNodes.size() - 1);
      foreach (VariableNode *pVariableNode, variableNodes) {
        VariablesTreeItem *pVariablesTreeItem = new VariablesTreeItem(pVariableNode->mVariableNodeData, pParentVariablesTreeItem);
        pVariablesTreeItem->setEditable(pVariableNode->mEditable);
        pVariablesTreeItem->setVariability(pVariableNode->mVariability);
        pParentVariablesTreeItem->insertChild(row++, pVariablesTreeItem);
      }
      endInsertRows();
    }

    foreach (VariablesTreeItem *pVariablesTreeItem, pParentVariablesTreeItem->mChildren) {
      VariableNode *pVariableNode = pParentVariableNode->mChildren.value(pVariablesTreeItem->getVariableName());
      insertVariablesItems(pVariableNode, pVariablesTreeItem);
    }
  }
}

/*!
 * \brief VariablesTreeModel::removeSubscripts
 * Removes all subscripts from a variable name, e.g., der(a[1].x[2,3]) becomes der(a.x).
 * Subscripts inside quoted identifiers are kept.
 * \param name
 * \return
 */
QString VariablesTreeModel::removeSubscripts(const QString &name)
{
  QString result;
  result.reserve(name.size());
  int depth = 0;
  bool quoted = false;
  for (int i = 0; i < name.size(); ++i) {
    const QChar c = name.at(i);
    if (quoted) {
      if (c == '\\' && i + 1 < name.size()) {
        if (depth == 0) {
          result.append(c);
          result.append(name.at(i + 1));
        }
        ++i;
        continue;
      } else if (c == '\'') {
        quoted = false;
      }
    } else if (c == '\'') {
      quoted = true;
    } else if (c == '[') {
      ++depth;
      continue;
    } else if (c == ']' && depth > 0) {
      --depth;
      continue;
    }
    if (depth == 0) {
      result.append(c);
    }
  }
  return result;
}

/*!
 * \brief VariablesTreeModel::getVariableInformation
 * Returns the variable information like value, unit, displayunit and description.
 * \param pMatReader
 * \param variableToFind
 * \param type
 * \param value
 * \param changeAble
 * \param variability
 * \param unit
 * \param displayUnit
 * \param description
 */
void VariablesTreeModel::getVariableInformation(ResultFileReader *pMatReader, QString variableToFind, QString *type, QString *value, bool *changeAble,
                                                QString *variability, QString *unit, QString *displayUnit, QString *description)
{
  ScalarVariable scalarVariable = mScalarVariablesHash.value(variableToFind);
  bool found = scalarVariable.name.compare(variableToFind) == 0;
  /* An element x[i] of an ArrayVariable x. Its value can't be changed since the
   * simulation runtime only overrides the complete array.
   */
  if (!found && variableToFind.contains('[')) {
    auto arrayVariable = mArrayVariablesHash.constFind(removeSubscripts(variableToFind));
    if (arrayVariable != mArrayVariablesHash.constEnd()) {
      scalarVariable = arrayVariable.value();
      scalarVariable.isValueChangeable = false;
      found = true;
    }
  }
  if (found) {
    *type = scalarVariable.type;
    *changeAble = scalarVariable.isValueChangeable;
    *variability = scalarVariable.variability;
    if (*changeAble) {
      *value = scalarVariable.start;
    } else { /* Read the final value of the variable from the result file. */
      if (pMatReader->isOpen()) {
        *value = "";
        double res = 0.0;
        if (pMatReader->valueAt(variableToFind.toStdString(), pMatReader->stopTime(), res)) {
          *value = StringHandler::number(res);
        }
      }
    }
    *description = scalarVariable.description;
  }
  /* The result file's units win; the model's attributes fill in what it lacks. A .mat
   * written before display units were stored has only the unit.
   */
  QString fileUnit, fileDisplayUnit;
  if (pMatReader->isOpen()) {
    fileUnit = QString::fromStdString(pMatReader->unit(variableToFind.toStdString()));
    fileDisplayUnit = QString::fromStdString(pMatReader->displayUnit(variableToFind.toStdString()));
  }
  *unit = fileUnit.isEmpty() && found ? scalarVariable.unit : fileUnit;
  if (!fileDisplayUnit.isEmpty()) {
    *displayUnit = fileDisplayUnit;
  } else if (found && scalarVariable.unit.compare(*unit) == 0) {
    *displayUnit = scalarVariable.displayUnit;
  }
}

/*!
 * \brief VariablesTreeModel::removeVariableTreeItem
 * Slot activated when pDeleteResultAction triggered SIGNAL is raised.
 * Removes a VariablesTreeItem
 */
void VariablesTreeModel::removeVariableTreeItem()
{
  QAction *pAction = qobject_cast<QAction*>(sender());
  if (pAction) {
    removeVariableTreeItem(pAction->data().toString(), true);
    emit variableTreeItemRemoved(pAction->data().toString());
  }
}

/*!
 * \brief VariablesTreeModel::enableTimeControls
 * Slots activated when pEnableTimeControls triggered SIGNAL is raised.
 * Enables the time controls.
 */
void VariablesTreeModel::enableTimeControls()
{
  QAction *pAction = qobject_cast<QAction*>(sender());
  if (pAction) {
    VariablesTreeItem *pVariablesTreeItem = findVariablesTreeItem(pAction->data().toString(), mpRootVariablesTreeItem);
    if (pVariablesTreeItem) {
      mpActiveVariablesTreeItem = pVariablesTreeItem;
      mpVariablesTreeView->getVariablesWidget()->initializeVisualization();
    }
  }
}

/*!
 * \brief filterName
 * Returns the name that the filter of the Variable Browser compares, the result file without its suffix.
 */
static QString filterName(QString variableName)
{
  return variableName.remove(QRegularExpression("(\\.mat|\\.plt|\\.csv|\\.arrow|_res.mat|_res.plt|_res.csv|_res.arrow)"));
}

/*!
 * \brief dependencyNames
 * Returns the names of the variables used by the variable as the filter compares them.
 */
static QStringList dependencyNames(VariablesTreeItem *pVariablesTreeItem, const QStringList &uses)
{
  const QString name = pVariablesTreeItem->getVariableName();
  const QString prefix = name.left(name.length() - pVariablesTreeItem->getPlotVariable().length());
  QStringList names;
  foreach (const QString &use, uses) {
    names << filterName(prefix + use);
  }
  return names;
}

void VariablesTreeModel::filterDependencies()
{
  QAction *pAction = qobject_cast<QAction*>(sender());
  if (pAction) {
    QStringList uses = pAction->data().toStringList();
    QStringList escapedUses;
    foreach(QString s, uses) {
      escapedUses << QRegularExpression::escape(s);
    }
    QRegularExpression regexp("^(?:" + escapedUses.join("|") + ")$");
    mpVariablesTreeView->getVariablesWidget()->getVariableTreeProxyModel()->setFilterRegularExpression(regexp);
  }
}

/*!
 * \brief VariablesTreeModel::openTransformationsBrowser
 * Slot activated when open debugger equation context menu action triggered SIGNAL is raised.
 */
void VariablesTreeModel::openTransformationsBrowser()
{
  QAction *pAction = qobject_cast<QAction*>(sender());
  if (pAction) {
    QVariantList list = pAction->data().toList();
    QString fileName = list[0].toString();
    int equationIndex = list[1].toInt();
    QString variableName = list[2].toString();
    if (QFileInfo(fileName).exists()) {
      bool profiling = false;
      bool checkForProfilingFiles = true;
      VariablesTreeItem *pVariablesTreeItem = findVariablesTreeItem(variableName, mpRootVariablesTreeItem);
      if (pVariablesTreeItem) {
        pVariablesTreeItem = pVariablesTreeItem->rootParent();
        SimulationOptions simulationOptions = pVariablesTreeItem->getSimulationOptions();
        if (simulationOptions.isValid()) {
          profiling = simulationOptions.getProfiling().compare(QStringLiteral("none")) != 0;
          checkForProfilingFiles = false;
        }
      }
      TransformationsWidget *pTransformationsWidget = MainWindow::instance()->showTransformationsWidget(fileName, profiling, checkForProfilingFiles);
      pTransformationsWidget->selectEquation(equationIndex);
      pTransformationsWidget->fetchEquationData(equationIndex);
    } else {
      QMessageBox::critical(MainWindow::instance(), QString("%1 - %2").arg(Helper::applicationName, Helper::error),
                            GUIMessages::getMessage(GUIMessages::FILE_NOT_FOUND).arg(fileName), QMessageBox::Ok);
    }
  }
}

/*!
 * \class VariableTreeProxyModel
 * \brief A sort filter proxy model for Variable Browser.
 */
/*!
 * \brief VariableTreeProxyModel::VariableTreeProxyModel
 * \param parent
 */
VariableTreeProxyModel::VariableTreeProxyModel(QObject *parent)
  : QSortFilterProxyModel(parent)
{
}

/*!
 * \brief VariableTreeProxyModel::filterAcceptsRow
 * Filters the VariablesTreeItems based on the filter reguler expression.
 * \param sourceRow
 * \param sourceParent
 * \return
 */
bool VariableTreeProxyModel::filterAcceptsRow(int sourceRow, const QModelIndex &sourceParent) const
{
  if (!filterRegularExpression().pattern().isEmpty()) {
    QModelIndex index = sourceModel()->index(sourceRow, 0, sourceParent);
    if (index.isValid()) {
      // if any of children matches the filter, then current index matches the filter as well
      int rows = sourceModel()->rowCount(index);
      for (int i = 0 ; i < rows ; ++i) {
        if (filterAcceptsRow(i, index)) {
          return true;
        }
      }
      // check current index itself
      VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
      if (pVariablesTreeItem) {
        QString name = filterName(pVariablesTreeItem->getVariableName());
        // the tree has x.[2] for the element x[2]
        return name.contains(filterRegularExpression()) || name.replace(".[", "[").contains(filterRegularExpression());
      } else {
        return sourceModel()->data(index).toString().contains(filterRegularExpression());
      }
      QString key = sourceModel()->data(index, filterRole()).toString();
      return key.contains(filterRegularExpression());
    }
  }
  return QSortFilterProxyModel::filterAcceptsRow(sourceRow, sourceParent);
}

/*!
 * \brief VariableTreeProxyModel::lessThan
 * Sorts the VariablesTreeItems using the natural sort.
 * \param left
 * \param right
 * \return
 */
bool VariableTreeProxyModel::lessThan(const QModelIndex &left, const QModelIndex &right) const
{
  QVariant l = (left.model() ? left.model()->data(left) : QVariant());
  QVariant r = (right.model() ? right.model()->data(right) : QVariant());
  return StringHandler::naturalSort(l.toString(), r.toString());
}

VariablesTreeView::VariablesTreeView(VariablesWidget *pVariablesWidget)
  : QTreeView(pVariablesWidget)
{
  mpVariablesWidget = pVariablesWidget;
  setItemDelegate(new ItemDelegate(this));
  setTextElideMode(Qt::ElideMiddle);
  setIndentation(Helper::treeIndentation);
  setIconSize(Helper::iconSize);
  setContextMenuPolicy(Qt::CustomContextMenu);
  setExpandsOnDoubleClick(false);
  setEditTriggers(QAbstractItemView::AllEditTriggers);
  setUniformRowHeights(true);
}

/*!
 * \brief VariablesTreeView::mouseReleaseEvent
 * Reimplementation of QTreeView::mouseReleaseEvent\n
 * Checks if user clicks on the first column then check/uncheck the corresponsing checkbox of the column.\n
 * Otherwise calls the QTreeView::mouseReleaseEvent
 * \param event
 */
void VariablesTreeView::mouseReleaseEvent(QMouseEvent *event)
{
  QModelIndex index = indexAt(event->pos());
  if (index.isValid() &&
      index.column() == 0 &&
      index.parent().isValid() &&
      index.flags() & Qt::ItemIsUserCheckable &&
      event->button() == Qt::LeftButton) {
    if (visualRect(index).contains(event->pos())) {
      index = mpVariablesWidget->getVariableTreeProxyModel()->mapToSource(index);
      VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
      if (pVariablesTreeItem && !pVariablesTreeItem->isString()) {
        if (pVariablesTreeItem->isChecked()) {
          mpVariablesWidget->getVariablesTreeModel()->setData(index, Qt::Unchecked, Qt::CheckStateRole);
        } else {
          mpVariablesWidget->getVariablesTreeModel()->setData(index, Qt::Checked, Qt::CheckStateRole);
        }
      }
      return;
    }
  }
  QTreeView::mouseReleaseEvent(event);
}

/*!
 * \brief VariablesTreeView::keyPressEvent
 * Reimplementation of keypressevent.
 * \param event
 */
void VariablesTreeView::keyPressEvent(QKeyEvent *event)
{
  QModelIndexList indexes = selectionModel()->selectedIndexes();
  if (!indexes.isEmpty()) {
    QModelIndex index = indexes.at(0);
    index = mpVariablesWidget->getVariableTreeProxyModel()->mapToSource(index);
    VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
    if (event->key() == Qt::Key_Delete && pVariablesTreeItem->isRootItem()) {
      mpVariablesWidget->getVariablesTreeModel()->removeVariableTreeItem(pVariablesTreeItem->getVariableName(), true);
      return;
    }
  }
  QTreeView::keyPressEvent(event);
}

VariablesWidget::VariablesWidget(QWidget *pParent)
  : QWidget(pParent)
{
  // tree search filters
  mpTreeSearchFilters = new TreeSearchFilters(this);
  mpTreeSearchFilters->getFilterTextBox()->setPlaceholderText(Helper::filterVariables);
  mpTreeSearchFilters->getFilterTimer()->setInterval(OptionsDialog::instance()->getPlottingPage()->getFilterIntervalSpinBox()->value() * 1000);
  connect(mpTreeSearchFilters->getFilterTextBox(), &LineEdit::returnPressed, this, &VariablesWidget::findVariables);
  connect(mpTreeSearchFilters->getFilterTextBox(), &LineEdit::textEdited, mpTreeSearchFilters->getFilterTimer(), QOverload<>::of(&QTimer::start));
  connect(mpTreeSearchFilters->getFilterTimer(), &QTimer::timeout, this, &VariablesWidget::findVariables);
  connect(mpTreeSearchFilters->getCaseSensitiveCheckBox(), &QCheckBox::toggled, this, &VariablesWidget::findVariables);
  connect(mpTreeSearchFilters->getSyntaxComboBox(), QOverload<int>::of(&QComboBox::currentIndexChanged), this, &VariablesWidget::findVariables);
  // simulation time label and combobox
  mpSimulationTimeLabel = new Label(tr("Simulation Time Unit"));
  mpSimulationTimeComboBox = new QComboBox;
  mpSimulationTimeComboBox->addItem("s");
  mpSimulationTimeComboBox->addItems(Helper::timeDisplayUnits);
  connect(mpSimulationTimeComboBox, QOverload<int>::of(&QComboBox::currentIndexChanged), this, &VariablesWidget::timeUnitChanged);
  // simulation time slider
  mSliderRange = 1000;
  mpTimeControlsDescriptionLabel = new Label;
  mpTimeControlsDescriptionLabel->setElideMode(Qt::ElideMiddle);
  mpSimulationTimeSlider = new QSlider(Qt::Horizontal);
  mpSimulationTimeSlider->setRange(0, mSliderRange);
  mpSimulationTimeSlider->setSliderPosition(0);
  connect(mpSimulationTimeSlider, &QSlider::valueChanged, this, &VariablesWidget::simulationTimeChanged);
  // toolbar
  mpToolBar = new QToolBar;
  int toolbarIconSize = OptionsDialog::instance()->getGeneralSettingsPage()->getToolbarIconSizeSpinBox()->value();
  mpToolBar->setIconSize(QSize(toolbarIconSize, toolbarIconSize));
  // rewind action
  mpRewindAction = new QAction(QIcon(":/Resources/icons/initialize.svg"), tr("Rewind"), this);
  mpRewindAction->setStatusTip(tr("Rewind the visualization to the start"));
  connect(mpRewindAction, &QAction::triggered, this, &VariablesWidget::rewindVisualization);
  // play action
  mpPlayAction = new QAction(QIcon(":/Resources/icons/play_animation.svg"), Helper::animationPlay, this);
  mpPlayAction->setStatusTip(tr("Play the visualization"));
  connect(mpPlayAction, &QAction::triggered, this, &VariablesWidget::playVisualization);
  // pause action
  mpPauseAction = new QAction(QIcon(":/Resources/icons/pause.svg"), Helper::animationPause, this);
  mpPauseAction->setStatusTip(tr("Pause the visualization"));
  connect(mpPauseAction, &QAction::triggered, this, &VariablesWidget::pauseVisualization);
  // time
  QDoubleValidator *pDoubleValidator = new QDoubleValidator(this);
  pDoubleValidator->setBottom(0);
  mpTimeLabel = new Label;
  mpTimeLabel->setText(tr("Time:"));
  mpTimeTextBox = new QLineEdit("0.0");
  mpTimeTextBox->setMaximumHeight(toolbarIconSize);
  mpTimeTextBox->setValidator(pDoubleValidator);
  connect(mpTimeTextBox, &QLineEdit::returnPressed, this, &VariablesWidget::visualizationTimeChanged);
  // speed
  mpSpeedLabel = new Label;
  mpSpeedLabel->setText(Helper::speed);
  mpSpeedComboBox = new QComboBox;
  mpSpeedComboBox->setEditable(true);
  mpSpeedComboBox->addItems(Helper::speedOptions.split(","));
  mpSpeedComboBox->setCurrentIndex(3);
  mpSpeedComboBox->setMaximumHeight(toolbarIconSize);
  mpSpeedComboBox->setValidator(pDoubleValidator);
  mpSpeedComboBox->setCompleter(0);
  connect(mpSpeedComboBox, QOverload<int>::of(&QComboBox::currentIndexChanged), this, &VariablesWidget::visualizationSpeedChanged);
  connect(mpSpeedComboBox->lineEdit(), &QLineEdit::textChanged, this, &VariablesWidget::visualizationSpeedChanged);
  // add actions to toolbar
  mpToolBar->addAction(mpRewindAction);
  mpToolBar->addSeparator();
  mpToolBar->addAction(mpPlayAction);
  mpToolBar->addAction(mpPauseAction);
  mpToolBar->addSeparator();
  mpToolBar->addWidget(mpTimeLabel);
  mpToolBar->addWidget(mpTimeTextBox);
  mpToolBar->addSeparator();
  mpToolBar->addWidget(mpSpeedLabel);
  mpToolBar->addWidget(mpSpeedComboBox);
  // time manager
  mpTimeManager = new TimeManager(0.0, 0.0, 0.0, 0.0, 0.016, 0.0, 1.0);
  mpTimeManager->setStartTime(0.0);
  mpTimeManager->setEndTime(1.0);
  mpTimeManager->setVisTime(mpTimeManager->getStartTime());
  mpTimeManager->setPause(true);
  connect(mpTimeManager->getUpdateSceneTimer(), &QTimer::timeout, this, &VariablesWidget::incrementVisualization);
  // create variables tree widget
  mpVariablesTreeView = new VariablesTreeView(this);
  mpVariablesTreeModel = new VariablesTreeModel(mpVariablesTreeView);
  mpVariableTreeProxyModel = new VariableTreeProxyModel;
  mpVariableTreeProxyModel->setDynamicSortFilter(true);
  mpVariableTreeProxyModel->setSourceModel(mpVariablesTreeModel);
  mpVariablesTreeView->setModel(mpVariableTreeProxyModel);
  mpVariablesTreeView->setColumnWidth(0, 150);
  mpVariablesTreeView->setColumnWidth(1, 70);
  mpVariablesTreeView->setColumnWidth(2, 50);
  mpVariablesTreeView->setColumnWidth(3, 70);
  mpVariablesTreeView->setColumnHidden(2, true); // hide Unit column
  mpLastActiveSubWindow = 0;
  // create the layout
  QGridLayout *pMainLayout = new QGridLayout;
  pMainLayout->setContentsMargins(0, 0, 0, 0);
  pMainLayout->setAlignment(Qt::AlignTop);
  pMainLayout->addWidget(mpTreeSearchFilters, 0, 0, 1, 2);
  pMainLayout->addWidget(mpSimulationTimeLabel, 1, 0);
  pMainLayout->addWidget(mpSimulationTimeComboBox, 1, 1);
  pMainLayout->addWidget(mpTimeControlsDescriptionLabel, 2, 0, 1, 2);
  pMainLayout->addWidget(mpSimulationTimeSlider, 3, 0, 1, 2);
  pMainLayout->addWidget(mpToolBar, 4, 0, 1, 2);
  pMainLayout->addWidget(mpVariablesTreeView, 5, 0, 1, 2);
  setLayout(pMainLayout);
  connect(mpTreeSearchFilters->getExpandAllButton(), &QToolButton::clicked, mpVariablesTreeView, &VariablesTreeView::expandAll);
  connect(mpTreeSearchFilters->getCollapseAllButton(), &QToolButton::clicked, mpVariablesTreeView, &VariablesTreeView::collapseAll);
  connect(mpVariablesTreeModel, &VariablesTreeModel::itemChecked, this, [this](const QModelIndex &index, qreal curveThickness, int curveStyle, int keyDown) {
    plotVariables(index, curveThickness, curveStyle, keyDown);
  });
  connect(mpVariablesTreeModel, &VariablesTreeModel::unitChanged, this, &VariablesWidget::unitChanged);
  connect(mpVariablesTreeModel, &VariablesTreeModel::valueEntered, this, &VariablesWidget::valueEntered);
  connect(mpVariablesTreeView, &VariablesTreeView::customContextMenuRequested, this, &VariablesWidget::showContextMenu);
  connect(MainWindow::instance()->getPlotWindowContainer(), &PlotWindowContainer::subWindowActivated, this, &VariablesWidget::updateVariablesTree);
  connect(mpVariablesTreeModel, &VariablesTreeModel::variableTreeItemRemoved, MainWindow::instance()->getPlotWindowContainer(), &PlotWindowContainer::updatePlotWindows);
  enableVisualizationControls(false);
}

/*!
 * \brief VariablesWidget::enableVisualizationControls
 * Enables/Disables the visualization controls.
 * \param enable
 */
void VariablesWidget::enableVisualizationControls(bool enable)
{
  mpSimulationTimeSlider->setEnabled(enable);
  mpToolBar->setEnabled(enable);
}

/*!
 * \brief VariablesWidget::insertVariablesItemsToTree
 * Inserts the result variables in the Variable Browser.
 * \param fileName
 * \param filePath
 * \param variablesList
 * \param simulationOptions
 */
void VariablesWidget::insertVariablesItemsToTree(QString fileName, QString filePath, QStringList variablesList, SimulationOptions simulationOptions)
{
  MainWindow::instance()->showProgressBar();
  MainWindow::instance()->getStatusBar()->showMessage(tr("Loading simulation result variables"));
  // In order to improve the response time of insertVariablesItems function we should disbale sorting and clear the filter.
  mpVariablesTreeView->setSortingEnabled(false);
  mpVariableTreeProxyModel->setFilterRegularExpression(QRegularExpression(""));
  // insert the plot variables
  bool updateVariables = mpVariablesTreeModel->insertVariablesItems(fileName, filePath, variablesList, simulationOptions);
  // update the plot variables tree
  if (updateVariables) {
    variablesUpdated();
  }
  mOpenedResultFileName = "";
  initializeVisualization();
#if defined(__EMSCRIPTEN__)
  // QSortFilterProxyModel::sort traps under Asyncify on wasm: the proxy's
  // lessThan virtual dispatch is a call_indirect whose function pointer is
  // threaded through Asyncify's instrumentation and gets mis-typed. Sort the
  // source items directly instead (a non-virtual comparator, no call_indirect)
  // and leave the proxy's own sorting off — the proxy then shows source order.
  mpVariablesTreeModel->sortVariablesTreeItems();
  mpVariablesTreeView->setSortingEnabled(false);
#else
  mpVariablesTreeView->setSortingEnabled(true);
  mpVariablesTreeView->sortByColumn(0, Qt::AscendingOrder);
#endif
  // since we cleared the filter above so we need to apply it back.
  findVariables();
  MainWindow::instance()->getStatusBar()->clearMessage();
  MainWindow::instance()->hideProgressBar();
}

/*!
 * \brief VariablesWidget::variablesUpdated
 * Updates the already plotted variables after simulation with new values.
 */
void VariablesWidget::variablesUpdated()
{
  foreach (QMdiSubWindow *pSubWindow, MainWindow::instance()->getPlotWindowContainer()->subWindowList(QMdiArea::StackingOrder)) {
    PlotWindow *pPlotWindow = qobject_cast<PlotWindow*>(pSubWindow->widget());
    if (pPlotWindow) { // we can have an AnimateWindow there as well so always check
      /* Issue #14586 Do not add automatic prefix unit when updating variables.
       * The display unit and prefix are already set when the variable is first plotted.
       */
      bool prefixUnitsState = pPlotWindow->getPrefixUnits();
      pPlotWindow->setPrefixUnits(false);
      foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
        if (pPlotWindow->isPlot() || pPlotWindow->isPlotArray()) {
          QString curveNameStructure = pPlotCurve->getNameStructure();
          VariablesTreeItem *pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(curveNameStructure, mpVariablesTreeModel->getRootVariablesTreeItem());
          if (pVariablesTreeItem) {
            pPlotCurve->detach();
            bool state = mpVariablesTreeModel->blockSignals(true);
            updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pVariablesTreeItem);
            pPlotCurve->setYUnit(pVariablesTreeItem->getUnit());
            pPlotCurve->setYDisplayUnit(pVariablesTreeItem->getDisplayUnit());
            pPlotCurve->resetPrefixUnit(false);
            QModelIndex index = mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem);
            mpVariablesTreeModel->setData(index, Qt::Checked, Qt::CheckStateRole);
            plotVariables(index, pPlotCurve->getCurveWidth(), pPlotCurve->getCurveStyle(), Qt::NoModifier, pPlotCurve, pPlotWindow);
            mpVariablesTreeModel->blockSignals(state);
          } else {
            pPlotWindow->getPlot()->removeCurve(pPlotCurve);
            pPlotCurve->detach();
          }
        } else if (pPlotWindow->isPlotParametric() || pPlotWindow->isPlotArrayParametric()) {
          QString xVariable = QString(pPlotCurve->getFileName()).append(".").append(pPlotCurve->getXVariable());
          VariablesTreeItem *pXVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(xVariable, mpVariablesTreeModel->getRootVariablesTreeItem());
          QString yVariable = QString(pPlotCurve->getFileName()).append(".").append(pPlotCurve->getYVariable());
          VariablesTreeItem *pYVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(yVariable, mpVariablesTreeModel->getRootVariablesTreeItem());
          if (pXVariablesTreeItem && pYVariablesTreeItem) {
            pPlotCurve->detach();
            bool state = mpVariablesTreeModel->blockSignals(true);
            updateDisplayUnitAndValue(pPlotCurve->getXUnitPrefix(), pPlotCurve->getXDisplayUnit(), pXVariablesTreeItem);
            pPlotCurve->setXUnit(pXVariablesTreeItem->getUnit());
            pPlotCurve->setXDisplayUnit(pXVariablesTreeItem->getDisplayUnit());
            pPlotCurve->resetPrefixUnit(false);
            QModelIndex xIndex = mpVariablesTreeModel->variablesTreeItemIndex(pXVariablesTreeItem);
            mpVariablesTreeModel->setData(xIndex, Qt::Checked, Qt::CheckStateRole);
            plotVariables(xIndex, pPlotCurve->getCurveWidth(), pPlotCurve->getCurveStyle(), Qt::ShiftModifier, pPlotCurve, pPlotWindow);
            updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pYVariablesTreeItem);
            pPlotCurve->setYUnit(pYVariablesTreeItem->getUnit());
            pPlotCurve->setYDisplayUnit(pYVariablesTreeItem->getDisplayUnit());
            // No need to call pPlotCurve->resetPrefixUnit(false); again, is already done above
            QModelIndex yIndex = mpVariablesTreeModel->variablesTreeItemIndex(pYVariablesTreeItem);
            mpVariablesTreeModel->setData(yIndex, Qt::Checked, Qt::CheckStateRole);
            plotVariables(yIndex, pPlotCurve->getCurveWidth(), pPlotCurve->getCurveStyle(), Qt::NoModifier, pPlotCurve, pPlotWindow);
            mpVariablesTreeModel->blockSignals(state);
          } else {
            pPlotWindow->getPlot()->removeCurve(pPlotCurve);
            pPlotCurve->detach();
          }
        }
      }
      pPlotWindow->setPrefixUnits(prefixUnitsState);
      pPlotWindow->updatePlot();
    }
  }
  updateVariablesTreeHelper(MainWindow::instance()->getPlotWindowContainer()->currentSubWindow());
}

void VariablesWidget::updateVariablesTreeHelper(QMdiSubWindow *pSubWindow)
{
  /* We always pause the visualization if we reach this function
   * This function can be reached via following ways,
   * When active PlotWindow is changed.
   * When active PlotWindow variables are updated.
   * When clearing the PlotWindow curves
   */
  pauseVisualization();
  if (!pSubWindow) {
    return;
  }
  // first clear all the check boxes in the tree
  bool state = mpVariablesTreeModel->blockSignals(true);
  mpVariablesTreeModel->unCheckVariables(mpVariablesTreeModel->getRootVariablesTreeItem());
  mpVariablesTreeModel->blockSignals(state);
  // all plotwindows are closed down then simply return
  if (MainWindow::instance()->getPlotWindowContainer()->subWindowList().size() == 0) {
    return;
  }
  PlotWindow *pPlotWindow = qobject_cast<PlotWindow*>(pSubWindow->widget());
  if (pPlotWindow) { // we can have an AnimateWindow there as well so always check
    // update the simulation time unit
    mpSimulationTimeComboBox->setCurrentIndex(mpSimulationTimeComboBox->findText(pPlotWindow->getTimeUnit(), Qt::MatchExactly));
    // now loop through the curves and tick variables in the tree whose curves are on the plot
    state = mpVariablesTreeModel->blockSignals(true);
    foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
      VariablesTreeItem *pVariablesTreeItem;
      if (pPlotWindow->isPlot() || pPlotWindow->isPlotArray()) {
        QString variable = pPlotCurve->getNameStructure();
        pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(variable, mpVariablesTreeModel->getRootVariablesTreeItem());
        if (pVariablesTreeItem) {
          mpVariablesTreeModel->setData(mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem), Qt::Checked, Qt::CheckStateRole);
          updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pVariablesTreeItem);
        }
      } else if (pPlotWindow->isPlotParametric() || pPlotWindow->isPlotArrayParametric()) {
        // check the xvariable
        QString xVariable = QString(pPlotCurve->getFileName()).append(".").append(pPlotCurve->getXVariable());
        pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(xVariable, mpVariablesTreeModel->getRootVariablesTreeItem());
        if (pVariablesTreeItem) {
          mpVariablesTreeModel->setData(mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem), Qt::Checked, Qt::CheckStateRole);
          updateDisplayUnitAndValue(pPlotCurve->getXUnitPrefix(), pPlotCurve->getXDisplayUnit(), pVariablesTreeItem);
        }
        // check the y variable
        QString yVariable = QString(pPlotCurve->getFileName()).append(".").append(pPlotCurve->getYVariable());
        pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(yVariable, mpVariablesTreeModel->getRootVariablesTreeItem());
        if (pVariablesTreeItem) {
          mpVariablesTreeModel->setData(mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem), Qt::Checked, Qt::CheckStateRole);
          updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pVariablesTreeItem);
        }
      } else if (pPlotWindow->isPlotInteractive()) {
        QString variable = pPlotCurve->getNameStructure();
        pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(variable, mpVariablesTreeModel->getRootVariablesTreeItem());
        if (pVariablesTreeItem) {
          mpVariablesTreeModel->setData(mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem), Qt::Checked, Qt::CheckStateRole);
          updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pVariablesTreeItem);
        }
        // if a simulation was left running, make a replot
        pPlotWindow->updatePlot();
      }
    }
    mpVariablesTreeModel->blockSignals(state);
  }
  /* invalidate the view so that the items show the updated values. */
  mpVariableTreeProxyModel->invalidate();
}

/*!
 * \brief VariablesWidget::readChangedVariables
 * Reads the values that the user changed.
 * \param pVariablesTreeItem
 * \param outputFileName
 * \param values - variable name -> value
 */
void VariablesWidget::readChangedVariables(VariablesTreeItem *pVariablesTreeItem, const QString &outputFileName, QMap<QString, QString> *variables)
{
  for (int i = 0 ; i < pVariablesTreeItem->mChildren.size() ; i++) {
    VariablesTreeItem *pChildVariablesTreeItem = pVariablesTreeItem->child(i);
    if (pChildVariablesTreeItem->isEditable() && pChildVariablesTreeItem->isValueChanged()) {
      /* Ticket #2250, 4031
       * The simulation runtime takes the values in the base unit.
       */
      QString value = pChildVariablesTreeItem->getValue(pChildVariablesTreeItem->getDisplayUnit(),
                                                        pChildVariablesTreeItem->getUnit()).toString();
      if (pChildVariablesTreeItem->isString()) {
        value = QString("\"%1\"").arg(StringHandler::escapeString(value));
      }
      QString variableToFind = pChildVariablesTreeItem->getVariableName();
      variableToFind.remove(QRegularExpression(outputFileName + "."));
      variables->insert(variableToFind, value);
    }
    readChangedVariables(pChildVariablesTreeItem, outputFileName, variables);
  }
}

/*!
 * \brief VariablesWidget::reSimulate
 * Re-simulates the model with the given simulation options.
 * \param showSetup
 */
void VariablesWidget::reSimulate(bool showSetup)
{
  QModelIndexList indexes = mpVariablesTreeView->selectionModel()->selectedIndexes();
  if (indexes.isEmpty()) {
    QMessageBox::information(this, QString(Helper::applicationName).append(" - ").append(Helper::information),
                             tr("You must select a class to re-simulate."), QMessageBox::Ok);
    return;
  }
  QModelIndex index = indexes.at(0);
  index = mpVariableTreeProxyModel->mapToSource(index);
  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  pVariablesTreeItem = pVariablesTreeItem->rootParent();
  SimulationOptions simulationOptions = pVariablesTreeItem->getSimulationOptions();
  if (simulationOptions.isValid()) {
    reSimulate(simulationOptions, pVariablesTreeItem, showSetup);
  } else {
    QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                             tr("You cannot re-simulate this class.<br />This is just a result file loaded via menu <b>File->Open Result File(s)</b>."), QMessageBox::Ok);
  }
}

/*!
 * \brief VariablesWidget::reSimulate
 * Re-simulates the model with the given simulation options and the changed values.
 * \param simulationOptions
 * \param pVariablesTreeItem
 * \param showSetup
 */
void VariablesWidget::reSimulate(SimulationOptions simulationOptions, VariablesTreeItem *pVariablesTreeItem, bool showSetup)
{
  simulationOptions.setReSimulate(true);
  if (pVariablesTreeItem) {
    MainWindow::instance()->getSimulationDialog()->removeInteractiveSimulation(simulationOptions.isInteractiveSimulation(), pVariablesTreeItem->getFileName(), false);
    writeOverrideFile(pVariablesTreeItem, &simulationOptions, showSetup);
  }

  if (showSetup) {
    MainWindow::instance()->getSimulationDialog()->show(0, true, simulationOptions);
  } else {
    MainWindow::instance()->getSimulationDialog()->reSimulate(simulationOptions);
  }
}

/*!
 * \brief VariablesWidget::unusedOverrideFile
 * Returns the name of an -overrideFile that no other result of the model uses.
 * \param pVariablesTreeItem
 * \param simulationOptions
 * \param showSetup - the user can give the new result another name, then the current one stays.
 * \return
 */
QString VariablesWidget::unusedOverrideFile(VariablesTreeItem *pVariablesTreeItem, const SimulationOptions &simulationOptions, bool showSetup)
{
  QStringList usedFiles;
  foreach (VariablesTreeItem *pResultItem, mpVariablesTreeModel->getRootVariablesTreeItem()->mChildren) {
    if (showSetup || pResultItem != pVariablesTreeItem) {
      QStringList simulationFlags = pResultItem->getSimulationOptions().getSimulationFlags();
      usedFiles.append(takeOverrideFile(&simulationFlags));
    }
  }
  const QString prefix = QString("%1/%2_override").arg(simulationOptions.getWorkingDirectory(), simulationOptions.getOutputFileName());
  QString fileName = prefix + ".txt";
  for (int i = 2; usedFiles.contains(fileName); i++) {
    fileName = QString("%1%2.txt").arg(prefix).arg(i);
  }
  return fileName;
}

/*!
 * \brief VariablesWidget::writeOverrideFile
 * Writes the changed values and those of the previous -overrideFile to a file of this result,
 * and replaces the -overrideFile flag of the simulation options with it.
 * \param pVariablesTreeItem
 * \param pSimulationOptions
 * \param showSetup
 */
void VariablesWidget::writeOverrideFile(VariablesTreeItem *pVariablesTreeItem, SimulationOptions *pSimulationOptions, bool showSetup)
{
  QStringList simulationFlags = pSimulationOptions->getSimulationFlags();
  QMap<QString, QString> overrides = readOverrideFile(takeOverrideFile(&simulationFlags));
  readChangedVariables(pVariablesTreeItem, pSimulationOptions->getFullResultFileName(), &overrides);
  if (overrides.isEmpty()) {
    return;
  }
  QFile overrideFile(unusedOverrideFile(pVariablesTreeItem, *pSimulationOptions, showSetup));
  if (!overrideFile.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, GUIMessages::getMessage(GUIMessages::ERROR_OPENING_FILE).arg(overrideFile.fileName())
                                                          .arg(overrideFile.errorString()), Helper::scriptingKind, Helper::errorLevel));
    return;
  }
  QTextStream textStream(&overrideFile);
  textStream.setEncoding(QStringConverter::Utf8);
  textStream.setGenerateByteOrderMark(false);
  for (auto it = overrides.constBegin(); it != overrides.constEnd(); ++it) {
    textStream << it.key() << "=" << it.value() << "\n";
  }
  overrideFile.close();
  const QString overrideFlag = QString("-overrideFile=%1").arg(overrideFile.fileName());
  pSimulationOptions->setSimulationFlags(simulationFlags << overrideFlag);
  // The setup dialog builds the simulation flags again from its fields.
  QStringList additionalSimulationFlags = StringHandler::splitStringWithSpaces(pSimulationOptions->getAdditionalSimulationFlags());
  takeOverrideFile(&additionalSimulationFlags);
  additionalSimulationFlags << overrideFlag;
  for (QString &flag : additionalSimulationFlags) {
    if (flag.contains(' ')) {
      flag = QString("\"%1\"").arg(flag);
    }
  }
  pSimulationOptions->setAdditionalSimulationFlags(additionalSimulationFlags.join(" "));
}

/*!
 * \brief VariablesWidget::initializeVisualization
 * Initializes the TimeManager for visualization.
 */
void VariablesWidget::initializeVisualization()
{
  VariablesTreeItem *pVariablesTreeItem = nullptr;
  PlotWindowContainer *pPlotWindowContainer = MainWindow::instance()->getPlotWindowContainer();
  bool isDiagramWindow = (pPlotWindowContainer->currentSubWindow() && pPlotWindowContainer->isDiagramWindow(pPlotWindowContainer->currentSubWindow()->widget())
                          && pPlotWindowContainer->getDiagramWindow() && pPlotWindowContainer->getDiagramWindow()->getModelWidget()
                          && pPlotWindowContainer->getDiagramWindow()->getModelWidget()->getLibraryTreeItem());
  // if we came in due to diagram window then find the VariablesTreeItem
  if (isDiagramWindow) {
    const QString className = pPlotWindowContainer->getDiagramWindow()->getModelWidget()->getLibraryTreeItem()->getNameStructure();
    pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItemFromClassNameTopLevel(className);
  } else {
    pVariablesTreeItem = mpVariablesTreeModel->getActiveVariablesTreeItem();
  }

  if (pVariablesTreeItem) {
    /* Only initialize if already opened result file is different from the current one.
     * This is especially important when there are multiple plots of interest for the same simulation result and the user wants to inspect each of them at a specific timestamp.
     */
    QString fileName = QString("%1/%2").arg(pVariablesTreeItem->getFilePath(), pVariablesTreeItem->getFileName());
    if (mOpenedResultFileName != fileName) {
      // close any result file before opening a new one
      closeResultFile();
      // Open the file for reading
      double startTime = 0.0;
      double stopTime = 0.0;
      openResultFile(pVariablesTreeItem, startTime, stopTime);
      // Initialize the time manager
      mpTimeManager->setStartTime(startTime);
      mpTimeManager->setEndTime(stopTime);
      mpTimeManager->setVisTime(mpTimeManager->getStartTime());
      mpTimeManager->setPause(true);
      // reset the visualization controls
      mpTimeTextBox->setText(QString::number(mpTimeManager->getVisTime()));
      bool state = mpSimulationTimeSlider->blockSignals(true);
      mpSimulationTimeSlider->setValue(mpTimeManager->getTimeFraction());
      mpSimulationTimeSlider->blockSignals(state);
    }
    mpTimeControlsDescriptionLabel->setText(tr("Enabled for %1").arg(pVariablesTreeItem->getVariableName()));
    enableVisualizationControls(true);
    updateVisualization();
    updatePlotWindows();
  } else {
    mpTimeControlsDescriptionLabel->setText("");
    // disable visualization controls so the call to rewindVisualization doesn't try to update visualization.
    enableVisualizationControls(false);
    rewindVisualization();
    emit resetDynamicSelect();
  }
}

/*!
 * \brief VariablesWidget::readVariableValue
 * Reads the variable value at specific time.
 * \param variable
 * \param time
 * \param reportError
 * \return variable value
 */
QPair<double, bool> VariablesWidget::readVariableValue(QString variable, double time, bool reportError)
{
  double value = 0.0;
  bool found = false;
  if (mResultFile.isOpen()) {
    found = mResultFile.valueAt(variable.toStdString(), time, value);
  }

  if (reportError && !found) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, "No result for variable " + variable + " in result file.",
                                                          Helper::simulationKind, Helper::warningLevel));
  }

  return qMakePair(value, found);
}

/*!
 * \brief VariablesWidget::warnProtectedVariableNotFound
 * Shows a warning when a protected variable is missing from the active result file.
 * The warning is emitted once per model and variable until the result file is closed.
 * \param modelName The model containing the protected variable.
 * \param variable The qualified variable name missing from the result file.
 */
void VariablesWidget::warnProtectedVariableNotFound(const QString &modelName, const QString &variable)
{
  QSet<QString> &warnedVariables = mWarnedProtectedVariables[modelName];
  if (warnedVariables.contains(variable)) {
    return;
  }
  warnedVariables.insert(variable);
  MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
      tr("%1 not found in result file. Protected variables are only stored with <b>Simulation Setup->Output->Protected Variables if not encrypted</b>.")
          .arg(variable), Helper::simulationKind, Helper::warningLevel));
}

/*!
 * \brief VariablesWidget::plotVariables
 * Plot/unplot the checked/unchecked index.
 * \param index
 * \param curveThickness
 * \param curveStyle
 * \param keyDown
 * \param pPlotCurve
 * \param pPlotWindow
 */
void VariablesWidget::plotVariables(const QModelIndex &index, qreal curveThickness, int curveStyle, int keyDown, PlotCurve *pPlotCurve, PlotWindow *pPlotWindow)
{
  if (index.column() > 0) {
    return;
  }
  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  if (!pVariablesTreeItem) {
    return;
  }
  try {
    // if pPlotWindow is 0 then get the current window.
    if (!pPlotWindow) {
      QMdiSubWindow *pSubWindow = MainWindow::instance()->getPlotWindowContainer()->getPlotSubWindowFromMdi();
      if (pSubWindow) {
        pPlotWindow = qobject_cast<PlotWindow*>(pSubWindow->widget());
        /* Since we change the active subwindow so the variable check state might change after call to setActiveSubWindow
         * So we store the check state and apply it back after setActiveSubWindow.
         * This is done to fix issue #12911.
         * We plot on the previous plot window, if there is any and make it active. If there is no previous plot window then open a new plot window.
         * See also VariablesWidget::updateVariablesTree
         */
        bool checkState = pVariablesTreeItem->isChecked();
        MainWindow::instance()->getPlotWindowContainer()->setActiveSubWindow(pSubWindow);
        pVariablesTreeItem->setChecked(checkState);
      }
    }
    // if the variable is not an array and
    // pPlotWindow is 0 or the plot's type is PLOTARRAY or PLOTARRAYPARAMETRIC
    // then create a new plot window.
    if (!pVariablesTreeItem->isMainArray() && (!pPlotWindow || pPlotWindow->isPlotArray() || pPlotWindow->isPlotArrayParametric())) {
      bool checkedState = pVariablesTreeItem->isChecked();
      MainWindow::instance()->getPlotWindowContainer()->addPlotWindow();
      pPlotWindow = MainWindow::instance()->getPlotWindowContainer()->getCurrentWindow();
      checkVariable(index, checkedState);
    }
    // if the variable is an array and
    // pPlotWindow is 0 or the plot's type is PLOT or PLOTPARAMETRIC
    // then create a new plot window.
    else if (pVariablesTreeItem->isMainArray() && (!pPlotWindow || pPlotWindow->isPlot() || pPlotWindow->isPlotParametric())) {
      bool checkedState = pVariablesTreeItem->isChecked();
      MainWindow::instance()->getPlotWindowContainer()->addArrayPlotWindow();
      pPlotWindow = MainWindow::instance()->getPlotWindowContainer()->getCurrentWindow();
      checkVariable(index, checkedState);
    }
    // if still pPlotWindow is 0 then return.
    if (!pPlotWindow) {
      unCheckVariableAndErrorMessage(index, tr("No plot window is active for plotting. Please select a plot window or open a new one."));
      return;
    }
    connect(pPlotWindow, &OMPlot::PlotWindow::prefixUnitsChanged, this, &VariablesWidget::updatePlottedVariablesDisplayUnitAndValue, Qt::UniqueConnection);
    bool ctrl = Qt::KeyboardModifiers(keyDown).testFlag(Qt::ControlModifier);
    // if plottype is PLOT or PLOTARRAY then
    if (pPlotWindow->isPlot() || pPlotWindow->isPlotArray()) {
      // check the item checkstate
      if (pVariablesTreeItem->isChecked()) {
        VariablesTreeItem *pVariablesTreeRootItem = pVariablesTreeItem;
        if (!pVariablesTreeItem->isRootItem()) {
          pVariablesTreeRootItem = pVariablesTreeItem->rootParent();
        }
        if (pVariablesTreeRootItem->getSimulationOptions().isInteractiveSimulation()) {
          QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::information), tr("Cannot be attached to a plot window."), QMessageBox::Ok);
          pVariablesTreeItem->setChecked(false);
          return;
        }
        pPlotWindow->initializeFile(QString("%1/%2").arg(pVariablesTreeItem->getFilePath(), pVariablesTreeItem->getFileName()));
        pPlotWindow->setCurveWidth(curveThickness);
        pPlotWindow->setCurveStyle(curveStyle);
        pPlotWindow->setVariablesList(QStringList(pVariablesTreeItem->getPlotVariable()));
        pPlotWindow->setYUnit(pVariablesTreeItem->getUnit());
        pPlotWindow->setYDisplayUnit(pVariablesTreeItem->getDisplayUnit());
        PlotCurve *pLastPlotCurve = nullptr;
        if (!pPlotCurve && !pPlotWindow->getPlot()->getPlotCurvesList().isEmpty()) {
          pLastPlotCurve = pPlotWindow->getPlot()->getPlotCurvesList().last();
        }
        if (pPlotWindow->isPlot()) {
          pPlotWindow->plot(pPlotCurve);
          /* Ticket:5839
           * Check the toggle sign of the curve and apply it in case of update.
           */
          if (pPlotCurve && pPlotCurve->getToggleSign()) {
            pPlotCurve->setToggleSign(false);
            pPlotWindow->toggleSign(pPlotCurve, true);
          }
        } else {/* i.e., pPlotWindow->isPlotArray() */
          double time = mpTimeManager->getVisTime();
          pPlotWindow->plotArray(time, pPlotCurve);
        }
        if (!pPlotCurve && !pPlotWindow->getPlot()->getPlotCurvesList().isEmpty()) {
          pPlotCurve = pPlotWindow->getPlot()->getPlotCurvesList().last();
        }
        assert(pPlotCurve != pLastPlotCurve); // implies pPlotCurve != nullptr
        bool requiresUpdate = false;
        /* Ticket:15501. We could have prefix unit when we called pPlotWindow->plot(pPlotCurve); above.
          * So use it when converting since the values represent prefix + unit and not just unit.
          */
        QString yUnitPrefix = pPlotCurve->getYUnitPrefix();
        const QString yUnit = yUnitPrefix + pVariablesTreeItem->getUnit();
        if (!pVariablesTreeItem->isString() && yUnit.compare(pVariablesTreeItem->getDisplayUnit()) != 0) {
          OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits(yUnit, pVariablesTreeItem->getDisplayUnit());
          if (convertUnit.unitsCompatible) {
            requiresUpdate = true;
            for (int i = 0 ; i < pPlotCurve->mYAxisVector.size() ; i++) {
              pPlotCurve->updateYAxisValue(i, Utilities::convertUnit(pPlotCurve->mYAxisVector.at(i), convertUnit.offset, convertUnit.scaleFactor));
            }
          } else {
            pPlotCurve->setYDisplayUnit(pVariablesTreeItem->getDisplayUnit());
          }
        }
        // update the time values if time unit is different then s
        if (!pPlotWindow->isPlotArray() && pPlotWindow->getTimeUnit().compare("s") != 0) {
          OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits("s", pPlotWindow->getTimeUnit());
          if (convertUnit.unitsCompatible) {
            requiresUpdate = true;
            for (int i = 0 ; i < pPlotCurve->mXAxisVector.size() ; i++) {
              pPlotCurve->updateXAxisValue(i, Utilities::convertUnit(pPlotCurve->mXAxisVector.at(i), convertUnit.offset, convertUnit.scaleFactor));
            }
          }
        }
        if (ctrl) {
          pPlotCurve->setYAxisRight(true);
          requiresUpdate = true;
        }
        if (requiresUpdate) {
          pPlotCurve->plotData();
        }
        pPlotWindow->updatePlot();
        updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pVariablesTreeItem);
      } else if (!pVariablesTreeItem->isChecked()) {  // if user unchecks the variable then remove it from the plot
        foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
          QString curveTitle = pPlotCurve->getNameStructure();
          if (curveTitle.compare(pVariablesTreeItem->getVariableName()) == 0) {
            pPlotWindow->getPlot()->removeCurve(pPlotCurve);
            pPlotCurve->detach();
            pPlotWindow->updatePlot();
            break;
          }
        }
      }
    } else if (pPlotWindow->isPlotParametric() || pPlotWindow->isPlotArrayParametric()) { // if plottype is PLOTPARAMETRIC or PLOTARRAYPARAMETRIC then
      // check the item checkstate
      if (pVariablesTreeItem->isChecked()) {
        VariablesTreeItem *pVariablesTreeRootItem = pVariablesTreeItem;
        if (!pVariablesTreeItem->isRootItem()) {
          pVariablesTreeRootItem = pVariablesTreeItem->rootParent();
        }
        if (pVariablesTreeRootItem->getSimulationOptions().isInteractiveSimulation()) {
          QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::information), tr("Cannot be attached to a parametric plot window."), QMessageBox::Ok);
          pVariablesTreeItem->setChecked(false);
          return;
        }
        if (Qt::KeyboardModifiers(keyDown).testFlag(Qt::ShiftModifier)) {
          if (!mPlotParametricCurves.isEmpty()) {
            PlotParametricCurve plotParametricCurve = mPlotParametricCurves.last();
            if (plotParametricCurve.yVariables.isEmpty()) {
              unCheckVariableAndErrorMessage(index, tr("Cannot select two consecutive x-axis variables. <b>%1</b> is already selected as x-axis variable.")
                                             .arg(plotParametricCurve.xVariable.variableName));
              return;
            }
          }
          PlotParametricCurve plotParametricCurve;
          plotParametricCurve.xVariable.fileName = pVariablesTreeItem->getFileName();
          plotParametricCurve.xVariable.variableName = pVariablesTreeItem->getPlotVariable();
          plotParametricCurve.xVariable.unit = pVariablesTreeItem->getUnit();
          plotParametricCurve.xVariable.displayUnit = pVariablesTreeItem->getDisplayUnit();
          plotParametricCurve.xVariable.isString = pVariablesTreeItem->isString();
          mPlotParametricCurves.append(plotParametricCurve);
        } else {
          if (mPlotParametricCurves.isEmpty()) {
            unCheckVariableAndErrorMessage(index, tr("Select the x-axis variable first. Press and hold the shift key and then check the variable."));
            return;
          } else {
            if (mPlotParametricCurves.last().xVariable.fileName.compare(pVariablesTreeItem->getFileName()) != 0) {
              unCheckVariableAndErrorMessage(index, GUIMessages::getMessage(GUIMessages::PLOT_PARAMETRIC_DIFF_FILES));
              return;
            }
            PlotParametricCurve plotParametricCurve = mPlotParametricCurves.takeLast();
            PlotParametricVariable plotParametricVariable;
            plotParametricVariable.fileName = pVariablesTreeItem->getFileName();
            plotParametricVariable.variableName = pVariablesTreeItem->getPlotVariable();
            plotParametricVariable.unit = pVariablesTreeItem->getUnit();
            plotParametricVariable.displayUnit = pVariablesTreeItem->getDisplayUnit();
            plotParametricVariable.isString = pVariablesTreeItem->isString();
            plotParametricCurve.yVariables.append(plotParametricVariable);
            mPlotParametricCurves.append(plotParametricCurve); // Put the updated PlotParametricCurve to mPlotParametricCurves vector
            pPlotWindow->initializeFile(QString("%1/%2").arg(pVariablesTreeItem->getFilePath(), pVariablesTreeItem->getFileName()));
            pPlotWindow->setCurveWidth(curveThickness);
            pPlotWindow->setCurveStyle(curveStyle);
            pPlotWindow->setVariablesList(QStringList() << plotParametricCurve.xVariable.variableName << plotParametricVariable.variableName);
            pPlotWindow->setXUnit(plotParametricCurve.xVariable.unit);
            pPlotWindow->setXDisplayUnit(plotParametricCurve.xVariable.displayUnit);
            pPlotWindow->setYUnit(plotParametricVariable.unit);
            pPlotWindow->setYDisplayUnit(plotParametricVariable.displayUnit);
            PlotCurve *pLastPlotCurve = nullptr;
            if (!pPlotCurve && !pPlotWindow->getPlot()->getPlotCurvesList().isEmpty()) {
              pLastPlotCurve = pPlotWindow->getPlot()->getPlotCurvesList().last();
            }
            if (pPlotWindow->isPlotParametric()) {
              pPlotWindow->plotParametric(pPlotCurve);
              /* Ticket:5839
               * Check the toggle sign of the curve and apply it in case of update.
               */
              if (pPlotCurve && pPlotCurve->getToggleSign()) {
                pPlotCurve->setToggleSign(false);
                pPlotWindow->toggleSign(pPlotCurve, true);
              }
            } else { /* i.e., pPlotWindow->isPlotArrayParametric() */
              double time = mpTimeManager->getVisTime();
              pPlotWindow->plotArrayParametric(time, pPlotCurve);
            }
            if (!pPlotCurve && !pPlotWindow->getPlot()->getPlotCurvesList().isEmpty()) {
              pPlotCurve = pPlotWindow->getPlot()->getPlotCurvesList().last();
            }
            assert(pPlotCurve != pLastPlotCurve); // implies pPlotCurve != nullptr
            bool requiresUpdate = false;
            QString xVariable = pPlotCurve->getFileName() % "." % pPlotCurve->getXVariable();
            VariablesTreeItem *pXVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(xVariable, mpVariablesTreeModel->getRootVariablesTreeItem());
            QString yVariable = pPlotCurve->getFileName() % "." % pPlotCurve->getYVariable();
            VariablesTreeItem *pYVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(yVariable, mpVariablesTreeModel->getRootVariablesTreeItem());

            if (pXVariablesTreeItem && pYVariablesTreeItem) {
              // convert x value
              QString xUnitPrefix = pPlotCurve->getXUnitPrefix();
              const QString xUnit = xUnitPrefix + pXVariablesTreeItem->getUnit();
              if (!pXVariablesTreeItem->isString() && xUnit.compare(pXVariablesTreeItem->getDisplayUnit()) != 0) {
                OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits(xUnit, pXVariablesTreeItem->getDisplayUnit());
                if (convertUnit.unitsCompatible) {
                  requiresUpdate = true;
                  for (int i = 0 ; i < pPlotCurve->mXAxisVector.size() ; i++) {
                    pPlotCurve->updateXAxisValue(i, Utilities::convertUnit(pPlotCurve->mXAxisVector.at(i), convertUnit.offset, convertUnit.scaleFactor));
                  }
                } else {
                  pPlotCurve->setXDisplayUnit(pXVariablesTreeItem->getDisplayUnit());
                }
              }
              // convert y value
              QString yUnitPrefix = pPlotCurve->getYUnitPrefix();
              const QString yUnit = yUnitPrefix + pYVariablesTreeItem->getUnit();
              if (!pYVariablesTreeItem->isString() && yUnit.compare(pYVariablesTreeItem->getDisplayUnit()) != 0) {
                OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits(yUnit, pYVariablesTreeItem->getDisplayUnit());
                if (convertUnit.unitsCompatible) {
                  requiresUpdate = true;
                  for (int i = 0 ; i < pPlotCurve->mYAxisVector.size() ; i++) {
                    pPlotCurve->updateYAxisValue(i, Utilities::convertUnit(pPlotCurve->mYAxisVector.at(i), convertUnit.offset, convertUnit.scaleFactor));
                  }
                } else {
                  pPlotCurve->setYDisplayUnit(pYVariablesTreeItem->getDisplayUnit());
                }
              }
              if (ctrl) {
                pPlotCurve->setYAxisRight(true);
                requiresUpdate = true;
              }
              if (requiresUpdate) {
                pPlotCurve->plotData();
              }
              pPlotWindow->updatePlot();
              // update unit and value for x variable
              updateDisplayUnitAndValue(pPlotCurve->getXUnitPrefix(), pPlotCurve->getXDisplayUnit(), pXVariablesTreeItem);
              // update unit and value for y variable
              updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pYVariablesTreeItem);
            }
          }
        }
      } else if (!pVariablesTreeItem->isChecked()) {  // if user unchecks the variable then remove it from the plot
        bool curveRemoved = false;
        int i = 0;
        while (i < mPlotParametricCurves.size()) {
          PlotParametricCurve plotParametricCurve = mPlotParametricCurves.at(i);
          if (plotParametricCurve.xVariable.variableName.compare(pVariablesTreeItem->getPlotVariable()) == 0) {
            foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
              if (pPlotCurve->getXVariable().compare(plotParametricCurve.xVariable.variableName) == 0) {
                // uncheck x variable
                unCheckCurveVariable(QString("%1.%2").arg(pPlotCurve->getFileName(), pPlotCurve->getXVariable()));
                // uncheck y variable
                unCheckCurveVariable(QString("%1.%2").arg(pPlotCurve->getFileName(), pPlotCurve->getYVariable()));
                // remove the curve
                pPlotWindow->getPlot()->removeCurve(pPlotCurve);
                pPlotCurve->detach();
                curveRemoved = true;
              }
            }
            mPlotParametricCurves.remove(i);
            i = 0;  //Restart iteration on mPlotParametricCurves.size()
            continue;
          } else {
            int j = 0;
            int canRemovePlotParametricCurve = false;
            while (j < plotParametricCurve.yVariables.size()) {
              PlotParametricVariable plotParametricVariable = plotParametricCurve.yVariables.at(j);
              if (plotParametricVariable.variableName.compare(pVariablesTreeItem->getPlotVariable()) == 0) {
                foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
                  if (pPlotCurve->getYVariable().compare(plotParametricVariable.variableName) == 0) {
                    // uncheck x variable if size of y variables is 1.
                    if (plotParametricCurve.yVariables.size() == 1) {
                      unCheckCurveVariable(QString("%1.%2").arg(pPlotCurve->getFileName(), pPlotCurve->getXVariable()));
                      canRemovePlotParametricCurve = true;
                    }
                    // uncheck y variable
                    unCheckCurveVariable(QString("%1.%2").arg(pPlotCurve->getFileName(), pPlotCurve->getYVariable()));
                    // remove the curve
                    pPlotWindow->getPlot()->removeCurve(pPlotCurve);
                    pPlotCurve->detach();
                    curveRemoved = true;
                    plotParametricCurve.yVariables.remove(j);
                    mPlotParametricCurves.replace(i, plotParametricCurve);
                    break;
                  }
                }
              }
              j++;
            }
            if (canRemovePlotParametricCurve) {
              mPlotParametricCurves.remove(i);
              i = 0;  //Restart iteration on mPlotParametricCurves
              continue;
            }
          }
          i++;
        }
        if (curveRemoved) {
          pPlotWindow->updatePlot();
        }
      }
    } else { // if plottype is INTERACTIVE then
      VariablesTreeItem *pVariablesTreeRootItem = pVariablesTreeItem;
      if (!pVariablesTreeItem->isRootItem()) {
        pVariablesTreeRootItem = pVariablesTreeItem->rootParent();
      }
      int port = pVariablesTreeRootItem->getSimulationOptions().getInteractiveSimulationPortNumber();
      if (pVariablesTreeItem->isChecked()) { // if user checks the variable
        if (!pVariablesTreeRootItem->getSimulationOptions().isInteractiveSimulation()) {
          QMessageBox::information(this, QString(Helper::applicationName).append(" - ").append(Helper::information), tr("Cannot be attached to an interactive plot window."), QMessageBox::Ok);
          pVariablesTreeItem->setChecked(false);
        } else {
          // if user checks a variable belonging to an inactive plot window, switch to it.
          if (pPlotWindow->getInteractiveOwner() != pVariablesTreeRootItem->getFileName()) {
            pPlotWindow = MainWindow::instance()->getPlotWindowContainer()->getInteractiveWindow(pVariablesTreeRootItem->getFileName());
            MainWindow::instance()->getPlotWindowContainer()->setActiveSubWindow(pPlotWindow->getSubWindow());
          } else {
            pPlotWindow->setCurveWidth(curveThickness);
            pPlotWindow->setCurveStyle(curveStyle);
            QString plotVariable = pVariablesTreeItem->getPlotVariable();
            pPlotWindow->setVariablesList(QStringList(plotVariable));
            pPlotWindow->setYUnit(pVariablesTreeItem->getUnit());
            pPlotWindow->setYDisplayUnit(pVariablesTreeItem->getDisplayUnit());
            pPlotWindow->setInteractiveModelName(pVariablesTreeItem->getFileName());
#if !defined(__EMSCRIPTEN__)
            OpcUaClient *pOpcUaClient = MainWindow::instance()->getSimulationDialog()->getOpcUaClient(port);
            if (pOpcUaClient) {
              Variable *pCurveData = *pOpcUaClient->getVariables()->find(plotVariable);
              QwtSeriesData<QPointF>* pData = dynamic_cast<QwtSeriesData<QPointF>*>(pCurveData);
              pPlotWindow->setInteractivePlotData(pData);
              QPair<QVector<double>*, QVector<double>*> memory = pPlotWindow->plotInteractive(pPlotCurve);
              // use the same vectors as a normal plot
              pCurveData->setAxisVectors(memory);
              pOpcUaClient->checkVariable(pCurveData->getNodeId(), pVariablesTreeItem);
            }
#endif
          }
        }
      } else if (!pVariablesTreeItem->isChecked()) { // if user unchecks the variable
        // remove the variable from the data fetch list
#if !defined(__EMSCRIPTEN__)
        OpcUaClient *pOpcUaClient = MainWindow::instance()->getSimulationDialog()->getOpcUaClient(port);
        if (pOpcUaClient) {
          Variable *pCurveData = *pOpcUaClient->getVariables()->find(pVariablesTreeItem->getPlotVariable());
          pOpcUaClient->unCheckVariable(pCurveData->getNodeId(), pVariablesTreeItem->getPlotVariable());
        }
#endif
        foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
          /* FIX: Make sure to remove the right curve when implementing several interactive simulations at the same time */
          if (pVariablesTreeItem->getVariableName().endsWith("." + pPlotCurve->getYVariable())) {
            pPlotWindow->getPlot()->removeCurve(pPlotCurve);
            pPlotCurve->detach();
            pPlotWindow->updatePlot();
            break;
          }
        }
      }
    }
  } catch (PlotException &e) {
    QMessageBox::critical(this, QString(Helper::applicationName).append(" - ").append(Helper::error), e.what(), QMessageBox::Ok);
  }
}

/*!
 * \brief VariablesWidget::unitChanged
 * Handles the case when display unit is changed in VariablesTreeView.\n
 * Updates the values according to the new display unit.
 * \param index
 */
void VariablesWidget::unitChanged(const QModelIndex &index)
{
  if (index.column() != 3) {
    return;
  }
  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  if (!pVariablesTreeItem) {
    return;
  }
  try {
    OMPlot::PlotWindow *pPlotWindow = MainWindow::instance()->getPlotWindowContainer()->getCurrentWindow();
    // if still pPlotWindow is 0 then return.
    if (!pPlotWindow) {
      return;
    }
    OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits(pVariablesTreeItem->getPreviousUnit(), pVariablesTreeItem->getDisplayUnit());
    if (convertUnit.unitsCompatible) {
      /* update value */
      QVariant stringValue = pVariablesTreeItem->data(1, Qt::EditRole);
      bool ok = true;
      qreal realValue = stringValue.toDouble(&ok);
      if (ok) {
        realValue = Utilities::convertUnit(realValue, convertUnit.offset, convertUnit.scaleFactor);
        pVariablesTreeItem->setData(1, StringHandler::number(realValue), Qt::EditRole);
      }
      /* update plots */
      foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
        bool requiresUpdate = false;
        const QString yVariableName = QString("%1.%2").arg(pPlotCurve->getFileName(), pPlotCurve->getYVariable());
        if (yVariableName.compare(pVariablesTreeItem->getVariableName()) == 0) {
          // reset prefix unit
          pPlotCurve->resetPrefixUnit(false);
          requiresUpdate = true;
          for (int i = 0 ; i < pPlotCurve->mYAxisVector.size() ; i++) {
            pPlotCurve->updateYAxisValue(i, Utilities::convertUnit(pPlotCurve->mYAxisVector.at(i), convertUnit.offset, convertUnit.scaleFactor));
          }
          pPlotCurve->setYDisplayUnit(pVariablesTreeItem->getDisplayUnit());
        }
        if (pPlotWindow->isPlotParametric() || pPlotWindow->isPlotArrayParametric()) {
          const QString xVariableName = QString("%1.%2").arg(pPlotCurve->getFileName(), pPlotCurve->getXVariable());
          if (xVariableName.compare(pVariablesTreeItem->getVariableName()) == 0) {
            /* if requiresUpdate = false then call pPlotCurve->resetPrefixUnit() and set it to true.
             * otherwise avoid calling pPlotCurve->resetPrefixUnit() since it is already called above.
             */
            if (!requiresUpdate) {
              pPlotCurve->resetPrefixUnit(false);
              requiresUpdate = true;
            }
            for (int i = 0 ; i < pPlotCurve->mXAxisVector.size() ; i++) {
              pPlotCurve->updateXAxisValue(i, Utilities::convertUnit(pPlotCurve->mXAxisVector.at(i), convertUnit.offset, convertUnit.scaleFactor));
            }
            pPlotCurve->setXDisplayUnit(pVariablesTreeItem->getDisplayUnit());
          }
        }
        if (requiresUpdate) {
          // update plot data and do not break the loop as the variable can be used in multiple curves in the case of parametric plot.
          // we disable the automatic prefix unit calculation since user explicitly changed the display unit.
          bool state = pPlotWindow->getPrefixUnits();
          pPlotWindow->setPrefixUnits(false);
          pPlotCurve->plotData();
          pPlotWindow->setPrefixUnits(state);
        }
      }
      pPlotWindow->updatePlot();
    }
  } catch (PlotException &e) {
    QMessageBox::critical(this, QString(Helper::applicationName).append(" - ").append(Helper::error), e.what(), QMessageBox::Ok);
  }
}

/*!
 * \brief VariablesWidget::updatePlottedVariablesDisplayUnitAndValue
 * Updates the display unit and value for the variables that belong to plotted curves.
 */
void VariablesWidget::updatePlottedVariablesDisplayUnitAndValue()
{
  OMPlot::PlotWindow *pPlotWindow = qobject_cast<OMPlot::PlotWindow*>(sender());
  if (!pPlotWindow) {
    return;
  }

  foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
    if (pPlotWindow->isPlotParametric() || pPlotWindow->isPlotArrayParametric()) {
      // update unit and value for x variable
      QString xVariable = pPlotCurve->getFileName() % "." % pPlotCurve->getXVariable();
      VariablesTreeItem *pXVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(xVariable, mpVariablesTreeModel->getRootVariablesTreeItem());
      if (pXVariablesTreeItem) {
        updateDisplayUnitAndValue(pPlotCurve->getXUnitPrefix(), pPlotCurve->getXDisplayUnit(), pXVariablesTreeItem);
      }
    }

    // update unit and value for y variable
    QString yVariable = pPlotCurve->getFileName() % "." % pPlotCurve->getYVariable();
    VariablesTreeItem *pYVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(yVariable, mpVariablesTreeModel->getRootVariablesTreeItem());
    if (pYVariablesTreeItem) {
      updateDisplayUnitAndValue(pPlotCurve->getYUnitPrefix(), pPlotCurve->getYDisplayUnit(), pYVariablesTreeItem);
    }
  }
}

/*!
 * \brief VariablesWidget::simulationTimeChanged
 * SLOT activated when mpSimulationTimeSlider valueChanged SIGNAL is raised.
 * \param value
 */
void VariablesWidget::simulationTimeChanged(int value)
{
  if (value >= 0) {
    double start = mpTimeManager->getStartTime();
    double end = mpTimeManager->getEndTime();
    double time = (end - start) * (value / (double)mSliderRange) + start;
    updateBrowserTime(time);
  } else {
    bool state = mpSimulationTimeSlider->blockSignals(true);
    mpSimulationTimeSlider->setValue(mpTimeManager->getTimeFraction());
    mpSimulationTimeSlider->blockSignals(state);
  }
}

/*!
 * \brief VariablesWidget::updateBrowserTime
 * Updates the browser to the provided point of time
 * \param time The new point of time
 */
void VariablesWidget::updateBrowserTime(double time)
{
  double start = mpTimeManager->getStartTime();
  double end = mpTimeManager->getEndTime();
  if (time < start) {
    time = start;
  } else if (time > end) {
    time = end;
  }
  mpTimeManager->setVisTime(time);
  mpTimeTextBox->setText(QString::number(mpTimeManager->getVisTime()));
  bool state = mpSimulationTimeSlider->blockSignals(true);
  mpSimulationTimeSlider->setValue(mpTimeManager->getTimeFraction());
  mpSimulationTimeSlider->blockSignals(state);
  updateVisualization();
  updatePlotWindows();
}

/*!
 * \brief VariablesWidget::updatePlotWindows
 * Updates the plot windows.
 */
void VariablesWidget::updatePlotWindows()
{
  double time = mpTimeManager->getVisTime();
  foreach (QMdiSubWindow *pSubWindow, MainWindow::instance()->getPlotWindowContainer()->subWindowList(QMdiArea::StackingOrder)) {
    try {
      if (MainWindow::instance()->getPlotWindowContainer()->isPlotWindow(pSubWindow->widget())) {
        PlotWindow *pPlotWindow = qobject_cast<PlotWindow*>(pSubWindow->widget());
        if (pPlotWindow->isPlotArray() || pPlotWindow->isPlotArrayParametric()) {
          QList<PlotCurve*> curves = pPlotWindow->getPlot()->getPlotCurvesList();
          if (curves.isEmpty()) {
            if (!pPlotWindow->getFooter().isEmpty()) {
              pPlotWindow->setTime(time);
              pPlotWindow->updateTimeText();
            }
          } else if (pPlotWindow->isPlotArray()) {
            foreach (PlotCurve* curve, curves) {
              QString varName = curve->getYVariable();
              pPlotWindow->initializeFile(curve->getAbsoluteFilePath());
              pPlotWindow->setVariablesList(QStringList(varName));
              pPlotWindow->plotArray(time, curve);
            }
          } else {
            foreach (PlotCurve* curve, curves) {
              QString xVarName = curve->getXVariable();
              QString yVarName = curve->getYVariable();
              pPlotWindow->initializeFile(curve->getAbsoluteFilePath());
              pPlotWindow->setVariablesList({xVarName, yVarName});
              pPlotWindow->plotArrayParametric(time, curve);
            }
          }
        }
      }
    } catch (RecurringPlotException &e) {
      // Silence repeated exceptions
    } catch (PlotException &e) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, e.what(), Helper::scriptingKind, Helper::errorLevel));
    }
  }
}

/*!
 * \brief VariablesWidget::valueEntered
 * Handles the case when a new value is entered in VariablesTreeView.\n
 * \param index
 */
void VariablesWidget::valueEntered(const QModelIndex &index)
{
  if (index.column() != 1) {
    return;
  }
  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  if (!pVariablesTreeItem) {
    return;
  }
  try {
    OMPlot::PlotWindow *pPlotWindow = MainWindow::instance()->getPlotWindowContainer()->getCurrentWindow();
    // if still pPlotWindow is 0 then return.
    if (!pPlotWindow) {
      return;
    }
    QVariant variableValue = pVariablesTreeItem->getValue(pVariablesTreeItem->getDisplayUnit(), pVariablesTreeItem->getUnit()).toDouble();
    QString variableName = pVariablesTreeItem->getPlotVariable();
    // make sure the write goes to the right server
    VariablesTreeItem *pVariablesTreeRootItem = pVariablesTreeItem;
    if (!pVariablesTreeItem->isRootItem()) {
      pVariablesTreeRootItem = pVariablesTreeItem->rootParent();
    }
    int port = pVariablesTreeRootItem->getSimulationOptions().getInteractiveSimulationPortNumber();
#if !defined(__EMSCRIPTEN__)
    OpcUaClient *pOpcUaClient = MainWindow::instance()->getSimulationDialog()->getOpcUaClient(port);
    if (pOpcUaClient) {
      pOpcUaClient->writeValue(variableValue, variableName);
    }
#else
    Q_UNUSED(port);
    Q_UNUSED(variableValue);
    Q_UNUSED(variableName);
#endif

  } catch (PlotException &e) {
    QMessageBox::critical(this, QString(Helper::applicationName).append(" - ").append(Helper::error), e.what(), QMessageBox::Ok);
  }
}

void VariablesWidget::selectInteractivePlotWindow(VariablesTreeItem *pVariablesTreeItem)
{
  // look at the root parent
  if (!pVariablesTreeItem->isRootItem()) {
    pVariablesTreeItem = pVariablesTreeItem->rootParent();
  }
  // change to the corresponding subwindow
  if (pVariablesTreeItem->getSimulationOptions().isInteractiveSimulation()) {
    foreach (QMdiSubWindow *pSubWindow, MainWindow::instance()->getPlotWindowContainer()->subWindowList(QMdiArea::StackingOrder)) {
      PlotWindow *pPlotWindow = qobject_cast<PlotWindow*>(pSubWindow->widget());
      if (pPlotWindow->getInteractiveOwner() == pVariablesTreeItem->getFileName()) {
        MainWindow::instance()->getPlotWindowContainer()->setActiveSubWindow(pSubWindow);
      }
    }
  }
}

/*!
 * \brief VariablesWidget::closeResultFile
 * Closes the result file.
 */
void VariablesWidget::closeResultFile()
{
  mResultFile.close();
  mOpenedResultFileName = "";
  mWarnedProtectedVariables.clear();
}

/*!
 * \brief VariablesWidget::openResultFile
 * Opens the result file.
 * \param pVariablesTreeItem
 * \param startTime
 * \param stopTime
 */
void VariablesWidget::openResultFile(VariablesTreeItem *pVariablesTreeItem, double &startTime, double &stopTime)
{
  if (pVariablesTreeItem) {
    // read filename
    QString fileName = QString("%1/%2").arg(pVariablesTreeItem->getFilePath(), pVariablesTreeItem->getFileName());
    bool errorOpeningFile = false;
    QString errorString = "";
    try {
      mResultFile.open(fileName.toStdString());
      startTime = mResultFile.startTime();
      stopTime = mResultFile.stopTime();
    } catch (const omc::ResultError &e) {
      errorOpeningFile = true;
      errorString = e.what();
    }
    // check file opening error
    if (errorOpeningFile) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                            GUIMessages::getMessage(GUIMessages::ERROR_OPENING_FILE)
                                                            .arg(fileName, errorString), Helper::scriptingKind, Helper::errorLevel));
    } else {
      mOpenedResultFileName = fileName;
    }
  }
}

/*!
 * \brief VariablesWidget::updateVisualization
 * Updates the visualization.
 */
void VariablesWidget::updateVisualization()
{
  // check if visualization is enabled
  if (mpSimulationTimeSlider->isEnabled()) {
    mpTimeManager->updateTick();  //for real-time measurement
    double visTime = mpTimeManager->getRealTime();
    // Update the DiagramWindow by emitting updateDynamicSelect SIGNAL only if the DiagramWindow relates to the currently opened result file
    PlotWindowContainer *pPlotWindowContainer = MainWindow::instance()->getPlotWindowContainer();
    if (pPlotWindowContainer->getDiagramWindow() &&
        pPlotWindowContainer->getDiagramWindow()->getModelWidget() &&
        pPlotWindowContainer->getDiagramWindow()->getModelWidget()->getLibraryTreeItem()) {
      const QString className = pPlotWindowContainer->getDiagramWindow()->getModelWidget()->getLibraryTreeItem()->getNameStructure();
      VariablesTreeItem *pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItemFromClassNameTopLevel(className);
      if (pVariablesTreeItem) {
        QString fileName = QString("%1/%2").arg(pVariablesTreeItem->getFilePath(), pVariablesTreeItem->getFileName());
        if (mOpenedResultFileName == fileName) {
          emit updateDynamicSelect(mpTimeManager->getVisTime());
          pPlotWindowContainer->getDiagramWindow()->getModelWidget()->getDiagramGraphicsView()->scene()->update();
        }
      }
    }
    mpTimeManager->updateTick();  //for real-time measurement
    visTime = mpTimeManager->getRealTime() - visTime;
    mpTimeManager->setRealTimeFactor(mpTimeManager->getHVisual() / visTime);
  }
}

/*!
 * \brief VariablesWidget::checkVariable
 * \param index
 */
void VariablesWidget::checkVariable(const QModelIndex &index, bool checkState)
{
  /* When we add a new plotwindow then the checked variables are cleared based on the new plotwindow.
   * So check the active variable again
   */
  bool state = mpVariablesTreeModel->blockSignals(true);
  mpVariablesTreeModel->setData(index, checkState ? Qt::Checked : Qt::Unchecked, Qt::CheckStateRole);
  mpVariablesTreeModel->blockSignals(state);
}

/*!
 * \brief VariablesWidget::unCheckVariableAndErrorMessage
 * Unchecks the variable in case of error and shows an error message if any.
 * \param index
 * \param errorMessage
 */
void VariablesWidget::unCheckVariableAndErrorMessage(const QModelIndex &index, const QString &errorMessage)
{
  bool state = mpVariablesTreeModel->blockSignals(true);
  mpVariablesTreeModel->setData(index, Qt::Unchecked, Qt::CheckStateRole);
  mpVariablesTreeModel->blockSignals(state);
  if (!errorMessage.isEmpty()) {
    QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::error), errorMessage, QMessageBox::Ok);
  }
}

void VariablesWidget::unCheckCurveVariable(const QString &variable)
{
  bool state = mpVariablesTreeModel->blockSignals(true);
  VariablesTreeItem *pVariablesTreeItem = mpVariablesTreeModel->findVariablesTreeItem(variable, mpVariablesTreeModel->getRootVariablesTreeItem());
  if (pVariablesTreeItem) {
    mpVariablesTreeModel->setData(mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem), Qt::Unchecked, Qt::CheckStateRole);
  }
  mpVariablesTreeModel->blockSignals(state);
  if (pVariablesTreeItem) {
    mpVariablesTreeModel->updateVariablesTreeItem(pVariablesTreeItem, 0);
  }
}

/*!
 * \brief VariablesWidget::updateDisplayUnitAndValue
 * Updates the display unit and value in the VariablesTreeView.
 * This function is called when the automatic prefix is applied on the variable.
 * We pass the unitPrefix and displayUnit from the plot to update the display unit and value in the VariablesTreeView.
 * \param unitPrefix
 * \param displayUnit
 * \param pVariablesTreeItem
 */
void VariablesWidget::updateDisplayUnitAndValue(const QString &unitPrefix, const QString &displayUnit, VariablesTreeItem *pVariablesTreeItem)
{
  if (pVariablesTreeItem) {
    QString unit;
    if (unitPrefix.isEmpty()) {
      unit = displayUnit;
    } else {
      unit = unitPrefix % displayUnit;
    }

    if (unit.compare(pVariablesTreeItem->getDisplayUnit()) != 0) {
      // first update the display unit in the variables tree
      bool state = mpVariablesTreeModel->blockSignals(true);
      mpVariablesTreeModel->setData(mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem, 3), QVariant::fromValue(unit), Qt::EditRole);
      mpVariablesTreeModel->blockSignals(state);
      // then update the value in the variables tree
      QString value = pVariablesTreeItem->getValue(pVariablesTreeItem->getPreviousUnit(), pVariablesTreeItem->getDisplayUnit()).toString();
      state = mpVariablesTreeModel->blockSignals(true);
      mpVariablesTreeModel->setData(mpVariablesTreeModel->variablesTreeItemIndex(pVariablesTreeItem, 1), value, Qt::EditRole);
      mpVariablesTreeModel->blockSignals(state);
    }
  }
}

/*!
 * \brief VariablesWidget::timeUnitChanged
 * Handles the case when simulation time unit is changed.\n
 * Updates the x values of all the curves.
 * \param unit
 */
void VariablesWidget::timeUnitChanged(int index)
{
  const QString unit = mpSimulationTimeComboBox->itemText(index);
  if (unit.isEmpty()) {
    return;
  }
  try {
    OMPlot::PlotWindow *pPlotWindow = MainWindow::instance()->getPlotWindowContainer()->getCurrentWindow();
    // if still pPlotWindow is 0 then return.
    if (!pPlotWindow) {
      return;
    }
    if (pPlotWindow->isPlotArray() || pPlotWindow->isPlotArrayParametric()) {
      pPlotWindow->setTimeUnit(unit);
      pPlotWindow->updateTimeText();
    } else if (pPlotWindow->isPlot() || pPlotWindow->isPlotInteractive()) {
      OMCInterface::convertUnits_res convertUnit = MainWindow::instance()->getOMCProxy()->convertUnits(pPlotWindow->getTimeUnit(), unit);
      pPlotWindow->setTimeUnit(unit);
      if (convertUnit.unitsCompatible) {
        foreach (PlotCurve *pPlotCurve, pPlotWindow->getPlot()->getPlotCurvesList()) {
          for (int i = 0 ; i < pPlotCurve->mXAxisVector.size() ; i++) {
            pPlotCurve->updateXAxisValue(i, Utilities::convertUnit(pPlotCurve->mXAxisVector.at(i), convertUnit.offset, convertUnit.scaleFactor));
          }
          pPlotCurve->plotData();
        }
        pPlotWindow->updatePlot();
      }
    }
  } catch (PlotException &e) {
    QMessageBox::critical(this, QString(Helper::applicationName).append(" - ").append(Helper::error), e.what(), QMessageBox::Ok);
  }
}

/*!
 * \brief VariablesWidget::updateVariablesTree
 * Updates the VariablesTreeView when the subwindow is changed in PlotWindowContainer
 * \param pSubWindow
 */
void VariablesWidget::updateVariablesTree(QMdiSubWindow *pSubWindow)
{
  if (MainWindow::instance()->isPlottingPerspectiveActive() && MainWindow::instance()->getModelWidgetContainer()) {
    MainWindow::instance()->getModelWidgetContainer()->currentModelWidgetChanged(0);
  }
  if (!pSubWindow && MainWindow::instance()->getPlotWindowContainer()->subWindowList().size() != 0) {
    return;
  }
  /* if the same sub window is activated again then just return */
  if (mpLastActiveSubWindow == pSubWindow) {
    return;
  }
  mpLastActiveSubWindow = pSubWindow;
  // record the navigation point when a different plot window is shown so the back/forward navigation can restore it.
  NavigationManager::instance()->recordNavigationPoint(pSubWindow);
  /* update the tree variables to last active PlotWindow
   * This is done to fix issue #12911.
   * See also VariablesWidget::plotVariables
   */
  pSubWindow = MainWindow::instance()->getPlotWindowContainer()->getPlotSubWindowFromMdi();
  updateVariablesTreeHelper(pSubWindow);
  initializeVisualization();
}

void VariablesWidget::showContextMenu(QPoint point)
{
  int adjust = 24;
  QModelIndex index = mpVariablesTreeView->indexAt(point);
  index = mpVariableTreeProxyModel->mapToSource(index);
  VariablesTreeItem *pVariablesTreeItem = static_cast<VariablesTreeItem*>(index.internalPointer());
  if (pVariablesTreeItem && pVariablesTreeItem->isRootItem()) {
    /* delete result action */
    QAction *pDeleteResultAction = new QAction(QIcon(":/Resources/icons/delete.svg"), tr("Delete Result"), this);
    pDeleteResultAction->setData(pVariablesTreeItem->getVariableName());
    pDeleteResultAction->setShortcut(QKeySequence::Delete);
    pDeleteResultAction->setStatusTip(tr("Delete the result"));
    connect(pDeleteResultAction, &QAction::triggered, mpVariablesTreeModel, QOverload<>::of(&VariablesTreeModel::removeVariableTreeItem));
    /* set result active action */
    QAction *pEnableTimeControlsAction = new QAction(tr("Enable Time Controls"), this);
    pEnableTimeControlsAction->setData(pVariablesTreeItem->getVariableName());
    pEnableTimeControlsAction->setStatusTip(tr("Enables the time controls"));
    PlotWindowContainer *pPlotWindowContainer = MainWindow::instance()->getPlotWindowContainer();
    bool isDiagramWindow = pPlotWindowContainer->currentSubWindow() && pPlotWindowContainer->isDiagramWindow(pPlotWindowContainer->currentSubWindow()->widget());
    bool isActiveVariableTreeItem = pVariablesTreeItem == mpVariablesTreeModel->getActiveVariablesTreeItem();
    pEnableTimeControlsAction->setEnabled(!pVariablesTreeItem->getSimulationOptions().isInteractiveSimulation() && !isDiagramWindow && !isActiveVariableTreeItem);
    connect(pEnableTimeControlsAction, &QAction::triggered, mpVariablesTreeModel, &VariablesTreeModel::enableTimeControls);
    /* resimulate action */
    QAction *pReSimulateAction = new QAction(QIcon(":/Resources/icons/re-simulate.svg"), Helper::reSimulate, this);
    pReSimulateAction->setStatusTip(Helper::reSimulateTip);
    connect(pReSimulateAction, &QAction::triggered, this, &VariablesWidget::directReSimulate);
    /* resimulate setup action */
    QAction *pReSimulateSetupAction = new QAction(QIcon(":/Resources/icons/re-simulation-center.svg"), Helper::reSimulateSetup, this);
    pReSimulateSetupAction->setStatusTip(Helper::reSimulateSetupTip);
    connect(pReSimulateSetupAction, &QAction::triggered, this, &VariablesWidget::showReSimulateSetup);

    QMenu menu(this);
    menu.addAction(pDeleteResultAction);
    menu.addSeparator();
    menu.addAction(createShowAllVariablesAction());
    menu.addSeparator();
    menu.addAction(pEnableTimeControlsAction);
    menu.addSeparator();
    menu.addAction(pReSimulateAction);
    menu.addAction(pReSimulateSetupAction);
    point.setY(point.y() + adjust);
    menu.exec(mpVariablesTreeView->mapToGlobal(point));
  } else if (pVariablesTreeItem) {
    QAction *pGetDepends = new QAction(tr("Show only direct dependencies"), this);
    if (pVariablesTreeItem->getUses().size() <= 1 /* Self only */) {
      pGetDepends->setEnabled(false);
    }
    pGetDepends->setData(dependencyNames(pVariablesTreeItem, pVariablesTreeItem->getUses()));
    pGetDepends->setStatusTip(tr("Show only variables that depend on this variable"));

    QAction *pGetInitDepends = new QAction(tr("Show only direct dependencies (initial)"), this);
    if (pVariablesTreeItem->getInitialUses().size() <= 1 /* Self only */) {
      pGetInitDepends->setEnabled(false);
    }
    pGetInitDepends->setData(dependencyNames(pVariablesTreeItem, pVariablesTreeItem->getInitialUses()));
    pGetInitDepends->setStatusTip(tr("Show only variables that depend on this variable in the initial system of equations"));

    connect(pGetDepends, &QAction::triggered, mpVariablesTreeModel, &VariablesTreeModel::filterDependencies);
    connect(pGetInitDepends, &QAction::triggered, mpVariablesTreeModel, &VariablesTreeModel::filterDependencies);

    QMenu menu(this);
    menu.addAction(pGetDepends);
    menu.addAction(pGetInitDepends);
    menu.addAction(createShowAllVariablesAction());

    foreach(IntStringPair pair, pVariablesTreeItem->getDefinedIn()) {
      if (pair.second == QString("")) {
        continue;
      }
      QAction *pGetDefines = new QAction(tr("Open debugger (equation %1 - %2)").arg(QString::number(pair.first), pair.second), this);
      QVariantList lst;
      lst << QString("%1/%2").arg(pVariablesTreeItem->getFilePath(), pVariablesTreeItem->getInfoFileName());
      lst << pair.first;
      lst << pVariablesTreeItem->getVariableName();
      pGetDefines->setData(lst);
      pGetDefines->setStatusTip(tr("Open debugger for the equation"));
      menu.addAction(pGetDefines);

      connect(pGetDefines, &QAction::triggered, mpVariablesTreeModel, &VariablesTreeModel::openTransformationsBrowser);
    }

    menu.exec(mpVariablesTreeView->viewport()->mapToGlobal(point));
  }
}

/*!
 * \brief VariablesWidget::createShowAllVariablesAction
 * Creates the context menu action that removes the filter of the variables.
 */
QAction* VariablesWidget::createShowAllVariablesAction()
{
  QAction *pShowAllVariablesAction = new QAction(tr("Show all variables"), this);
  pShowAllVariablesAction->setStatusTip(tr("Removes the filter of the variables"));
  pShowAllVariablesAction->setEnabled(!mpVariableTreeProxyModel->filterRegularExpression().pattern().isEmpty());
  connect(pShowAllVariablesAction, &QAction::triggered, this, &VariablesWidget::showAllVariables);
  return pShowAllVariablesAction;
}

/*!
 * \brief VariablesWidget::showAllVariables
 * Removes the filter of the variables.
 */
void VariablesWidget::showAllVariables()
{
  mpTreeSearchFilters->getFilterTextBox()->clear();
  findVariables();
}

/*!
 * \brief VariablesWidget::findVariables
 * Finds the variables in the Variable Browser.
 */
void VariablesWidget::findVariables()
{
  QString findText = mpTreeSearchFilters->getFilterTextBox()->text();
  Qt::CaseSensitivity caseSensitivity = mpTreeSearchFilters->getCaseSensitiveCheckBox()->isChecked() ? Qt::CaseSensitive: Qt::CaseInsensitive;
  TreeSearchFilters::FilterSyntax syntax = mpTreeSearchFilters->getFilterSyntax();
  QRegularExpression regExp = TreeSearchFilters::getFilterRegularExpression(findText, caseSensitivity, syntax);
  mpVariableTreeProxyModel->setFilterRegularExpression(regExp);
  /* expand all so that the filtered items can be seen. */
  if (!findText.isEmpty()) {
    mpVariablesTreeView->expandAll();
  }
  if (mpVariablesTreeView->selectionModel()->selectedIndexes().isEmpty()) {
    QModelIndex proxyIndex = mpVariableTreeProxyModel->index(0, 0);
    if (proxyIndex.isValid()) {
      mpVariablesTreeView->selectionModel()->select(proxyIndex, QItemSelectionModel::Select | QItemSelectionModel::Rows);
    }
  }
}

void VariablesWidget::directReSimulate()
{
  reSimulate(false);
}

void VariablesWidget::showReSimulateSetup()
{
  reSimulate(true);
}

/*!
 * \brief VariablesWidget::rewindVisualization
 * Slot activated when mpRewindAction triggered SIGNAL is raised.
 */
void VariablesWidget::rewindVisualization()
{
  mpTimeManager->setPause(true);
  mpTimeManager->setRealTimeFactor(0.0);
  mpTimeManager->setVisTime(mpTimeManager->getStartTime());
  updateVisualization();
  updatePlotWindows();
  bool state = mpSimulationTimeSlider->blockSignals(true);
  mpSimulationTimeSlider->setValue(mpTimeManager->getTimeFraction());
  mpSimulationTimeSlider->blockSignals(state);
  mpTimeTextBox->setText(QString::number(mpTimeManager->getVisTime()));
}

/*!
 * \brief VariablesWidget::playVisualization
 * Slot activated when mpPlayAction triggered SIGNAL is raised.
 */
void VariablesWidget::playVisualization()
{
  mpTimeManager->setPause(false);
}

/*!
 * \brief VariablesWidget::pauseVisualization
 * Slot activated when mpPauseAction triggered SIGNAL is raised.
 */
void VariablesWidget::pauseVisualization()
{
  mpTimeManager->setPause(true);
}

/*!
 * \brief VariablesWidget::visualizationTimeChanged
 * Slot activated when mpTimeTextBox returnPressed SIGNAL is raised.
 */
void VariablesWidget::visualizationTimeChanged()
{
  bool isDouble = false;
  double time = mpTimeTextBox->text().toDouble(&isDouble);
  if (isDouble && time >= 0.0) {
    updateBrowserTime(time);
  } else {
    mpTimeTextBox->setText(QString::number(mpTimeManager->getVisTime()));
  }
}

/*!
 * \brief VariablesWidget::visualizationSpeedChanged
 * Slot activated when mpSpeedComboBox currentIndexChanged SIGNAL is raised,
 * as well as when mpSpeedComboBox->lineEdit() textChanged SIGNAL is raised.
 */
void VariablesWidget::visualizationSpeedChanged()
{
  bool isDouble = false;
  double speed = mpSpeedComboBox->lineEdit()->text().toDouble(&isDouble);
  if (isDouble && speed > 0.0) {
    mpTimeManager->setSpeedUp(speed);
  } else {
    mpSpeedComboBox->lineEdit()->setText(QString::number(mpTimeManager->getSpeedUp()));
  }
}

/*!
 * \brief VariablesWidget::incrementVisualization
 * Slot activated when TimeManager timer emits timeout SIGNAL.
 */
void VariablesWidget::incrementVisualization()
{
  // measure real time
  mpTimeManager->updateTick();
  // set next time step
  if (!mpTimeManager->isPaused()) {
    // finish animation with pause when end time is reached
    if (mpTimeManager->getVisTime() >= mpTimeManager->getEndTime()) {
      pauseVisualization();
    } else {
      // set new visualization time
      double newTime = mpTimeManager->getVisTime() + (mpTimeManager->getHVisual() * mpTimeManager->getSpeedUp());
      if (newTime <= mpTimeManager->getEndTime()) {
        mpTimeManager->setVisTime(newTime);
      } else {
        mpTimeManager->setVisTime(mpTimeManager->getEndTime());
      }
    }
    // update browser
    updateVisualization();
    updatePlotWindows();
    if (!mpTimeManager->isPaused()) {
      // set time label
      mpTimeTextBox->setText(QString::number(mpTimeManager->getVisTime()));
      // set time slider
      bool state = mpSimulationTimeSlider->blockSignals(true);
      mpSimulationTimeSlider->setValue(mpTimeManager->getTimeFraction());
      mpSimulationTimeSlider->blockSignals(state);
    }
  }
}
