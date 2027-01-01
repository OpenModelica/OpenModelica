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

/*
 * @author Adeel Asghar <adeel.asghar@liu.se>
 */

#include "LibraryTreeWidget.h"
#include "LibraryFileWatcher.h"
#include "ItemDelegate.h"
#include "MainWindow.h"
#include "ModelWidgetContainer.h"
#include "FunctionArgumentDialog.h"
#include "Options/OptionsDialog.h"
#include "FMI/FMUExportDialog.h"
#include "MessagesWidget.h"
#include "DocumentationWidget.h"
#include "Plotting/PlotWindowContainer.h"
#include "Plotting/VariablesWidget.h"
#include "Plotting/DiagramWindow.h"
#include "Simulation/SimulationOutputWidget.h"
#include "ModelicaClassDialog.h"
#include "OMS/ModelDialog.h"
#if !defined(__EMSCRIPTEN__)
#include "OMS/OMSCalibrationDialog.h"
#endif
#include "OMUQ/OMUQDialog.h"
#include "Util/ResourceCache.h"
#include "Search/FindUsageWidget.h"
#include "Cloud/CloudMount.h"
#if defined(__EMSCRIPTEN__)
#include "OMEditGUI/wasm/WasmLocalFiles.h"
#endif

#include <QApplication>
#include <QClipboard>
#include <QDockWidget>
#include <QDrag>
#include <QEvent>
#include <QGuiApplication>
#include <QMessageBox>
#include <QMenu>
#include <QPushButton>
#include <QScreen>

/*!
 * \brief isPackageFile
 * Returns true if the file is a package.mo. Unlike QFileInfo, this creates no file engine,
 * which on the web is a call into JavaScript.
 * \param fileName
 * \return
 */
static bool isPackageFile(const QString &fileName)
{
  return fileName.compare("package.mo") == 0 || QDir::fromNativeSeparators(fileName).endsWith("/package.mo");
}

/*!
 * \class LibraryTreeItem
 * \brief Contains the information about the Modelica class.
 */
/*!
 * \brief LibraryTreeItem::LibraryTreeItem
 * Used for creating the root item.
 */
LibraryTreeItem::LibraryTreeItem(QAbstractItemModel *pParent)
  : QObject(pParent)
{
  mIsRootItem = true;
}

/*!
 * \brief LibraryTreeItem::LibraryTreeItem
 * \param type
 * \param text
 * \param nameStructure
 * \param classInformation
 * \param fileName
 * \param isSaved
 * \param pParent
 */
LibraryTreeItem::LibraryTreeItem(LibraryType type, QString text, QString nameStructure, QString fileName, bool isSaved, bool isInternal, LibraryTreeItem *pParent)
  : QObject(pParent), mLibraryType(type), mSystemLibrary(false), mpModelWidget(0)
{
  mIsRootItem = false;
  mpParentLibraryTreeItem = pParent;
  setName(text);
  setNameStructure(nameStructure);
  setInternal(isInternal);
  setAccessAnnotations(false);
  setSaveContentsType(LibraryTreeItem::SaveInOneFile);
  // LibraryTreeModel::createLibraryTreeItemImpl sets the class information of a Modelica item
  if (type != LibraryTreeItem::Modelica) {
    setFileName(fileName);
    setReadOnly(!StringHandler::isFileWritAble(fileName));
  }
  setIsSaved(isSaved);
}

/*!
 * \brief LibraryTreeItem::~LibraryTreeItem
 * Destructor for LibraryTreeItem
 */
LibraryTreeItem::~LibraryTreeItem()
{
  if (mpModelWidget) {
    mpModelWidget->deleteLater();
  }
  removeChildren();
  if (mpOMSModel) {
    delete mpOMSModel;
    mpOMSModel = 0;
  }
}

QString LibraryTreeItem::getWhereToMoveFMU()
{
  QString nameTemplate = OptionsDialog::instance()->getFMIPage()->getMoveFMUTextBox()->text();
  QString underscorePlaceholder = getNameStructure();
  underscorePlaceholder.replace('.', '_');
  return nameTemplate
          .replace(FMIPage::FMU_FULL_CLASS_NAME_DOTS_PLACEHOLDER, getNameStructure())
          .replace(FMIPage::FMU_FULL_CLASS_NAME_UNDERSCORES_PLACEHOLDER, underscorePlaceholder)
      .replace(FMIPage::FMU_SHORT_CLASS_NAME_PLACEHOLDER, getName());
}

void LibraryTreeItem::updateClassInformation()
{
  if (isModelica()) {
    updateClassInformation(MainWindow::instance()->getOMCProxy()->getClassInformation(mNameStructure));
  }
}

/*!
 * \brief LibraryTreeItem::updateClassInformation
 * Updates the item from the class information.
 * \param classInformation
 * \param pExistingFiles - the files that exist, see Utilities::existingFilePaths. If null, the file is checked here.
 */
void LibraryTreeItem::updateClassInformation(const OMCInterface::getClassInformation_res &classInformation, const QSet<QString> *pExistingFiles)
{
  if (isModelica()) {
    mClassInformation = classInformation;
    setFileName(mClassInformation.fileName);
    mVersionDate = mClassInformation.versionDate;
    mVersionBuild = mClassInformation.versionBuild;
    mDateModified = mClassInformation.dateModified;
    mRevisionId = mClassInformation.revisionId;
    setReadOnly(mClassInformation.fileReadOnly);
    // set save contents type
    const SaveContentsType saveContentsType = isPackageFile(getFileName()) && (isTopLevel() || mpParentLibraryTreeItem->getFileName().compare(getFileName()) != 0)
                                              ? LibraryTreeItem::SaveFolderStructure : LibraryTreeItem::SaveInOneFile;
    // the file check is a round-trip to omc on the web, so only do it when the type changes
    if (saveContentsType != getSaveContentsType() && (pExistingFiles ? pExistingFiles->contains(getFileName()) : isFilePathValid())) {
      setSaveContentsType(saveContentsType);
    }
    // handle the Access annotation
    LibraryTreeItem::Access access = getAccess();
    switch (access) {
      case LibraryTreeItem::hide:
        if (mpModelWidget) {
          QMdiSubWindow *pSubWindow = MainWindow::instance()->getModelWidgetContainer()->getMdiSubWindow(mpModelWidget);
          if (pSubWindow) {
            pSubWindow->close();
          }
        }
        break;
      default:
        break;
    }
    if (mpModelWidget) {
      mpModelWidget->updateViewButtonsBasedOnAccess();
    }
  }
}

/*!
 * \brief LibraryTreeItem::getVersion
 * \return
 */
const QString &LibraryTreeItem::getVersion() const
{
  if (mClassInformation.version.isEmpty() && mpParentLibraryTreeItem && !mpParentLibraryTreeItem->isRootItem()) {
    return mpParentLibraryTreeItem->getVersion();
  } else {
    return mClassInformation.version;
  }
}

/*!
 * \brief LibraryTreeItem::getVersionDate
 * \return
 */
const QString &LibraryTreeItem::getVersionDate() const
{
  if (mVersionDate.isEmpty() && mpParentLibraryTreeItem && !mpParentLibraryTreeItem->isRootItem()) {
    return mpParentLibraryTreeItem->getVersionDate();
  } else {
    return mVersionDate;
  }
}

/*!
 * \brief LibraryTreeItem::getVersionBuild
 * \return
 */
const QString &LibraryTreeItem::getVersionBuild() const
{
  if (mVersionBuild.isEmpty() && mpParentLibraryTreeItem && !mpParentLibraryTreeItem->isRootItem()) {
    return mpParentLibraryTreeItem->getVersionBuild();
  } else {
    return mVersionBuild;
  }
}

/*!
 * \brief LibraryTreeItem::getDateModified
 * \return
 */
const QString &LibraryTreeItem::getDateModified() const
{
  if (mDateModified.isEmpty() && mpParentLibraryTreeItem && !mpParentLibraryTreeItem->isRootItem()) {
    return mpParentLibraryTreeItem->getDateModified();
  } else {
    return mDateModified;
  }
}

/*!
 * \brief LibraryTreeItem::getRevisionId
 * \return
 */
const QString &LibraryTreeItem::getRevisionId() const
{
  if (mRevisionId.isEmpty() && mpParentLibraryTreeItem && !mpParentLibraryTreeItem->isRootItem()) {
    return mpParentLibraryTreeItem->getRevisionId();
  } else {
    return mRevisionId;
  }
}

/*!
 * \brief LibraryTreeItem::isCRMLFile
 * Returns true of CRML file and CRML support is enabled.
 * \return
 */
bool LibraryTreeItem::isCRMLFile() const
{
  return mFileName.endsWith(".crml") && MainWindow::instance()->isCRMLEnabled();
}

/*!
 * \brief LibraryTreeItem::isFilePathValid
 * Returns true if file path is valid file location and not modelica class name.
 * \return
 */
bool LibraryTreeItem::isFilePathValid() {
  if (mFileName.isEmpty()) {
    return false;
  }
  // Since now we set the fileName via loadString() & parseString() so might get filename as className/<interactive>.
  QFileInfo fileInfo(mFileName);
  /* Ticket #3723
   * The only valid path for us is the absolute because we might have file name Test.C in OMEdit's working copy and
   * then this function will return true. Because Qt thinks its a relative path.
   */
  return fileInfo.exists() && !fileInfo.isRelative();
}

/*!
 * \brief LibraryTreeItem::isDocumentationClass
 * Returns true if class OR if any of its parent contains DocumentationClass annotation.
 * \return
 */
bool LibraryTreeItem::isDocumentationClass()
{
  if (mClassInformation.isDocumentationClass) {
    return true;
  } else if (isTopLevel()) {
    return false;
  }
  return mpParentLibraryTreeItem->isDocumentationClass();
}

/*!
 * \brief LibraryTreeItem::getAccess
 * Returns the Access annotation.
 * \return
 */
LibraryTreeItem::Access LibraryTreeItem::getAccess() const
{
  /* Activate the access annotations if the class is encrypted
   * OR if the LibraryTreeItem's mAccessAnnotations is marked true based on the activate access annotation setting.
   */
  if (isEncryptedClass() || isAccessAnnotationsEnabled()) {
    if (mClassInformation.access.compare("Access.hide") == 0) {
      return LibraryTreeItem::hide;
    } else if (mClassInformation.access.compare("Access.icon") == 0) {
      return LibraryTreeItem::icon;
    } else if (mClassInformation.access.compare("Access.documentation") == 0) {
      return LibraryTreeItem::documentation;
    } else if (mClassInformation.access.compare("Access.diagram") == 0) {
      return LibraryTreeItem::diagram;
    } else if (mClassInformation.access.compare("Access.nonPackageText") == 0) {
      return LibraryTreeItem::nonPackageText;
    } else if (mClassInformation.access.compare("Access.nonPackageDuplicate") == 0) {
      return LibraryTreeItem::nonPackageDuplicate;
    } else if (mClassInformation.access.compare("Access.packageText") == 0) {
      return LibraryTreeItem::packageText;
    } else if (mClassInformation.access.compare("Access.packageDuplicate") == 0) {
      return LibraryTreeItem::packageDuplicate;
    } else if (mpParentLibraryTreeItem && !mpParentLibraryTreeItem->isRootItem()) {   // if there is no override for Access annotation then look in the parent class.
      return mpParentLibraryTreeItem->getAccess();
    } else {
      if (isEncryptedClass()) { // if a class is encrypted and no Protection annotation is defined, the access annotation has the default value Access.documentation
        return LibraryTreeItem::documentation;
      } else {
        return LibraryTreeItem::all;
      }
    }
  } else {
    return LibraryTreeItem::all;
  }
}

/*!
 * \brief LibraryTreeItem::setClassText
 * \param classText
 */
void LibraryTreeItem::setClassText(QString classText)
{
  bool useInserText = !mClassText.isEmpty();
  mClassText = classText;
  if (mpModelWidget && mpModelWidget->getEditor()) {
    ModelicaEditor *pModelicaEditor = dynamic_cast<ModelicaEditor*>(mpModelWidget->getEditor());
    if (pModelicaEditor) {
      pModelicaEditor->setPlainText(classText, useInserText);
      return;
    }
    OMSimulatorEditor *pOMSimulatorEditor = dynamic_cast<OMSimulatorEditor*>(mpModelWidget->getEditor());
    if (pOMSimulatorEditor) {
      pOMSimulatorEditor->setPlainText(classText, useInserText);
      return;
    }
  }
}

/*!
 * \brief LibraryTreeItem::getClassText
 * Returns the class text. If the class text is empty then first read it.
 * \param pLibraryTreeModel
 * \return
 */
QString LibraryTreeItem::getClassText(LibraryTreeModel *pLibraryTreeModel)
{
  if (mClassText.isEmpty()) {
    pLibraryTreeModel->readLibraryTreeItemClassText(this);
  }
  return mClassText;
}


/*!
 * \brief LibraryTreeItem::getTooltip
 * Returns the LibraryTreeItem tooltip.
 */
QString LibraryTreeItem::getTooltip() const {
  QString tooltip = "";
  if (isModelica()) {
    tooltip = QString("%1: %2<br />%3 %4<br />%5: %6<br />%7: %8<br />%9: %10")
              .arg(Helper::type).arg(mClassInformation.restriction)
              .arg(Helper::name).arg(mName)
              .arg(Helper::description).arg(mClassInformation.comment)
              .arg(Helper::fileLocation).arg(mFileName)
              .arg(QObject::tr("Path")).arg(mNameStructure);
  } else if (isSSP()) {
    if (isTopLevel()) {
      tooltip = QString("%1 %2<br />%3: %4<br />%5: %6")
                .arg(Helper::name).arg(mName)
                .arg(Helper::type).arg("Model")
                .arg(Helper::fileLocation).arg(mFileName);
    } else if (isSystemElement()) {
      tooltip = QString("%1 %2<br />%3: %4<br />%5: %6")
                .arg(Helper::name).arg(mName)
                .arg(Helper::type).arg("System")
                .arg(Helper::fileLocation).arg(mFileName);
    } else if (isFMUComponent()) {
      //const OMSModel::FMUInfo &pfmuInfo = mpOMSModelElement->getFMUInfo();
      tooltip = QString("%1 %2<br />%3: %4<br />%5: %6<br />%7: %8<br />%9: %10")
                  .arg(Helper::name).arg(mName)
                  .arg(Helper::description).arg(mpFMUInfo.getDescription())
                  .arg(QObject::tr("FMU Kind")).arg(mpFMUInfo.getFMIKind())
                  .arg(QObject::tr("FMI Version")).arg(mpFMUInfo.getFMIVersion())
                  .arg(Helper::fileLocation).arg(mSubModelPath);
    } else if (isTableComponent()) {
      tooltip = QString("%1 %2<br />%3: %4")
                .arg(Helper::name).arg(mName)
                .arg(Helper::fileLocation).arg(mSubModelPath);
    } else if (mpOMSModelConnector) {
      tooltip = QString("%1 %2<br />%3: %4<br />%5: %6")
                .arg(Helper::name).arg(mName)
                .arg(Helper::type).arg(mpOMSModelConnector->getSignalTypeString())
                .arg(QObject::tr("Causality")).arg(mpOMSModelConnector->getCausalityString());
    }
  } else {
    tooltip = QString("%1 %2\n%3: %4")
              .arg(Helper::name).arg(mName)
              .arg(Helper::fileLocation).arg(mFileName);
  }
  return tooltip;
}

/*!
 * \brief LibraryTreeItem::getLibraryTreeItemIcon
 * \return QIcon - the LibraryTreeItem icon
 */
QIcon LibraryTreeItem::getLibraryTreeItemIcon() const
{
  if (isSSP()) {
    if (isTopLevel()) {
      return ResourceCache::getIcon(":/Resources/icons/model-icon.svg");
    } else if (isSystemElement()) {
        return ResourceCache::getIcon(":/Resources/icons/system-icon.svg");
    } else if (isFMUComponent()) {
        return ResourceCache::getIcon(":/Resources/icons/fmu-icon.svg");
    } else if (isTableComponent()) {
      if (mSubModelPath.endsWith(".csv")) {
        return ResourceCache::getIcon(":/Resources/icons/csv.svg");
      } else {
        return ResourceCache::getIcon(":/Resources/icons/mat.svg");
      }
    } else if (mpOMSModelConnector) {
      switch (mpOMSModelConnector->getSignalType()) {
        case OMSModel::SignalType::oms_signal_type_real:
          switch (mpOMSModelConnector->getCausality()) {
            case OMSModel::Causality::oms_causality_input:
              return ResourceCache::getIcon(":/Resources/icons/real-input-connector.svg");
            case OMSModel::Causality::oms_causality_output:
              return ResourceCache::getIcon(":/Resources/icons/real-output-connector.svg");
            default:
              return ResourceCache::getIcon(":/Resources/icons/package-icon.svg");
          }
        case OMSModel::SignalType::oms_signal_type_integer:
        case OMSModel::SignalType::oms_signal_type_enum:
          switch (mpOMSModelConnector->getCausality()) {
            case OMSModel::Causality::oms_causality_input:
              return ResourceCache::getIcon(":/Resources/icons/integer-input-connector.svg");
            case OMSModel::Causality::oms_causality_output:
              return ResourceCache::getIcon(":/Resources/icons/integer-output-connector.svg");
            default:
              return ResourceCache::getIcon(":/Resources/icons/package-icon.svg");
          }
        case OMSModel::SignalType::oms_signal_type_boolean:
          switch (mpOMSModelConnector->getCausality()) {
            case OMSModel::Causality::oms_causality_input:
              return ResourceCache::getIcon(":/Resources/icons/boolean-input-connector.svg");
            case OMSModel::Causality::oms_causality_output:
              return ResourceCache::getIcon(":/Resources/icons/boolean-output-connector.svg");
            default:
              return ResourceCache::getIcon(":/Resources/icons/package-icon.svg");
          }
        default:
          qDebug() << "Unhanled connector type" << mpOMSModelConnector->getSignalTypeString();
          break;
      }
    }
  } else if (isModelica()) {
    switch (getRestriction()) {
      case StringHandler::Model:
        return ResourceCache::getIcon(":/Resources/icons/model-icon.svg");
      case StringHandler::Class:
        return ResourceCache::getIcon(":/Resources/icons/class-icon.svg");
      case StringHandler::Connector:
        return ResourceCache::getIcon(":/Resources/icons/connector-icon.svg");
      case StringHandler::ExpandableConnector:
        return ResourceCache::getIcon(":/Resources/icons/connect-mode.svg");
      case StringHandler::Record:
        return ResourceCache::getIcon(":/Resources/icons/record-icon.svg");
      case StringHandler::Block:
        return ResourceCache::getIcon(":/Resources/icons/block-icon.svg");
      case StringHandler::Function:
        return ResourceCache::getIcon(":/Resources/icons/function-icon.svg");
      case StringHandler::Package:
        return ResourceCache::getIcon(":/Resources/icons/package-icon.svg");
      case StringHandler::Type:
      case StringHandler::Operator:
      case StringHandler::OperatorRecord:
      case StringHandler::OperatorFunction:
        return ResourceCache::getIcon(":/Resources/icons/type-icon.svg");
      case StringHandler::Optimization:
        return ResourceCache::getIcon(":/Resources/icons/optimization-icon.svg");
      default:
        return ResourceCache::getIcon(":/Resources/icons/type-icon.svg");
    }
  } else if (isText()) {
    if (isCRMLFile()) {
      return ResourceCache::getIcon(":/Resources/icons/crml-icon.svg");
    }
    if (isMOSFile()) {
      return ResourceCache::getIcon(":/Resources/icons/mos-icon.svg");
    }
  }
  return QIcon();
}

/*!
 * \brief LibraryTreeItem::inRange
 * Returns true if line number is in start and end range.\n
 * We only check this for Modelica LibraryTreeItems and simply returns true for other types.
 * \param lineNumber
 * \return
 */
bool LibraryTreeItem::inRange(int lineNumber)
{
  if (isModelica()) {
    return (lineNumber >= mClassInformation.lineNumberStart) && (lineNumber <= mClassInformation.lineNumberEnd);
  } else {
    return true;
  }
}

/*!
 * \brief LibraryTreeItem::isInPackageOneFile
 * Returns true if the LibraryTreeItem is nested and is set to be saved in parent's file.
 * \return
 */
bool LibraryTreeItem::isInPackageOneFile()
{
  if (!isTopLevel() && mpParentLibraryTreeItem && mpParentLibraryTreeItem->getFileName().compare(getFileName()) == 0) {
    return true;
  } else {
    return false;
  }
}

/*!
 * \brief LibraryTreeItem::getNestedLevelInPackage
 * Returns the nested level of class in a package if they are stored in a same file.
 * \return
 */
int LibraryTreeItem::getNestedLevelInPackage() const
{
  int level = 0;
  LibraryTreeItem *pParentLibraryTreeItem = parent();
  while (pParentLibraryTreeItem && pParentLibraryTreeItem->getFileName().compare(getFileName()) == 0) {
    level++;
    pParentLibraryTreeItem = pParentLibraryTreeItem->parent();
  }
  return level * 2;
}

/*!
 * \brief LibraryTreeItem::insertChild
 * Inserts a child LibraryTreeItem at the given position.
 * \param position
 * \param pLibraryTreeItem
 */
void LibraryTreeItem::insertChild(int position, LibraryTreeItem *pLibraryTreeItem)
{
  mChildren.insert(position, pLibraryTreeItem);
}

/*!
 * \brief LibraryTreeItem::child
 * Returns the child LibraryTreeItem stored at given row.
 * \param row
 * \return
 */
LibraryTreeItem* LibraryTreeItem::child(int row)
{
  return mChildren.value(row);
}

/*!
 * \brief LibraryTreeItem::moveChild
 * Moves the item from to to index in the list.
 * \param from
 * \param to
 */
void LibraryTreeItem::moveChild(int from, int to)
{
  mChildren.move(from, to);
}

const QList<LibraryTreeItem*> &LibraryTreeItem::getInheritedClasses()
{
  if (mpModelWidget && mpModelWidget->isDiagramViewLoaded()) {
    QVector<ModelInstance::Element*> elements = mpModelWidget->getModelInstance()->getElements();
    // reuse the mInheritedClasses list
    mInheritedClasses.clear();
    foreach (auto pElement, elements) {
      if (pElement->isExtend()) {
        LibraryTreeItem *pInheritedLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(pElement->getType());
        if (pInheritedLibraryTreeItem) {
          mInheritedClasses.append(pInheritedLibraryTreeItem);
        }
      }
    }
    return mInheritedClasses;
  } else {
    if (!mInheritedClassesLoaded) {
      mInheritedClasses.clear();
      if (!isRootItem()) {
        // get the inherited classes of the class
        QList<QString> inheritedClasses = MainWindow::instance()->getOMCProxy()->getInheritedClasses(getNameStructure());
        foreach (QString inheritedClass, inheritedClasses) {
          /* If the inherited class is one of the builtin type such as Real we can
           * stop here, because the class cannot contain any classes, etc.
           * Also check for cyclic loops.
           */
          if (!(MainWindow::instance()->getOMCProxy()->isBuiltinType(inheritedClass) || inheritedClass.compare(getNameStructure()) == 0)) {
            LibraryTreeItem *pInheritedLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(inheritedClass);
            if (pInheritedLibraryTreeItem) {
              mInheritedClasses.append(pInheritedLibraryTreeItem);
            }
          }
        }
      }
      mInheritedClassesLoaded = true;
    }
    return mInheritedClasses;
  }
}

QList<LibraryTreeItem*> LibraryTreeItem::getInheritedClassesDeepList()
{
  QList<LibraryTreeItem*> result;
  result.append(this);
  for (int i = 0; i < result.size(); ++i) {
    result.append(result[i]->getInheritedClasses());
  }
  return result;
}

void LibraryTreeItem::setModelWidget(ModelWidget *pModelWidget)
{
  mpModelWidget = pModelWidget;
  mComponents.clear();
  mComponentsLoaded = false;
}

const QList<ElementInfo> &LibraryTreeItem::getComponentsList()
{
  if (mpModelWidget && mpModelWidget->isDiagramViewLoaded()) {
    QVector<ModelInstance::Element*> elements = mpModelWidget->getModelInstance()->getElements();
    // reuse the mComponents list
    mComponents.clear();
    foreach (auto pElement, elements) {
      if (pElement->isComponent()) {
        /* construct the ElementInfo from the new instance API Element
         * We only need the name, type and comment.
         */
        ElementInfo elementInfo;
        elementInfo.setName(pElement->getName());
        elementInfo.setClassName(pElement->getType());
        elementInfo.setComment(pElement->getComment());
        mComponents.append(elementInfo);
      }
    }
    return mComponents;
  } else {
    if (!mComponentsLoaded) {
      const QString nameStructure = getNameStructure();
      if (!nameStructure.isEmpty()) {
        mComponents = MainWindow::instance()->getOMCProxy()->getElements(nameStructure);
      }
      mComponentsLoaded = true;
    }
    return mComponents;
  }
}

LibraryTreeItem *LibraryTreeItem::getDirectComponentsClass(const QString &name)
{
  QList<LibraryTreeItem*> children = childrenItems();
  for (int i = 0; i < children.size(); ++i) {
    if (children[i]->getName() == name) {
      return children[i];
    }
  }
  const QList<ElementInfo> &components = getComponentsList();
  for (int i = 0; i < components.size(); ++i) {
    if (components[i].getName() == name) {
      LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
      return pLibraryTreeModel->findLibraryTreeItem(components[i].getClassName());
    }
  }

  return 0;
}

LibraryTreeItem *LibraryTreeItem::getComponentsClass(const QString &name)
{
  QList<LibraryTreeItem*> inheritedClasses = getInheritedClassesDeepList();
  for (int i = 0; i < inheritedClasses.size(); ++i) {
    LibraryTreeItem *result = inheritedClasses[i]->getDirectComponentsClass(name);
    if (result)
      return result;
  }

  return 0;
}

void LibraryTreeItem::tryToComplete(QList<CompleterItem> &completionClasses, QList<CompleterItem> &completionComponents, const QString &lastPart)
{
  QList<LibraryTreeItem*> baseClasses = getInheritedClassesDeepList();

  for (int bc = 0; bc < baseClasses.size(); ++bc) {
    QList<LibraryTreeItem*> classes = baseClasses[bc]->childrenItems();
    for (int i = 0; i < classes.size(); ++i) {
      if (classes[i]->getName().startsWith(lastPart, Qt::CaseInsensitive) && classes[i]->getNameStructure().compare(Helper::OMEditInternal) != 0)
        completionClasses << (CompleterItem(classes[i]->getName(), classes[i]->getHTMLDescription()));
    }

    if (!baseClasses[bc]->isRootItem() && baseClasses[bc]->isModelica()) {
      const QList<ElementInfo> &components = baseClasses[bc]->getComponentsList();
      for (int i = 0; i < components.size(); ++i) {
        if (components[i].getName().startsWith(lastPart, Qt::CaseInsensitive))
          completionComponents << CompleterItem(components[i].getName(), components[i].getHTMLDescription() + QString("<br/>// Inside %1").arg(baseClasses[bc]->mNameStructure));
      }
    }
  }
}

/*!
 * \brief LibraryTreeItem::removeChildren
 * Removes and deletes all child LibraryTreeItems.
 */
void LibraryTreeItem::removeChildren()
{
  for (LibraryTreeItem *pChildLibraryTreeItem : std::as_const(mChildren)) {
    if (pChildLibraryTreeItem) {
      // Use deleteLater since LibraryTreeItem inherits from QObject. Avoids QObject delete while in use issues.
      pChildLibraryTreeItem->deleteLater();
    }
  }
  mChildren.clear();
}

/*!
 * \brief LibraryTreeItem::removeChild
 * Removes and deletes the child LibraryTreeItem.
 * \param pLibraryTreeItem
 */
void LibraryTreeItem::removeChild(LibraryTreeItem *pLibraryTreeItem)
{
  mChildren.removeOne(pLibraryTreeItem);
  // Use deleteLater since LibraryTreeItem inherits from QObject. Avoids QObject delete while in use issues.
  pLibraryTreeItem->deleteLater();
}

/*!
 * \brief LibraryTreeItem::data
 * Returns the data stored under the given role for the item referred to by the column.
 * \param column
 * \param role
 * \return
 */
QVariant LibraryTreeItem::data(int column, int role) const
{
  switch (column) {
    case 0:
      switch (role) {
        case Qt::DisplayRole:
          return mName;
        case Qt::DecorationRole: {
          if (isText()) {
            if (isCRMLFile() || isMOSFile()) {
              return mPixmap.isNull() ? getLibraryTreeItemIcon() : mPixmap;
            } else {
              QFileInfo fileInfo(getFileName());
              return Utilities::FileIconProvider::icon(fileInfo);
            }
          } else {
            return mPixmap.isNull() ? getLibraryTreeItemIcon() : mPixmap;
          }
        }
        case Qt::ToolTipRole:
          return getTooltip();
        case Qt::FontRole:
          if (!mIsSaved || (mpModelWidget && mpModelWidget == MainWindow::instance()->getModelWidgetContainer()->getCurrentModelWidget())) {
            QFont font;
            if (mpModelWidget && mpModelWidget == MainWindow::instance()->getModelWidgetContainer()->getCurrentModelWidget()) {
              font.setBold(true);
            }
            if (!mIsSaved) {
              font.setItalic(true);
            }
            return font;
          } else {
            return QVariant();
          }
        default:
          return QVariant();
      }
    default:
      return QVariant();
  }
}

/*!
 * \brief LibraryTreeItem::row
 * Returns the row number corresponding to LibraryTreeItem.
 * \return
 */
int LibraryTreeItem::row() const
{
  if (mpParentLibraryTreeItem) {
    return mpParentLibraryTreeItem->mChildren.indexOf(const_cast<LibraryTreeItem*>(this));
  }

  return 0;
}

/*!
 * \brief LibraryTreeItem::isTopLevel
 * Checks whether the LibraryTreeItem is top level or not.
 * \return
 */
bool LibraryTreeItem::isTopLevel() const
{
  if (mpParentLibraryTreeItem && mpParentLibraryTreeItem->isRootItem()) {
    return true;
  } else {
    return false;
  }
}

/*!
 * \brief LibraryTreeItem::isSimulationAllowed
 * Checks whether simulation is allowed for this item or not.
 * \return
 */
bool LibraryTreeItem::isSimulationAllowed()
{
  // if the class is partial then return false.
  if (isPartial()) {
    return false;
  }
  switch (getRestriction()) {
    case StringHandler::Model:
    case StringHandler::Class:
    case StringHandler::Block:
    case StringHandler::Optimization:
      return true;
    default:
      return false;
  }
}

/*!
 * \brief LibraryTreeItem::updateChildrenNameStructure
 * Updates the children name structure recursively.
 */
void LibraryTreeItem::updateChildrenNameStructure()
{
  for (int i = 0; i < childrenSize(); i++) {
    LibraryTreeItem *pChildLibraryTreeItem = child(i);
    if (pChildLibraryTreeItem) {
      pChildLibraryTreeItem->setNameStructure(QString("%1.%2").arg(mNameStructure, pChildLibraryTreeItem->getName()));
      pChildLibraryTreeItem->updateChildrenNameStructure();
    }
  }
}

/*!
 * \brief LibraryTreeItem::updateChildrenNameStructureAndSourceFileName
 * Updates the children name structure and source file name recursively.
 * \param newNameStructure - the new name structure of this class.
 */
void LibraryTreeItem::updateChildrenNameStructureAndSourceFileName(const QString &nameStructure)
{
  for (int i = 0; i < childrenSize(); i++) {
    LibraryTreeItem *pChildLibraryTreeItem = child(i);
    if (pChildLibraryTreeItem) {
      // rename the child to use the new class name
      const QString childNameStructure = QString("%1.%2").arg(nameStructure, pChildLibraryTreeItem->getName());
      pChildLibraryTreeItem->setNameStructure(childNameStructure);
      // reset the source file name of the child and update the OMCProxy.
      pChildLibraryTreeItem->setFileName(childNameStructure);
      pChildLibraryTreeItem->mClassInformation.fileName = childNameStructure;
      MainWindow::instance()->getOMCProxy()->setSourceFile(pChildLibraryTreeItem->getNameStructure(), childNameStructure);
      pChildLibraryTreeItem->updateChildrenNameStructureAndSourceFileName(childNameStructure);
    }
  }
}

QString LibraryTreeItem::getHTMLDescription() const
{
  return QString("<b>%1</b> %2<br/>&nbsp;&nbsp;&nbsp;&nbsp;<i>\"%3\"</i><br/>...")
      .arg(mClassInformation.restriction, mName, Utilities::escapeForHtmlNonSecure(mClassInformation.comment));
}

/*!
 * \brief LibraryTreeItem::handleIconUpdated
 * Handles a case when class icon update is required.
 */
void LibraryTreeItem::handleIconUpdated()
{
  if (mpModelWidget && mpModelWidget->isElementMode()) {
    return;
  }

  MainWindow *pMainWindow = MainWindow::instance();
  // load new icon for the class.
  pMainWindow->getLibraryWidget()->getLibraryTreeModel()->loadLibraryTreeItemPixmap(this);
  // update the icon in the library browser view.
  pMainWindow->getLibraryWidget()->getLibraryTreeModel()->updateLibraryTreeItem(this);
  emit iconUpdated();
}

/*!
 * \class LibraryTreeProxyModel
 * \brief A sort filter proxy model for Library Browser.
 */
/*!
 * \brief LibraryTreeProxyModel::LibraryTreeProxyModel
 * \param pLibraryWidget
 */
LibraryTreeProxyModel::LibraryTreeProxyModel(LibraryWidget *pLibraryWidget, bool showOnlyModelica)
  : QSortFilterProxyModel(pLibraryWidget)
{
  mpLibraryWidget = pLibraryWidget;
  mShowOnlyModelica = showOnlyModelica;
}

/*!
 * \brief LibraryTreeProxyModel::filterAcceptsRow
 * Filters the LibraryTreeItems based on the filter reguler expression.
 * Also checks if LibraryTreeItem is protected and show/hide it based on Show Protected Classes settings value.
 * \param sourceRow
 * \param sourceParent
 * \return
 */
bool LibraryTreeProxyModel::filterAcceptsRow(int sourceRow, const QModelIndex &sourceParent) const
{
  QModelIndex index = sourceModel()->index(sourceRow, 0, sourceParent);
  LibraryTreeItem *pLibraryTreeItem = static_cast<LibraryTreeItem*>(index.internalPointer());
  if (pLibraryTreeItem) {
    // if showOnlyModelica flag is enabled then filter out all other types of LibraryTreeItem e.g., OMS & Text.
    if (mShowOnlyModelica && !pLibraryTreeItem->isModelica()) {
      return false;
    }
    // filter the internal LibraryTreeItem
    if (pLibraryTreeItem->isInternal()) {
      return false;
    }

    bool hide = ((pLibraryTreeItem->getAccess() == LibraryTreeItem::hide
                  && !(OptionsDialog::instance()->getGeneralSettingsPage()->getShowHiddenClasses() && !pLibraryTreeItem->isEncryptedClass()))
                 || (pLibraryTreeItem->isProtected() && !OptionsDialog::instance()->getGeneralSettingsPage()->getShowProtectedClasses()));

    // if any of children matches the filter, then current index matches the filter as well
    int rows = sourceModel()->rowCount(index);
    for (int i = 0 ; i < rows ; ++i) {
      if (filterAcceptsRow(i, index)) {
        return !hide;
      }
    }
    // check current index itself
    if (hide) {
      return false;
    } else {
      return pLibraryTreeItem->getNameStructure().contains(filterRegularExpression());
    }
  } else {
    return QSortFilterProxyModel::filterAcceptsRow(sourceRow, sourceParent);
  }
}

/*!
 * \class LibraryTreeModel
 * \brief A model for Library Browser.
 */
/*!
 * \brief LibraryTreeModel::LibraryTreeModel
 * \param pLibraryWidget
 */
LibraryTreeModel::LibraryTreeModel(LibraryWidget *pLibraryWidget)
  : QAbstractItemModel(pLibraryWidget)
{
  mpLibraryWidget = pLibraryWidget;
  mpRootLibraryTreeItem = new LibraryTreeItem(this);
}

/*!
 * \brief LibraryTreeModel::columnCount
 * Returns the number of columns for the children of the given parent.
 * \param parent
 * \return
 */
int LibraryTreeModel::columnCount(const QModelIndex &parent) const
{
  Q_UNUSED(parent);
  return 1;
}

/*!
 * \brief LibraryTreeModel::rowCount
 * Returns the number of rows under the given parent.
 * When the parent is valid it means that rowCount is returning the number of children of parent.
 * \param parent
 * \return
 */
int LibraryTreeModel::rowCount(const QModelIndex &parent) const
{
  LibraryTreeItem *pParentLibraryTreeItem;
  if (parent.column() > 0) {
    return 0;
  }

  if (!parent.isValid()) {
    pParentLibraryTreeItem = mpRootLibraryTreeItem;
  } else {
    pParentLibraryTreeItem = static_cast<LibraryTreeItem*>(parent.internalPointer());
  }
  return pParentLibraryTreeItem ? pParentLibraryTreeItem->childrenSize() : 0;
}

/*!
 * \brief LibraryTreeModel::headerData
 * Returns the data for the given role and section in the header with the specified orientation.
 * \param section
 * \param orientation
 * \param role
 * \return
 */
QVariant LibraryTreeModel::headerData(int section, Qt::Orientation orientation, int role) const
{
  Q_UNUSED(section);
  if (orientation == Qt::Horizontal && role == Qt::DisplayRole) {
    return Helper::libraries;
  }
  return QVariant();
}

/*!
 * \brief LibraryTreeModel::index
 * Returns the index of the item in the model specified by the given row, column and parent index.
 * \param row
 * \param column
 * \param parent
 * \return
 */
QModelIndex LibraryTreeModel::index(int row, int column, const QModelIndex &parent) const
{
  if (!hasIndex(row, column, parent)) {
    return QModelIndex();
  }

  LibraryTreeItem *pParentLibraryTreeItem;
  if (!parent.isValid()) {
    pParentLibraryTreeItem = mpRootLibraryTreeItem;
  } else {
    pParentLibraryTreeItem = static_cast<LibraryTreeItem*>(parent.internalPointer());
  }

  if (row < 0 || row >= pParentLibraryTreeItem->childrenSize()) {
    return QModelIndex();
  }

  return createIndex(row, column, pParentLibraryTreeItem->child(row));
}

/*!
 * \brief LibraryTreeModel::parent
 * Finds the parent for QModelIndex
 * \param index
 * \return
 */
QModelIndex LibraryTreeModel::parent(const QModelIndex &index) const
{
  if (!index.isValid()) {
    return QModelIndex();
  }

  LibraryTreeItem *pChildLibraryTreeItem = static_cast<LibraryTreeItem*>(index.internalPointer());
  LibraryTreeItem *pParentLibraryTreeItem = pChildLibraryTreeItem->parent();
  if (pParentLibraryTreeItem == mpRootLibraryTreeItem)
    return QModelIndex();

  return createIndex(pParentLibraryTreeItem->row(), 0, pParentLibraryTreeItem);
}

/*!
 * \brief LibraryTreeModel::data
 * Returns the LibraryTreeItem data.
 * \param index
 * \param role
 * \return
 */
QVariant LibraryTreeModel::data(const QModelIndex &index, int role) const
{
  if (!index.isValid()) {
    return QVariant();
  }

  LibraryTreeItem *pLibraryTreeItem = static_cast<LibraryTreeItem*>(index.internalPointer());
  return pLibraryTreeItem->data(index.column(), role);
}

/*!
 * \brief LibraryTreeModel::flags
 * Returns the LibraryTreeItem flags.
 * \param index
 * \return
 */
Qt::ItemFlags LibraryTreeModel::flags(const QModelIndex &index) const
{
  if (!index.isValid()) {
    return Qt::ItemIsEnabled;
  } else {
    return Qt::ItemIsEnabled | Qt::ItemIsSelectable | Qt::ItemIsDragEnabled;
  }
}

/*!
 * \brief LibraryTreeModel::findLibraryTreeItem
 * Finds the LibraryTreeItem based on the name and case sensitivity.
 * \param name
 * \param pLibraryTreeItem
 * \return
 */
LibraryTreeItem* LibraryTreeModel::findLibraryTreeItem(const QString &name, LibraryTreeItem *pLibraryTreeItem, Qt::CaseSensitivity caseSensitivity) const
{
  if (!pLibraryTreeItem) {
    pLibraryTreeItem = mpRootLibraryTreeItem;
  } else if (pLibraryTreeItem->getNameStructure().compare(name, caseSensitivity) == 0) {
    return pLibraryTreeItem;
  }

  // Strip the prefix of the path if it matches the name structure of the current item
  QString path = name;
  StringHandler::removeTypePrefix(path, pLibraryTreeItem->getNameStructure());

  // 1. Try incremental (qualified name) lookup first — cheap, no I/O
  if (!path.isEmpty()) {
    QStringList parts = StringHandler::splitPath(path);
    if (!parts.isEmpty()) {
      LibraryTreeItem *pCandidate = pLibraryTreeItem;
      for (const QString &part : parts) {
        const QString item = pCandidate->getNameStructure().isEmpty() ? part : pCandidate->getNameStructure() + "." + part;
        pCandidate = findLibraryTreeItemOneLevel(item, pCandidate, caseSensitivity);
        if (!pCandidate) {
          break;  // Qualified path broken, fall through to file lookup
        }
      }
      if (pCandidate) {
        return pCandidate;  // Qualified name resolved successfully
      }
    }
  }

  // 2. Fall back to file-based linear search — only pay the QFile::exists cost if needed
  if (QFile::exists(name)) {
    QStack<LibraryTreeItem*> stack;
    stack.push(pLibraryTreeItem);
    while (!stack.isEmpty()) {
      LibraryTreeItem *pCurrentLibraryTreeItem = stack.pop();
      if (pCurrentLibraryTreeItem->getNameStructure().compare(name, caseSensitivity) == 0) {
        return pCurrentLibraryTreeItem;
      }
      for (int i = pCurrentLibraryTreeItem->childrenSize(); --i >= 0;) {
        stack.push(pCurrentLibraryTreeItem->childAt(i));
      }
    }
  }

  return nullptr;
}

/*!
 * \brief LibraryTreeModel::findLibraryTreeItem
 * Finds the LibraryTreeItem based on the Regular Expression.
 * \param regExp
 * \param pLibraryTreeItem
 * \return
 */
LibraryTreeItem* LibraryTreeModel::findLibraryTreeItem(const QRegularExpression &regExp, LibraryTreeItem *pLibraryTreeItem) const
{
  if (!pLibraryTreeItem) {
    pLibraryTreeItem = mpRootLibraryTreeItem;
  }
  if (pLibraryTreeItem->getNameStructure().contains(regExp)) {
    return pLibraryTreeItem;
  }
  for (int i = pLibraryTreeItem->childrenSize(); --i >= 0; ) {
    if (LibraryTreeItem *item = findLibraryTreeItem(regExp, pLibraryTreeItem->childAt(i))) {
      return item;
    }
  }
  return 0;
}

/*!
 * \brief LibraryTreeModel::findLibraryTreeItemOneLevel
 * Finds the LibraryTreeItem based on the name and case sensitivity only in the children of pLibraryTreeItem
 * \param name
 * \param pLibraryTreeItem
 * \return
 */
LibraryTreeItem* LibraryTreeModel::findLibraryTreeItemOneLevel(const QString &name, LibraryTreeItem *pLibraryTreeItem, Qt::CaseSensitivity caseSensitivity) const
{
  if (!pLibraryTreeItem) {
    pLibraryTreeItem = mpRootLibraryTreeItem;
  }
  for (int i = pLibraryTreeItem->childrenSize(); --i >= 0; ) {
    if (pLibraryTreeItem->childAt(i)->getNameStructure().compare(name, caseSensitivity) == 0) {
      return pLibraryTreeItem->childAt(i);
    }
  }
  return 0;
}

/*!
 * \brief LibraryTreeModel::libraryTreeItemIndex
 * Finds the QModelIndex attached to LibraryTreeItem.
 * \param pLibraryTreeItem
 * \return
 */
QModelIndex LibraryTreeModel::libraryTreeItemIndex(const LibraryTreeItem *pLibraryTreeItem) const
{
  if (!pLibraryTreeItem || pLibraryTreeItem == mpRootLibraryTreeItem) {
    return QModelIndex();
  }

  return createIndex(pLibraryTreeItem->row(), 0, const_cast<LibraryTreeItem *>(pLibraryTreeItem));
}

/*!
 * \brief LibraryTreeModel::addModelicaLibraries
 * Loads the system and user defined Modelica Libraries.
 * Automatically loads the OpenModelica as system library.
 * \param libraries
 */
void LibraryTreeModel::addModelicaLibraries(const QVector<QPair<QString, QString> > libraries)
{
  mpLibraryWidget->setLoadingLibraries(true);
  // create a LibraryTreeItem for internal usage e.g., annotation auto complete.
  LibraryTreeItem *pLibraryTreeItem = createLibraryTreeItem(LibraryTreeItem::Text, "All", Helper::OMEditInternal, "", true, true, mpRootLibraryTreeItem);
  // reset name structure so nested OpenModelica gets correct name structure
  pLibraryTreeItem->setNameStructure("");
  /*! @note OpenModelica is needed for the auto completion to work.
   *  Create OpenModelica inside OMEditInternal.
   *  Do not remove/move the following code.
   */
  createLibraryTreeItem("OpenModelica", pLibraryTreeItem, true, true, true);
  // restore name structure
  pLibraryTreeItem->setNameStructure(Helper::OMEditInternal);
  // load Modelica System Libraries.
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
#if defined(__EMSCRIPTEN__)
  WasmSplash::setMessage(tr("Loading system libraries"));
#endif
  pOMCProxy->loadSystemLibraries(libraries);
  QStringList systemLibs = pOMCProxy->getClassNames();
  foreach (QString systemLib, systemLibs) {
    LibraryTreeItem *pLibraryTreeItem = findLibraryTreeItem(systemLib);
    if (!pLibraryTreeItem) {
#if !defined(__EMSCRIPTEN__)
      SplashScreen::instance()->showMessage(QString("%1 %2").arg(Helper::loading, systemLib), Qt::AlignRight, Qt::white);
#else
      WasmSplash::setMessage(QString("%1 %2").arg(Helper::loading, systemLib));
#endif
      createLibraryTreeItem(systemLib, mpRootLibraryTreeItem, true, true, true);
    }
  }
  // load Modelica User Libraries.
  pOMCProxy->loadUserLibraries();
  mpLibraryWidget->setLoadingLibraries(false);
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItem
 * Creates a LibraryTreeItem
 * \param name
 * \param pParentLibraryTreeItem
 * \param isSaved
 * \param isSystemLibrary
 * \param load
 * \param row
 */
LibraryTreeItem* LibraryTreeModel::createLibraryTreeItem(QString name, LibraryTreeItem *pParentLibraryTreeItem, bool isSaved,
                                                         bool isSystemLibrary, bool load, int row, bool loadingMOL)
{
  bool activateAccessAnnotations = false;
  QComboBox *pActivateAccessAnnotationsComboBox = OptionsDialog::instance()->getGeneralSettingsPage()->getActivateAccessAnnotationsComboBox();
  if (pActivateAccessAnnotationsComboBox->itemData(pActivateAccessAnnotationsComboBox->currentIndex()) == GeneralSettingsPage::Always
      || (loadingMOL && pActivateAccessAnnotationsComboBox->itemData(pActivateAccessAnnotationsComboBox->currentIndex()) == GeneralSettingsPage::Loading)) {
    activateAccessAnnotations = true;
  }

  if (row == -1) {
    row = pParentLibraryTreeItem->childrenSize();
  }
  QModelIndex index = libraryTreeItemIndex(pParentLibraryTreeItem);
  beginInsertRows(index, row, row);
  LibraryTreeItem *pLibraryTreeItem = createLibraryTreeItemImpl(name, pParentLibraryTreeItem, isSaved, isSystemLibrary, load, row, activateAccessAnnotations);
  endInsertRows();
  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItem
 * Creates a LibraryTreeItem and add it to the Library Browser.
 * \param type
 * \param name
 * \param nameStructure
 * \param path
 * \param isSaved
 * \param isInternal
 * \param pParentLibraryTreeItem
 * \param row
 * \return
 */
LibraryTreeItem* LibraryTreeModel::createLibraryTreeItem(LibraryTreeItem::LibraryType type, QString name, QString nameStructure, QString path,
                                                         bool isSaved, bool isInternal, LibraryTreeItem *pParentLibraryTreeItem, int row)
{
  if (row == -1) {
    row = pParentLibraryTreeItem->childrenSize();
  }
  QModelIndex index = libraryTreeItemIndex(pParentLibraryTreeItem);
  beginInsertRows(index, row, row);
  LibraryTreeItem *pLibraryTreeItem = createLibraryTreeItemImpl(type, name, nameStructure, path, isSaved, isInternal, pParentLibraryTreeItem, row);
  endInsertRows();
  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItem
 * Creates a OMS LibraryTreeItem and add it to the Library Browser.
 * \param name
 * \param nameStructure
 * \param path
 * \param isSaved
 * \param pParentLibraryTreeItem
 * \param pOMSElement
 * \param pOMSConnector
 * \param row
 * \return
 */
LibraryTreeItem* LibraryTreeModel::createLibraryTreeItem(QString name, QString nameStructure, QString path, bool isSaved, LibraryTreeItem *pParentLibraryTreeItem,
                                                         OMSModel::Element *pOMSElement, OMSModel::Connector *pOMSConnector, int row)
{
  if (row == -1) {
    row = pParentLibraryTreeItem->childrenSize();
  }
  QModelIndex index = libraryTreeItemIndex(pParentLibraryTreeItem);
  beginInsertRows(index, row, row);
  LibraryTreeItem *pLibraryTreeItem = createOMSLibraryTreeItemImpl(name, nameStructure, path, isSaved, pParentLibraryTreeItem,
                                                                   pOMSElement, pOMSConnector);
  pParentLibraryTreeItem->insertChild(row, pLibraryTreeItem);
  endInsertRows();
  // create library tree items
  createLibraryTreeItems(pLibraryTreeItem);
  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::createProjectLibraryTreeItems
 * Creates the LibraryTreeItems from the folder.
 * \param fileInfo
 * \param pParentLibraryTreeItem
 * \param row
 */
void LibraryTreeModel::createLibraryTreeItems(QFileInfo fileInfo, LibraryTreeItem *pParentLibraryTreeItem, int row)
{
  if (row == -1) {
    row = pParentLibraryTreeItem->childrenSize();
  }
  beginInsertRows(libraryTreeItemIndex(pParentLibraryTreeItem), row, row);
  createLibraryTreeItemsImpl(fileInfo, pParentLibraryTreeItem, row);
  endInsertRows();
}

/*!
 * \brief LibraryTreeModel::updateLibraryTreeItem
 * Triggers a view update for the LibraryTreeItem in the Library Browser.
 * \param pLibraryTreeItem
 */
void LibraryTreeModel::updateLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  QModelIndex index = libraryTreeItemIndex(pLibraryTreeItem);
  emit dataChanged(index, index);
}

/*!
 * \brief LibraryTreeModel::updateLibraryTreeItemClassText
 * Updates the class text of LibraryTreeItem
 * Uses OMCProxy::listFile() and OMCProxy::diffModelicaFileListings() to get the correct Modelica Text.
 * \param pLibraryTreeItem
 * \sa OMCProxy::listFile()
 * \sa OMCProxy::diffModelicaFileListings()
 */
void LibraryTreeModel::updateLibraryTreeItemClassText(LibraryTreeItem *pLibraryTreeItem)
{
  // set the library node not saved.
  pLibraryTreeItem->setIsSaved(false);
  updateLibraryTreeItem(pLibraryTreeItem);
  if (pLibraryTreeItem->isModelica()) {
    // update the containing parent LibraryTreeItem class text.
    LibraryTreeItem *pParentLibraryTreeItem = getContainingFileParentLibraryTreeItem(pLibraryTreeItem);
    // we also mark the containing parent class unsaved because it is very important for saving of single file packages.
    pParentLibraryTreeItem->setIsSaved(false);
    updateLibraryTreeItem(pParentLibraryTreeItem);
    OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
    QString before = pParentLibraryTreeItem->getClassText(this);
    QString after = pOMCProxy->listFile(pParentLibraryTreeItem->getNameStructure());
    QString contents = pOMCProxy->diffModelicaFileListings(before, after);
    pParentLibraryTreeItem->setClassText(contents);
    if (pParentLibraryTreeItem->getModelWidget()) {
      pParentLibraryTreeItem->getModelWidget()->setWindowTitle(QString(pParentLibraryTreeItem->getName()).append("*"));
    }
    // if we first updated the parent class then the child classes needs to be updated as well.
    if (pParentLibraryTreeItem != pLibraryTreeItem) {
      pOMCProxy->loadString(pParentLibraryTreeItem->getClassText(this), pParentLibraryTreeItem->getFileName(), Helper::utf8,
                            pParentLibraryTreeItem->isSaveFolderStructure(), false);
      updateChildLibraryTreeItemClassText(pParentLibraryTreeItem, contents, pParentLibraryTreeItem->getFileName());
      pParentLibraryTreeItem->updateClassInformation();
    }
  }
}

/*!
 * \brief LibraryTreeModel::updateChildLibraryTreeItemClassText
 * Updates the class text of child LibraryTreeItems
 * \param pLibraryTreeItem
 * \param contents
 * \param fileName
 */
void LibraryTreeModel::updateChildLibraryTreeItemClassText(LibraryTreeItem *pLibraryTreeItem, QString contents, QString fileName)
{
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
    LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->child(i);
    if (pChildLibraryTreeItem && pChildLibraryTreeItem->getFileName().compare(fileName) == 0) {
      pChildLibraryTreeItem->updateClassInformation();
      readLibraryTreeItemClassTextFromText(pChildLibraryTreeItem, contents);
      updateChildLibraryTreeItemClassText(pChildLibraryTreeItem, contents, fileName);
    }
  }
}

/*!
 * \brief LibraryTreeModel::updateChildClasses
 * Removes the child LibraryTreeItems of classes that omc no longer has and
 * creates the ones for new classes.
 * \param pLibraryTreeItem
 * \param isSaved the saved state of the new LibraryTreeItems
 */
void LibraryTreeModel::updateChildClasses(LibraryTreeItem *pLibraryTreeItem, bool isSaved)
{
  QStringList classNames = MainWindow::instance()->getOMCProxy()->getClassNames(pLibraryTreeItem->getNameStructure());
  // first remove the classes that are removed by the user
  int i = 0;
  while(i != pLibraryTreeItem->childrenSize()) {
    LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->child(i);
    if (!classNames.contains(pChildLibraryTreeItem->getName())) {
      removeLibraryTreeItem(pChildLibraryTreeItem, false);
      i = 0;  //Restart iteration if list has changed
    } else {
      i++;
    }
  }
  // update and create any new classes
  int index = 0;
  foreach (QString className, classNames) {
    QString classNameStructure = QString("%1.%2").arg(pLibraryTreeItem->getNameStructure()).arg(className);
    LibraryTreeItem *pChildLibraryTreeItem = findLibraryTreeItem(classNameStructure);
    // if the class already exists then we update it if needed.
    if (pChildLibraryTreeItem) {
      if (pChildLibraryTreeItem->isInPackageOneFile()) {
        // update the class information
        pChildLibraryTreeItem->updateClassInformation();
        if (pLibraryTreeItem->isExpanded()) {
          if (pChildLibraryTreeItem->getModelWidget()) {
            pChildLibraryTreeItem->getModelWidget()->reDrawModelWidget();
            readLibraryTreeItemClassText(pChildLibraryTreeItem);
          }
          updateChildClasses(pChildLibraryTreeItem, isSaved);
        }
      }
    } else if (!pChildLibraryTreeItem) {  // if the class doesn't exists then create one.
      createLibraryTreeItem(className, pLibraryTreeItem, isSaved, false, true, index);
    }
    index++;
  }
}

/*!
 * \brief LibraryTreeModel::loadClassText
 * Loads the class text in omc as it is, without formatting it again, and
 * updates the classes stored in the same file.
 * \param pLibraryTreeItem
 * \param classText the text in the format of LibraryTreeItem::getClassText().
 * \param isSaved true if the text is the contents of the file on disk.
 * \return false if omc could not load the text.
 */
bool LibraryTreeModel::loadClassText(LibraryTreeItem *pLibraryTreeItem, const QString &classText, bool isSaved)
{
  LibraryTreeItem *pFileLibraryTreeItem = getContainingFileParentLibraryTreeItem(pLibraryTreeItem);
  QString fileText = classText;
  if (pFileLibraryTreeItem != pLibraryTreeItem) {
    fileText = pLibraryTreeItem->getClassTextBefore() + StringHandler::trimmedEnd(classText) + "\n" + pLibraryTreeItem->getClassTextAfter();
  }
  if (!MainWindow::instance()->getOMCProxy()->loadString(fileText, pFileLibraryTreeItem->getFileName(), Helper::utf8,
                                                         pFileLibraryTreeItem->isSaveFolderStructure())) {
    return false;
  }
  pFileLibraryTreeItem->updateClassInformation();
  pFileLibraryTreeItem->setClassText(fileText);
  updateChildClasses(pLibraryTreeItem, isSaved);
  updateChildLibraryTreeItemClassText(pFileLibraryTreeItem, fileText, pFileLibraryTreeItem->getFileName());
  for (LibraryTreeItem *pItem : getLibraryTreeItemsInFile(pFileLibraryTreeItem)) {
    if (!isSaved && (pItem == pLibraryTreeItem || pItem == pFileLibraryTreeItem)) {
      pItem->setIsSaved(false);
      updateLibraryTreeItem(pItem);
    }
    if (pItem->getModelWidget()) {
      pItem->getModelWidget()->setWindowTitle(pItem->getName() + (pItem->isSaved() ? "" : "*"));
      pItem->getModelWidget()->reDrawModelWidget();
    }
  }
  emitModelStateChanged(pLibraryTreeItem->getNameStructure(), false);
  return true;
}

/*!
 * \brief LibraryTreeModel::readLibraryTreeItemClassText
 * Reads the LibraryTreeItem class text from file/OMC.
 * \param pLibraryTreeItem
 */
void LibraryTreeModel::readLibraryTreeItemClassText(LibraryTreeItem *pLibraryTreeItem)
{
  if (pLibraryTreeItem->isSSP()) {
    QString contents;
    if (OMSProxy::instance()->exportSnapshot(pLibraryTreeItem->getNameStructure(), contents)) {
      pLibraryTreeItem->setClassText(contents);
    }
  } else {
    if (!pLibraryTreeItem->isFilePathValid()) {
      // If class is nested in a class and nested class is saved in the same file as parent.
      if (pLibraryTreeItem->isInPackageOneFile()) {
        updateLibraryTreeItemClassText(pLibraryTreeItem);
      } else {
        if (pLibraryTreeItem->isModelica()) {
          pLibraryTreeItem->setClassText(MainWindow::instance()->getOMCProxy()->listFile(pLibraryTreeItem->getNameStructure()));
        }
      }
    } else {
      // If class is nested in a class and nested class is saved in the same file as parent.
      if (pLibraryTreeItem->isInPackageOneFile()) {
        LibraryTreeItem *pParentLibraryTreeItem = getContainingFileParentLibraryTreeItem(pLibraryTreeItem);
        if (pParentLibraryTreeItem) {
          readLibraryTreeItemClassTextFromText(pLibraryTreeItem, pParentLibraryTreeItem->getClassText(this));
        }
      } else {
        pLibraryTreeItem->setClassText(readLibraryTreeItemClassTextFromFile(pLibraryTreeItem));
      }
    }
  }
}

/*!
 * \brief LibraryTreeModel::getContainingFileParentLibraryTreeItem
 * Finds the top most LibraryTreeItem that has the same file as LibraryTreeItem. Used to find parent LibraryTreeItem for single file packages.
 * \param pLibraryTreeItem
 * \return
 */
LibraryTreeItem* LibraryTreeModel::getContainingFileParentLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  if (pLibraryTreeItem->isTopLevel()) {
    return pLibraryTreeItem;
  }
  if (pLibraryTreeItem->parent()->getFileName().compare(pLibraryTreeItem->getFileName()) == 0) {
    pLibraryTreeItem = getContainingFileParentLibraryTreeItem(pLibraryTreeItem->parent());
  }
  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::getLibraryTreeItemsInFile
 * Returns the LibraryTreeItem and its descendants that are stored in its file.
 * \param pLibraryTreeItem
 * \return
 */
QList<LibraryTreeItem*> LibraryTreeModel::getLibraryTreeItemsInFile(LibraryTreeItem *pLibraryTreeItem)
{
  QList<LibraryTreeItem*> items = {pLibraryTreeItem};
  for (int i = 0; i < items.size(); ++i) {
    LibraryTreeItem *pItem = items.at(i);
    for (int j = 0; j < pItem->childrenSize(); ++j) {
      LibraryTreeItem *pChildLibraryTreeItem = pItem->child(j);
      if (pChildLibraryTreeItem->getFileName().compare(pLibraryTreeItem->getFileName()) == 0) {
        items.append(pChildLibraryTreeItem);
      }
    }
  }
  return items;
}

/*!
 * \brief LibraryTreeModel::getTopLevelLibraryTreeItem
 * Returns the top level LibraryTreeItem.
 * \param pLibraryTreeItem
 * \return
 */
LibraryTreeItem *LibraryTreeModel::getTopLevelLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  if (pLibraryTreeItem->isTopLevel()) {
    return pLibraryTreeItem;
  }
  return getTopLevelLibraryTreeItem(pLibraryTreeItem->parent());
}

/*!
 * \brief LibraryTreeModel::loadLibraryTreeItemPixmap
 * Loads a pixmap for LibraryTreeItem
 * The pixmap is based on Modelica class icon representation
 * \param pLibraryTreeItem
 */
void LibraryTreeModel::loadLibraryTreeItemPixmap(LibraryTreeItem *pLibraryTreeItem)
{
  // Return if the class is OMSimulator connector.
  if (pLibraryTreeItem->isSSP() /*&& pLibraryTreeItem->getOMSConnector()*/) {
    return;
  }
  if (!pLibraryTreeItem->getModelWidget()) {
    showModelWidget(pLibraryTreeItem, false);
  }
  GraphicsView *pGraphicsView = pLibraryTreeItem->getModelWidget()->getIconGraphicsView();
  if (pGraphicsView && pGraphicsView->hasAnnotation()) {
    QRectF source = Utilities::adjustSceneRectangle(pGraphicsView->mMergedCoordinateSystem.getExtentRectangle(), 0.125);
    /* Ticket #5554
     * Create an equal size square for rendering the scene.
     * Don't stretch to fit a square.
     */
    if (source.width() != source.height()) {
      int widhtOrHeight = qMax(source.width(), source.height());
      source = QRectF(source.center().x() - (widhtOrHeight/2), source.center().y() - (widhtOrHeight/2), widhtOrHeight, widhtOrHeight);
    }
    // library icon pixmap
    QPixmap libraryPixmap(source.size().toSize());
    libraryPixmap.fill(QColor(Qt::transparent));
    QPainter libraryPainter(&libraryPixmap);
    libraryPainter.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
    libraryPainter.scale(1.0, -1.0);
    libraryPainter.translate(0, ((-source.top()) - source.bottom()));
    libraryPainter.setWindow(source.toRect());
    // render library pixmap
    pGraphicsView->setRenderingLibraryPixmap(true);
    pGraphicsView->scene()->render(&libraryPainter, source, source);
    libraryPainter.end();
    pLibraryTreeItem->setPixmap(libraryPixmap);
    // drag pixmap
    QPixmap dragPixmap(source.size().toSize());
    dragPixmap.fill(QColor(Qt::transparent));
    QPainter dragPainter(&dragPixmap);
    dragPainter.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
    dragPainter.scale(1.0, -1.0);
    dragPainter.translate(0, ((-source.top()) - source.bottom()));
    dragPainter.setWindow(source.toRect());
    // render drag pixmap
    pGraphicsView->scene()->render(&dragPainter, source, source);
    dragPainter.end();
    pLibraryTreeItem->setDragPixmap(dragPixmap.scaled(QSize(50, 50), Qt::KeepAspectRatio, Qt::SmoothTransformation));
    pGraphicsView->setRenderingLibraryPixmap(false);
  } else {
    pLibraryTreeItem->setPixmap(QPixmap());
    pLibraryTreeItem->setDragPixmap(pLibraryTreeItem->getLibraryTreeItemIcon().pixmap(QSize(50, 50)));
  }
}

/*!
 * \brief LibraryTreeModel::loadDependentLibraries
 * Since few libraries load dependent libraries automatically. So if the dependent library is not added then add it.
 * \param libraries
 */
void LibraryTreeModel::loadDependentLibraries(QStringList libraries)
{
  foreach (QString library, libraries) {
    LibraryTreeItem* pLoadedLibraryTreeItem = findLibraryTreeItem(library);
    if (!pLoadedLibraryTreeItem) {
      MainWindow::instance()->getStatusBar()->showMessage(QString("%1: %2").arg(Helper::loading).arg(library));
      createLibraryTreeItem(library, mpRootLibraryTreeItem, true, true, true);
      MainWindow::instance()->getStatusBar()->clearMessage();
    }
  }
}

/*!
 * \brief LibraryTreeModel::getLibraryTreeItemFromFile
 * Search the LibraryTreeItem using the file name and line number.
 * \param fileName
 * \param lineNumber
 * \return
 */
LibraryTreeItem* LibraryTreeModel::getLibraryTreeItemFromFile(QString fileName, int lineNumber)
{
  return getLibraryTreeItemFromFileHelper(mpRootLibraryTreeItem, fileName, lineNumber);
}

/*!
 * \brief LibraryTreeModel::showModelWidget
 * Shows the ModelWidget
 * \param pLibraryTreeItem
 * \param show
 */
void LibraryTreeModel::showModelWidget(LibraryTreeItem *pLibraryTreeItem, bool show)
{
  QApplication::setOverrideCursor(Qt::WaitCursor);
  if (show && pLibraryTreeItem->isModelica()
      && ((pLibraryTreeItem->mClassInformation.preferredView.compare("info") == 0) ||
          (pLibraryTreeItem->mClassInformation.preferredView.isEmpty() && pLibraryTreeItem->isDocumentationClass()) ||
          (pLibraryTreeItem->mClassInformation.preferredView.isEmpty() &&
           OptionsDialog::instance()->getGraphicalViewsPage()->getDefaultView().compare(Helper::documentationViewForSettings) == 0))) {
    bool state = MainWindow::instance()->getDocumentationDockWidget()->blockSignals(true);
    MainWindow::instance()->getDocumentationDockWidget()->show();
    MainWindow::instance()->getDocumentationDockWidget()->blockSignals(state);
  }
  // only switch to modeling perspective if show is true and we are not in a plotting or debugging perspective.
  if (show
      && !MainWindow::instance()->isDebuggingPerspectiveActive()) {
    MainWindow::instance()->switchToModelingPerspectiveSlot();
  }
  if (!pLibraryTreeItem->getModelWidget()) {
    ModelWidget *pModelWidget = new ModelWidget(pLibraryTreeItem, MainWindow::instance()->getModelWidgetContainer());
    pLibraryTreeItem->setModelWidget(pModelWidget);
  }
  /* Ticket #3797
   * Only show the class Name as window title instead of full path
   */
  pLibraryTreeItem->getModelWidget()->setWindowTitle(pLibraryTreeItem->getName() + (pLibraryTreeItem->isSaved() ? "" : "*"));
  if (show) {
    MainWindow::instance()->getModelWidgetContainer()->addModelWidget(pLibraryTreeItem->getModelWidget(), true);
  } else {
    pLibraryTreeItem->getModelWidget()->hide();
  }
  QApplication::restoreOverrideCursor();
}

/*!
 * \brief LibraryTreeModel::showHideProtectedClasses
 * Shows/hides the protected LibraryTreeItems by invalidating the view.
 * The LibraryTreeProxyModel shows/hides the LibraryTreeItems in LibraryTreeProxyModel::filterAcceptsRow() based on the settings value.
 */
void LibraryTreeModel::showHideProtectedClasses()
{
  /* invalidate the view so that the items show the updated values. */
  mpLibraryWidget->getLibraryTreeProxyModel()->invalidate();
}

/*!
 * \brief LibraryTreeModel::unloadClass
 * Unloads/deletes the Modelica class.
 * \param pLibraryTreeItem
 * \param askQuestion
 * \param doDeleteClass
 * \return
 */
bool LibraryTreeModel::unloadClass(LibraryTreeItem *pLibraryTreeItem, bool askQuestion, bool doDeleteClass)
{
  if (askQuestion) {
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::question));
    pMessageBox->setIcon(QMessageBox::Question);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    if (pLibraryTreeItem->isTopLevel()) {
      pMessageBox->setText(GUIMessages::getMessage(GUIMessages::UNLOAD_CLASS_MSG).arg(pLibraryTreeItem->getNameStructure()));
    } else {
      pMessageBox->setText(GUIMessages::getMessage(GUIMessages::DELETE_CLASS_MSG).arg(pLibraryTreeItem->getNameStructure()));
    }
    pMessageBox->setStandardButtons(QMessageBox::Yes | QMessageBox::No);
    pMessageBox->setDefaultButton(QMessageBox::Yes);
    int answer = pMessageBox->exec();
    switch (answer) {
      case QMessageBox::Yes:
        // Yes was clicked. Don't return.
        break;
      case QMessageBox::No:
        // No was clicked. Return
        return false;
      default:
        // should never be reached
        return false;
    }
  }
  /* Delete the class in OMC.
   * If deleteClass is successful remove the class from Library Browser and delete the corresponding ModelWidget.
   */
  if (!doDeleteClass || MainWindow::instance()->getOMCProxy()->deleteClass(pLibraryTreeItem->getNameStructure())) {
    removeLibraryTreeItem(pLibraryTreeItem, false);
    return true;
  } else {
    QMessageBox::critical(MainWindow::instance(), QString(Helper::applicationName).append(" - ").append(Helper::error),
                          GUIMessages::getMessage(GUIMessages::ERROR_OCCURRED).arg(MainWindow::instance()->getOMCProxy()->getResult())
                          .append(tr(" while deleting ") + pLibraryTreeItem->getNameStructure()), QMessageBox::Ok);
    return false;
  }
}

/*!
 * \brief LibraryTreeModel::reloadClass
 * Reloads the Modelica class.
 * \param pLibraryTreeItem
 * \param askQuestion
 * \return
 */
bool LibraryTreeModel::reloadClass(LibraryTreeItem *pLibraryTreeItem, bool askQuestion)
{
  if (askQuestion) {
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, Helper::question));
    pMessageBox->setIcon(QMessageBox::Question);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(GUIMessages::getMessage(GUIMessages::RELOAD_CLASS_MSG).arg(pLibraryTreeItem->getNameStructure()));
    pMessageBox->setStandardButtons(QMessageBox::Yes | QMessageBox::No);
    pMessageBox->setDefaultButton(QMessageBox::Yes);
    int answer = pMessageBox->exec();
    switch (answer) {
      case QMessageBox::Yes:
        // Yes was clicked. Don't return.
        break;
      case QMessageBox::No:
      default:
        // No was clicked. Return
        return false;
    }
  }

  QString nameStructure;
  QString filePath;
  int row;
  // get the active model
  QString activeModel, activeFile;
  ModelWidget *pCurrentModelWidget = MainWindow::instance()->getModelWidgetContainer()->getCurrentModelWidget();
  if (pCurrentModelWidget && pCurrentModelWidget->getLibraryTreeItem()) {
    activeModel = pCurrentModelWidget->getLibraryTreeItem()->getNameStructure();
    activeFile = pCurrentModelWidget->getLibraryTreeItem()->getFileName();
  }
  QStringList expandedLibraryTreeItemsList;
  QHash<QString, QPair<QStringList, QStringList> > openedModelWidgetsAndSelectedElements;
  // unload the class
  bool unloadSuccessful = false;
  /* We only allow reloading LibraryTreeItem of types Modelica and Text.
   * This function is only called when LibraryTreeItem is either Modelica or Text (only files that ends with .mo).
   */
  if (pLibraryTreeItem->isText()) {
    /* Find the top level LibraryTreeItem
     * call LibraryWidget::OpenModelicaFile with package.mo if its a directory else call openModelicaFile with the file name
     */
    LibraryTreeItem *pTopLevelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(pLibraryTreeItem);
    if (pTopLevelLibraryTreeItem) {
      // Save the expanded LibraryTreeItems list
      getExpandedLibraryTreeItemsList(pTopLevelLibraryTreeItem, &expandedLibraryTreeItemsList);
      // save the opened ModelWidgets that belong to this class and save the selected elements
      MainWindow::instance()->getModelWidgetContainer()->getOpenedModelWidgetsAndSelectedElementsOfClass(pTopLevelLibraryTreeItem, &openedModelWidgetsAndSelectedElements);
      nameStructure = pTopLevelLibraryTreeItem->getNameStructure();
      QFileInfo fileInfo(pTopLevelLibraryTreeItem->getNameStructure());
      if (fileInfo.isDir()) {
        filePath = pTopLevelLibraryTreeItem->getNameStructure() + "/package.mo";
      } else {
        filePath = pTopLevelLibraryTreeItem->getNameStructure();
      }
      row = pTopLevelLibraryTreeItem->row();
      unloadSuccessful = unloadTextFile(pTopLevelLibraryTreeItem, false);
    }
  } else { // pLibraryTreeItem->isModelica()
    // Save the expanded LibraryTreeItems list
    getExpandedLibraryTreeItemsList(pLibraryTreeItem, &expandedLibraryTreeItemsList);
    // save the opened ModelWidgets that belong to this class and save the selected elements
    MainWindow::instance()->getModelWidgetContainer()->getOpenedModelWidgetsAndSelectedElementsOfClass(pLibraryTreeItem, &openedModelWidgetsAndSelectedElements);
    nameStructure = pLibraryTreeItem->getNameStructure();
    filePath = pLibraryTreeItem->getFileName();
    row = pLibraryTreeItem->row();
    unloadSuccessful = unloadClass(pLibraryTreeItem, false, true);
  }

  if (unloadSuccessful) {
    // load the class again if unload was successful
    mpLibraryWidget->openModelicaFile(filePath, Helper::utf8, true, false, row);
    // find the newly created LibraryTreeItem
    LibraryTreeItem *pNewLibraryTreeItem = findLibraryTreeItemOneLevel(nameStructure);
    if (pNewLibraryTreeItem) {
      // Restore the expanded LibraryTreeItems list
      expandLibraryTreeItems(pNewLibraryTreeItem, expandedLibraryTreeItemsList);
      // Restore the closed ModelWidgets and select elements in them
      MainWindow::instance()->getModelWidgetContainer()->openModelWidgetsAndSelectElement(openedModelWidgetsAndSelectedElements);
    }
    // find the active model and show it
    LibraryTreeItem *pActiveLibraryTreeItem = findLibraryTreeItem(activeModel);
    // a class with syntax errors is reloaded as a text file and the other way round
    if (!pActiveLibraryTreeItem && !activeFile.isEmpty()) {
      pActiveLibraryTreeItem = getLibraryTreeItemFromFile(activeFile, 0);
    }
    if (pActiveLibraryTreeItem) {
      showModelWidget(pActiveLibraryTreeItem);
      // clear the Library Browser selection and select the active model
      mpLibraryWidget->getLibraryTreeView()->clearSelection();
      QModelIndex modelIndex = libraryTreeItemIndex(pActiveLibraryTreeItem);
      QModelIndex proxyIndex = mpLibraryWidget->getLibraryTreeProxyModel()->mapFromSource(modelIndex);
      mpLibraryWidget->getLibraryTreeView()->selectionModel()->select(proxyIndex, QItemSelectionModel::Select);
    }
  }
  return true;
}

/*!
 * \brief LibraryTreeModel::unloadTextFile
 * Unloads/deletes the Text class.
 * \param pLibraryTreeItem
 * \param askQuestion
 * \return
 */
bool LibraryTreeModel::unloadTextFile(LibraryTreeItem *pLibraryTreeItem, bool askQuestion)
{
  if (askQuestion) {
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::question));
    pMessageBox->setIcon(QMessageBox::Question);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(GUIMessages::getMessage(GUIMessages::UNLOAD_TEXT_FILE_MSG).arg(pLibraryTreeItem->getNameStructure()));
    pMessageBox->setStandardButtons(QMessageBox::Yes | QMessageBox::No);
    pMessageBox->setDefaultButton(QMessageBox::Yes);
    int answer = pMessageBox->exec();
    switch (answer) {
      case QMessageBox::Yes:
        // Yes was clicked. Don't return.
        break;
      case QMessageBox::No:
        // No was clicked. Return
        return false;
      default:
        // should never be reached
        return false;
    }
  }
  removeLibraryTreeItem(pLibraryTreeItem, false);
  return true;
}

/*!
 * \brief LibraryTreeModel::unloadOMSModel
 * Unloads/deletes the OMSimulator model.
 * \param pLibraryTreeItem
 * \param doDelete
 * \param askQuestion
 * \return
 */
bool LibraryTreeModel::unloadOMSModel(LibraryTreeItem *pLibraryTreeItem, bool doDelete, bool askQuestion)
{
  if (askQuestion) {
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::question));
    pMessageBox->setIcon(QMessageBox::Question);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(GUIMessages::getMessage(GUIMessages::UNLOAD_TEXT_FILE_MSG).arg(pLibraryTreeItem->getNameStructure()));
    pMessageBox->setStandardButtons(QMessageBox::Yes | QMessageBox::No);
    pMessageBox->setDefaultButton(QMessageBox::Yes);
    int answer = pMessageBox->exec();
    switch (answer) {
      case QMessageBox::Yes:
        // Yes was clicked. Don't return.
        break;
      case QMessageBox::No:
        // No was clicked. Return
        return false;
      default:
        // should never be reached
        return false;
    }
  }
  // unload OMSimulator model
  if (!doDelete || OMSProxy::instance()->omsDelete(pLibraryTreeItem->getNameStructure())) {
    removeLibraryTreeItem(pLibraryTreeItem, false);
    return true;
  } else {
    return false;
  }
}

/*!
 * \brief LibraryTreeModel::getExpandedLibraryTreeItemsList
 * Creates a list of LibraryTreeItems that are expanded in passed LibraryTreeItem.
 * \param pLibraryTreeItem
 * \param pExpandedLibraryTreeItemsList
 */
void LibraryTreeModel::getExpandedLibraryTreeItemsList(LibraryTreeItem *pLibraryTreeItem, QStringList *pExpandedLibraryTreeItemsList)
{
  QModelIndex modelIndex = libraryTreeItemIndex(pLibraryTreeItem);
  QModelIndex proxyIndex = mpLibraryWidget->getLibraryTreeProxyModel()->mapFromSource(modelIndex);
  if (mpLibraryWidget->getLibraryTreeView()->isExpanded(proxyIndex)) {
    pExpandedLibraryTreeItemsList->append(pLibraryTreeItem->getNameStructure());
  }
  // check recursively nested items
  for (int i = pLibraryTreeItem->childrenSize(); --i >= 0; ) {
    getExpandedLibraryTreeItemsList(pLibraryTreeItem->childAt(i), pExpandedLibraryTreeItemsList);
  }
}

/*!
 * \brief LibraryTreeModel::expandLibraryTreeItems
 * Expands the LibraryTreeItems of passed LibraryTreeItem based on the list.
 * \param pLibraryTreeItem
 * \param expandedLibraryTreeItemsList
 */
void LibraryTreeModel::expandLibraryTreeItems(LibraryTreeItem *pLibraryTreeItem, QStringList expandedLibraryTreeItemsList)
{
  if (expandedLibraryTreeItemsList.contains(pLibraryTreeItem->getNameStructure())) {
    expandedLibraryTreeItemsList.removeOne(pLibraryTreeItem->getNameStructure());
    QModelIndex modelIndex = libraryTreeItemIndex(pLibraryTreeItem);
    QModelIndex proxyIndex = mpLibraryWidget->getLibraryTreeProxyModel()->mapFromSource(modelIndex);
    mpLibraryWidget->getLibraryTreeView()->setExpanded(proxyIndex, true);
  }
  // check recursively nested items
  for (int i = pLibraryTreeItem->childrenSize(); --i >= 0; ) {
    expandLibraryTreeItems(pLibraryTreeItem->childAt(i), expandedLibraryTreeItemsList);
  }
}

/*!
 * \brief updateNameStructure
 * Updates the name structure of the children after a new name of pLibraryTreeItem.
 */
static void updateNameStructure(LibraryTreeItem *pLibraryTreeItem)
{
  for (int i = pLibraryTreeItem->childrenSize(); --i >= 0; ) {
    LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->childAt(i);
    pChildLibraryTreeItem->setNameStructure(pLibraryTreeItem->getNameStructure() + "." + pChildLibraryTreeItem->getName());
    updateNameStructure(pChildLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeModel::renameOMSimulatorModel
 * Gives the LibraryTreeItems of the model the name that the model has in OMSimulator.
 * \param pModelLibraryTreeItem
 * \param newName
 */
void LibraryTreeModel::renameOMSimulatorModel(LibraryTreeItem *pModelLibraryTreeItem, const QString &newName)
{
  pModelLibraryTreeItem->setName(newName);
  pModelLibraryTreeItem->setNameStructure(newName);
  updateNameStructure(pModelLibraryTreeItem);
  if (pModelLibraryTreeItem->getModelWidget()) {
    pModelLibraryTreeItem->getModelWidget()->setWindowTitle(QString(newName).append(pModelLibraryTreeItem->isSaved() ? "" : "*"));
  }
}

/*!
 * \brief LibraryTreeModel::reLoadOMSimulatorModel
 * Reloads the OMSimulator model LibraryTreeItems and ModelWidgets
 * \param modelName
 * \param editedCref
 * \param snapShot
 */
void LibraryTreeModel::reLoadOMSimulatorModel(const QString &modelName, const QString &editedCref, const QString &snapShot, const QString &oldEditedCref, const QString &newEditedCref)
{
  // Get the top level LibraryTreeItem and its ModelWidget
  LibraryTreeItem *pModelLibraryTreeItem = findLibraryTreeItemOneLevel(modelName);
  assert(pModelLibraryTreeItem);
  if (!pModelLibraryTreeItem->getModelWidget()) {
    showModelWidget(pModelLibraryTreeItem, false);
  }
  ModelWidget *pModelModelWidget = pModelLibraryTreeItem->getModelWidget();
  pModelLibraryTreeItem->setModelWidget(0);
  const QString filePath = pModelLibraryTreeItem->getFileName();
  // Get the edited LibraryTreeItem and its ModelWidget
  LibraryTreeItem *pEditedLibraryTreeItem = findLibraryTreeItem(oldEditedCref.isEmpty() ? editedCref : oldEditedCref);
  ModelWidget *pEditedModelWidget = 0;
  if (pEditedLibraryTreeItem) {
    if (!pEditedLibraryTreeItem->getModelWidget()) {
      showModelWidget(pEditedLibraryTreeItem, false);
    }
    pEditedModelWidget = pEditedLibraryTreeItem->getModelWidget();
  }
  // if the top level model and edited model are not the same
  bool sameModelAndEditedCref = modelName.compare(oldEditedCref.isEmpty() ? editedCref : oldEditedCref) == 0;
  if (!sameModelAndEditedCref && pEditedLibraryTreeItem) {
    pEditedLibraryTreeItem->setModelWidget(0);
  }
  // unload the LibraryTreeItems and close the ModelWidgets
  unloadOMSModel(pModelLibraryTreeItem, false, false);
  // create a new tree hirerchy of the model and redraw it on the same ModelWidget
  LibraryTreeItem *pNewModelLibraryTreeItem = createLibraryTreeItem(modelName, modelName, filePath, false, mpRootLibraryTreeItem);
  pNewModelLibraryTreeItem->setModelWidget(pModelModelWidget);
  pModelModelWidget->setLibraryTreeItem(pNewModelLibraryTreeItem);
  // Pre-assign the edited ModelWidget to the new LibraryTreeItem before reDrawModelWidget.
  // drawOMSModelDiagramElements checks getModelWidget() before creating a new one; pre-assigning
  // prevents an unassigned duplicate ModelWidget that would later crash when its old LibraryTreeItem is freed.
  LibraryTreeItem *pNewEditedLibraryTreeItem = 0;
  if (!sameModelAndEditedCref) {
    pNewEditedLibraryTreeItem = findLibraryTreeItem(newEditedCref.isEmpty() ? editedCref : newEditedCref);
    if (pNewEditedLibraryTreeItem && pEditedModelWidget) {
      // Found: wire the existing widget to the new LibraryTreeItem so reDrawModelWidget won't create a duplicate.
      pNewEditedLibraryTreeItem->setModelWidget(pEditedModelWidget);
      pEditedModelWidget->setLibraryTreeItem(pNewEditedLibraryTreeItem);
    } else if (pEditedModelWidget) {
      // Not found: the element was renamed or removed. Clear the dangling mpLibraryTreeItem pointer
      // and close the widget now to prevent it from crashing when the old LTI is freed by deleteLater.
      pEditedModelWidget->setLibraryTreeItem(0);
      QMdiSubWindow *pMdiSubWindow = MainWindow::instance()->getModelWidgetContainer()->getMdiSubWindow(pEditedModelWidget);
      if (pMdiSubWindow) {
        pMdiSubWindow->close();
        pMdiSubWindow->deleteLater();
      }
      pEditedModelWidget->deleteLater();
      pEditedModelWidget = 0;
    }
  }
  pModelModelWidget->reDrawModelWidget();
  pNewModelLibraryTreeItem->setClassText(snapShot);
  // Finish setting up the edited ModelWidget: update title, redraw content, export snapshot.
  if (!sameModelAndEditedCref && pNewEditedLibraryTreeItem && pEditedModelWidget) {
    pEditedModelWidget->setWindowTitle(QString("%1*").arg(pNewEditedLibraryTreeItem->getName()));
    pEditedModelWidget->reDrawModelWidget();
    QString contents;
    if (OMSProxy::instance()->exportSnapshot(pNewEditedLibraryTreeItem->getNameStructure(), contents)) {
      pNewEditedLibraryTreeItem->setClassText(contents);
    }
  }
}

/*!
 * \brief LibraryTreeModel::unloadLibraryTreeItem
 * Removes the LibraryTreeItem and deletes the Modelica class if doDeleteClass argument is true.
 * \param pLibraryTreeItem
 * \param doDeleteClass
 * \return
 */
bool LibraryTreeModel::unloadLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool doDeleteClass)
{
  /* Delete the class in OMC.
   * If deleteClass is successful remove the class from Library Browser.
   */
  if (!doDeleteClass || MainWindow::instance()->getOMCProxy()->deleteClass(pLibraryTreeItem->getNameStructure())) {
    removeLibraryTreeItem(pLibraryTreeItem, false);
    return true;
  } else {
    QMessageBox::critical(MainWindow::instance(), QString(Helper::applicationName).append(" - ").append(Helper::error),
                          GUIMessages::getMessage(GUIMessages::ERROR_OCCURRED).arg(MainWindow::instance()->getOMCProxy()->getResult())
                          .append(tr(" while deleting ") + pLibraryTreeItem->getNameStructure()), QMessageBox::Ok);
    return false;
  }
}

/*!
 * \brief LibraryTreeModel::removeLibraryTreeItem
 * Removes the LibraryTreeItem.
 * \param pLibraryTreeItem
 * \param deleteFile
 */
void LibraryTreeModel::removeLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool deleteFile)
{
  unloadClassChildren(pLibraryTreeItem, deleteFile);
  if (pLibraryTreeItem->isModelica()) {
    if (!pLibraryTreeItem->isTopLevel()) {
      LibraryTreeItem *pContainingFileParentLibraryTreeItem = getContainingFileParentLibraryTreeItem(pLibraryTreeItem);
      // if we unload in a package saved in one file structure then we should update its containing file item text.
      if (pContainingFileParentLibraryTreeItem != pLibraryTreeItem) {
        updateLibraryTreeItemClassText(pLibraryTreeItem);
      } else {
        // if we unload in a package saved in folder strucutre then we should mark its parent unsaved.
        pLibraryTreeItem->parent()->setIsSaved(false);
        updateLibraryTreeItem(pLibraryTreeItem->parent());
      }
    }
    // set --loadMissingLibraries to false to avoid automatically loading the library again.
    MainWindow::instance()->getOMCProxy()->setCommandLineOptions("--loadMissingLibraries=false");
    emit modelStateChanged(pLibraryTreeItem->getNameStructure(), true);
    // reset the --loadMissingLibraries to true.
    MainWindow::instance()->getOMCProxy()->setCommandLineOptions("--loadMissingLibraries=true");
  }
  // Now remove the LibraryTreeItem itself from its parent
  unloadClassHelper(pLibraryTreeItem, deleteFile);
  LibraryTreeItem *pParentLibraryTreeItem = pLibraryTreeItem->parent();
  if (pParentLibraryTreeItem) {
    int row = pLibraryTreeItem->row();
    beginRemoveRows(libraryTreeItemIndex(pParentLibraryTreeItem), row, row);
    pParentLibraryTreeItem->removeChild(pLibraryTreeItem);
    endRemoveRows();
  }
  /* Update the model switcher toolbar button. */
  MainWindow::instance()->updateModelSwitcherMenu(0);
  mpLibraryWidget->refreshLibraryFileWatcher();
}

/*!
 * \brief LibraryTreeModel::deleteTextFile
 * Deletes the Text LibraryTreeItem.
 * \param pLibraryTreeItem
 * \param askQuestion
 * \return
 */
bool LibraryTreeModel::deleteTextFile(LibraryTreeItem *pLibraryTreeItem, bool askQuestion)
{
  if (askQuestion) {
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, Helper::question));
    pMessageBox->setIcon(QMessageBox::Question);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(GUIMessages::getMessage(GUIMessages::DELETE_TEXT_FILE_MSG).arg(pLibraryTreeItem->getNameStructure()));
    pMessageBox->setStandardButtons(QMessageBox::Yes | QMessageBox::No);
    pMessageBox->setDefaultButton(QMessageBox::Yes);
    int answer = pMessageBox->exec();
    switch (answer) {
      case QMessageBox::Yes:
        // Yes was clicked. Don't return.
        break;
      case QMessageBox::No:
        // No was clicked. Return
        return false;
      default:
        // should never be reached
        return false;
    }
  }
  removeLibraryTreeItem(pLibraryTreeItem, true);
  return true;
}

/*!
 * \brief LibraryTreeModel::moveClassUpDown
 * Moves the class one level up/down.
 * \param pLibraryTreeItem
 * \param up
 */
void LibraryTreeModel::moveClassUpDown(LibraryTreeItem *pLibraryTreeItem, bool up)
{
  LibraryTreeItem *pParentLibraryTreeItem = pLibraryTreeItem->parent();
  QModelIndex parentIndex = libraryTreeItemIndex(pParentLibraryTreeItem);
  int row = pLibraryTreeItem->row();
  bool update = false;
  if (up && row > 0) {
    if (MainWindow::instance()->getOMCProxy()->moveClass(pLibraryTreeItem->getNameStructure(), -1)) {
      if (beginMoveRows(parentIndex, row, row, parentIndex, row - 1)) {
        pParentLibraryTreeItem->moveChild(row, row - 1);
        endMoveRows();
        update = true;
      }
    }
  } else if (!up && row < pParentLibraryTreeItem->childrenSize() - 1) {
    if (MainWindow::instance()->getOMCProxy()->moveClass(pLibraryTreeItem->getNameStructure(), 1)) {
      if (beginMoveRows(parentIndex, row, row, parentIndex, row + 2)) {
        pParentLibraryTreeItem->moveChild(row, row + 1);
        endMoveRows();
        update = true;
      }
    }
  }
  if (update) {
    LibraryTreeItem *pContainingFileParentLibraryTreeItem = getContainingFileParentLibraryTreeItem(pLibraryTreeItem);
    // if we order in a package saved in one file strucutre then we should update its containing file item text.
    if (pContainingFileParentLibraryTreeItem != pLibraryTreeItem) {
      if (pLibraryTreeItem->getModelWidget()) {
        pLibraryTreeItem->getModelWidget()->updateModelText();
      } else {
        updateLibraryTreeItemClassText(pLibraryTreeItem);
      }
    } else {
      // if we order in a package saved in folder structure then we should mark its parent unsaved so new package.order can be saved.
      pParentLibraryTreeItem->setIsSaved(false);
      updateLibraryTreeItem(pParentLibraryTreeItem);
      if (pParentLibraryTreeItem->getModelWidget()) {
        pParentLibraryTreeItem->getModelWidget()->setWindowTitle(QString(pParentLibraryTreeItem->getName()).append("*"));
      }
    }
  }
}

/*!
 * \brief LibraryTreeModel::moveClassTopBottom
 * Moves the class to top or to bottom.
 * \param pLibraryTreeItem
 * \param top
 */
void LibraryTreeModel::moveClassTopBottom(LibraryTreeItem *pLibraryTreeItem, bool top)
{
  LibraryTreeItem *pParentLibraryTreeItem = pLibraryTreeItem->parent();
  QModelIndex parentIndex = libraryTreeItemIndex(pParentLibraryTreeItem);
  int row = pLibraryTreeItem->row();
  bool update = false;
  if (top && row > 0) {
    if (MainWindow::instance()->getOMCProxy()->moveClassToTop(pLibraryTreeItem->getNameStructure())) {
      if (beginMoveRows(parentIndex, row, row, parentIndex, 0)) {
        pParentLibraryTreeItem->moveChild(row, 0);
        endMoveRows();
        update = true;
      }
    }
  } else if (!top && row < pParentLibraryTreeItem->childrenSize() - 1) {
    if (MainWindow::instance()->getOMCProxy()->moveClassToBottom(pLibraryTreeItem->getNameStructure())) {
      if (beginMoveRows(parentIndex, row, row, parentIndex, pParentLibraryTreeItem->childrenSize())) {
        pParentLibraryTreeItem->moveChild(row, pParentLibraryTreeItem->childrenSize() - 1);
        endMoveRows();
        update = true;
      }
    }
  }
  if (update) {
    LibraryTreeItem *pContainingFileParentLibraryTreeItem = getContainingFileParentLibraryTreeItem(pLibraryTreeItem);
    // if we order in a package saved in one file strucutre then we should update its containing file item text.
    if (pContainingFileParentLibraryTreeItem != pLibraryTreeItem) {
      if (pLibraryTreeItem->getModelWidget()) {
        pLibraryTreeItem->getModelWidget()->updateModelText();
      } else {
        updateLibraryTreeItemClassText(pLibraryTreeItem);
      }
    } else {
      // if we order in a package saved in folder strucutre then we should mark its parent unsaved so new package.order can be saved.
      pParentLibraryTreeItem->setIsSaved(false);
      updateLibraryTreeItem(pParentLibraryTreeItem);
      if (pParentLibraryTreeItem->getModelWidget()) {
        pParentLibraryTreeItem->getModelWidget()->setWindowTitle(QString(pParentLibraryTreeItem->getName()).append("*"));
      }
    }
  }
}

/*!
 * \brief LibraryTreeModel::updateBindings
 * Updates the bindings.
 * \param pLibraryTreeItem
 */
void LibraryTreeModel::updateBindings(LibraryTreeItem *pLibraryTreeItem)
{
  if (MainWindow::instance()->getOMCProxy()->inferBindings(pLibraryTreeItem->getNameStructure())) {
    if (pLibraryTreeItem->getModelWidget()) {
      pLibraryTreeItem->getModelWidget()->updateModelText();
    } else {
      updateLibraryTreeItemClassText(pLibraryTreeItem);
    }
  }
}

/*!
 * \brief LibraryTreeModel::generateVerificationScenarios
 * \param pLibraryTreeItem
 */
void LibraryTreeModel::generateVerificationScenarios(LibraryTreeItem *pLibraryTreeItem)
{
  if (MainWindow::instance()->getOMCProxy()->generateVerificationScenarios(pLibraryTreeItem->getNameStructure())) {
    if (pLibraryTreeItem->getModelWidget()) {
      pLibraryTreeItem->getModelWidget()->updateModelText();
    } else {
      updateLibraryTreeItemClassText(pLibraryTreeItem);
    }
    /* generateVerificationScenarios deletes everything from the class and creates new scenario classes.
     * Remove the LibraryTreeItems
     * Load the newly created scenrario classes.
     */
    unloadClassChildren(pLibraryTreeItem, false);
    const int n = pLibraryTreeItem->childrenSize();
    if (n > 0) {
      beginRemoveRows(libraryTreeItemIndex(pLibraryTreeItem), 0, n - 1);
      pLibraryTreeItem->removeChildren();
      endRemoveRows();
    }
    createLibraryTreeItems(pLibraryTreeItem);
    updateLibraryTreeItem(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeModel::getUniqueTopLevelItemName
 * Finds the unique name for a new top level LibraryTreeItem based on the suggested name.
 * \param name
 * \param number
 * \return
 */
QString LibraryTreeModel::getUniqueTopLevelItemName(QString name, int number)
{
  QString newItemName = QString(name).append(QString::number(number));
  for (int i = 0; i < mpRootLibraryTreeItem->childrenSize(); ++i) {
    LibraryTreeItem *pLibraryTreeItem = mpRootLibraryTreeItem->child(i);
    if (pLibraryTreeItem->getNameStructure().compare(newItemName, Qt::CaseSensitive) == 0) {
      newItemName = getUniqueTopLevelItemName(name, ++number);
      break;
    }
  }
  return newItemName;
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItemFromOMSModelElement
 * Creates a LibraryTreeItem from an OMSModel::Element and attaches it to the given parent item.
 * The created item inherits the parent file information and saved state.
 * \param pElement - The OMS model element used to create the tree item.
 * \param pParent - The parent LibraryTreeItem under which the new item will be added.
 * \return A pointer to the created LibraryTreeItem, or nullptr if the input is invalid.
 */
LibraryTreeItem* LibraryTreeModel::createLibraryTreeItemFromOMSModelElement(OMSModel::Element *pElement, LibraryTreeItem *pParent)
{
  if (!pElement || !pParent) {
    return 0;
  }

  QString name = pElement->getName();
  if (name.isEmpty()) {
    return 0;
  }

  LibraryTreeItem *pLibraryTreeItem =
    createLibraryTreeItem(
      name,
      QString("%1.%2").arg(pParent->getNameStructure()).arg(name),
      pParent->getFileName(),
      pParent->isSaved(),
      pParent,
      pElement,
      0,
      -1);

  //pLibraryTreeItem->setOMSModelElement(pElement);

  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItemFromOMSModelConnector
 * Creates a LibraryTreeItem from an OMSModel::Connector and attaches it to the given parent item.
 * The created item inherits the parent file information and saved state.
 * \param pConnector - The OMS model connector used to create the tree item.
 * \param pParent - The parent LibraryTreeItem under which the connector item will be added.
 * \return A pointer to the created LibraryTreeItem, or nullptr if the input is invalid.
 */
LibraryTreeItem* LibraryTreeModel::createLibraryTreeItemFromOMSModelConnector(OMSModel::Connector *pConnector, LibraryTreeItem *pParent)
{
  if (!pConnector || !pParent) {
    return 0;
  }

  QString name = pConnector->getName();
  if (name.isEmpty()) {
    return 0;
  }

  LibraryTreeItem *pLibraryTreeItem =
    createLibraryTreeItem(
      name,
      QString("%1.%2").arg(pParent->getNameStructure()).arg(name),
      pParent->getFileName(),
      pParent->isSaved(),
      pParent,
      0,
      pConnector,
      -1);

  //pLibraryTreeItem->setOMSModelConnector(pConnector);

  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItemsFromOMSModel
 * Recursively creates LibraryTreeItems for OMS model elements and their connectors.
 * For each OMSModel::Element, a corresponding LibraryTreeItem is created under the
 * specified parent item. All connectors of the element are also added as child items,
 * and the function is recursively called for nested elements.
 * \param elements - A vector containing OMS model elements to be added to the tree.
 * \param pParent - The parent LibraryTreeItem under which the items will be created.
 */
void LibraryTreeModel::createLibraryTreeItemsFromOMSModel(const QVector<OMSModel::Element*> &elements, LibraryTreeItem *pParent)
{
  for (OMSModel::Element *pElement : elements) {
    LibraryTreeItem *pElementLibraryTreeItem = createLibraryTreeItemFromOMSModelElement(pElement, pParent);

    if (!pElementLibraryTreeItem) {
      continue;
    }

    for (OMSModel::Connector *pConnector : pElement->getConnectors()) {
      createLibraryTreeItemFromOMSModelConnector(pConnector, pElementLibraryTreeItem);
    }

    createLibraryTreeItemsFromOMSModel(pElement->getElements(), pElementLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItems
 * Creates all the nested Library items.
 * \param pLibraryTreeItem
 */
void LibraryTreeModel::createLibraryTreeItems(LibraryTreeItem *pLibraryTreeItem)
{
  if (pLibraryTreeItem->isModelica()) {
    OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
    QStringList libs = pOMCProxy->getClassNames(pLibraryTreeItem->getNameStructure(), true, true);
    if (!libs.isEmpty()) {
      libs.removeFirst();
    }
    /* $Code is a special OpenModelica keyword. No API command will work if we use it. */
    libs.removeIf([](const QString &lib) {return lib.contains("$Code");});
    // fetch for all items at once: on the web, one round-trip instead of one per item
    const QList<OMCInterface::getClassInformation_res> classInformations = pOMCProxy->getClassInformation(libs);
    QStringList packageFiles;
    for (const OMCInterface::getClassInformation_res &classInformation : classInformations) {
      if (isPackageFile(classInformation.fileName)) {
        packageFiles.append(classInformation.fileName);
      }
    }
    const QSet<QString> existingFiles = Utilities::existingFilePaths(packageFiles);
    LibraryTreeItem *pParentLibraryTreeItem = 0;
    for (int i = 0; i < libs.size(); ++i) {
#if defined(__EMSCRIPTEN__)
      // Drive the startup-splash progress bar; setProgress throttles the repaint.
      WasmSplash::setProgress(i + 1, libs.size());
#endif
      const QString &lib = libs.at(i);
      QString name = StringHandler::getLastWordAfterDot(lib);
      QString parentName = StringHandler::removeLastWordAfterDot(lib);
      if (!(pParentLibraryTreeItem && pParentLibraryTreeItem->getNameStructure().compare(parentName) == 0)) {
        pParentLibraryTreeItem = findLibraryTreeItem(parentName, pLibraryTreeItem);
      }
      if (pParentLibraryTreeItem) {
        createLibraryTreeItemImpl(name, pParentLibraryTreeItem, pParentLibraryTreeItem->isSaved(), false, false, -1, pParentLibraryTreeItem->isAccessAnnotationsEnabled(),
                                  &classInformations.at(i), &existingFiles);
      }
    }
  } else if (pLibraryTreeItem->isSSP()) {
    if (pLibraryTreeItem->isTopLevel()) {
      QJsonArray pElementsJson;
      if (OMSProxy::instance()->getElementsJson(pLibraryTreeItem->getNameStructure(), pElementsJson)) {
        OMSModel::Model *pOMSModel = new OMSModel::Model(pElementsJson);
        pOMSModel->deserialize();
        //pOMSModel->debugPrint();
        pLibraryTreeItem->setOMSModel(pOMSModel);
        createLibraryTreeItemsFromOMSModel(pOMSModel->getRootElements(), pLibraryTreeItem);
      }
    }
  } else {
    qDebug() << "Unable to create LibraryTreeItems, unknown library type.";
  }
}

/*!
 * \brief LibraryTreeModel::getLibraryTreeItemFromFileHelper
 * Helper function for LibraryTreeModel::getLibraryTreeItemFromFile()
 * \param pLibraryTreeItem
 * \param fileName
 * \param lineNumber - 0 for any line.
 * \return
 */
LibraryTreeItem* LibraryTreeModel::getLibraryTreeItemFromFileHelper(LibraryTreeItem *pLibraryTreeItem, QString fileName, int lineNumber)
{
  LibraryTreeItem *pFoundLibraryTreeItem = 0;
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
    LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->child(i);
    if ((pChildLibraryTreeItem->getFileName().compare(fileName) == 0)
        && (lineNumber == 0 || pChildLibraryTreeItem->inRange(lineNumber))) {
      return pChildLibraryTreeItem;
    }
  }
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
    pFoundLibraryTreeItem = getLibraryTreeItemFromFileHelper(pLibraryTreeItem->child(i), fileName, lineNumber);
    if (pFoundLibraryTreeItem) {
      return pFoundLibraryTreeItem;
    }
  }
  return 0;
}

/*!
 * \brief LibraryTreeModel::readLibraryTreeItemClassTextFromText
 * Reads the contents of the Modelica class nested in another class.
 * \param pLibraryTreeItem
 * \param contents
 */
void LibraryTreeModel::readLibraryTreeItemClassTextFromText(LibraryTreeItem *pLibraryTreeItem, QString contents)
{
  QString before, text, after;
  QTextStream textStream(&contents);
  int lineNumber = 1;
  while (!textStream.atEnd()) {
    QString currentLine = textStream.readLine();
    if (lineNumber < pLibraryTreeItem->mClassInformation.lineNumberStart) {
      before += currentLine + "\n";
    } else if (lineNumber > pLibraryTreeItem->mClassInformation.lineNumberEnd) {
      after += currentLine + "\n";
    } else if (pLibraryTreeItem->inRange(lineNumber)) {
      /* Ticket #4233
       * We could have code like this,
       *
       * package P
       *   package Q
       *       model M1
       *      end M1;
       *
       *      model M2
       *      end M2; end Q;
       *   end P;
       *
       * So we need to consider column start and end.
       */
      if (lineNumber == pLibraryTreeItem->mClassInformation.lineNumberStart) {
        QString leftStr = currentLine.left(pLibraryTreeItem->mClassInformation.columnNumberStart - 1);
        int nonSpaceIndex = TabSettings::firstNonSpace(leftStr);
        /* If there is no other text on the first line of class then take the whole line.
         */
        if (nonSpaceIndex >= pLibraryTreeItem->mClassInformation.columnNumberStart - 1) {
          text += currentLine + "\n";
        } else {
          before += currentLine.left(pLibraryTreeItem->mClassInformation.columnNumberStart - 1);
          text += currentLine.mid(pLibraryTreeItem->mClassInformation.columnNumberStart - 1) + "\n";
        }
      } else if (lineNumber == pLibraryTreeItem->mClassInformation.lineNumberEnd) {
        text += currentLine.left(pLibraryTreeItem->mClassInformation.columnNumberEnd);
        if (!currentLine.mid(pLibraryTreeItem->mClassInformation.columnNumberEnd).isEmpty()) {
          after += currentLine.mid(pLibraryTreeItem->mClassInformation.columnNumberEnd) + "\n";
        }
      } else {
        text += currentLine + "\n";
      }
    }
    lineNumber++;
  }
  pLibraryTreeItem->setClassTextBefore(before);
  pLibraryTreeItem->setClassText(text);
  pLibraryTreeItem->setClassTextAfter(after);
}

/*!
 * \brief LibraryTreeModel::readLibraryTreeItemClassTextFromFile
 * Reads the contents of the Modelica file.
 * \return
 */
QString LibraryTreeModel::readLibraryTreeItemClassTextFromFile(LibraryTreeItem *pLibraryTreeItem)
{
  QString contents = "";
  QFileInfo fileInfo(pLibraryTreeItem->getFileName());
  // if the file is encrypted use listFile
  if ((fileInfo.suffix().compare("moc") == 0)
      && (pLibraryTreeItem->getAccess() >= LibraryTreeItem::packageText
          || (pLibraryTreeItem->getAccess() >= LibraryTreeItem::nonPackageText
              && pLibraryTreeItem->getRestriction() != StringHandler::Package))) {
    contents = MainWindow::instance()->getOMCProxy()->listFile(pLibraryTreeItem->getNameStructure());
  } else { // else read the file contents
    QFile file(pLibraryTreeItem->getFileName());
    if (!file.open(QIODevice::ReadOnly)) {
      QMessageBox::critical(MainWindow::instance(), QString(Helper::applicationName).append(" - ").append(Helper::error),
                            GUIMessages::getMessage(GUIMessages::ERROR_OPENING_FILE).arg(pLibraryTreeItem->getFileName())
                            .arg(file.errorString()), QMessageBox::Ok);
    } else {
      contents = QString(file.readAll());
      file.close();
    }
  }
  return contents;
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItemImpl
 * Creates a LibraryTreeItem.
 * \param name
 * \param pParentLibraryTreeItem
 * \param isSaved
 * \param isSystemLibrary
 * \param load
 * \param row
 * \param activateAccessAnnotations
 * \param pClassInformation - the class information, if already fetched.
 * \param pExistingFiles - see LibraryTreeItem::updateClassInformation.
 * \return
 */
LibraryTreeItem* LibraryTreeModel::createLibraryTreeItemImpl(QString name, LibraryTreeItem *pParentLibraryTreeItem, bool isSaved,
                                                             bool isSystemLibrary, bool load, int row, bool activateAccessAnnotations,
                                                             const OMCInterface::getClassInformation_res *pClassInformation,
                                                             const QSet<QString> *pExistingFiles)
{
  QString nameStructure = pParentLibraryTreeItem->getNameStructure().isEmpty() ? name : pParentLibraryTreeItem->getNameStructure() + "." + name;
  LibraryTreeItem *pLibraryTreeItem = new LibraryTreeItem(LibraryTreeItem::Modelica, name, nameStructure, "", isSaved, pParentLibraryTreeItem->isInternal(), pParentLibraryTreeItem);
  if (pClassInformation) {
    pLibraryTreeItem->updateClassInformation(*pClassInformation, pExistingFiles);
  } else {
    pLibraryTreeItem->updateClassInformation();
  }
  pLibraryTreeItem->setSystemLibrary(pParentLibraryTreeItem == mpRootLibraryTreeItem ? isSystemLibrary : pParentLibraryTreeItem->isSystemLibrary());
  pLibraryTreeItem->setAccessAnnotations(activateAccessAnnotations);
  if (row == -1) {
    row = pParentLibraryTreeItem->childrenSize();
  }
  pParentLibraryTreeItem->insertChild(row, pLibraryTreeItem);
  if (load) {
    // create library tree items
    createLibraryTreeItems(pLibraryTreeItem);
    // load the LibraryTreeItem pixmap
    loadLibraryTreeItemPixmap(pLibraryTreeItem);
  }
  emit modelStateChanged(nameStructure, false);
  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItemsImpl
 * Creates the LibraryTreeItems for a folder structure.
 * \param fileInfo
 * \param pParentLibraryTreeItem
 * \param row
 */
void LibraryTreeModel::createLibraryTreeItemsImpl(QFileInfo fileInfo, LibraryTreeItem *pParentLibraryTreeItem, int row)
{
  // create root project folder
  LibraryTreeItem *pLibraryTreeItem = createLibraryTreeItemImpl(LibraryTreeItem::Text, fileInfo.fileName(), fileInfo.absoluteFilePath(),
                                                                fileInfo.absoluteFilePath(), true, pParentLibraryTreeItem->isInternal(), pParentLibraryTreeItem, row);
  // get the files in the directory
  if (fileInfo.isDir()) {
    QDir directory(fileInfo.absoluteFilePath());
    QFileInfoList files = directory.entryInfoList(QDir::Dirs | QDir::Files | QDir::NoSymLinks | QDir::NoDotAndDotDot,
                                                  QDir::Name | QDir::DirsFirst | QDir::IgnoreCase);
    foreach (QFileInfo file, files) {
      createLibraryTreeItemsImpl(file, pLibraryTreeItem);
    }
  }
}

/*!
 * \brief LibraryTreeModel::createLibraryTreeItemImpl
 * Creates the LibraryTreeItem
 * \param type
 * \param name
 * \param nameStructure
 * \param path
 * \param isSaved
 * \param isInternal
 * \param pParentLibraryTreeItem
 * \param row
 * \return
 */
LibraryTreeItem* LibraryTreeModel::createLibraryTreeItemImpl(LibraryTreeItem::LibraryType type, QString name, QString nameStructure,
                                                             QString path, bool isSaved, bool isInternal, LibraryTreeItem *pParentLibraryTreeItem, int row)
{
  LibraryTreeItem *pLibraryTreeItem = new LibraryTreeItem(type, name, nameStructure, path, isSaved, isInternal, pParentLibraryTreeItem);
  pLibraryTreeItem->setInternal(isInternal);
  if (row == -1) {
    row = pParentLibraryTreeItem->childrenSize();
  }
  pParentLibraryTreeItem->insertChild(row, pLibraryTreeItem);
  if (pLibraryTreeItem->isSSP()) {
    // create library tree items
    createLibraryTreeItems(pLibraryTreeItem);
  }
  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::createOMSLibraryTreeItemImpl
 * Creates the OMS LibraryTreeItem\n
 * \param name
 * \param nameStructure
 * \param path
 * \param isSaved
 * \param pParentLibraryTreeItem
 * \param pOMSElement
 * \param pOMSConnector
 * \return
 */
LibraryTreeItem* LibraryTreeModel::createOMSLibraryTreeItemImpl(QString name, QString nameStructure, QString path, bool isSaved,
                                                                LibraryTreeItem *pParentLibraryTreeItem, OMSModel::Element* pOMSElement, OMSModel::Connector *pOMSConnector)

{
  LibraryTreeItem *pLibraryTreeItem = new LibraryTreeItem(LibraryTreeItem::OMS, name, nameStructure, path, isSaved, pParentLibraryTreeItem->isInternal(), pParentLibraryTreeItem);
  if (pOMSElement)
    pLibraryTreeItem->setOMSModelElement(pOMSElement);
  if (pOMSConnector)
    pLibraryTreeItem->setOMSModelConnector(pOMSConnector);

  if (pLibraryTreeItem && pLibraryTreeItem->isComponentElement()) {
    if (pLibraryTreeItem && pLibraryTreeItem->getOMSModelElement()->hasFMUInfo()) {
      const OMSModel::FMUInfo &pFMUInfo = pLibraryTreeItem->getOMSModelElement()->getFMUInfo();
      pLibraryTreeItem->setFMUInfo(pFMUInfo);
      pLibraryTreeItem->setSubModelPath(pFMUInfo.getPath());
    }
  } else if (pLibraryTreeItem && pLibraryTreeItem->isTableComponent()) {
    pLibraryTreeItem->setSubModelPath(pLibraryTreeItem->getOMSModelElement()->getFilePath());
  }
  return pLibraryTreeItem;
}

/*!
 * \brief LibraryTreeModel::unloadClassChildren
 * Unloads/deletes the LibraryTreeItem childrens.
 * \param pLibraryTreeItem
 * \param deleteFile
 */
void LibraryTreeModel::unloadClassChildren(LibraryTreeItem *pLibraryTreeItem, bool deleteFile)
{
  // unload children recursively first
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); ++i) {
    LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->child(i);
    unloadClassChildren(pChildLibraryTreeItem, deleteFile);
    unloadClassHelper(pChildLibraryTreeItem, deleteFile);
  }
}

/*!
 * \brief LibraryTreeModel::unloadClassHelper
 * Helper function for unloading/deleting the LibraryTreeItem.
 * \param pLibraryTreeItem
 * \param deleteFile
 */
void LibraryTreeModel::unloadClassHelper(LibraryTreeItem *pLibraryTreeItem, bool deleteFile)
{
  MainWindow *pMainWindow = MainWindow::instance();
  pMainWindow->getDocumentationWidget()->updateDocumentationHistory(pLibraryTreeItem);
  /* close the ModelWidget of LibraryTreeItem. */
  if (pLibraryTreeItem->getModelWidget()) {
    // if ModelWidget is used by DiagramWindow
    if (pMainWindow->getPlotWindowContainer()->getDiagramSubWindowFromMdi()
        && pMainWindow->getPlotWindowContainer()->getDiagramWindow()->getModelWidget() == pLibraryTreeItem->getModelWidget()) {
      pMainWindow->getPlotWindowContainer()->getDiagramWindow()->removeVisualizationDiagram();
    }
    QMdiSubWindow *pMdiSubWindow = pMainWindow->getModelWidgetContainer()->getMdiSubWindow(pLibraryTreeItem->getModelWidget());
    if (pMdiSubWindow) {
      pMdiSubWindow->close();
      pMdiSubWindow->deleteLater();
    }
    pLibraryTreeItem->getModelWidget()->clearGraphicsViews();
    if (pLibraryTreeItem->getModelWidget()->getDiagramGraphicsView()) {
      pLibraryTreeItem->getModelWidget()->getDiagramGraphicsView()->deleteLater();
      pLibraryTreeItem->getModelWidget()->setDiagramGraphicsView(0);
    }
    if (pLibraryTreeItem->getModelWidget()->getIconGraphicsView()) {
      pLibraryTreeItem->getModelWidget()->getIconGraphicsView()->deleteLater();
      pLibraryTreeItem->getModelWidget()->setIconGraphicsView(0);
    }
    pLibraryTreeItem->getModelWidget()->clearDependsOnModels();
    QObject::disconnect(MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel(), &LibraryTreeModel::modelStateChanged,
                        pLibraryTreeItem->getModelWidget(), &ModelWidget::updateModelIfDependsOn);
    pLibraryTreeItem->getModelWidget()->deleteLater();
    pLibraryTreeItem->setModelWidget(0);
  }
  // delete the file/folder
  if (deleteFile) {
    QFileInfo fileInfo(pLibraryTreeItem->getFileName());
    bool fail = false;
    if (fileInfo.isDir()) {
      fail = !QDir().rmdir(fileInfo.absoluteFilePath());
    } else {
      fail = !QFile::remove(fileInfo.absoluteFilePath());
    }
    if (fail) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, GUIMessages::getMessage(GUIMessages::UNABLE_TO_DELETE_FILE)
                                                            .arg(fileInfo.absoluteFilePath()), Helper::scriptingKind, Helper::errorLevel));
    } else {
      mpLibraryWidget->ignoreFileChange(fileInfo.absoluteFilePath());
    }
  }
}

/*!
 * \brief LibraryTreeModel::supportedDropActions
 * \return
 */
Qt::DropActions LibraryTreeModel::supportedDropActions() const
{
  return Qt::CopyAction;
}

/*!
 * \brief LibraryTreeView::LibraryTreeView
 * \param pLibraryWidget
 */
LibraryTreeView::LibraryTreeView(LibraryWidget *pLibraryWidget)
  : QTreeView(pLibraryWidget), mpLibraryWidget(pLibraryWidget)
{
  setItemDelegate(new ItemDelegate(this));
  setTextElideMode(Qt::ElideMiddle);
  setIndentation(Helper::treeIndentation);
  setDragEnabled(true);
  int libraryIconSize = OptionsDialog::instance()->getGeneralSettingsPage()->getLibraryIconSizeSpinBox()->value();
  setIconSize(QSize(libraryIconSize, libraryIconSize));
  setContextMenuPolicy(Qt::CustomContextMenu);
  setExpandsOnDoubleClick(false);
  setUniformRowHeights(true);
  setHeaderHidden(true);
  createActions();
  connect(this, &QTreeView::expanded, this, QOverload<const QModelIndex &>::of(&LibraryTreeView::libraryTreeItemExpanded));
  connect(this, &QTreeView::doubleClicked, this, &LibraryTreeView::libraryTreeItemDoubleClicked);
  connect(this, &QTreeView::customContextMenuRequested, this, &LibraryTreeView::showContextMenu);
}

/*!
 * \brief LibraryTreeView::createActions
 * Creates the context menu actions.
 */
void LibraryTreeView::createActions()
{
  // open class action
  mpOpenClassAction = new QAction(QIcon(":/Resources/icons/modeling.png"), Helper::openClass, this);
  mpOpenClassAction->setStatusTip(Helper::openClassTip);
  connect(mpOpenClassAction, &QAction::triggered, this, &LibraryTreeView::openClass);
  // information Action
  mpInformationAction = new QAction(Helper::information, this);
  mpInformationAction->setStatusTip(tr("Opens the class information dialog"));
  connect(mpInformationAction, &QAction::triggered, this, &LibraryTreeView::openInformationDialog);
  // new Modelica Class Action
  mpNewModelicaClassAction = new QAction(QIcon(":/Resources/icons/new.svg"), Helper::newModelicaClassLibraryBrowser, this);
  mpNewModelicaClassAction->setStatusTip(Helper::createNewModelicaClass);
  connect(mpNewModelicaClassAction, &QAction::triggered, this, &LibraryTreeView::createNewModelicaClass);
  // save Action
  mpSaveAction = new QAction(QIcon(":/Resources/icons/save.svg"), Helper::save, this);
  mpSaveAction->setStatusTip(Helper::saveTip);
  connect(mpSaveAction, &QAction::triggered, this, &LibraryTreeView::saveClass);
  // save as file action
  mpSaveAsAction = new QAction(QIcon(":/Resources/icons/saveas.svg"), Helper::saveAs, this);
  mpSaveAsAction->setStatusTip(Helper::saveAsTip);
  connect(mpSaveAsAction, &QAction::triggered, this, &LibraryTreeView::saveAsClass);
  // Save Total action
  mpSaveTotalAction = new QAction(Helper::saveTotal, this);
  mpSaveTotalAction->setStatusTip(Helper::saveTotalTip);
  connect(mpSaveTotalAction, &QAction::triggered, this, &LibraryTreeView::saveTotalClass);
  // Copy path action
  mpCopyPathAction = new QAction(tr("Copy Path"), this);
  mpCopyPathAction->setShortcut(QKeySequence("Ctrl+C"));
  mpCopyPathAction->setStatusTip(tr("Copy the class path"));
  connect(mpCopyPathAction, &QAction::triggered, this, &LibraryTreeView::copyClassPath);
  // Move class up action
  mpMoveUpAction = new QAction(QIcon(":/Resources/icons/up.svg"), Helper::moveUp, this);
  mpMoveUpAction->setShortcut(QKeySequence("Ctrl+Up"));
  mpMoveUpAction->setStatusTip(tr("Moves the class one level up"));
  connect(mpMoveUpAction, &QAction::triggered, this, &LibraryTreeView::moveClassUp);
  // Move class down action
  mpMoveDownAction = new QAction(QIcon(":/Resources/icons/down.svg"), Helper::moveDown, this);
  mpMoveDownAction->setShortcut(QKeySequence("Ctrl+Down"));
  mpMoveDownAction->setStatusTip(tr("Moves the class one level down"));
  connect(mpMoveDownAction, &QAction::triggered, this, &LibraryTreeView::moveClassDown);
  // Move class top action
  mpMoveTopAction = new QAction(QIcon(":/Resources/icons/top.svg"), tr("Move to Top"), this);
  mpMoveTopAction->setShortcut(QKeySequence("Ctrl+PgUp"));
  mpMoveTopAction->setStatusTip(tr("Moves the class to top"));
  connect(mpMoveTopAction, &QAction::triggered, this, &LibraryTreeView::moveClassTop);
  // Move class bottom action
  mpMoveBottomAction = new QAction(QIcon(":/Resources/icons/bottom.svg"), tr("Move to Bottom"), this);
  mpMoveBottomAction->setShortcut(QKeySequence("Ctrl+PgDown"));
  mpMoveBottomAction->setStatusTip(tr("Moves the class to bottom"));
  connect(mpMoveBottomAction, &QAction::triggered, this, &LibraryTreeView::moveClassBottom);
  // Order Menu
  mpOrderMenu = new QMenu(tr("Order"), this);
  mpOrderMenu->setIcon(QIcon(":/Resources/icons/order.svg"));
  // add the move action to order menu
  mpOrderMenu->addAction(mpMoveUpAction);
  mpOrderMenu->addAction(mpMoveDownAction);
  mpOrderMenu->addSeparator();
  mpOrderMenu->addAction(mpMoveTopAction);
  mpOrderMenu->addAction(mpMoveBottomAction);
  // instantiate Model Action
  mpInstantiateModelAction = new QAction(QIcon(":/Resources/icons/flatmodel.svg"), Helper::instantiateModel, this);
  mpInstantiateModelAction->setStatusTip(Helper::instantiateModelTip);
  connect(mpInstantiateModelAction, &QAction::triggered, this, &LibraryTreeView::instantiateModel);
  // check Model Action
  mpCheckModelAction = new QAction(QIcon(":/Resources/icons/check.svg"), Helper::checkModel, this);
  mpCheckModelAction->setStatusTip(Helper::checkModelTip);
  connect(mpCheckModelAction, &QAction::triggered, this, &LibraryTreeView::checkModel);
  // check all Models Action
  mpCheckAllModelsAction = new QAction(QIcon(":/Resources/icons/check-all.svg"), Helper::checkAllModels, this);
  mpCheckAllModelsAction->setStatusTip(Helper::checkAllModelsTip);
  connect(mpCheckAllModelsAction, &QAction::triggered, this, &LibraryTreeView::checkAllModels);
  // simulate Action
  mpSimulateAction = new QAction(QIcon(":/Resources/icons/simulate.svg"), Helper::simulate, this);
  mpSimulateAction->setStatusTip(Helper::simulateTip);
  connect(mpSimulateAction, &QAction::triggered, this, &LibraryTreeView::simulate);
  if (MainWindow::instance()->isCRMLEnabled()) {
    // translate CRML Action
    mpTranslateCRMLAction = new QAction(QIcon(":/Resources/icons/translate.svg"), Helper::translateCRML, this);
    mpTranslateCRMLAction->setStatusTip(Helper::translateCRMLTip);
    connect(mpTranslateCRMLAction, &QAction::triggered, this, &LibraryTreeView::translateCRML);
    // translateAs CRML Action
    mpTranslateAsCRMLAction = new QAction(QIcon(":/Resources/icons/translateAs.svg"), Helper::translateAsCRML, this);
    mpTranslateAsCRMLAction->setStatusTip(Helper::translateAsCRMLTip);
    connect(mpTranslateAsCRMLAction, &QAction::triggered, this, &LibraryTreeView::translateAsCRML);
    // CRML Diagram Action
    mpCRMLDiagramAction = new QAction(Helper::crmlDiagram, this);
    mpCRMLDiagramAction->setStatusTip(Helper::crmlDiagramTip);
    connect(mpCRMLDiagramAction, &QAction::triggered, this, &LibraryTreeView::showCRMLDiagram);
  }
  // run Script Action
  mpRunScriptAction = new QAction(QIcon(":/Resources/icons/runScript.svg"), Helper::runScript, this);
  mpRunScriptAction->setStatusTip(Helper::runScriptTip);
  connect(mpRunScriptAction, &QAction::triggered, this, &LibraryTreeView::runScript);
  // call function Action
  mpCallFunctionAction = new QAction(QIcon(":/Resources/icons/simulate.svg"), Helper::callFunction, this);
  mpCallFunctionAction->setStatusTip(Helper::callFunctionTip);
  connect(mpCallFunctionAction, &QAction::triggered, this, &LibraryTreeView::callFunction);
  // simulate with transformational debugger Action
  mpSimulateWithTransformationalDebuggerAction = new QAction(QIcon(":/Resources/icons/simulate-equation.svg"), Helper::simulateWithTransformationalDebugger, this);
  mpSimulateWithTransformationalDebuggerAction->setStatusTip(Helper::simulateWithTransformationalDebuggerTip);
  connect(mpSimulateWithTransformationalDebuggerAction, &QAction::triggered, this, &LibraryTreeView::simulateWithTransformationalDebugger);
  // simulate with algorithmic debugger Action
  mpSimulateWithAlgorithmicDebuggerAction = new QAction(QIcon(":/Resources/icons/simulate-debug.svg"), Helper::simulateWithAlgorithmicDebugger, this);
  mpSimulateWithAlgorithmicDebuggerAction->setStatusTip(Helper::simulateWithAlgorithmicDebuggerTip);
  connect(mpSimulateWithAlgorithmicDebuggerAction, &QAction::triggered, this, &LibraryTreeView::simulateWithAlgorithmicDebugger);
#if !defined(WITHOUT_ANIMATION)
  // simulate with animation Action
  mpSimulateWithAnimationAction = new QAction(QIcon(":/Resources/icons/simulate-animation.svg"), Helper::simulateWithAnimation, this);
  mpSimulateWithAnimationAction->setStatusTip(Helper::simulateWithAnimationTip);
  connect(mpSimulateWithAnimationAction, &QAction::triggered, this, &LibraryTreeView::simulateWithAnimation);
#endif
  // simulation setup Action
  mpSimulationSetupAction = new QAction(QIcon(":/Resources/icons/simulation-center.svg"), Helper::simulationSetup, this);
  mpSimulationSetupAction->setStatusTip(Helper::simulationSetupTip);
  connect(mpSimulationSetupAction, &QAction::triggered, this, &LibraryTreeView::simulationSetup);
  // find usage Action
  mpFindUsageAction = new QAction(Helper::findUsage, this);
  mpFindUsageAction->setStatusTip(Helper::findUsageTip);
  connect(mpFindUsageAction, &QAction::triggered, this, &LibraryTreeView::findUsageOfClass);
  // class diagram action
  mpClassDiagramAction = new QAction(Helper::classDiagram, this);
  mpClassDiagramAction->setStatusTip(Helper::classDiagramTip);
  connect(mpClassDiagramAction, &QAction::triggered, this, &LibraryTreeView::showClassDiagram);
  // Duplicate action
  /* Ticket #3265
   * Changed the name from Copy to Duplicate.
   */
  mpDuplicateClassAction = new QAction(QIcon(":/Resources/icons/duplicate.svg"), Helper::duplicate, this);
  mpDuplicateClassAction->setStatusTip(Helper::duplicateTip);
  connect(mpDuplicateClassAction, &QAction::triggered, this, &LibraryTreeView::duplicateClass);
  // unload Action
  mpUnloadClassAction = new QAction(QIcon(":/Resources/icons/delete.svg"), Helper::unloadClass, this);
  mpUnloadClassAction->setShortcut(QKeySequence::Delete);
  mpUnloadClassAction->setStatusTip(Helper::unloadClassTip);
  connect(mpUnloadClassAction, &QAction::triggered, this, &LibraryTreeView::unloadClass);
  // reload Action
  mpReloadClassAction = new QAction(QIcon(":/Resources/icons/refresh.svg"), Helper::reloadClass, this);
  mpReloadClassAction->setStatusTip(Helper::reloadClassTip);
  connect(mpReloadClassAction, &QAction::triggered, this, &LibraryTreeView::reloadClass);
  // unload Text file Action
  mpUnloadTextFileAction = new QAction(QIcon(":/Resources/icons/delete.svg"), Helper::unloadClass, this);
  mpUnloadTextFileAction->setShortcut(QKeySequence::Delete);
  mpUnloadTextFileAction->setStatusTip(Helper::unloadTextFileTip);
  connect(mpUnloadTextFileAction, &QAction::triggered, this, &LibraryTreeView::unloadTextFile);
  // new file Action
  mpNewFileAction = new QAction(QIcon(":/Resources/icons/new.svg"), tr("New File"), this);
  mpNewFileAction->setStatusTip(tr("Creates a new file"));
  connect(mpNewFileAction, &QAction::triggered, this, &LibraryTreeView::createNewFile);
  // new file empty Action
  mpNewFileEmptyAction = new QAction(QIcon(":/Resources/icons/new.svg"), tr("New File"), this);
  mpNewFileEmptyAction->setStatusTip(tr("Creates a new file"));
  connect(mpNewFileEmptyAction, &QAction::triggered, this, &LibraryTreeView::createNewFileEmpty);
  // new file Action
  mpNewFolderAction = new QAction(tr("New Folder"), this);
  mpNewFolderAction->setStatusTip(tr("Creates a new folder"));
  connect(mpNewFolderAction, &QAction::triggered, this, &LibraryTreeView::createNewFolder);
  // new file empty Action
  mpNewFolderEmptyAction = new QAction(tr("New Folder"), this);
  mpNewFolderEmptyAction->setStatusTip(tr("Creates a new folder"));
  connect(mpNewFolderEmptyAction, &QAction::triggered, this, &LibraryTreeView::createNewFolderEmpty);
  // rename Action
  mpRenameAction = new QAction(Helper::rename, this);
  mpRenameAction->setStatusTip(Helper::renameTip);
  connect(mpRenameAction, &QAction::triggered, this, &LibraryTreeView::renameLibraryTreeItem);
  // Delete Action
  mpDeleteAction = new QAction(QIcon(":/Resources/icons/delete.svg"), Helper::deleteStr, this);
  mpDeleteAction->setStatusTip(tr("Deletes the file"));
  connect(mpDeleteAction, &QAction::triggered, this, &LibraryTreeView::deleteTextFile);
  // convert class to use newer uses libraries
  mpConvertClassUsesLibrariesAction = new QAction(tr("Convert to newer versions of used libraries"), this);
  mpConvertClassUsesLibrariesAction->setStatusTip(tr("Updates the class to use the newer versions of the uses annotation libraries"));
  connect(mpConvertClassUsesLibrariesAction, &QAction::triggered, this, &LibraryTreeView::convertClassUsesLibraries);
  // Export FMU Action
  mpExportFMUAction = new QAction(QIcon(":/Resources/icons/export-fmu.svg"), Helper::FMU, this);
  mpExportFMUAction->setStatusTip(Helper::exportFMUTip);
  connect(mpExportFMUAction, &QAction::triggered, this, &LibraryTreeView::exportModelFMU);
  mpExportFMUWithSetupAction = new QAction(QIcon(":/Resources/icons/export-fmu.svg"), Helper::FMUWithSetup, this);
  mpExportFMUWithSetupAction->setStatusTip(Helper::exportFMUWithSetupTip);
  connect(mpExportFMUWithSetupAction, &QAction::triggered, this, &LibraryTreeView::exportModelFMUWithSetup);
  // Export encrypted package Action
  mpExportEncryptedPackageAction = new QAction(Helper::exportEncryptedPackage, this);
  mpExportEncryptedPackageAction->setStatusTip(Helper::exportEncryptedPackageTip);
  connect(mpExportEncryptedPackageAction, &QAction::triggered, this, &LibraryTreeView::exportEncryptedPackage);
  // Export read-only package action
  mpExportReadonlyPackageAction = new QAction(Helper::exportReadonlyPackage, this);
  mpExportReadonlyPackageAction->setStatusTip(Helper::exportReadonlyPackageTip);
  connect(mpExportReadonlyPackageAction, &QAction::triggered, this, &LibraryTreeView::exportReadonlyPackage);
  // Export Figaro Action
  mpExportFigaroAction = new QAction(QIcon(":/Resources/icons/console.svg"), tr("Figaro"), this);
  mpExportFigaroAction->setStatusTip(Helper::exportFigaroTip);
  connect(mpExportFigaroAction, &QAction::triggered, this, &LibraryTreeView::exportModelFigaro);
  // Update Bindings Action
  mpUpdateBindingsAction = new QAction(tr("Update Bindings"), this);
  mpUpdateBindingsAction->setStatusTip(tr("Updates the bindings"));
  connect(mpUpdateBindingsAction, &QAction::triggered, this, &LibraryTreeView::updateBindings);
  // Generate Verification Scenarios Action
  mpGenerateVerificationScenariosAction = new QAction(tr("Generate Verification Scenarios"), this);
  mpGenerateVerificationScenariosAction->setStatusTip(tr("Generates the verification scenarios"));
  connect(mpGenerateVerificationScenariosAction, &QAction::triggered, this, &LibraryTreeView::generateVerificationScenarios);
  // OMSimulator rename Action
  mpOMSRenameAction = new QAction(Helper::rename, this);
  mpOMSRenameAction->setStatusTip(Helper::OMSRenameTip);
  connect(mpOMSRenameAction, &QAction::triggered, this, &LibraryTreeView::OMSRename);
  // unload OMSimulator model Action
  mpUnloadOMSModelAction = new QAction(QIcon(":/Resources/icons/delete.svg"), Helper::unloadClass, this);
  mpUnloadOMSModelAction->setShortcut(QKeySequence::Delete);
  mpUnloadOMSModelAction->setStatusTip(Helper::unloadOMSModelTip);
  connect(mpUnloadOMSModelAction, &QAction::triggered, this, &LibraryTreeView::unloadOMSModel);
#if !defined(__EMSCRIPTEN__)
  // calibrate OMSimulator model action
  mpOMSCalibrateAction = new QAction(tr("Calibrate..."), this);
  mpOMSCalibrateAction->setStatusTip(tr("Calibrates the parameters of the model against reference data"));
  connect(mpOMSCalibrateAction, &QAction::triggered, this, &LibraryTreeView::OMSCalibrate);
#endif
  // omuq UQ activities Action
  mpOMUQActivitiesAction = new QAction(tr("UQ Activities..."), this);
  mpOMUQActivitiesAction->setStatusTip(tr("Runs the uncertainty quantification activities attached to the SSP model with omuq"));
  connect(mpOMUQActivitiesAction, &QAction::triggered, this, &LibraryTreeView::runOMUQActivities);
}

/*!
 * \brief LibraryTreeView::getSelectedLibraryTreeItem
 * Returns the first selected LibraryTreeItem if any.
 * \return
 */
LibraryTreeItem* LibraryTreeView::getSelectedLibraryTreeItem()
{
  const QModelIndexList modelIndexes = selectedIndexes();
  if (!modelIndexes.isEmpty()) {
    QModelIndex index = modelIndexes.at(0);
    index = mpLibraryWidget->getLibraryTreeProxyModel()->mapToSource(index);
    return static_cast<LibraryTreeItem*>(index.internalPointer());
  }
  return 0;
}

/*!
 * \brief LibraryTreeView::libraryTreeItemExpanded
 * Expands the LibraryTreeItem
 * \param pLibraryTreeItem
 */
void LibraryTreeView::libraryTreeItemExpanded(LibraryTreeItem *pLibraryTreeItem)
{
  if (!pLibraryTreeItem->isExpanded()) {
    // set the range for progress bar.
    int progressValue = 0;
    MainWindow::instance()->getProgressBar()->setRange(0, pLibraryTreeItem->childrenSize());
    MainWindow::instance()->showProgressBar();
    pLibraryTreeItem->setExpanded(true);
    for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
      LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->child(i);
      MainWindow::instance()->getStatusBar()->showMessage(QString(Helper::loading).append(": ").append(pChildLibraryTreeItem->getNameStructure()));
      mpLibraryWidget->getLibraryTreeModel()->loadLibraryTreeItemPixmap(pChildLibraryTreeItem);
      MainWindow::instance()->getStatusBar()->clearMessage();
      MainWindow::instance()->getProgressBar()->setValue(++progressValue);
    }
    MainWindow::instance()->hideProgressBar();
  }
}

/*!
 * \brief LibraryTreeView::copyClassPathHelper
 * Copies the class path to clipboard.
 * \param pLibraryTreeItem
 */
void LibraryTreeView::copyClassPathHelper(const QString &classPath)
{
  QClipboard *pClipboard = QApplication::clipboard();
  if (!pClipboard) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, "Unable to get the clipboard using QApplication::clipboard().",
                                                          Helper::scriptingKind, Helper::errorLevel));
    pClipboard = qApp->clipboard();
    if (!pClipboard) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, "Unable to get the clipboard using qApp->clipboard().",
                                                            Helper::scriptingKind, Helper::errorLevel));
      pClipboard = QGuiApplication::clipboard();
      if (!pClipboard) {
        MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, "Unable to get the clipboard using QGuiApplication::clipboard().",
                                                              Helper::scriptingKind, Helper::errorLevel));
      }
    }
  }
  if (pClipboard) {
    pClipboard->setText(classPath);
  }
}

/*!
 * \brief LibraryTreeView::libraryTreeItemExpanded
 * Calls the function that expands the LibraryTreeItem
 * \param index
 */
void LibraryTreeView::libraryTreeItemExpanded(const QModelIndex &index)
{
  // since expanded SIGNAL is triggered when tree has expanded the index so we must collapse it first and then load data and expand it back.
  collapse(index);
  QModelIndex sourceIndex = mpLibraryWidget->getLibraryTreeProxyModel()->mapToSource(index);
  LibraryTreeItem *pLibraryTreeItem = static_cast<LibraryTreeItem*>(sourceIndex.internalPointer());
  if (pLibraryTreeItem->isModelica() || pLibraryTreeItem->isSSP()) {
    libraryTreeItemExpanded(pLibraryTreeItem);
  }
  bool state = blockSignals(true);
  expand(index);
  blockSignals(state);
}

/*!
 * \brief LibraryTreeView::libraryTreeItemDoubleClicked
 * Slot activated when LibraryTreeView doubleClicked SIGNAL is raised.\n
 * Opens the ModelWidget of the selected LibraryTreeItem.
 * \param index
 */
void LibraryTreeView::libraryTreeItemDoubleClicked(const QModelIndex &index)
{
  QModelIndex sourceIndex = mpLibraryWidget->getLibraryTreeProxyModel()->mapToSource(index);
  LibraryTreeItem *pLibraryTreeItem = static_cast<LibraryTreeItem*>(sourceIndex.internalPointer());
  if (pLibraryTreeItem) {
    if (pLibraryTreeItem->isText()) {
      QFileInfo fileInfo(pLibraryTreeItem->getFileName());
      if (fileInfo.isDir()) {
        if (isExpanded(index)) {
          collapse(index);
        } else {
          expand(index);
        }
      } else {
        mpLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
      }
    } else if (pLibraryTreeItem->isSSP()) {
      if (pLibraryTreeItem->getOMSModelConnector()) {
        return;
      } else {
        mpLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
      }
    } else { // LibraryTreeItem::Modelica
      /* if Model text is changed manually by user then validate it before opening double clicked ModelWidget. */
      if (!MainWindow::instance()->getModelWidgetContainer()->validateText()) {
        return;
      }
      mpLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
    }
  }
}

/*!
 * \brief LibraryTreeView::showContextMenu
 * Displays the context menu.
 * \param point
 */
void LibraryTreeView::showContextMenu(QPoint point)
{
  QMenu menu(this);
  QMenu exportMenu(Helper::exportt);
  if (indexAt(point).isValid()) {
    QModelIndex index = mpLibraryWidget->getLibraryTreeProxyModel()->mapToSource(indexAt(point));
    LibraryTreeItem *pLibraryTreeItem = static_cast<LibraryTreeItem*>(index.internalPointer());
    if (pLibraryTreeItem) {
      QFileInfo fileInfo(pLibraryTreeItem->getFileName());
      switch (pLibraryTreeItem->getLibraryType()) {
        case LibraryTreeItem::Modelica:
          menu.addAction(mpOpenClassAction);
          menu.addAction(mpInformationAction);
          if (!pLibraryTreeItem->isSystemLibrary()) {
            menu.addSeparator();
            menu.addAction(mpNewModelicaClassAction);
            if (!pLibraryTreeItem->isTopLevel()) {
              menu.addMenu(mpOrderMenu);
            }
            menu.addSeparator();
            menu.addAction(mpSaveAction);
            if (pLibraryTreeItem->isTopLevel()) {
              menu.addAction(mpSaveAsAction);
            }
            menu.addAction(mpSaveTotalAction);
          } else {
            menu.addSeparator();
            menu.addAction(mpSaveTotalAction);
          }
          menu.addSeparator();
          menu.addAction(mpCopyPathAction);
          menu.addSeparator();
          menu.addAction(mpInstantiateModelAction);
          if (pLibraryTreeItem->getAccess() >= LibraryTreeItem::packageText
              || ((pLibraryTreeItem->getAccess() == LibraryTreeItem::nonPackageText
                   || pLibraryTreeItem->getAccess() == LibraryTreeItem::nonPackageDuplicate)
                  && pLibraryTreeItem->getRestriction() != StringHandler::Package)) {
            mpInstantiateModelAction->setEnabled(true);
          } else {
            mpInstantiateModelAction->setEnabled(false);
          }
          menu.addAction(mpCheckModelAction);
          menu.addAction(mpCheckAllModelsAction);
          /* Ticket #3040.
           * Only show the simulation actions for Modelica types on which the simulation is allowed.
           */
          if (pLibraryTreeItem->isSimulationAllowed()) {
            menu.addAction(mpSimulateAction);
            menu.addAction(mpSimulateWithTransformationalDebuggerAction);
            menu.addAction(mpSimulateWithAlgorithmicDebuggerAction);
  #if !defined(WITHOUT_ANIMATION)
            menu.addAction(mpSimulateWithAnimationAction);
  #endif
            menu.addAction(mpSimulationSetupAction);
          }
          if (pLibraryTreeItem->getRestriction() == StringHandler::ModelicaClasses::Function) {
            menu.addAction(mpCallFunctionAction);
          }
          menu.addSeparator();
          menu.addAction(mpFindUsageAction);
#if !defined(OM_OMEDIT_NO_WEBENGINE)
          // The draw.io viewer needs QtWebEngine, or the browser of the web build, see ClassDiagramWidget.
          menu.addAction(mpClassDiagramAction);
#endif
          /* If item is OpenModelica or part of it then don't show the duplicate menu item for it. */
          if (!(StringHandler::getFirstWordBeforeDot(pLibraryTreeItem->getNameStructure()).compare("OpenModelica") == 0)) {
            menu.addSeparator();
            menu.addAction(mpDuplicateClassAction);
            if ((pLibraryTreeItem->getAccess() >= LibraryTreeItem::packageDuplicate)
                || (pLibraryTreeItem->getRestriction() != StringHandler::Package
                    && pLibraryTreeItem->getAccess() == LibraryTreeItem::nonPackageDuplicate)) {
              mpDuplicateClassAction->setEnabled(true);
            } else {
              mpDuplicateClassAction->setEnabled(false);
            }
          }
          /* Add unload/delete menu item for top level libraries
           * Add reload menu item for top level non system libraries
           * Add unload/delete menu item for non top level and non system libraries
           */
          if (pLibraryTreeItem->isTopLevel()) {
            mpUnloadClassAction->setText(Helper::unloadClass);
            mpUnloadClassAction->setStatusTip(Helper::unloadClassTip);
            menu.addAction(mpUnloadClassAction);
            if (!pLibraryTreeItem->isSystemLibrary()) {
              menu.addAction(mpReloadClassAction);
            }
          } else {
            if (!pLibraryTreeItem->isSystemLibrary()) {
              mpUnloadClassAction->setText(Helper::deleteStr);
              mpUnloadClassAction->setStatusTip(tr("Deletes the Modelica class"));
              menu.addAction(mpUnloadClassAction);
            }
          }
          menu.addSeparator();
          // add actions to Export menu
          exportMenu.addAction(mpExportFMUAction);
          exportMenu.addAction(mpExportFMUWithSetupAction);
          if (pLibraryTreeItem->isTopLevel() && pLibraryTreeItem->getRestriction() == StringHandler::Package
              && pLibraryTreeItem->isSaveFolderStructure()) {
            exportMenu.addAction(mpExportReadonlyPackageAction);
            exportMenu.addAction(mpExportEncryptedPackageAction);
          }
          exportMenu.addAction(mpExportFigaroAction);
          menu.addMenu(&exportMenu);
          if (pLibraryTreeItem->isTopLevel() && !pLibraryTreeItem->isSystemLibrary()) {
            menu.addSeparator();
            menu.addAction(mpConvertClassUsesLibrariesAction);
          }
          if (pLibraryTreeItem->isSimulationAllowed()) {
            menu.addSeparator();
            menu.addAction(mpUpdateBindingsAction);
          }
          if (pLibraryTreeItem->getRestriction() == StringHandler::Package) {
            menu.addSeparator();
            menu.addAction(mpGenerateVerificationScenariosAction);
          }
          break;
        case LibraryTreeItem::Text:
          if (pLibraryTreeItem->isCRMLFile()) {
            menu.addAction(mpTranslateCRMLAction);
            menu.addAction(mpTranslateAsCRMLAction);
#if !defined(OM_OMEDIT_NO_WEBENGINE)
            // The draw.io viewer needs QtWebEngine, or the browser of the web build, see ClassDiagramWidget.
            menu.addAction(mpCRMLDiagramAction);
#endif
            menu.addSeparator();
          } else if (pLibraryTreeItem->isMOSFile()) {
            menu.addAction(mpRunScriptAction);
            menu.addSeparator();
          }
          if (fileInfo.isDir()) {
            menu.addAction(mpNewFileAction);
            menu.addAction(mpNewFolderAction);
            menu.addSeparator();
          }
          menu.addAction(mpCopyPathAction);
          menu.addSeparator();
          menu.addAction(mpRenameAction);
          menu.addAction(mpDeleteAction);
          if (pLibraryTreeItem->isTopLevel()) {
            menu.addSeparator();
            menu.addAction(mpUnloadTextFileAction);
          }
          if (pLibraryTreeItem->isModelicaFile() || QFile::exists(pLibraryTreeItem->getNameStructure() + "/package.mo")) {
            menu.addSeparator();
            menu.addAction(mpReloadClassAction);
          }
          break;
        case LibraryTreeItem::OMS:
          if (pLibraryTreeItem->isTopLevel() || (!pLibraryTreeItem->getOMSModelConnector())) {
            menu.addAction(mpOMSRenameAction);
          }
          if (pLibraryTreeItem->isTopLevel()) {
            menu.addSeparator();
            menu.addAction(mpSaveAction);
            menu.addAction(mpSaveAsAction);
#if !defined(__EMSCRIPTEN__)
            menu.addSeparator();
            menu.addAction(mpOMSCalibrateAction);
            menu.addSeparator();
            menu.addAction(mpOMUQActivitiesAction);
#endif
            menu.addSeparator();
            menu.addAction(mpUnloadOMSModelAction);
          }
          menu.addSeparator();
          menu.addAction(mpCopyPathAction);
          break;
        default:
          qDebug() << "Unhanled library type" << pLibraryTreeItem->getLibraryType();
          break;
      }
    }
  } else {
    menu.addMenu(MainWindow::instance()->getNewModelMenu());
    menu.addSeparator();
    menu.addAction(mpNewFileEmptyAction);
    menu.addAction(mpNewFolderEmptyAction);
    menu.addSeparator();
    menu.addAction(MainWindow::instance()->getUnloadAllAction());
  }
  menu.exec(viewport()->mapToGlobal(point));
}

/*!
 * \brief LibraryTreeView::openClass
 * Shows the class view of the selected LibraryTreeItem.
 */
void LibraryTreeView::openClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::openInformationDialog
 * Opens the dialog to display the class information like version, version date etc.
 */
void LibraryTreeView::openInformationDialog()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    QDialog *pInformationDialog = new QDialog(MainWindow::instance());
    pInformationDialog->setAttribute(Qt::WA_DeleteOnClose);
    pInformationDialog->setWindowTitle(QString("%1 - %2 - %3").arg(Helper::applicationName, pLibraryTreeItem->getNameStructure(), Helper::information));
    pInformationDialog->setMinimumWidth(300);
    // Allow to take 90% of screen width
    int screenWidth = QApplication::primaryScreen()->availableGeometry().width() * 0.9;
    pInformationDialog->setMaximumWidth(screenWidth);
    Label *pHeadingLabel = Utilities::getHeadingLabel(pLibraryTreeItem->getNameStructure());
    pHeadingLabel->setElideMode(Qt::ElideMiddle);
    QVBoxLayout *pLayout = new QVBoxLayout;
    pLayout->setAlignment(Qt::AlignTop);
    pLayout->addWidget(pHeadingLabel);
    pLayout->addWidget(new Label(tr("Version: %1").arg(pLibraryTreeItem->getVersion())));
    pLayout->addWidget(new Label(tr("Version Date: %1").arg(pLibraryTreeItem->getVersionDate())));
    pLayout->addWidget(new Label(tr("Version Build: %1").arg(pLibraryTreeItem->getVersionBuild())));
    pLayout->addWidget(new Label(tr("Date Modified: %1").arg(pLibraryTreeItem->getDateModified())));
    pLayout->addWidget(new Label(tr("Revision ID: %1").arg(pLibraryTreeItem->getRevisionId())));
    pInformationDialog->setLayout(pLayout);
    pInformationDialog->exec();
  }
}

/*!
 * \brief LibraryTreeView::createNewModelicaClass
 * Opens the create new ModelicaClassDialog for creating a new nested class in the selected LibraryTreeItem.
 */
void LibraryTreeView::createNewModelicaClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    ModelicaClassDialog *pModelicaClassDialog = new ModelicaClassDialog(MainWindow::instance());
    pModelicaClassDialog->getParentClassTextBox()->setText(pLibraryTreeItem->getNameStructure());
    pModelicaClassDialog->exec();
  }
}

/*!
 * \brief LibraryTreeView::saveClass
 * Saves the class.
 */
void LibraryTreeView::saveClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->saveLibraryTreeItem(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::saveAsClass
 * Save a copy of the class in a new file.
 */
void LibraryTreeView::saveAsClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->saveAsLibraryTreeItem(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::saveTotalClass
 * Save class with all used classes.
 */
void LibraryTreeView::saveTotalClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->saveTotalLibraryTreeItem(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::copyClassPath
 * Copies the class path.
 */
void LibraryTreeView::copyClassPath()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    copyClassPathHelper(pLibraryTreeItem->getNameStructure());
  }
}

/*!
 * \brief LibraryTreeView::moveClassUp
 * Moves the class one level up.
 */
void LibraryTreeView::moveClassUp()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->moveClassUpDown(pLibraryTreeItem, true);
  }
}

/*!
 * \brief LibraryTreeView::moveClassDown
 * Moves the class one level down.
 */
void LibraryTreeView::moveClassDown()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->moveClassUpDown(pLibraryTreeItem, false);
  }
}

/*!
 * \brief LibraryTreeView::moveClassTop
 * Moves the class to top.
 */
void LibraryTreeView::moveClassTop()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->moveClassTopBottom(pLibraryTreeItem, true);
  }
}

/*!
 * \brief LibraryTreeView::moveClassBottom
 * Moves the class to bottom.
 */
void LibraryTreeView::moveClassBottom()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->moveClassTopBottom(pLibraryTreeItem, false);
  }
}

/*!
 * \brief LibraryTreeView::instantiateModel
 * Instantiates the selected LibraryTreeItem.
 */
void LibraryTreeView::instantiateModel()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->instantiateModel(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::checkModel
 * Checks the selected LibraryTreeItem.
 */
void LibraryTreeView::checkModel()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->checkModel(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::checkModel
 * Checks the selected LibraryTreeItem and all its nested LibraryTreeItems.
 */
void LibraryTreeView::checkAllModels()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->checkAllModels(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::callFunction
 * Opens the call function dialog for the selected LibraryTreeItem
 */
void LibraryTreeView::callFunction()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  /* if Modelica text is changed manually by user then validate it before saving. */
  if (pLibraryTreeItem->getModelWidget()) {
    if (!pLibraryTreeItem->getModelWidget()->validateText(&pLibraryTreeItem)) {
      return;
    }
  }
  // Load the class if its not loaded so we can get the components
  if (!pLibraryTreeItem->getModelWidget()) {
    mpLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem, false);
  }

  FunctionArgumentDialog functionArgumentDialog(pLibraryTreeItem, MainWindow::instance());

  if (functionArgumentDialog.exec() == QDialog::Accepted) {
    QString cmd = functionArgumentDialog.getFunctionCallCommand();
    MainWindow::instance()->getOMCProxy()->openOMCLoggerWidget();
    MainWindow::instance()->getOMCProxy()->sendCommand(cmd, true);
  }
}

/*!
 * \brief LibraryTreeView::simulate
 * Simulates the selected LibraryTreeItem.
 */
void LibraryTreeView::simulate()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->simulate(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::simulateWithTransformationalDebugger
 * Simulates the selected LibraryTreeItem with the Transformational Debugger.
 */
void LibraryTreeView::simulateWithTransformationalDebugger()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->simulateWithTransformationalDebugger(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::simulateWithAlgorithmicDebugger
 * Simulates the selected LibraryTreeItem with the Algorithmic Debugger.
 */
void LibraryTreeView::simulateWithAlgorithmicDebugger()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->simulateWithAlgorithmicDebugger(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::simulate
 * Simulates the selected LibraryTreeItem.
 */
void LibraryTreeView::simulateWithAnimation()
{
#if !defined(WITHOUT_ANIMATION)
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->simulateWithAnimation(pLibraryTreeItem);
  }
#else
  assert(0);
#endif
}

/*!
 * \brief LibraryTreeView::simulationSetup
 * Opens the simulation setup dialog for the selected LibraryTreeItem.
 */
void LibraryTreeView::simulationSetup()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->simulationSetup(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::translateCRML
 * Translates the selected LibraryTreeItem CRML model to Modelica.
 */
void LibraryTreeView::translateCRML()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->translateCRML(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::translateAsCRML
 * Translates the selected LibraryTreeItem CRML model to Modelica with different options.
 */
void LibraryTreeView::translateAsCRML()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->translateAsCRML(pLibraryTreeItem);
  }
}


/*!
 * \brief LibraryTreeView::runScript
 * Runs the the selected LibraryTreeItem Modelica Script.
 */
void LibraryTreeView::runScript()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->runScript(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::findUsageOfClass
 * Calls FindUsageWidget to find the usage of the selected LibraryTreeItem.
 */
void LibraryTreeView::findUsageOfClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    FindUsageWidget::instance()->findUsageOfClass(pLibraryTreeItem->getNameStructure());
    MainWindow::instance()->getFindUsageDockWidget()->show();
  }
}

/*!
 * \brief LibraryTreeView::showClassDiagram
 * Shows the class diagram of the selected LibraryTreeItem.
 */
void LibraryTreeView::showClassDiagram()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->showClassDiagramWidget(pLibraryTreeItem->getNameStructure());
  }
}

/*!
 * \brief LibraryTreeView::showCRMLDiagram
 * Shows the class-object diagram of the selected CRML file.
 */
void LibraryTreeView::showCRMLDiagram()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->showClassDiagramWidget(pLibraryTreeItem->getNameStructure(), true);
  }
}

/*!
 * \brief LibraryTreeView::duplicateClass
 * Opens the DuplicateClassDialog.
 */
void LibraryTreeView::duplicateClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    DuplicateClassDialog *pDuplicateClassDialog = new DuplicateClassDialog(pLibraryTreeItem, MainWindow::instance());
    pDuplicateClassDialog->exec();
  }
}

/*!
 * \brief LibraryTreeView::unloadClass
 * Unloads/Deletes the Modelica LibraryTreeItem.
 */
void LibraryTreeView::unloadClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->unloadClass(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::reloadClass
 * Reloads the LibraryTreeItem.
 * If LibraryTreeItem is Modelica type then reloads the class else it will be Text type and we are trying to reload as Modelica.
 */
void LibraryTreeView::reloadClass()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->reloadClass(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::unloadTextFile
 * Unloads the Text LibraryTreeItem.
 */
void LibraryTreeView::unloadTextFile()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->unloadTextFile(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::createNewFile
 * Creates a new file.
 */
void LibraryTreeView::createNewFile()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (!pLibraryTreeItem) {
    return;
  }
  CreateNewItemDialog *pCreateNewItemDialog = new CreateNewItemDialog(pLibraryTreeItem->getFileName(), true, "", MainWindow::instance());
  pCreateNewItemDialog->exec();
}

/*!
 * \brief LibraryTreeView::createNewFileEmpty
 * Creates a new file. Needs to provide path.
 */
void LibraryTreeView::createNewFileEmpty()
{
  CreateNewItemDialog *pCreateNewItemDialog = new CreateNewItemDialog("", true, "", MainWindow::instance());
  pCreateNewItemDialog->exec();
}

/*!
 * \brief LibraryTreeView::createNewFolder
 * Creates a new folder.
 */
void LibraryTreeView::createNewFolder()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (!pLibraryTreeItem) {
    return;
  }
  CreateNewItemDialog *pCreateNewItemDialog = new CreateNewItemDialog(pLibraryTreeItem->getFileName(), false, "", MainWindow::instance());
  pCreateNewItemDialog->exec();
}
/*!
 * \brief LibraryTreeView::createNewFolderEmpty
 * Creates a new folder. Needs to provide path.
 */
void LibraryTreeView::createNewFolderEmpty()
{
  CreateNewItemDialog *pCreateNewItemDialog = new CreateNewItemDialog("", false, "", MainWindow::instance());
  pCreateNewItemDialog->exec();
}

/*!
 * \brief LibraryTreeView::renameLibraryTreeItem
 * Renames the LibraryTreeItem.
 */
void LibraryTreeView::renameLibraryTreeItem()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (!pLibraryTreeItem) {
    return;
  }
  RenameItemDialog *pRenameItemDialog = new RenameItemDialog(pLibraryTreeItem, MainWindow::instance());
  pRenameItemDialog->exec();
}

/*!
 * \brief LibraryTreeView::deleteTextFile
 * Deletes the Text LibraryTreeItem.
 */
void LibraryTreeView::deleteTextFile()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->deleteTextFile(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::convertClassUsesLibraries
 * Opens the dialog to convert the class uses libraries.
 */
void LibraryTreeView::convertClassUsesLibraries()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    // Makesure we save before calling conversions
    if (mpLibraryWidget->saveLibraryTreeItem(pLibraryTreeItem)) {
      ConvertClassUsesAnnotationDialog *pConvertClassUsesAnnotationDialog = new ConvertClassUsesAnnotationDialog(pLibraryTreeItem);
      pConvertClassUsesAnnotationDialog->exec();
    }
  }
}

/*!
 * \brief LibraryTreeView::exportModelFMU
 * Exports the selected LibraryTreeItem to FMU.
 */
void LibraryTreeView::exportModelFMU()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->exportModelFMU(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::exportModelFMUWithSetup
 * Shows the settings of the FMU export for the selected LibraryTreeItem.
 */
void LibraryTreeView::exportModelFMUWithSetup()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    FMUExportDialog *pFMUExportDialog = new FMUExportDialog(pLibraryTreeItem, MainWindow::instance());
    pFMUExportDialog->exec();
  }
}

/*!
 * \brief LibraryTreeView::exportEncryptedPackage
 * Exports an encrypted package.
 */
void LibraryTreeView::exportEncryptedPackage()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->exportEncryptedPackage(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::exportReadonlyPackage
 * Exports a read-only package.
 */
void LibraryTreeView::exportReadonlyPackage()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->exportReadonlyPackage(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::exportModelFigaro
 * Exports the selected LibraryTreeItem to Figaro Model.
 */
void LibraryTreeView::exportModelFigaro()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    MainWindow::instance()->exportModelFigaro(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::updateBindings
 * Updates the bindings.
 */
void LibraryTreeView::updateBindings()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->updateBindings(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::generateVerificationScenarios
 * Generate verification scenarios
 */
void LibraryTreeView::generateVerificationScenarios()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->generateVerificationScenarios(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::OMSRename
 * Opens the RenameItemDialog.
 */
void LibraryTreeView::OMSRename()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    RenameItemDialog *pRenameItemDialog = new RenameItemDialog(pLibraryTreeItem, MainWindow::instance());
    pRenameItemDialog->exec();
  }
}

/*!
 * \brief LibraryTreeView::unloadOMSModel
 * Calls LibraryTreeModel::unloadOMSModel()
 */
void LibraryTreeView::unloadOMSModel()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    mpLibraryWidget->getLibraryTreeModel()->unloadOMSModel(pLibraryTreeItem);
  }
}

/*!
 * \brief LibraryTreeView::OMSCalibrate
 * Opens the calibration dialog for the selected OMSimulator model.
 */
void LibraryTreeView::OMSCalibrate()
{
#if !defined(__EMSCRIPTEN__)
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    OMSCalibrationDialog *pOMSCalibrationDialog = new OMSCalibrationDialog(pLibraryTreeItem, MainWindow::instance());
    pOMSCalibrationDialog->show();
  }
#endif
}

/*!
 * \brief LibraryTreeView::runOMUQActivities
 * Opens the OMUQDialog to run the UQ activities of the SSP model.
 */
void LibraryTreeView::runOMUQActivities()
{
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    OMUQDialog *pOMUQDialog = new OMUQDialog(pLibraryTreeItem, MainWindow::instance());
    pOMUQDialog->exec();
  }
}

/*!
 * \brief LibraryTreeView::startDrag
 * Starts the drag operation for LibraryTreeItem.
 * \param supportedActions
 */
void LibraryTreeView::startDrag(Qt::DropActions supportedActions)
{
  QModelIndex index = currentIndex();
  index = mpLibraryWidget->getLibraryTreeProxyModel()->mapToSource(index);
  LibraryTreeItem *pLibraryTreeItem = static_cast<LibraryTreeItem*>(index.internalPointer());
  if (pLibraryTreeItem) {
    QByteArray itemData;
    QDataStream dataStream(&itemData, QIODevice::WriteOnly);
    dataStream << pLibraryTreeItem->getNameStructure();
    QMimeData *mimeData = new QMimeData;
    mimeData->setData(Helper::modelicaComponentFormat, itemData);
    qreal adjust = 35;
    QDrag *drag = new QDrag(this);
    drag->setMimeData(mimeData);
    // if we have component pixmap
    if (!pLibraryTreeItem->getDragPixmap().isNull()) {
      QPixmap pixmap = pLibraryTreeItem->getDragPixmap();
      drag->setPixmap(pixmap);
      drag->setHotSpot(QPoint((drag->hotSpot().x() + adjust), (drag->hotSpot().y() + adjust)));
    }
    drag->exec(supportedActions);
  }
}

/*!
 * \brief LibraryTreeView::keyPressEvent
 * Reimplementation of keypressevent.
 * \param event
 */
void LibraryTreeView::keyPressEvent(QKeyEvent *event)
{
  bool controlModifier = event->modifiers().testFlag(Qt::ControlModifier);
  LibraryTreeItem *pLibraryTreeItem = getSelectedLibraryTreeItem();
  if (pLibraryTreeItem) {
    bool isSystemLibrary = pLibraryTreeItem->isSystemLibrary();
    bool isModelicaLibraryType = pLibraryTreeItem->isModelica() ? true : false;
    bool isOMSimulatorLibraryType = pLibraryTreeItem->isSSP() ? true : false;
    bool isTopLevel = pLibraryTreeItem->isTopLevel() ? true : false;
    if (controlModifier && event->key() == Qt::Key_Up && !isSystemLibrary && isModelicaLibraryType && !isTopLevel) {
      moveClassUp();
    } else if (controlModifier && event->key() == Qt::Key_Down && !isSystemLibrary && isModelicaLibraryType && !isTopLevel) {
      moveClassDown();
    } else if (controlModifier && event->key() == Qt::Key_PageUp && !isSystemLibrary && isModelicaLibraryType && !isTopLevel) {
      moveClassTop();
    } else if (controlModifier && event->key() == Qt::Key_PageDown && !isSystemLibrary && isModelicaLibraryType && !isTopLevel) {
      moveClassBottom();
    } else if (controlModifier && event->key() == Qt::Key_C) {
      copyClassPathHelper(pLibraryTreeItem->getNameStructure());
    } else if (event->key() == Qt::Key_Delete) {
      if (isModelicaLibraryType) {
        // If item is system library and not a toplevel then don't unload it.
        if (!isSystemLibrary || (isSystemLibrary && isTopLevel)) {
          unloadClass();
        }
      } else if (isTopLevel && isOMSimulatorLibraryType) {
        unloadOMSModel();
      } else if (isTopLevel) {
        unloadTextFile();
      }
    } else if (event->key() == Qt::Key_Enter || event->key() == Qt::Key_Return) {
      if (pLibraryTreeItem->isText()) {
        QFileInfo fileInfo(pLibraryTreeItem->getFileName());
        if (fileInfo.isFile()) {
          mpLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
        } else {
          mpLibraryWidget->getLibraryTreeModel()->libraryTreeItemIndex(pLibraryTreeItem);
          QModelIndex modelIndex = mpLibraryWidget->getLibraryTreeModel()->libraryTreeItemIndex(pLibraryTreeItem);
          QModelIndex proxyIndex = mpLibraryWidget->getLibraryTreeProxyModel()->mapFromSource(modelIndex);
          if (isExpanded(proxyIndex)) {
            collapse(proxyIndex);
          } else {
            expand(proxyIndex);
          }
        }
      } else {
        mpLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
      }
    } else {
      QTreeView::keyPressEvent(event);
    }
  } else {
    QTreeView::keyPressEvent(event);
  }
}

/*!
 * \class LibraryWidget
 * \brief A widget for Library Browser.
 */
/*!
 * \brief LibraryWidget::LibraryWidget
 * \param pParent
 */
LibraryWidget::LibraryWidget(QWidget *pParent)
  : QWidget(pParent), mpLibraryTreeModel(nullptr), mpLibraryFileWatcher(nullptr)
{
  setLoadingLibraries(false);
  mAutoLoadedLibrariesTimer.setSingleShot(true);
  connect(&mAutoLoadedLibrariesTimer, &QTimer::timeout, this, &LibraryWidget::handleAutoLoadedLibrary);
  mAutoLoadedLibrariesList.clear();
  // tree search filters
  mpTreeSearchFilters = new TreeSearchFilters(this);
  mpTreeSearchFilters->getFilterTextBox()->setPlaceholderText(Helper::filterClasses);
  connect(mpTreeSearchFilters->getFilterTextBox(), &QLineEdit::returnPressed, this, &LibraryWidget::searchClasses);
  connect(mpTreeSearchFilters->getFilterTextBox(), &QLineEdit::textEdited, this, &LibraryWidget::searchClasses);
  connect(mpTreeSearchFilters->getCaseSensitiveCheckBox(), &QCheckBox::toggled, this, &LibraryWidget::searchClasses);
  connect(mpTreeSearchFilters->getSyntaxComboBox(), QOverload<int>::of(&QComboBox::currentIndexChanged), this, &LibraryWidget::searchClasses);
  mpTreeSearchFilters->getScrollToActiveButton()->setVisible(!OptionsDialog::instance()->getGeneralSettingsPage()->getSynchronizeWithModelWidgetCheckBox()->isChecked());
  connect(mpTreeSearchFilters->getScrollToActiveButton(), &QToolButton::clicked, this, &LibraryWidget::scrollToActiveLibraryTreeItem);
  // create tree view
  mpLibraryTreeModel = new LibraryTreeModel(this);
  mpLibraryFileWatcher = new LibraryFileWatcher(this);
  connect(mpLibraryTreeModel, &LibraryTreeModel::modelStateChanged, this, &LibraryWidget::refreshLibraryFileWatcher);
  connect(mpLibraryFileWatcher, &RecursiveFileWatcher::filesChanged, this, &LibraryWidget::handleLibraryFileWatcherChanges);
  mpLibraryTreeProxyModel = new LibraryTreeProxyModel(this, false);
  mpLibraryTreeProxyModel->setDynamicSortFilter(true);
  mpLibraryTreeProxyModel->setSourceModel(mpLibraryTreeModel);
  mpLibraryTreeView = new LibraryTreeView(this);
  mpLibraryTreeView->setModel(mpLibraryTreeProxyModel);
  connect(mpTreeSearchFilters->getExpandAllButton(), &QToolButton::clicked, mpLibraryTreeView, &QTreeView::expandAll);
  connect(mpTreeSearchFilters->getCollapseAllButton(), &QToolButton::clicked, mpLibraryTreeView, &QTreeView::collapseAll);
  // Defer the file change dialogs until the main window is active again.
  if (pParent) {
    pParent->installEventFilter(this);
  }
  connect(qApp, &QGuiApplication::applicationStateChanged, this, [this](Qt::ApplicationState state) {
    if (state == Qt::ApplicationActive) {
      QTimer::singleShot(0, this, [this]() { processPendingLibraryFileWatcherChanges(); });
    }
  });
  // create the layout
  QGridLayout *pMainLayout = new QGridLayout;
  pMainLayout->setContentsMargins(0, 0, 0, 0);
  pMainLayout->setAlignment(Qt::AlignTop | Qt::AlignLeft);
  pMainLayout->addWidget(mpTreeSearchFilters, 0, 0);
  pMainLayout->addWidget(mpLibraryTreeView, 2, 0);
  setLayout(pMainLayout);
}

/*!
 * \brief LibraryWidget::eventFilter
 * Processes the deferred library file changes when the main window becomes
 * active again.
 * \param pObject
 * \param pEvent
 * \return
 */
bool LibraryWidget::eventFilter(QObject *pObject, QEvent *pEvent)
{
  if (pObject == parent()
      && (pEvent->type() == QEvent::Show || pEvent->type() == QEvent::WindowActivate || pEvent->type() == QEvent::WindowStateChange)) {
    // Let the window finish changing its state before asking the user.
    QTimer::singleShot(0, this, [this]() { processPendingLibraryFileWatcherChanges(); });
  }
  return QWidget::eventFilter(pObject, pEvent);
}

/*!
 * \brief LibraryWidget::openFile
 * Opens a file.
 * \param fileName
 * \param encoding
 * \param showProgress
 * \param checkFileExists
 * \param loadExternalModel
 */
void LibraryWidget::openFile(QString fileName, QString encoding, bool showProgress, bool checkFileExists, bool loadExternalModel, bool skipAddRecentFile)
{
  /* if the file doesn't exist then remove it from the recent files list. */
  QFileInfo fileInfo(fileName);
  if (checkFileExists) {
    if (!fileInfo.exists()) {
      QMessageBox::information(MainWindow::instance(), QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                               GUIMessages::getMessage(GUIMessages::FILE_NOT_FOUND).arg(fileName), QMessageBox::Ok);
      QSettings *pSettings = Utilities::getApplicationSettings();
      QList<QVariant> files = pSettings->value("recentFilesList/files").toList();
      // remove the RecentFile instance from the list.
      foreach (QVariant file, files) {
        RecentFile recentFile = qvariant_cast<RecentFile>(file);
        if (recentFile.fileName.compare(fileName) == 0) {
          files.removeOne(file);
        }
      }
      pSettings->setValue("recentFilesList/files", files);
      MainWindow::instance()->updateRecentFileActionsAndList();
      return;
    }
  }
  /* Ticket#6434 Handle the .lnk file links
   * QFileInfo::isSymbolicLink() returns false for *.lnk files.
   * Qt docs says,
   * "In addition, true will be returned for shortcuts (*.lnk files) on Windows.
   *  This behavior is deprecated and will likely change in a future version of Qt. Opening those will open the .lnk file itself."
   * QFileInfo::symLinkTarget() returns the absolute path to the file or directory a symbolic link points to, or an empty string if the object isn't a symbolic link.
   */
  QString targetFileName = fileInfo.symLinkTarget();
  if (!targetFileName.isEmpty()) {
    fileInfo = QFileInfo(targetFileName);
  }

  if ((fileInfo.suffix().compare("mo") == 0 || fileInfo.suffix().compare("bmo") == 0) && !loadExternalModel) {
    openModelicaFile(fileInfo.absoluteFilePath(), encoding, showProgress, false, -1, skipAddRecentFile);
  } else if (fileInfo.suffix().compare("mol") == 0 && !loadExternalModel) {
    openEncryptedModelicaLibrary(fileInfo.absoluteFilePath(), encoding, showProgress, skipAddRecentFile);
  } else if (fileInfo.suffix().compare("ssp") == 0 && !loadExternalModel) {
    openOMSModelFile(fileInfo, showProgress, skipAddRecentFile);
  } else if (fileInfo.isDir()) {
    openDirectory(fileInfo, showProgress, skipAddRecentFile);
  } else {
    openTextFile(fileInfo, showProgress, skipAddRecentFile);
  }
}

/*!
 * \brief LibraryWidget::openModelicaFile
 * Opens a Modelica file and creates a LibraryTreeItem for it.
 * \param fileName
 * \param encoding
 * \param showProgress
 * \param secondAttempt - If true then do not try to resolve the loaded libraries conflicts.
 * \param row - insert position for the new LibraryTreeItem.
 */
void LibraryWidget::openModelicaFile(QString fileName, QString encoding, bool showProgress, bool secondAttempt, int row, bool skipAddRecentFile)
{
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->showMessage(QString(Helper::loading).append(": ").append(fileName));
  }
  if (!skipAddRecentFile) {
    MainWindow::instance()->addRecentFile(fileName, encoding);
  }
  /* Call parseFile with printErrors = false to skip printing errors in the MessagesWidget
   * we will add the errors after loading the file as text file so the errors are linked properly.
   */
  QStringList classesList = MainWindow::instance()->getOMCProxy()->parseFile(fileName, encoding, false);
  if (!classesList.isEmpty()) {
    if (multipleTopLevelClasses(classesList, fileName)) {
      if (showProgress) {
        MainWindow::instance()->getStatusBar()->clearMessage();
      }
      return;
    }
    QStringList existingmodelsList;
    bool existModel = false;
    // check if the model already exists
    foreach(QString model, classesList) {
      if (mpLibraryTreeModel->findLibraryTreeItemOneLevel(model)) {
        existingmodelsList.append(model);
        existModel = true;
      }
    }
    // if existModel is true, show user an error message
    if (existModel) {
      QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
      pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::information));
      pMessageBox->setIcon(QMessageBox::Information);
      pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
      pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(fileName)));
      pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES))
                                      .arg(existingmodelsList.join(",")).append("\n")
                                      .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg(fileName)));
      pMessageBox->setStandardButtons(QMessageBox::Ok);
      pMessageBox->exec();
    } else { // if no conflicting model found then just load the file simply
      setLoadingLibraries(true);
      QStringList classes = MainWindow::instance()->getOMCProxy()->getClassNames();
      /* load the file in OMC
       * Same as parseFile above, call loadFile with printErrors = false to skip printing errors in the MessagesWidget
       */
      if (MainWindow::instance()->getOMCProxy()->loadFile(fileName, encoding, true, true, false, false, false)) {
        if (isConflictWithLoadedLibraries(classes)) {
          if (secondAttempt) {
            // clear loadModelCallback classes
            mAutoLoadedLibrariesList.clear();
            // cancel loading the library
            LibraryWidget::cancelLoadingLibraries(classes);
            // show error message
            MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                                  tr("Unable to load %1. See messages above for more details.").arg(classesList.join(",")),
                                                                  Helper::scriptingKind, Helper::errorLevel));
          } else {
            if (resolveConflictWithLoadedLibraries(classesList.join(","), classes)) {
              openModelicaFile(fileName, encoding, showProgress, true, -1, skipAddRecentFile);
            }
          }
        } else {
          // create library tree nodes for loaded models
          int progressvalue = 0;
          if (showProgress) {
            MainWindow::instance()->getProgressBar()->setRange(0, classesList.size());
            MainWindow::instance()->showProgressBar();
          }
          foreach (QString model, classesList) {
            mpLibraryTreeModel->createLibraryTreeItem(model, mpLibraryTreeModel->getRootLibraryTreeItem(), true, false, true, row);
            if (showProgress) {
              MainWindow::instance()->getProgressBar()->setValue(++progressvalue);
            }
          }
          if (showProgress) {
            MainWindow::instance()->hideProgressBar();
          }
        }
      } else {
        openModelicaFileHelper(fileName, encoding, showProgress, false, row);
      }
      setLoadingLibraries(false);
    }
  } else {
    openModelicaFileHelper(fileName, encoding, showProgress, true, row);
  }
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->clearMessage();
  }
  refreshLibraryFileWatcher();
}

/*!
 * \brief LibraryWidget::openEncryptedModelicaLibrary
 * Opens the encrypted library package.
 * \param fileName
 * \param encoding
 * \param showProgress
 */
void LibraryWidget::openEncryptedModelicaLibrary(QString fileName, QString encoding, bool showProgress, bool skipAddRecentFile)
{
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->showMessage(QString(Helper::loading).append(": ").append(fileName));
  }

  // create unique directory to extract .mol contents
  QFileInfo fileInfo(fileName);
  QString tempDirectoryPath = Utilities::tempDirectory();
  QString outputDirectory = QString("%1/%2%3").arg(Utilities::tempDirectory(), fileInfo.baseName(), QDateTime::currentDateTime().toString("yyyyMMddhhmmsszzz"));
  if (!QDir().exists(outputDirectory)) {
    QDir().mkpath(outputDirectory);
    MainWindow::instance()->mMOLDirectoriesList.append(outputDirectory);
    tempDirectoryPath = outputDirectory;
  }

  QStringList classesList = MainWindow::instance()->getOMCProxy()->parseEncryptedPackage(fileName, tempDirectoryPath);
  if (!classesList.isEmpty()) {
    if (multipleTopLevelClasses(classesList, fileName)) {
      if (showProgress) {
        MainWindow::instance()->getStatusBar()->clearMessage();
      }
      return;
    }
    QStringList existingmodelsList;
    bool existModel = false;
    // check if the model already exists
    foreach(QString model, classesList) {
      if (mpLibraryTreeModel->findLibraryTreeItemOneLevel(model)) {
        existingmodelsList.append(model);
        existModel = true;
      }
    }
    // if existModel is true, show user an error message
    if (existModel) {
      QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
      pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::information));
      pMessageBox->setIcon(QMessageBox::Information);
      pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
      pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(fileName)));
      pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES))
                                      .arg(existingmodelsList.join(",")).append("\n")
                                      .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg(fileName)));
      pMessageBox->setStandardButtons(QMessageBox::Ok);
      pMessageBox->exec();
    } else { // if no conflicting model found then just load the file simply
      setLoadingLibraries(true);
      // load the encrypted package in OMC
      // we pass true for skipUnzip as we have alredy extracted mol with parseEncryptedPackage earlier.
      if (MainWindow::instance()->getOMCProxy()->loadEncryptedPackage(fileName, tempDirectoryPath, true)) {
        // create library tree nodes for loaded models
        int progressvalue = 0;
        if (showProgress) {
          MainWindow::instance()->getProgressBar()->setRange(0, classesList.size());
          MainWindow::instance()->showProgressBar();
        }
        foreach (QString model, classesList) {
          mpLibraryTreeModel->createLibraryTreeItem(model, mpLibraryTreeModel->getRootLibraryTreeItem(), true, true, true, -1, true);
          if (showProgress) {
            MainWindow::instance()->getProgressBar()->setValue(++progressvalue);
          }
        }
        if (!skipAddRecentFile) {
          MainWindow::instance()->addRecentFile(fileName, encoding);
        }
        if (showProgress) {
          MainWindow::instance()->hideProgressBar();
        }
      }
      setLoadingLibraries(false);
    }
  }
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->clearMessage();
  }
}

/*!
 * \brief LibraryWidget::openTextFile
 * Opens a text file and creates a LibraryTreeItem for it.
 * \param fileInfo
 * \param showProgress
 * \param skipAddRecentFile - if true then do not add the file to recent files list.
 * \param row
 */
void LibraryWidget::openTextFile(QFileInfo fileInfo, bool showProgress, bool skipAddRecentFile, int row)
{
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->showMessage(QString(Helper::loading).append(": ").append(fileInfo.absoluteFilePath()));
  }
  // check if the file is already loaded.
  for (int i = 0; i < mpLibraryTreeModel->getRootLibraryTreeItem()->childrenSize(); ++i) {
    LibraryTreeItem *pLibraryTreeItem = mpLibraryTreeModel->getRootLibraryTreeItem()->child(i);
    if (pLibraryTreeItem && pLibraryTreeItem->getFileName().compare(fileInfo.absoluteFilePath()) == 0) {
      QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
      pMessageBox->setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, Helper::information));
      pMessageBox->setIcon(QMessageBox::Information);
      pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
      pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(fileInfo.absoluteFilePath())));
      pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES))
                                      .arg(fileInfo.fileName()).append("\n")
                                      .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg(fileInfo.absoluteFilePath())));
      pMessageBox->setStandardButtons(QMessageBox::Ok);
      pMessageBox->exec();
      if (showProgress) {
        MainWindow::instance()->getStatusBar()->clearMessage();
      }
      return;
    }
  }

  if (fileInfo.suffix().compare(QStringLiteral("crml")) == 0 && !MainWindow::instance()->isCRMLEnabled()) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, GUIMessages::getMessage(GUIMessages::CRML_SUPPORT),
                                                          Helper::scriptingKind, Helper::errorLevel));
  } else {
    // create a LibraryTreeItem for new loaded file.
    LibraryTreeItem *pLibraryTreeItem = mpLibraryTreeModel->createLibraryTreeItem(LibraryTreeItem::Text, fileInfo.fileName(), fileInfo.absoluteFilePath(),
                                                                                  fileInfo.absoluteFilePath(), true, false, mpLibraryTreeModel->getRootLibraryTreeItem(), row);
    if (pLibraryTreeItem) {
      mpLibraryTreeModel->readLibraryTreeItemClassText(pLibraryTreeItem);
      refreshLibraryFileWatcher();
      if (!skipAddRecentFile) {
        MainWindow::instance()->addRecentFile(fileInfo.absoluteFilePath(), Helper::utf8);
      }
    }
  }
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->clearMessage();
  }
}

/*!
 * \brief LibraryWidget::openOMSModelFile
 * Opens a OMSimulator model file and creates a LibraryTreeItem for it.
 * \param fileInfo
 * \param showProgress
 */
void LibraryWidget::openOMSModelFile(QFileInfo fileInfo, bool showProgress, bool skipAddRecentFile)
{
#if defined(__EMSCRIPTEN__)
  // SSP files are handled by OMSimulator, which the web version does not have yet.
  Q_UNUSED(showProgress);
  Q_UNUSED(skipAddRecentFile);
  QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
  pMessageBox->setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, Helper::information));
  pMessageBox->setIcon(QMessageBox::Information);
  pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
  pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(fileInfo.fileName())));
  pMessageBox->setInformativeText(tr("Opening SSP files is not yet supported in the web version of OMEdit. "
                                     "Use the desktop version of OMEdit to open %1.").arg(fileInfo.fileName()));
  pMessageBox->setStandardButtons(QMessageBox::Ok);
  pMessageBox->open();
  return;
#endif
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->showMessage(QString(Helper::loading).append(": ").append(fileInfo.absoluteFilePath()));
  }
  // load the model in OMSimulator
  QString modelName;
  bool success = OMSProxy::instance()->loadModel(fileInfo.absoluteFilePath(), modelName);
  if (!success) {
    // loadModel fails when the model is already loaded in the server
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::information));
    pMessageBox->setIcon(QMessageBox::Information);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(fileInfo.absoluteFilePath())));
    pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES))
                                    .arg(modelName).append("\n")
                                    .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg(fileInfo.absoluteFilePath())));
    pMessageBox->setStandardButtons(QMessageBox::Ok);
    pMessageBox->exec();
    if (showProgress) {
      MainWindow::instance()->getStatusBar()->clearMessage();
    }
    return;
  }
  // create a LibraryTreeItem
  LibraryTreeItem *pLibraryTreeItem = 0;
  pLibraryTreeItem = mpLibraryTreeModel->createLibraryTreeItem(modelName, modelName, fileInfo.absoluteFilePath(), true, mpLibraryTreeModel->getRootLibraryTreeItem());
  // add the item to recent files list
  if (pLibraryTreeItem && !skipAddRecentFile) {
    MainWindow::instance()->addRecentFile(fileInfo.absoluteFilePath(), Helper::utf8);
  }
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->clearMessage();
  }
}

/*!
 * \brief LibraryWidget::openDirectory
 * Opens the directory and starts creating LibraryTreeItems for it.
 * \param fileInfo
 * \param showProgress
 * \param skipAddRecentFile - if true then do not add the file to recent files list.
 * \param row
 */
void LibraryWidget::openDirectory(QFileInfo fileInfo, bool showProgress, bool skipAddRecentFile, int row)
{
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->showMessage(QString(Helper::loading).append(": ").append(fileInfo.absoluteFilePath()));
  }
  // check if the file is already loaded.
  for (int i = 0; i < mpLibraryTreeModel->getRootLibraryTreeItem()->childrenSize(); ++i) {
    LibraryTreeItem *pLibraryTreeItem = mpLibraryTreeModel->getRootLibraryTreeItem()->child(i);
    if (pLibraryTreeItem && pLibraryTreeItem->getName().compare(fileInfo.fileName()) == 0) {
      QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
      pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::information));
      pMessageBox->setIcon(QMessageBox::Information);
      pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
      pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(fileInfo.absoluteFilePath())));
      pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES))
                                      .arg(fileInfo.fileName()).append("\n")
                                      .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg(fileInfo.absoluteFilePath())));
      pMessageBox->setStandardButtons(QMessageBox::Ok);
      pMessageBox->exec();
      if (showProgress) {
        MainWindow::instance()->getStatusBar()->clearMessage();
      }
      return;
    }
  }
  // create a LibraryTreeItem for new loaded file.
  mpLibraryTreeModel->createLibraryTreeItems(fileInfo, mpLibraryTreeModel->getRootLibraryTreeItem(), row);
  refreshLibraryFileWatcher();
  if (!skipAddRecentFile) {
    MainWindow::instance()->addRecentFile(fileInfo.absoluteFilePath(), Helper::utf8);
  }
  if (showProgress) {
    MainWindow::instance()->getStatusBar()->clearMessage();
  }
}

/*!
 * \brief LibraryWidget::parseAndLoadModelicaText
 * Parses and loads the Modelica text and creates a LibraryTreeItems based on the text.
 * \param modelText
 */
void LibraryWidget::parseAndLoadModelicaText(QString modelText)
{
  QStringList classNames = MainWindow::instance()->getOMCProxy()->parseString(modelText, "");
  if (classNames.size() == 0) {
    return;
  }
  // if user is defining multiple top level classes.
  if (classNames.size() > 1) {
    QMessageBox::critical(MainWindow::instance(), QString(Helper::applicationName).append(" - ").append(Helper::error),
                          QString(GUIMessages::getMessage(GUIMessages::MULTIPLE_TOP_LEVEL_CLASSES)).arg("").arg(classNames.join(",")),
                          QMessageBox::Ok);
    return;
  }
  QString className = classNames.at(0);
  bool existModel = mpLibraryTreeModel->findLibraryTreeItemOneLevel(className);
  // check if existModel is true
  if (existModel) {
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::information));
    pMessageBox->setIcon(QMessageBox::Information);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_MODEL).arg("")));
    pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES))
                                    .arg(className).append("\n")
                                    .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg("")));
    pMessageBox->setStandardButtons(QMessageBox::Ok);
    pMessageBox->exec();
  } else {  // if no conflicting model found then just load the file simply
    setLoadingLibraries(true);
    // load the model text in OMC
    if (MainWindow::instance()->getOMCProxy()->loadString(modelText, className)) {
      QString modelName = StringHandler::getLastWordAfterDot(className);
      QString parentName = StringHandler::removeLastWordAfterDot(className);
      LibraryTreeItem *pParentLibraryTreeItem = 0;
      if (parentName.isEmpty() || (modelName.compare(parentName) == 0)) {
        pParentLibraryTreeItem = mpLibraryTreeModel->getRootLibraryTreeItem();
      } else {
        pParentLibraryTreeItem = mpLibraryTreeModel->findLibraryTreeItem(parentName);
      }
      mpLibraryTreeModel->createLibraryTreeItem(modelName, pParentLibraryTreeItem, false, false, true);
    }
    setLoadingLibraries(false);
  }
}

/*!
 * \brief LibraryWidget::saveFile
 * Saves the file with contents.
 * \param fileName
 * \param contents
 * \return
 */
bool LibraryWidget::saveFile(QString fileName, QString contents)
{
  const QString absoluteFilePath = QDir::cleanPath(QFileInfo(fileName).absoluteFilePath());
  if (mpLibraryFileWatcher && mpLibraryFileWatcher->hasChangedSinceSnapshot(fileName)) {
    mExternallyChangedFiles.insert(absoluteFilePath);
  }
  if (mExternallyChangedFiles.contains(absoluteFilePath)) {
    // Do not interrupt another application with an auto save prompt. The auto save timer tries again.
    if (mAutoSaving
        && (QApplication::applicationState() != Qt::ApplicationActive
            || !MainWindow::instance()->isActiveWindow() || MainWindow::instance()->isMinimized())) {
      return false;
    }
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, tr("Warning")));
    pMessageBox->setIcon(QMessageBox::Warning);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(tr("The file <b>%1</b> changed or was deleted on disk after OMEdit loaded it.").arg(Utilities::escapeForHtmlNonSecure(fileName)));
    pMessageBox->setInformativeText(tr("Saving now overwrites the changes made outside OMEdit. Do you want to overwrite the file?"));
    pMessageBox->setStandardButtons(QMessageBox::Yes | QMessageBox::No);
    pMessageBox->setDefaultButton(QMessageBox::No);
    if (pMessageBox->exec() != QMessageBox::Yes) {
      return false;
    }
  }

  // set the BOM settings
  QComboBox *pBOMComboBox = OptionsDialog::instance()->getTextEditorPage()->getBOMComboBox();
  Utilities::BomMode bomMode = (Utilities::BomMode)pBOMComboBox->itemData(pBOMComboBox->currentIndex()).toInt();
  bool bom = false;
  switch (bomMode) {
    case Utilities::AlwaysAddBom:
      bom = true;
      break;
    case Utilities::KeepBom:
      bom = Utilities::detectBOM(fileName);
      break;
    case Utilities::AlwaysDeleteBom:
    default:
      bom = false;
      break;
  }
  // set the line ending format
  QString newContents;
  QComboBox *pLineEndingComboBox = OptionsDialog::instance()->getTextEditorPage()->getLineEndingComboBox();
  Utilities::LineEndingMode lineEndingMode = (Utilities::LineEndingMode)pLineEndingComboBox->itemData(pLineEndingComboBox->currentIndex()).toInt();
  QTextStream crlfTextStream(&contents);
  switch (lineEndingMode) {
    case Utilities::CRLFLineEnding:
      while (!crlfTextStream.atEnd()) {
        newContents += crlfTextStream.readLine() + "\r\n";
      }
      break;
    case Utilities::LFLineEnding:
      newContents = contents;
      newContents.replace(QLatin1String("\r\n"), QLatin1String("\n"));
    default:
      break;
  }
  /* Issue #12567
   * Try to remove the file if it already exists since Windows can't handle case sensitive file names.
   * So if we already have `a.mo` and wants to save it as `A.mo` then the file is saved with new contents but the filename remains `a.mo`
   */
#ifdef Q_OS_WIN
  if (QFile::exists(fileName)) {
    QFile::remove(fileName);
  }
#endif
  // open the file for writing
  QFile file(fileName);
  if (file.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
    QTextStream textStream(&file);
    // set to UTF-8
    textStream.setEncoding(QStringConverter::Utf8);
    textStream.setGenerateByteOrderMark(bom);
    textStream << newContents;
    file.close();
    ignoreFileChange(fileName);
    emit fileSaved(fileName);
    return true;
  } else {
    QString msg = GUIMessages::getMessage(GUIMessages::ERROR_OCCURRED)
        .arg(GUIMessages::getMessage(GUIMessages::UNABLE_TO_SAVE_FILE)
             .arg(fileName).arg(file.errorString()));
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::errorLevel));
    return false;
  }
}

/*!
 * \brief LibraryWidget::ignoreFileChange
 * Records the current state of a file that OMEdit has just written or renamed.
 * \param filePath
 */
void LibraryWidget::ignoreFileChange(const QString &filePath)
{
  if (mpLibraryFileWatcher) {
    mpLibraryFileWatcher->ignorePath(filePath);
  }
  mExternallyChangedFiles.remove(QDir::cleanPath(QFileInfo(filePath).absoluteFilePath()));
}

/*!
 * \brief LibraryWidget::resyncLibraryFileWatcher
 * Reads the watched files again after OMEdit changed the tree on disk in a way
 * that does not map to a single file, so the change is not reported back.
 */
void LibraryWidget::resyncLibraryFileWatcher()
{
  if (!mpLibraryFileWatcher) {
    return;
  }
  refreshLibraryFileWatcher();
  mpLibraryFileWatcher->resync();
}

/*!
 * \brief LibraryWidget::saveLibraryTreeItem
 * Saves the LibraryTreeItem
 * \param pLibraryTreeItem
 * \param skipValidate
 * \return
 */
bool LibraryWidget::saveLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool skipValidate)
{
  if (pLibraryTreeItem->getModelWidget()) {
    pLibraryTreeItem->getModelWidget()->processPendingModelUpdate();
  }
  bool result = false;
  MainWindow::instance()->getStatusBar()->showMessage(tr("Saving %1").arg(pLibraryTreeItem->getNameStructure()));
  MainWindow::instance()->showProgressBar();
  if (pLibraryTreeItem->isModelica()) {
    /* if user has done some changes in the Modelica text view then save & validate it in the AST before saving it to file. */
    if (!skipValidate && pLibraryTreeItem->getModelWidget() && !pLibraryTreeItem->getModelWidget()->validateText(&pLibraryTreeItem)) {
      return false;
    }
    result = saveModelicaLibraryTreeItem(pLibraryTreeItem, false);
  } else if (pLibraryTreeItem->isText()) {
    result = saveTextLibraryTreeItem(pLibraryTreeItem, false);
  } else if (pLibraryTreeItem->isSSP()) {
    if (pLibraryTreeItem->isTopLevel()) {
      /* if user has done some changes in the OMSimulator text view then save & validate it before saving it to file. */
      if (pLibraryTreeItem->getModelWidget() && !pLibraryTreeItem->getModelWidget()->validateText(&pLibraryTreeItem)) {
        return false;
      }
      result = saveOMSLibraryTreeItem(pLibraryTreeItem);
    } else {
      result = saveLibraryTreeItem(pLibraryTreeItem->parent());
      return result;
    }
  } else {
    QMessageBox::information(this, Helper::applicationName + " - " + Helper::error, GUIMessages::getMessage(GUIMessages::ERROR_OCCURRED)
                             .arg(tr("Unable to save the file, unknown library type.")), QMessageBox::Ok);
    result = false;
  }
  /* Ticket #4788. Add the file to the recent files list. */
  if (result) {
    // A new class has no file name until it is saved.
    refreshLibraryFileWatcher();
    QString topLevelLibraryTreeItemName = StringHandler::getFirstWordBeforeDot(pLibraryTreeItem->getNameStructure());
    LibraryTreeItem *pTopLevelLibraryTreeItem = mpLibraryTreeModel->findLibraryTreeItem(topLevelLibraryTreeItemName);
    // Ticket #4987. Only add the top level model/package to recent files list.
    if (pLibraryTreeItem->isTopLevel() ||
        (pTopLevelLibraryTreeItem && pLibraryTreeItem->getFileName().compare(pTopLevelLibraryTreeItem->getFileName()) == 0)) {
      QFileInfo fileInfo(pLibraryTreeItem->getFileName());
      MainWindow::instance()->addRecentFile(fileInfo.absoluteFilePath(), Helper::utf8);
    }
    // Saving into a mounted cloud folder has only written the working copy; what
    // makes it saved is the push.
    const CloudMount mount = CloudMountManager::instance()->mountForPath(pLibraryTreeItem->getFileName());
    if (mount.isValid() && mount.autoPush) {
      MainWindow::instance()->pushMountInBackground(mount.mountId);
    }
  }
  MainWindow::instance()->getStatusBar()->clearMessage();
  MainWindow::instance()->hideProgressBar();
  return result;
}

/*!
 * \brief LibraryWidget::saveAsLibraryTreeItem
 * Save a copy of the class in a new file.
 * \param pLibraryTreeItem
 * \return
 */
void LibraryWidget::saveAsLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  pLibraryTreeItem->getModelWidget()->processPendingModelUpdate();
  /* if user has done some changes in the Modelica text view then save & validate it in the AST before saving it to file. */
  if (pLibraryTreeItem->getModelWidget() && !pLibraryTreeItem->getModelWidget()->validateText(&pLibraryTreeItem)) {
    return;
  }
  if (pLibraryTreeItem->isModelica()) {
    if (pLibraryTreeItem->isSaveFolderStructure()) {
      QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::error), tr("Save As is not possible for a Modelica package that is saved as a directory hierarchy."), QMessageBox::Ok);
    } else {
      saveModelicaLibraryTreeItem(pLibraryTreeItem, true);
    }
  } else if (pLibraryTreeItem->isSSP()) {
    if (pLibraryTreeItem->isTopLevel()) {
      saveAsOMSLibraryTreeItem(pLibraryTreeItem);
    } else {
      saveAsLibraryTreeItem(pLibraryTreeItem->parent());
    }
  } else if (pLibraryTreeItem->isText()) {
    saveTextLibraryTreeItem(pLibraryTreeItem, true);
  } else {
    QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::error), GUIMessages::getMessage(GUIMessages::ERROR_OCCURRED)
                             .arg(tr("Unable to save the file, unknown library type.")), QMessageBox::Ok);
  }
  refreshLibraryFileWatcher();
}

/*!
 * \brief LibraryWidget::saveTotalLibraryTreeItem
 * Save class with all used classes.
 * \param pLibraryTreeItem
 * \return
 */
void LibraryWidget::saveTotalLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  pLibraryTreeItem->getModelWidget()->processPendingModelUpdate();
  MainWindow::instance()->getStatusBar()->showMessage(tr("Saving %1").arg(pLibraryTreeItem->getNameStructure()));
  MainWindow::instance()->showProgressBar();
  saveTotalLibraryTreeItemHelper(pLibraryTreeItem);
  MainWindow::instance()->getStatusBar()->clearMessage();
  MainWindow::instance()->hideProgressBar();
}

/*!
 * \brief LibraryWidget::openLibraryTreeItem
 * Opens a ModelWidget associated with the LibraryTreeItem.
 * \param nameStructure
 */
void LibraryWidget::openLibraryTreeItem(QString nameStructure)
{
  LibraryTreeItem *pLibraryTreeItem = mpLibraryTreeModel->findLibraryTreeItem(nameStructure);
  if (pLibraryTreeItem) {
    mpLibraryTreeModel->showModelWidget(pLibraryTreeItem);
  } else {
    // show error message
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Failed to find the class <b>%1</b>.").arg(nameStructure),
                                                          Helper::scriptingKind, Helper::errorLevel));
  }
}

/*!
 * \brief LibraryWidget::loadAutoLoadedLibrary
 * Load the automatically loaded libraries.
 * \param modelName
 */
void LibraryWidget::loadAutoLoadedLibrary(const QString &modelName)
{
  mAutoLoadedLibrariesList.append(modelName);
  mAutoLoadedLibrariesTimer.start();
}

/*!
 * \brief LibraryWidget::setLoadingLibraries
 * Sets the loading libraries flag.
 * If flag is false then see if any model needs update because of it.
 * \param loadingLibraries
 */
void LibraryWidget::setLoadingLibraries(bool loadingLibraries)
{
  mLoadingLibraries = loadingLibraries;
  // if we finish loading libraries then see if any model needs update because of it.
  if (!loadingLibraries) {
    reDrawModelsToUpdate();
    refreshLibraryFileWatcher();
    processPendingLibraryFileWatcherChanges();
  }
}

/*!
 * \brief LibraryWidget::setCreatingAutoLoadedLibrary
 * Sets the creating auto loaded library flag.
 * If flag is false then see if any model needs update because of it.
 * \param creatingAutoLoadedLibrary
 */
void LibraryWidget::setCreatingAutoLoadedLibrary(bool creatingAutoLoadedLibrary)
{
  mCreatingAutoLoadedLibrary = creatingAutoLoadedLibrary;
  if (!creatingAutoLoadedLibrary) {
    reDrawModelsToUpdate();
    refreshLibraryFileWatcher();
    processPendingLibraryFileWatcherChanges();
  }
}

/*!
 * \brief LibraryWidget::multipleTopLevelClasses
 * Checks if we have more than one classes in the list.
 * \param classesList
 * \param fileName
 * \return
 */
bool LibraryWidget::multipleTopLevelClasses(const QStringList &classesList, const QString &fileName)
{
  /*
    Only allow loading of files that has just one nonstructured entity.
    From Modelica specs section 13.2.2.2,
    "A nonstructured entity [e.g. the file A.mo] shall contain only a stored-definition that defines a class [A] with a name
     matching the name of the nonstructured entity."
    */
  if (classesList.size() > 1) {
    QMessageBox *pMessageBox = new QMessageBox(MainWindow::instance());
    pMessageBox->setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, Helper::error));
    pMessageBox->setIcon(QMessageBox::Critical);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(fileName)));
    pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::MULTIPLE_TOP_LEVEL_CLASSES)).arg(fileName).arg(classesList.join(",")));
    pMessageBox->setStandardButtons(QMessageBox::Ok);
    pMessageBox->exec();
    return true;
  }
  return false;
}

/*!
 * \brief LibraryWidget::openModelicaFileHelper
 * Helper function for LibraryWidget::openModelicaFile
 * Handles the case when parseFile or loadFile fails.
 * Loads the file/directory as text files and let the user fix the errors.
 * \param fileName
 * \param encoding
 * \param showProgress
 * \param parse - Use parseFile when true otherwise use loadFile.
 * \param row
 */
void LibraryWidget::openModelicaFileHelper(QString fileName, QString encoding, bool showProgress, bool parse, int row)
{
  QFileInfo fileInfo(fileName);
  if (fileInfo.fileName().compare(QStringLiteral("package.mo")) == 0) {
    openDirectory(QFileInfo(fileInfo.absoluteDir().path()), showProgress, true, row);
  } else {
    openTextFile(fileInfo, showProgress, true, row);
  }
  // Call parseFile/loadFile again to show the clickable errors in MessagesWidget
  if (parse) {
    MainWindow::instance()->getOMCProxy()->parseFile(fileName, encoding);
  } else {
    MainWindow::instance()->getOMCProxy()->loadFile(fileName, encoding);
  }
}

/*!
 * \brief LibraryWidget::saveModelicaLibraryTreeItem
 * Saves a Modelica LibraryTreeItem.
 * \param pLibraryTreeItem
 * \param saveAs
 * \return
 */
bool LibraryWidget::saveModelicaLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool saveAs)
{
  bool result = false;
  // if some file within folder structure package is changed and has valid file path then we should only save it.
  pLibraryTreeItem = mpLibraryTreeModel->getContainingFileParentLibraryTreeItem(pLibraryTreeItem);
  if (pLibraryTreeItem->isFilePathValid() && mpLibraryTreeModel->getContainingFileParentLibraryTreeItem(pLibraryTreeItem) == pLibraryTreeItem) {
    result = saveModelicaLibraryTreeItemHelper(pLibraryTreeItem, saveAs);
  } else {
    QString topLevelClassName = StringHandler::getFirstWordBeforeDot(pLibraryTreeItem->getNameStructure());
    LibraryTreeItem *pTopLevelLibraryTreeItem = mpLibraryTreeModel->findLibraryTreeItem(topLevelClassName);
    result = saveModelicaLibraryTreeItemHelper(pTopLevelLibraryTreeItem, saveAs);
  }
  return result;
}

/*!
 * \brief LibraryWidget::saveModelicaLibraryTreeItemHelper
 * Helper function for LibraryWidget::saveModelicaLibraryTreeItem()
 * \param pLibraryTreeItem
 * \param saveAs
 * \return
 */
bool LibraryWidget::saveModelicaLibraryTreeItemHelper(LibraryTreeItem *pLibraryTreeItem, bool saveAs)
{
  bool result = false;
  if (pLibraryTreeItem->isSaveInOneFile()) {
    result = saveModelicaLibraryTreeItemOneFile(pLibraryTreeItem, saveAs);
    if (result) {
      saveChildLibraryTreeItemsOneFile(pLibraryTreeItem);
    }
    if (pLibraryTreeItem->parent() && pLibraryTreeItem->parent()->isSaveFolderStructure()) {
      saveModelicaLibraryTreeItemFolder(pLibraryTreeItem->parent());
    }
  } else {
    result = saveModelicaLibraryTreeItemFolder(pLibraryTreeItem);
    if (result) {
      for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
        // if any child is saved in package.mo then only mark it saved and update its information because it should be already saved.
        LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->child(i);
        if (pLibraryTreeItem->getFileName().compare(pChildLibraryTreeItem->getFileName()) == 0) {
          saveChildLibraryTreeItemsOneFileHelper(pChildLibraryTreeItem);
          saveChildLibraryTreeItemsOneFile(pChildLibraryTreeItem);
        } else {
          saveModelicaLibraryTreeItemHelper(pChildLibraryTreeItem, saveAs);
        }
      }
    }
  }
  return result;
}

/*!
 * \brief LibraryWidget::saveModelicaLibraryTreeItemOneFile
 * Saves a Modelica LibraryTreeItem in one file.
 * \param pLibraryTreeItem
 * \param saveAs
 * \return
 */
bool LibraryWidget::saveModelicaLibraryTreeItemOneFile(LibraryTreeItem *pLibraryTreeItem, bool saveAs)
{
  if (!pLibraryTreeItem->isSaved() || saveAs) {
    MainWindow::instance()->getStatusBar()->showMessage(tr("Saving %1").arg(pLibraryTreeItem->getNameStructure()));
    QString fileName;
    if (pLibraryTreeItem->isTopLevel() && (!pLibraryTreeItem->isFilePathValid() || saveAs)) {
      QString name = pLibraryTreeItem->getName();
      fileName = StringHandler::getSaveFileName(this, tr("%1 - Save %2 %3 as Modelica File").arg(Helper::applicationName)
                                                .arg(pLibraryTreeItem->mClassInformation.restriction).arg(pLibraryTreeItem->getName()), NULL,
                                                "", NULL, "mo", &name);
      if (fileName.isEmpty()) { // if user press ESC
        return false;
      }
    } else if (pLibraryTreeItem->isFilePathValid()
               && pLibraryTreeItem->parent()
               && !pLibraryTreeItem->parent()->isSaveFolderStructure()) {
      fileName = pLibraryTreeItem->getFileName();
    } else {
      QFileInfo fileInfo(pLibraryTreeItem->parent()->getFileName());
      fileName = QString("%1/%2.mo").arg(fileInfo.absoluteDir().absolutePath()).arg(pLibraryTreeItem->getName());
    }
    // save the class
    QString contents;
    if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->getEditor()) {
      contents = pLibraryTreeItem->getModelWidget()->getEditor()->getPlainTextEdit()->toPlainText();
    } else {
      contents = pLibraryTreeItem->getClassText(mpLibraryTreeModel);
    }
    if (saveFile(fileName, contents)) {
      /* mark the file as saved and update the labels. */
      pLibraryTreeItem->setIsSaved(true);
      pLibraryTreeItem->setFileName(fileName);
      pLibraryTreeItem->mClassInformation.fileName = fileName;
      MainWindow::instance()->getOMCProxy()->setSourceFile(pLibraryTreeItem->getNameStructure(), fileName);
      if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->isLoadedWidgetComponents()) {
        pLibraryTreeItem->getModelWidget()->setWindowTitle(pLibraryTreeItem->getName());
        pLibraryTreeItem->getModelWidget()->setModelFilePathLabel(fileName);
      }
      mpLibraryTreeModel->updateLibraryTreeItem(pLibraryTreeItem);
#if defined(__EMSCRIPTEN__)
      // A file inside a cloud mount is uploaded by the sync engine; handing the
      // user a download of it as well would be wrong.
      if (!isInsideCloudMount(fileName)) {
        WasmLocalFiles::download(fileName);
      }
#endif
    } else {
      return false;
    }
  }
  return true;
}

/*!
 * \brief LibraryWidget::saveChildLibraryTreeItemsOneFile
 * Updates the LibraryTreeItem children to be saved in one file as their parent.
 * \param pLibraryTreeItem
 */
void LibraryWidget::saveChildLibraryTreeItemsOneFile(LibraryTreeItem *pLibraryTreeItem)
{
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
    LibraryTreeItem *pChildLibraryTreeItem = pLibraryTreeItem->child(i);
    saveChildLibraryTreeItemsOneFileHelper(pChildLibraryTreeItem);
    saveChildLibraryTreeItemsOneFile(pChildLibraryTreeItem);
  }
}

/*!
 * \brief LibraryWidget::saveChildLibraryTreeItemsOneFileHelper
 * Helper function for LibraryWidget::saveChildLibraryTreeItemsOneFile()
 * \param pLibraryTreeItem
 */
void LibraryWidget::saveChildLibraryTreeItemsOneFileHelper(LibraryTreeItem *pLibraryTreeItem)
{
  pLibraryTreeItem->setIsSaved(true);
  pLibraryTreeItem->setFileName(pLibraryTreeItem->parent()->getFileName());
  pLibraryTreeItem->mClassInformation.fileName = pLibraryTreeItem->parent()->getFileName();
  MainWindow::instance()->getOMCProxy()->setSourceFile(pLibraryTreeItem->getNameStructure(), pLibraryTreeItem->parent()->getFileName());
  if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->isLoadedWidgetComponents()) {
    pLibraryTreeItem->getModelWidget()->setWindowTitle(pLibraryTreeItem->getName());
    pLibraryTreeItem->getModelWidget()->setModelFilePathLabel(pLibraryTreeItem->parent()->getFileName());
  }
  mpLibraryTreeModel->updateLibraryTreeItem(pLibraryTreeItem);
}

/*!
 * \brief LibraryWidget::saveModelicaLibraryTreeItemFolder
 * Saves a Modelica LibraryTreeItem in folder structure.
 * \param pLibraryTreeItem
 * \return
 */
bool LibraryWidget::saveModelicaLibraryTreeItemFolder(LibraryTreeItem *pLibraryTreeItem)
{
  if (!pLibraryTreeItem->isSaved()) {
    MainWindow::instance()->getStatusBar()->showMessage(tr("Saving %1").arg(pLibraryTreeItem->getNameStructure()));
    QString directoryName;
    QString fileName;
    if (pLibraryTreeItem->isTopLevel() && !pLibraryTreeItem->isFilePathValid()) {
      QString name = pLibraryTreeItem->getName();
      directoryName = StringHandler::getSaveFolderName(this, tr("%1 - Save %2 %3 as Modelica Directory").arg(Helper::applicationName)
                                                       .arg(pLibraryTreeItem->mClassInformation.restriction).arg(pLibraryTreeItem->getName()),
                                                       NULL, "Directory Files (*)", NULL, &name);
      if (directoryName.isEmpty()) {  // if user press ESC
        return false;
      }
      directoryName = directoryName.replace("\\", "/");
      fileName = QString("%1/package.mo").arg(directoryName);
    } else if (pLibraryTreeItem->isFilePathValid()) {
      fileName = pLibraryTreeItem->getFileName();
      QFileInfo fileInfo(fileName);
      directoryName = fileInfo.absoluteDir().absolutePath();
    } else {
      QFileInfo fileInfo(pLibraryTreeItem->parent()->getFileName());
      directoryName = QString("%1/%2").arg(fileInfo.absoluteDir().absolutePath()).arg(pLibraryTreeItem->getName());
      fileName = QString("%1/package.mo").arg(directoryName);
    }
    // create the folder
    if (!QDir().exists(directoryName)) {
      QDir().mkpath(directoryName);
    }
    // save the class
    QString contents;
    if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->getEditor()) {
      contents = pLibraryTreeItem->getModelWidget()->getEditor()->getPlainTextEdit()->toPlainText();
    } else {
      contents = pLibraryTreeItem->getClassText(mpLibraryTreeModel);
    }
    if (saveFile(fileName, contents)) {
      /* mark the file as saved and update the labels. */
      pLibraryTreeItem->setIsSaved(true);
      pLibraryTreeItem->setFileName(fileName);
      pLibraryTreeItem->mClassInformation.fileName = fileName;
      MainWindow::instance()->getOMCProxy()->setSourceFile(pLibraryTreeItem->getNameStructure(), fileName);
      if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->isLoadedWidgetComponents()) {
        pLibraryTreeItem->getModelWidget()->setWindowTitle(pLibraryTreeItem->getName());
        pLibraryTreeItem->getModelWidget()->setModelFilePathLabel(fileName);
      }
      mpLibraryTreeModel->updateLibraryTreeItem(pLibraryTreeItem);
#if defined(__EMSCRIPTEN__)
      // One download per file; the folder structure itself stays in the omc
      // filesystem for the session.
      // A file inside a cloud mount is uploaded by the sync engine; handing the
      // user a download of it as well would be wrong.
      if (!isInsideCloudMount(fileName)) {
        WasmLocalFiles::download(fileName);
      }
#endif
    } else {
      return false;
    }
    // read the package.order file if it already exists and rename any removed classes as class.bak-mo
    QFileInfo fileInfo(pLibraryTreeItem->getFileName());
    QFile file(QString("%1/package.order").arg(fileInfo.absoluteDir().absolutePath()));
    if (file.open(QIODevice::ReadOnly)) {
      QTextStream textStream(&file);
      while (!textStream.atEnd()) {
        QString currentLine = textStream.readLine();
        if (!currentLine.isEmpty()) { // ignore empty lines in package.order
          bool classExists = false;
          for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
            // Issue #12567. Compare case insensitive on Windows as `a` and `A` means the same thing.
#ifdef Q_OS_WIN
            if (pLibraryTreeItem->child(i)->getName().compare(currentLine, Qt::CaseInsensitive) == 0) {
#else // #ifdef Q_OS_WIN
            if (pLibraryTreeItem->child(i)->getName().compare(currentLine) == 0) {
#endif // #ifdef Q_OS_WIN
              classExists = true;
              break;
            }
          }
          if (!classExists) {
            const QString basePath = QString("%1/%2").arg(fileInfo.absoluteDir().absolutePath()).arg(currentLine);
            const bool isClassDirectory = QDir(basePath).exists();
            const QString classPath = isClassDirectory ? basePath + QStringLiteral("/package.mo") : basePath + QStringLiteral(".mo");
            const QString backupPath = classPath.left(classPath.length() - 3) + QStringLiteral(".bak-mo");
            const bool createBackup = OptionsDialog::instance()->getGeneralSettingsPage()->getCreateBackupFileCheckbox()->isChecked();
            if (createBackup) {
              QFile::rename(classPath, backupPath);
            } else if (isClassDirectory) {
              Utilities::removeDirectoryRecursively(basePath);
            } else {
              QFile::remove(classPath);
            }
            // Both paths are OMEdit's own doing, not an external change.
            ignoreFileChange(classPath);
            ignoreFileChange(backupPath);
            if (isClassDirectory && !createBackup) {
              ignoreFileChange(basePath);
            }
          }
        }
      }
      file.close();
    }
    // create a package.order file
    /* Ticket #4152. package.order should contain constants and classes.*/
    QStringList childClasses = MainWindow::instance()->getOMCProxy()->getClassNames(pLibraryTreeItem->getNameStructure(), false, false, false, false, true, true);
    const QString classesOrder = childClasses.isEmpty() ? "" : childClasses.join("\n") + "\n";
    // create a new package.order file
    saveFile(QString("%1/package.order").arg(fileInfo.absoluteDir().absolutePath()), classesOrder);
  }
  return true;
}

/*!
 * \brief LibraryWidget::saveTextLibraryTreeItem
 * Saves a Text LibraryTreeItem.
 * \param pLibraryTreeItem
 * \return
 */
bool LibraryWidget::saveTextLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool saveAs)
{
  // save all files recursively if it is a directory
  QFileInfo fileInfo(pLibraryTreeItem->getFileName());
  if (fileInfo.isDir()) {
    for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
      saveTextLibraryTreeItem(pLibraryTreeItem->child(i), saveAs);
    }
  }

  if (!pLibraryTreeItem->isSaved() || saveAs) {
    QString fileName;
    if (pLibraryTreeItem->getFileName().isEmpty() || saveAs) {
      QFileInfo fileInfo(pLibraryTreeItem->getFileName());
      QString name = fileInfo.completeBaseName();
      fileName = StringHandler::getSaveFileName(this, QString("%1 - %2").arg(Helper::applicationName, Helper::saveFile), NULL, "", NULL, fileInfo.suffix(), &name);
      if (fileName.isEmpty()) { // if user press ESC
        return false;
      }
    } else {
      fileName = pLibraryTreeItem->getFileName();
    }

    if (saveFile(fileName, pLibraryTreeItem->getModelWidget()->getEditor()->getPlainTextEdit()->toPlainText())) {
      // if saveAs and the new file location already exists then unload it
      if (saveAs) {
        LibraryTreeItem *pExistingLibraryTreeItem = mpLibraryTreeModel->findLibraryTreeItem(fileName);
        if (pExistingLibraryTreeItem) {
          mpLibraryTreeModel->unloadTextFile(pExistingLibraryTreeItem, false);
        }
      }
      /* mark the file as saved and update the labels. */
      pLibraryTreeItem->setIsSaved(true);
      pLibraryTreeItem->setFileName(fileName);
      QFileInfo fileInfo(pLibraryTreeItem->getFileName());
      pLibraryTreeItem->setName(fileInfo.fileName());
      pLibraryTreeItem->setNameStructure(fileName);
      if (pLibraryTreeItem->getModelWidget()) {
        pLibraryTreeItem->getModelWidget()->setWindowTitle(pLibraryTreeItem->getName());
        pLibraryTreeItem->getModelWidget()->setModelFilePathLabel(fileName);
      }
      mpLibraryTreeModel->updateLibraryTreeItem(pLibraryTreeItem);
#if defined(__EMSCRIPTEN__)
      // A file inside a cloud mount is uploaded by the sync engine; handing the
      // user a download of it as well would be wrong.
      if (!isInsideCloudMount(fileName)) {
        WasmLocalFiles::download(fileName);
      }
#endif
    } else {
      return false;
    }
  }
  return true;
}

/*!
 * \brief LibraryWidget::saveOMSLibraryTreeItem
 * Saves a OMSimualtor LibraryTreeItem.
 * \param pLibraryTreeItem
 * \return
 */
bool LibraryWidget::saveOMSLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  QString fileName;
  if (pLibraryTreeItem->getFileName().isEmpty()) {
    QString name = pLibraryTreeItem->getName();
    fileName = StringHandler::getSaveFileName(this, QString("%1 - %2").arg(Helper::applicationName, Helper::saveFile), NULL, "", NULL, "ssp", &name);
    if (fileName.isEmpty()) { // if user press ESC
      return false;
    }
  } else {
    fileName = pLibraryTreeItem->getFileName();
  }

  if (OMSProxy::instance()->saveModel(pLibraryTreeItem->getNameStructure(), fileName)) {
    /* mark the file as saved and update the labels. */
    saveOMSLibraryTreeItemHelper(pLibraryTreeItem, fileName);
  } else {
    return false;
  }
  return true;
}

/*!
 * \brief LibraryWidget::saveOMSLibraryTreeItemHelper
 * Saves the OMS type LibraryTreeItem and its children.
 * \param pLibraryTreeItem
 * \param fileName
 */
void LibraryWidget::saveOMSLibraryTreeItemHelper(LibraryTreeItem *pLibraryTreeItem, QString fileName)
{
  pLibraryTreeItem->setIsSaved(true);
  pLibraryTreeItem->setFileName(fileName);
  if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->isLoadedWidgetComponents()) {
    pLibraryTreeItem->getModelWidget()->setWindowTitle(pLibraryTreeItem->getName());
    pLibraryTreeItem->getModelWidget()->setModelFilePathLabel(fileName);
  }
  mpLibraryTreeModel->updateLibraryTreeItem(pLibraryTreeItem);
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); i++) {
    saveOMSLibraryTreeItemHelper(pLibraryTreeItem->child(i), fileName);
  }
}

/*!
 * \brief LibraryWidget::saveAsOMSLibraryTreeItem
 * Save as OMSimulator model.
 * \param pLibraryTreeItem
 * \return
 */
bool LibraryWidget::saveAsOMSLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  QString fileName;
  QString name = pLibraryTreeItem->getName();
  fileName = StringHandler::getSaveFileName(this, QString("%1 - %2").arg(Helper::applicationName, Helper::saveFile), NULL, "", NULL, "ssp", &name);
  if (fileName.isEmpty()) { // if user press ESC
    return false;
  }

  if (OMSProxy::instance()->saveModel(pLibraryTreeItem->getNameStructure(), fileName)) {
    /* mark the file as saved and update the labels. */
    saveOMSLibraryTreeItemHelper(pLibraryTreeItem, fileName);
  } else {
    return false;
  }
  return true;
}

/*!
 * \brief LibraryWidget::saveTotalLibraryTreeItemHelper
 * Helper function for LibraryWidget::saveTotalLibraryTreeItem()
 * \param pLibraryTreeItem
 * \return
 */
void LibraryWidget::saveTotalLibraryTreeItemHelper(LibraryTreeItem *pLibraryTreeItem)
{
  /* if user has done some changes in the Modelica text view then save & validate it in the AST before saving it to file. */
  if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->validateText(&pLibraryTreeItem)) {
    SaveTotalFileDialog *pSaveTotalFileDialog = new SaveTotalFileDialog(pLibraryTreeItem);
    pSaveTotalFileDialog->exec();
  }
}

/*!
 * \brief LibraryWidget::isConflictWithLoadedLibraries
 * Checks if there was a version warning and a newly loaded class uses another version of one of the already loaded classes.
 * A version warning between classes loaded in the same operation is not resolved by unloading all classes, see #18423.
 * \param classes - the classes loaded before the operation.
 * \return
 */
bool LibraryWidget::isConflictWithLoadedLibraries(const QStringList &classes)
{
  if (!MainWindow::instance()->getOMCProxy()->isLoadModelError()) {
    return false;
  }
  foreach (const QString &loadedClass, MainWindow::instance()->getOMCProxy()->getClassNames()) {
    if (!classes.contains(loadedClass)) {
      foreach (const QList<QString> &usedLibrary, MainWindow::instance()->getOMCProxy()->getUses(loadedClass)) {
        if (usedLibrary.size() > 1 && !usedLibrary.at(1).isEmpty() && classes.contains(usedLibrary.at(0))
            && usedLibrary.at(1).compare(MainWindow::instance()->getOMCProxy()->getVersion(usedLibrary.at(0))) != 0) {
          return true;
        }
      }
    }
  }
  return false;
}

/*!
 * \brief LibraryWidget::resolveConflictWithLoadedLibraries
 * Check if the library loaded is compatiable with the already loaded libraries.
 * \param library
 * \param classes
 * \return
 */
bool LibraryWidget::resolveConflictWithLoadedLibraries(const QString &library, const QStringList classes)
{
  /* Issue #8183
   * If the library required is already loaded with some other version.
   * Then allow the user to cancel the operation or unload everything and reload the class again.
   * Issue #16862: Use clickedButton() instead of exec() return value for custom buttons (Qt6 change).
   */
  // clear loadModelCallback classes
  mAutoLoadedLibrariesList.clear();

  QMessageBox messageBox(MainWindow::instance());
  messageBox.setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, Helper::error));
  messageBox.setIcon(QMessageBox::Critical);
  messageBox.setText(tr("The loaded class(es) <b>%1</b> uses versions of already loaded libraries which are not compatible with the required ones.<br /><br />"
                        "<b>Cancel Operation</b> does not load class <b>%1</b> and its dependencies.<br />"
                        "<b>Unload All & Reload %1</b> unloads all previously loaded classes and loads <b>%1</b> starting from a clean environment. "
                        "Make sure to save your work.").arg(library));
  QPushButton *pCancelButton = messageBox.addButton(tr("Cancel Operation"), QMessageBox::RejectRole);
  QPushButton *pReloadButton = messageBox.addButton(tr("Unload all && Reload %1").arg(library), QMessageBox::ActionRole);
  messageBox.setDefaultButton(pCancelButton);
  messageBox.setEscapeButton(pCancelButton);
  messageBox.exec();
  if (messageBox.clickedButton() == pReloadButton) {
    MainWindow::instance()->unloadAll(true);
    // Just return true and the calling function will load the library.
    return true;
  }
  LibraryWidget::cancelLoadingLibraries(classes);
  return false;
}

/*!
 * \brief LibraryWidget::cancelLoadingLibraries
 * \param classes
 */
void LibraryWidget::cancelLoadingLibraries(const QStringList classes)
{
  LibraryTreeItem *pLibraryTreeItem = 0;
  QStringList classes1 = MainWindow::instance()->getOMCProxy()->getClassNames();
  if (classes1.size() > classes.size()) {
    foreach (QString loadedClass, classes1) {
      if (!classes.contains(loadedClass)) {
        pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItemOneLevel(loadedClass);
        if (pLibraryTreeItem) {
          MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->unloadClass(pLibraryTreeItem, false, true);
        } else {
          MainWindow::instance()->getOMCProxy()->deleteClass(loadedClass);
        }
      }
    }
  }
}

/*!
 * \brief LibraryWidget::reDrawModelsToUpdate
 * Redraws the models that needs update.
 */
void LibraryWidget::reDrawModelsToUpdate()
{
  mModelsToUpdate.removeDuplicates();
  QStringList models = mModelsToUpdate;
  mModelsToUpdate.clear();
  foreach (QString model, models) {
    LibraryTreeItem *pLibraryTreeItem = mpLibraryTreeModel->findLibraryTreeItem(model);
    if (pLibraryTreeItem && pLibraryTreeItem->getModelWidget()) {
      pLibraryTreeItem->getModelWidget()->reDrawModelWidget(pLibraryTreeItem->getModelWidget()->createModelInfo());
    }
  }
}

/*!
 * \brief LibraryWidget::libraryFileWatcherRootForItem
 * Returns the file or directory that LibraryFileWatcher should watch for a top
 * level library item. A package stored as a directory hierarchy is watched as
 * a directory so that files added to or removed from it are seen. A relative
 * path is a class name assigned to an unsaved item and is not watched.
 * \param pLibraryTreeItem
 * \return watched path
 */
QString LibraryWidget::libraryFileWatcherRootForItem(LibraryTreeItem *pLibraryTreeItem) const
{
  if (!pLibraryTreeItem || pLibraryTreeItem->isSystemLibrary() || pLibraryTreeItem->isSSP()
      || pLibraryTreeItem->isEncryptedClass() || pLibraryTreeItem->getFileName().isEmpty()) {
    return QString();
  }
  const QFileInfo fileInfo(pLibraryTreeItem->getFileName());
  // Absolute paths that no longer exist stay watched so deletions are detected.
  if (fileInfo.isRelative()) {
    return QString();
  }
  if (pLibraryTreeItem->isModelica()) {
    if (fileInfo.fileName().compare(QStringLiteral("package.mo")) == 0) {
      return fileInfo.absolutePath();
    }
    return fileInfo.absoluteFilePath();
  }
  /* A Text item that is a directory has no Modelica semantics and reloadClass()
   * assumes that every text directory contains a package.mo. Reloading also runs
   * the Modelica parser, which only makes sense for .mo files. */
  if (pLibraryTreeItem->isText() && !fileInfo.isDir()
      && fileInfo.suffix().compare(QStringLiteral("mo"), Qt::CaseInsensitive) == 0) {
    return fileInfo.absoluteFilePath();
  }
  return QString();
}

/*!
 * \brief LibraryWidget::topLevelLibraryTreeItemForFile
 * Finds the loaded top level library that contains the file.
 * \param filePath
 * \return top level LibraryTreeItem or 0
 */
LibraryTreeItem* LibraryWidget::topLevelLibraryTreeItemForFile(const QString &filePath) const
{
  const QString absoluteFilePath = QDir::cleanPath(QFileInfo(filePath).absoluteFilePath());
  LibraryTreeItem *pRootLibraryTreeItem = mpLibraryTreeModel->getRootLibraryTreeItem();
  if (!pRootLibraryTreeItem) {
    return 0;
  }
  for (int i = 0; i < pRootLibraryTreeItem->childrenSize(); ++i) {
    LibraryTreeItem *pLibraryTreeItem = pRootLibraryTreeItem->child(i);
    const QString root = libraryFileWatcherRootForItem(pLibraryTreeItem);
    if (root.isEmpty()) {
      continue;
    }
    if (absoluteFilePath.compare(root) == 0) {
      return pLibraryTreeItem;
    }
    // A package.mo is the root of a directory hierarchy even when the
    // directory has just been removed and isDir() is false.
    const bool rootIsDirectory = pLibraryTreeItem->isModelica()
        && QFileInfo(pLibraryTreeItem->getFileName()).fileName().compare(QStringLiteral("package.mo")) == 0;
    if ((rootIsDirectory || QFileInfo(root).isDir()) && absoluteFilePath.startsWith(root + QLatin1Char('/'))) {
      return pLibraryTreeItem;
    }
  }
  return 0;
}

/*!
 * \brief LibraryWidget::libraryHasUnsavedChanges
 * Checks the whole subtree of a library for unsaved changes.
 * \param pLibraryTreeItem
 * \return true if an item in the subtree is unsaved
 */
bool LibraryWidget::libraryHasUnsavedChanges(LibraryTreeItem *pLibraryTreeItem)
{
  if (!pLibraryTreeItem) {
    return false;
  }
  if (!pLibraryTreeItem->isSaved()) {
    return true;
  }
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); ++i) {
    if (libraryHasUnsavedChanges(pLibraryTreeItem->child(i))) {
      return true;
    }
  }
  return false;
}

/*!
 * \brief LibraryWidget::clearExternallyChangedFilesForLibrary
 * Forgets the files of a library that changed outside OMEdit.
 * \param pLibraryTreeItem
 */
void LibraryWidget::clearExternallyChangedFilesForLibrary(LibraryTreeItem *pLibraryTreeItem)
{
  for (auto it = mExternallyChangedFiles.begin(); it != mExternallyChangedFiles.end();) {
    if (topLevelLibraryTreeItemForFile(*it) == pLibraryTreeItem) {
      it = mExternallyChangedFiles.erase(it);
    } else {
      ++it;
    }
  }
}

/*!
 * \brief LibraryWidget::reloadLibraryTreeItem
 * Reloads a top level library from disk, keeping the expanded tree items and
 * the open model tabs.
 * \param pLibraryTreeItem
 */
void LibraryWidget::reloadLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem)
{
  if (pLibraryTreeItem) {
    mpLibraryTreeModel->reloadClass(pLibraryTreeItem, false);
  }
}

/*!
 * \brief LibraryWidget::refreshLibraryFileWatcher
 * Updates the files watched for external changes from the loaded libraries.
 */
void LibraryWidget::refreshLibraryFileWatcher()
{
  if (!mpLibraryTreeModel || !mpLibraryFileWatcher) {
    return;
  }
  // Every class creation emits modelStateChanged; wait until the load ends.
  if (isLoadingLibraries() || isCreatingAutoLoadedLibrary()) {
    return;
  }
  QStringList roots;
  LibraryTreeItem *pRootLibraryTreeItem = mpLibraryTreeModel->getRootLibraryTreeItem();
  if (pRootLibraryTreeItem) {
    for (int i = 0; i < pRootLibraryTreeItem->childrenSize(); ++i) {
      const QString root = libraryFileWatcherRootForItem(pRootLibraryTreeItem->child(i));
      if (!root.isEmpty() && !roots.contains(root)) {
        roots.append(root);
      }
    }
  }
  mpLibraryFileWatcher->setRoots(roots);
  // Changes to a library that is no longer loaded are not interesting.
  for (auto it = mExternallyChangedFiles.begin(); it != mExternallyChangedFiles.end();) {
    if (!topLevelLibraryTreeItemForFile(*it)) {
      it = mExternallyChangedFiles.erase(it);
    } else {
      ++it;
    }
  }
}

/*!
 * \brief LibraryWidget::handleLibraryFileWatcherChanges
 * Queues the files that LibraryFileWatcher reported and processes them.
 * \param changedFiles
 * \param createdFiles
 * \param deletedFiles
 */
void LibraryWidget::handleLibraryFileWatcherChanges(const QStringList &changedFiles, const QStringList &createdFiles, const QStringList &deletedFiles)
{
  // Created files need the same handling as changed files; only deletions
  // affect whether the library root disappeared.
  mPendingChangedFiles.append(changedFiles);
  mPendingChangedFiles.append(createdFiles);
  mPendingDeletedFiles.append(deletedFiles);
  /* The dialog below waits until OMEdit is active again. Remember the files now
   * so that an auto save cannot overwrite them in the meantime. */
  for (const QString &filePath : changedFiles) {
    mExternallyChangedFiles.insert(QDir::cleanPath(QFileInfo(filePath).absoluteFilePath()));
  }
  for (const QString &filePath : createdFiles) {
    mExternallyChangedFiles.insert(QDir::cleanPath(QFileInfo(filePath).absoluteFilePath()));
  }
  for (const QString &filePath : deletedFiles) {
    mExternallyChangedFiles.insert(QDir::cleanPath(QFileInfo(filePath).absoluteFilePath()));
  }
  processPendingLibraryFileWatcherChanges();
}

/*!
 * \brief LibraryWidget::collectLibraryFileChanges
 * Groups the changed and deleted files by their loaded top level library.
 * \param changedFiles
 * \param deletedFiles
 * \param pLibraryChanges the changes of each library.
 * \return the libraries with changes, in the order of the files.
 */
QList<LibraryTreeItem*> LibraryWidget::collectLibraryFileChanges(const QStringList &changedFiles, const QStringList &deletedFiles,
                                                                 QHash<LibraryTreeItem*, LibraryFileChanges> *pLibraryChanges)
{
  QList<LibraryTreeItem*> libraries;
  const auto noteFile = [&](const QString &filePath, QStringList LibraryFileChanges::*pFiles) {
    LibraryTreeItem *pLibraryTreeItem = topLevelLibraryTreeItemForFile(filePath);
    if (!pLibraryTreeItem) {
      return;
    }
    if (!pLibraryChanges->contains(pLibraryTreeItem)) {
      libraries.append(pLibraryTreeItem);
      pLibraryChanges->insert(pLibraryTreeItem, LibraryFileChanges());
    }
    const QString absoluteFilePath = QDir::cleanPath(QFileInfo(filePath).absoluteFilePath());
    QStringList &files = (*pLibraryChanges)[pLibraryTreeItem].*pFiles;
    if (!files.contains(absoluteFilePath)) {
      files.append(absoluteFilePath);
    }
  };
  for (const QString &filePath : changedFiles) {
    noteFile(filePath, &LibraryFileChanges::changedFiles);
  }
  for (const QString &filePath : deletedFiles) {
    noteFile(filePath, &LibraryFileChanges::deletedFiles);
  }

  for (int i = libraries.size() - 1; i >= 0; --i) {
    LibraryTreeItem *pLibraryTreeItem = libraries.at(i);
    LibraryFileChanges &libraryChange = (*pLibraryChanges)[pLibraryTreeItem];
    // An atomic save removes and recreates a file. Do not treat it as deleted
    // if it is back by the time the batch is handled.
    for (int j = libraryChange.deletedFiles.size() - 1; j >= 0; --j) {
      if (QFileInfo(libraryChange.deletedFiles.at(j)).isFile()) {
        libraryChange.changedFiles.append(libraryChange.deletedFiles.takeAt(j));
      }
    }
    if (libraryChange.changedFiles.isEmpty() && libraryChange.deletedFiles.isEmpty()) {
      pLibraryChanges->remove(pLibraryTreeItem);
      libraries.removeAt(i);
      continue;
    }
    const QString libraryFileName = QDir::cleanPath(QFileInfo(pLibraryTreeItem->getFileName()).absoluteFilePath());
    libraryChange.rootFileDeleted = libraryChange.deletedFiles.contains(libraryFileName);
    libraryChange.hasUnsavedChanges = libraryHasUnsavedChanges(pLibraryTreeItem);
  }
  return libraries;
}

/*!
 * \brief findFileLibraryTreeItem
 * Finds the outermost Modelica class stored in a file.
 * \param pLibraryTreeItem the item to search from.
 * \param fileName absolute and clean file path.
 * \return
 */
static LibraryTreeItem* findFileLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, const QString &fileName)
{
  if (pLibraryTreeItem->isModelica() && QDir::cleanPath(QFileInfo(pLibraryTreeItem->getFileName()).absoluteFilePath()).compare(fileName) == 0) {
    return pLibraryTreeItem;
  }
  for (int i = 0; i < pLibraryTreeItem->childrenSize(); ++i) {
    if (LibraryTreeItem *pFileLibraryTreeItem = findFileLibraryTreeItem(pLibraryTreeItem->child(i), fileName)) {
      return pFileLibraryTreeItem;
    }
  }
  return nullptr;
}

/*!
 * \brief LibraryWidget::reloadChangedLibraryFiles
 * Loads the library files that changed on disk now, without a question, if the
 * option to reload libraries when files change is on. A file of a known class
 * is loaded on its own, other changes reload the library. A library with
 * unsaved changes or with a file that does not parse is kept.
 * \return the libraries that were kept and why.
 */
QList<QPair<QString, LibraryWidget::FileReloadProblem>> LibraryWidget::reloadChangedLibraryFiles()
{
  QList<QPair<QString, FileReloadProblem>> problems;
  if (!mpLibraryFileWatcher || mHandlingLibraryFileChanges || isLoadingLibraries() || isCreatingAutoLoadedLibrary()) {
    return problems;
  }
  mHandlingLibraryFileChanges = true;
  // handleLibraryFileWatcherChanges only queues the files while mHandlingLibraryFileChanges is set.
  mpLibraryFileWatcher->rescan();
  const QStringList changed = mPendingChangedFiles;
  const QStringList deleted = mPendingDeletedFiles;
  mPendingChangedFiles.clear();
  mPendingDeletedFiles.clear();

  QHash<LibraryTreeItem*, LibraryFileChanges> libraryChanges;
  const QList<LibraryTreeItem*> libraries = collectLibraryFileChanges(changed, deleted, &libraryChanges);
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  const bool autoReload = OptionsDialog::instance()->getGeneralSettingsPage()->getReloadLibraryOnFileChangeCheckBox()->isChecked();
  bool reloaded = false;
  for (LibraryTreeItem *pLibraryTreeItem : libraries) {
    const LibraryFileChanges &libraryChange = libraryChanges[pLibraryTreeItem];
    const auto keep = [&](FileReloadProblem problem) {
      mPendingChangedFiles.append(libraryChange.changedFiles);
      mPendingDeletedFiles.append(libraryChange.deletedFiles);
      problems.append(qMakePair(pLibraryTreeItem->isModelica() ? pLibraryTreeItem->getNameStructure() : pLibraryTreeItem->getName(), problem));
    };
    if (libraryChange.hasUnsavedChanges) {
      keep(UnsavedChanges);
      continue;
    }
    if (!autoReload) {
      keep(ReloadOptionOff);
      continue;
    }
    if (libraryChange.rootFileDeleted) {
      keep(LibraryFileDeleted);
      continue;
    }
    bool reloadLibrary = !pLibraryTreeItem->isModelica() || !libraryChange.deletedFiles.isEmpty();
    bool fileErrors = false;
    QList<QPair<LibraryTreeItem*, QString>> fileTexts;
    for (const QString &fileName : libraryChange.changedFiles) {
      if (QFileInfo(fileName).suffix().compare(QStringLiteral("mo"), Qt::CaseInsensitive) != 0) {
        reloadLibrary = true;
        continue;
      }
      QFile file(fileName);
      if (!file.open(QIODevice::ReadOnly)) {
        fileErrors = true;
        continue;
      }
      const QString contents = QString::fromUtf8(file.readAll());
      file.close();
      const QStringList classNames = pOMCProxy->parseString(contents, fileName);
      if (classNames.isEmpty()) {
        fileErrors = true;
        continue;
      }
      LibraryTreeItem *pFileLibraryTreeItem = findFileLibraryTreeItem(pLibraryTreeItem, fileName);
      if (pFileLibraryTreeItem && classNames == QStringList(pFileLibraryTreeItem->getNameStructure())) {
        fileTexts.append(qMakePair(pFileLibraryTreeItem, contents));
      } else {
        reloadLibrary = true;
      }
    }
    if (fileErrors) {
      keep(FileErrors);
      continue;
    }
    for (int i = 0; i < fileTexts.size() && !reloadLibrary; ++i) {
      reloadLibrary = !mpLibraryTreeModel->loadClassText(fileTexts.at(i).first, fileTexts.at(i).second, true);
    }
    clearExternallyChangedFilesForLibrary(pLibraryTreeItem);
    if (reloadLibrary) {
      reloadLibraryTreeItem(pLibraryTreeItem);
    }
    reloaded = true;
  }
  mHandlingLibraryFileChanges = false;
  if (reloaded) {
    refreshLibraryFileWatcher();
  }
  return problems;
}

/*!
 * \brief LibraryWidget::processPendingLibraryFileWatcherChanges
 * Reloads the libraries whose files were changed outside OMEdit. All libraries
 * that need a decision are shown in one message box.
 */
void LibraryWidget::processPendingLibraryFileWatcherChanges()
{
  if (mHandlingLibraryFileChanges) {
    return;
  }
  // Waiting for the load keeps the tree consistent while it is built.
  if (isLoadingLibraries() || isCreatingAutoLoadedLibrary()) {
    return;
  }
  if (mPendingChangedFiles.isEmpty() && mPendingDeletedFiles.isEmpty()) {
    return;
  }
  // Collect changes in the background and process them when OMEdit becomes active.
  if (QApplication::applicationState() != Qt::ApplicationActive
      || !MainWindow::instance()->isActiveWindow() || MainWindow::instance()->isMinimized()) {
    return;
  }

  mHandlingLibraryFileChanges = true;
  while (!mPendingChangedFiles.isEmpty() || !mPendingDeletedFiles.isEmpty()) {
    const QStringList changed = mPendingChangedFiles;
    const QStringList deleted = mPendingDeletedFiles;
    mPendingChangedFiles.clear();
    mPendingDeletedFiles.clear();

    QHash<LibraryTreeItem*, LibraryFileChanges> libraryChanges;
    const QList<LibraryTreeItem*> libraries = collectLibraryFileChanges(changed, deleted, &libraryChanges);
    QList<LibraryTreeItem*> promptLibraries;
    const bool autoReload = OptionsDialog::instance()->getGeneralSettingsPage()->getReloadLibraryOnFileChangeCheckBox()->isChecked();
    for (LibraryTreeItem *pLibraryTreeItem : libraries) {
      const LibraryFileChanges &libraryChange = libraryChanges[pLibraryTreeItem];
      // A removed library is always shown in the message box so that it does
      // not disappear from the Libraries Browser unexpectedly.
      if (autoReload && !libraryChange.rootFileDeleted && !libraryChange.hasUnsavedChanges) {
        clearExternallyChangedFilesForLibrary(pLibraryTreeItem);
        reloadLibraryTreeItem(pLibraryTreeItem);
      } else {
        promptLibraries.append(pLibraryTreeItem);
      }
    }

    if (!promptLibraries.isEmpty()) {
      bool anyUnsavedChanges = false;
      QStringList libraryNames;
      for (LibraryTreeItem *pLibraryTreeItem : promptLibraries) {
        const LibraryFileChanges &libraryChange = libraryChanges[pLibraryTreeItem];
        anyUnsavedChanges |= libraryChange.hasUnsavedChanges;
        libraryNames.append(pLibraryTreeItem->isModelica() ? pLibraryTreeItem->getNameStructure() : pLibraryTreeItem->getName());
      }

      LibraryFileChangeDialog libraryFileChangeDialog(MainWindow::instance());
      libraryFileChangeDialog.listChangedLibraries(libraryNames, anyUnsavedChanges);
      if (libraryFileChangeDialog.exec() == QDialog::Accepted) {
        const QList<int> selectedRows = libraryFileChangeDialog.getSelectedRows();
        for (int i = 0; i < promptLibraries.size(); ++i) {
          if (!selectedRows.contains(i)) {
            continue;
          }
          LibraryTreeItem *pLibraryTreeItem = promptLibraries.at(i);
          const bool rootFileDeleted = libraryChanges[pLibraryTreeItem].rootFileDeleted;
          clearExternallyChangedFilesForLibrary(pLibraryTreeItem);
          if (rootFileDeleted) {
            if (pLibraryTreeItem->isText()) {
              mpLibraryTreeModel->unloadTextFile(pLibraryTreeItem, false);
            } else {
              mpLibraryTreeModel->unloadClass(pLibraryTreeItem, false, true);
            }
          } else {
            reloadLibraryTreeItem(pLibraryTreeItem);
          }
        }
      }
    }
  }
  mHandlingLibraryFileChanges = false;
  refreshLibraryFileWatcher();
}

/*!
 * \brief LibraryWidget::handleAutoLoadedLibrary
 * Slot activated when auto load library timer is timeout.
 */
void LibraryWidget::handleAutoLoadedLibrary()
{
  if (isLoadingLibraries()) {
    mAutoLoadedLibrariesTimer.start();
  } else {
    setCreatingAutoLoadedLibrary(true);
    mpLibraryTreeModel->loadDependentLibraries(mAutoLoadedLibrariesList);
    mAutoLoadedLibrariesList.clear();
    setCreatingAutoLoadedLibrary(false);
  }
}

/*!
 * \brief LibraryWidget::loadSystemLibrary
 * Loads a system library.
 */
void LibraryWidget::loadSystemLibrary()
{
  QAction *pAction = qobject_cast<QAction*>(sender());
  if (pAction) {
    QStringList actionData = pAction->data().toStringList();
    if (actionData.size() > 1) {
      loadSystemLibrary(actionData.at(0), actionData.at(1));
    }
  }
}

/*!
 * \brief LibraryWidget::loadSystemLibrary
 * Loads a system library.
 * \param library
 * \param version
 * \param secondAttempt - If true then do not try to resolve the loaded libraries conflicts.
 */
void LibraryWidget::loadSystemLibrary(const QString &library, QString version, bool secondAttempt)
{
  /* check if library is already loaded. */
  if (mpLibraryTreeModel->findLibraryTreeItemOneLevel(library)) {
    QMessageBox *pMessageBox = new QMessageBox(this);
    pMessageBox->setWindowTitle(QString("%1 - %2").arg(Helper::applicationName, Helper::information));
    pMessageBox->setIcon(QMessageBox::Information);
    pMessageBox->setAttribute(Qt::WA_DeleteOnClose);
    pMessageBox->setText(QString(GUIMessages::getMessage(GUIMessages::UNABLE_TO_LOAD_FILE).arg(library)));
    pMessageBox->setInformativeText(QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES)).arg(library).append("\n")
                                    .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg(library)));
    pMessageBox->setStandardButtons(QMessageBox::Ok);
    pMessageBox->exec();
  } else {  /* if library is not loaded then load it. */
    MainWindow::instance()->getProgressBar()->setRange(0, 0);
    MainWindow::instance()->showProgressBar();
    MainWindow::instance()->getStatusBar()->showMessage(QString(Helper::loading).append(": ").append(library));

    if (version.isEmpty()) {
      version = QString("default");
    }

    setLoadingLibraries(true);
    QStringList classes = MainWindow::instance()->getOMCProxy()->getClassNames();
    if (MainWindow::instance()->getOMCProxy()->loadModel(library, version, true, "", true)) {
      if (isConflictWithLoadedLibraries(classes)) {
        if (secondAttempt) {
          // clear loadModelCallback classes
          mAutoLoadedLibrariesList.clear();
          // cancel loading the library
          LibraryWidget::cancelLoadingLibraries(classes);
          // show error message
          MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Unable to load %1. See messages above for more details.").arg(library), Helper::scriptingKind,
                                                                Helper::errorLevel));
        } else {
          if (resolveConflictWithLoadedLibraries(library, classes)) {
            loadSystemLibrary(library, version, true);
          }
        }
      } else {
        mpLibraryTreeModel->createLibraryTreeItem(library, mpLibraryTreeModel->getRootLibraryTreeItem(), true, true, true);
      }
    }
    setLoadingLibraries(false);
    MainWindow::instance()->getStatusBar()->clearMessage();
    MainWindow::instance()->hideProgressBar();
  }
}

/*!
 * \brief LibraryWidget::scrollToActiveLibraryTreeItem
 * Makes sure that active LibraryTreeItem is visible. Scrolls to active LibraryTreeItem.
 */
void LibraryWidget::scrollToActiveLibraryTreeItem()
{
  ModelWidget *pModelWidget = MainWindow::instance()->getModelWidgetContainer()->getCurrentModelWidget();
  if (pModelWidget && pModelWidget->getLibraryTreeItem()) {
    QModelIndex modelIndex = mpLibraryTreeModel->libraryTreeItemIndex(pModelWidget->getLibraryTreeItem());
    QModelIndex proxyIndex = mpLibraryTreeProxyModel->mapFromSource(modelIndex);
    mpLibraryTreeView->scrollTo(proxyIndex);
  }
}

/*!
 * \brief LibraryWidget::searchClasses
 * Searches the classes in the Library Browser.
 */
void LibraryWidget::searchClasses()
{
  QString searchText = mpTreeSearchFilters->getFilterTextBox()->text();
  Qt::CaseSensitivity caseSensitivity = mpTreeSearchFilters->getCaseSensitiveCheckBox()->isChecked() ? Qt::CaseSensitive: Qt::CaseInsensitive;
  TreeSearchFilters::FilterSyntax syntax = mpTreeSearchFilters->getFilterSyntax();
  mpLibraryTreeProxyModel->setFilterRegularExpression(TreeSearchFilters::getFilterRegularExpression(searchText, caseSensitivity, syntax));
}
