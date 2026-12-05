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

#ifndef LIBRARYTREEWIDGET_H
#define LIBRARYTREEWIDGET_H

#include "OMC/OMCProxy.h"
#include "Util/StringHandler.h"
#include "Simulation/SimulationOptions.h"
#include "OMS/OMSProxy.h"
#include "OMS/OMSModel.h"

#include <QTreeView>
#include <QRegularExpression>
#include <QSet>
#include <QSortFilterProxyModel>
#include <QStringList>

class CompleterItem;
class GraphicsView;
class ModelWidget;
class ShapeAnnotation;
class Element;
class LineAnnotation;
class LibraryTreeModel;
class LibraryFileWatcher;
class LibraryTreeItem : public QObject
{
  Q_OBJECT
public:
  enum LibraryType {
    Modelica,         /* Used to represent Modelica models. */
    Text,             /* Used to represent text based files. */
    OMS               /* Used to represent OMSimulator models. */
  };
  enum Access {
    hide,
    icon,
    documentation,
    diagram,
    nonPackageText,
    nonPackageDuplicate,
    packageText,
    packageDuplicate,
    all,   /* OMEdit specific when there is no Access annotation. Everything is allowed. */
  };
  enum SaveContentsType {
    SaveInOneFile,
    SaveFolderStructure
  };
  LibraryTreeItem(QAbstractItemModel *pParent);
  LibraryTreeItem(LibraryType type, QString text, QString nameStructure, QString fileName, bool isSaved, bool isInternal, LibraryTreeItem *pParent = 0);
  ~LibraryTreeItem();
  bool isRootItem() const {return mIsRootItem;}
  int childrenSize() const {return mChildren.size();}
  LibraryTreeItem* childAt(int index) const {return mChildren.at(index);}
  QList<LibraryTreeItem*> childrenItems() {return mChildren;}
  LibraryType getLibraryType() {return mLibraryType;}
  void setLibraryType(LibraryType libraryType) {mLibraryType = libraryType;}
  bool isModelica() const {return mLibraryType == LibraryTreeItem::Modelica;}
  bool isText() const {return mLibraryType == LibraryTreeItem::Text;}
  bool isSSP() const {return mLibraryType == LibraryTreeItem::OMS;}
  void setSystemLibrary(bool systemLibrary) {mSystemLibrary = systemLibrary;}
  bool isSystemLibrary() {return mSystemLibrary;}
  void setModelWidget(ModelWidget *pModelWidget);
  ModelWidget* getModelWidget() {return mpModelWidget;}
  void setName(QString name) {mName = name;}
  const QString& getName() const {return mName;}
  void setNameStructure(QString nameStructure) {mNameStructure = nameStructure;}
  const QString& getNameStructure() const {return mNameStructure;}
  QString getWhereToMoveFMU();
  void updateClassInformation();
  void updateClassInformation(const OMCInterface::getClassInformation_res &classInformation, const QSet<QString> *pExistingFiles = nullptr);
  void setFileName(QString fileName) {mFileName = fileName;}
  const QString& getFileName() const {return mFileName;}
  const QString& getVersion() const;
  const QString& getVersionDate() const;
  const QString& getVersionBuild() const;
  const QString& getDateModified() const;
  const QString& getRevisionId() const;
  bool isCRMLFile() const;
  bool isModelicaFile() const {return mFileName.endsWith(".mo");}
  bool isMOSFile() const {return mFileName.endsWith(".mos");}
  bool isFilePathValid();
  void setReadOnly(bool readOnly) {mReadOnly = readOnly;}
  bool isReadOnly() {return mReadOnly;}
  void setIsSaved(bool isSaved) {mIsSaved = isSaved;}
  bool isSaved() {return mIsSaved;}
  bool isProtected() {return mLibraryType == LibraryTreeItem::Modelica ? mClassInformation.isProtectedClass : false;}
  bool isDocumentationClass();
  StringHandler::ModelicaClasses getRestriction() const {return StringHandler::getModelicaClassType(mClassInformation.restriction);}
  bool isConnector() {return (getRestriction() == StringHandler::ExpandableConnector || getRestriction() == StringHandler::Connector);}
  bool isPartial() {return mClassInformation.partialPrefix;}
  Access getAccess() const;
  void setSaveContentsType(LibraryTreeItem::SaveContentsType saveContentsType) {mSaveContentsType = saveContentsType;}
  SaveContentsType getSaveContentsType() {return mSaveContentsType;}
  bool isSaveInOneFile() const {return mSaveContentsType == LibraryTreeItem::SaveInOneFile;}
  bool isSaveFolderStructure() const {return mSaveContentsType == LibraryTreeItem::SaveFolderStructure;}
  void setPixmap(QPixmap pixmap) {mPixmap = pixmap;}
  QPixmap getPixmap() {return mPixmap;}
  void setDragPixmap(QPixmap dragPixmap) {mDragPixmap = dragPixmap;}
  QPixmap getDragPixmap() {return mDragPixmap;}
  void setClassTextBefore(QString classTextBefore) {mClassTextBefore = classTextBefore;}
  QString getClassTextBefore() {return mClassTextBefore;}
  void setClassText(QString classText);
  QString getClassText(LibraryTreeModel *pLibraryTreeModel);
  void setClassTextAfter(QString classTextAfter) {mClassTextAfter = classTextAfter;}
  QString getClassTextAfter() {return mClassTextAfter;}
  void setExpanded(bool expanded) {mExpanded = expanded;}
  bool isExpanded() const {return mExpanded;}
  bool isEncryptedClass() const {return mFileName.endsWith(".moc");}
  bool isInternal() const {return mInternal;}
  void setInternal(bool internal) {mInternal = internal;}
  bool isAccessAnnotationsEnabled() const {return mAccessAnnotations;}
  void setAccessAnnotations(bool accessAnnotations) {mAccessAnnotations = accessAnnotations;}
  bool isSystemElement() const {return (mpOMSModelElement && mpOMSModelElement->isSystem());}
  bool isComponentElement() const {return (mpOMSModelElement && mpOMSModelElement->isComponent());}
  bool isFMUComponent() const {return (mpOMSModelElement && mpOMSModelElement->isComponent() && mpOMSModelElement->hasFMUInfo());}
  bool isTableComponent() const {return (mpOMSModelElement && mpOMSModelElement->isComponentTable());}

  void setOMSModel(OMSModel::Model *pOMSModel) {mpOMSModel = pOMSModel;}
  void setOMSModelElement(OMSModel::Element *pElement) {mpOMSModelElement = pElement;}
  OMSModel::Element* getOMSModelElement() const {return mpOMSModelElement;}

  void setOMSModelConnector(OMSModel::Connector *pConnector) {mpOMSModelConnector = pConnector;}
  OMSModel::Connector* getOMSModelConnector() const {return mpOMSModelConnector;}
  void setFMUInfo(const OMSModel::FMUInfo &pFMUInfo) {mpFMUInfo = pFMUInfo;}
  const OMSModel::FMUInfo& getFMUInfo() const {return mpFMUInfo;}
  void setSubModelPath(QString subModelPath) {mSubModelPath = subModelPath;}
  QString getSubModelPath() const {return mSubModelPath;}
  QString getTooltip() const;
  QIcon getLibraryTreeItemIcon() const;
  bool inRange(int lineNumber);
  bool isInPackageOneFile();
  int getNestedLevelInPackage() const;
  void insertChild(int position, LibraryTreeItem *pLibraryTreeItem);
  LibraryTreeItem* child(int row);
  void moveChild(int from, int to);
  const QList<LibraryTreeItem*> &getInheritedClasses();
  QList<LibraryTreeItem*> getInheritedClassesDeepList();
  LibraryTreeItem *getDirectComponentsClass(const QString &name);
  LibraryTreeItem *getComponentsClass(const QString &name);
  void tryToComplete(QList<CompleterItem> &completionClasses, QList<CompleterItem> &completionComponents, const QString &lastPart);
  void removeChildren();
  void removeChild(LibraryTreeItem *pLibraryTreeItem);
  QVariant data(int column, int role = Qt::DisplayRole) const;
  int row() const;
  void setParent(LibraryTreeItem *pParentLibraryTreeItem) {mpParentLibraryTreeItem = pParentLibraryTreeItem;}
  LibraryTreeItem* parent() const {return mpParentLibraryTreeItem;}
  bool isTopLevel() const;
  bool isSimulationAllowed();
  void updateChildrenNameStructure();
  void updateChildrenNameStructureAndSourceFileName(const QString &nameStructure);
  QString getHTMLDescription() const;

  OMCInterface::getClassInformation_res mClassInformation;
  SimulationOptions mSimulationOptions;
  const QList<ElementInfo> &getComponentsList();
private:
  bool mIsRootItem;
  LibraryTreeItem *mpParentLibraryTreeItem = 0;
  QList<LibraryTreeItem*> mChildren;
  bool mInheritedClassesLoaded = false;
  QList<LibraryTreeItem*> mInheritedClasses;
  QList<ElementInfo> mComponents;
  bool mComponentsLoaded = false;
  LibraryType mLibraryType = LibraryTreeItem::Modelica;
  bool mSystemLibrary = false;
  ModelWidget *mpModelWidget = 0;
  QString mName;
  QString mParentName;
  QString mNameStructure;
  QString mFileName;
  QString mVersionDate;
  QString mVersionBuild;
  QString mDateModified;
  QString mRevisionId;
  bool mReadOnly = false;
  bool mIsSaved = false;
  SaveContentsType mSaveContentsType = LibraryTreeItem::SaveInOneFile;
  QPixmap mPixmap;
  QPixmap mDragPixmap;
  QString mClassTextBefore;
  QString mClassText;
  QString mClassTextAfter;
  bool mExpanded = false;
  bool mInternal = false;
  bool mAccessAnnotations = false;
  QString mSubModelPath;
  // new OMSModel instance structure for OMS-3.0
  OMSModel::FMUInfo mpFMUInfo;
  OMSModel::Model * mpOMSModel = 0;
  OMSModel::Element *mpOMSModelElement = 0;
  OMSModel::Connector *mpOMSModelConnector = 0;
signals:
  void iconUpdated();
public slots:
  void handleIconUpdated();
};

class LibraryWidget;
class LibraryTreeProxyModel : public QSortFilterProxyModel
{
  Q_OBJECT
public:
  LibraryTreeProxyModel(LibraryWidget *pLibraryWidget, bool showOnlyModelica);
private:
  LibraryWidget *mpLibraryWidget;
  bool mShowOnlyModelica;
protected:
  virtual bool filterAcceptsRow(int sourceRow, const QModelIndex &sourceParent) const override;
};

class LibraryTreeModel : public QAbstractItemModel
{
  Q_OBJECT
public:
  LibraryTreeModel(LibraryWidget *pLibraryWidget);
  LibraryTreeItem* getRootLibraryTreeItem() {return mpRootLibraryTreeItem;}
  int columnCount(const QModelIndex &parent = QModelIndex()) const override;
  int rowCount(const QModelIndex &parent = QModelIndex()) const override;
  QVariant headerData(int section, Qt::Orientation orientation, int role = Qt::DisplayRole) const override;
  QModelIndex index(int row, int column, const QModelIndex &parent = QModelIndex()) const override;
  QModelIndex parent(const QModelIndex & index) const override;
  QVariant data(const QModelIndex & index, int role = Qt::DisplayRole) const override;
  Qt::ItemFlags flags(const QModelIndex &index) const override;
  LibraryTreeItem* findLibraryTreeItem(const QString &name, LibraryTreeItem *pLibraryTreeItem = 0, Qt::CaseSensitivity caseSensitivity = Qt::CaseSensitive) const;
  LibraryTreeItem* findLibraryTreeItem(const QRegularExpression &regExp, LibraryTreeItem *pLibraryTreeItem = 0) const;
  LibraryTreeItem* findLibraryTreeItemOneLevel(const QString &name, LibraryTreeItem *pLibraryTreeItem = 0, Qt::CaseSensitivity caseSensitivity = Qt::CaseSensitive) const;
  QModelIndex libraryTreeItemIndex(const LibraryTreeItem *pLibraryTreeItem) const;
  void addModelicaLibraries(const QVector<QPair<QString, QString> > libraries = QVector<QPair<QString, QString> >());
  LibraryTreeItem* createLibraryTreeItem(QString name, LibraryTreeItem *pParentLibraryTreeItem, bool isSaved = true,
                                         bool isSystemLibrary = false, bool load = false, int row = -1, bool loadingMOL = false);
  void createLibraryTreeItems(QFileInfo fileInfo, LibraryTreeItem *pParentLibraryTreeItem, int row = -1);
  LibraryTreeItem* createLibraryTreeItem(LibraryTreeItem::LibraryType type, QString name, QString nameStructure, QString path, bool isSaved, bool isInternal,
                                         LibraryTreeItem *pParentLibraryTreeItem, int row = -1);
  LibraryTreeItem* createLibraryTreeItem(QString name, QString nameStructure, QString path, bool isSaved, LibraryTreeItem *pParentLibraryTreeItem,
                                         OMSModel::Element *pOMSElement = 0, OMSModel::Connector *pOMSConnector = 0, int row = -1);
  void updateLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  void updateLibraryTreeItemClassText(LibraryTreeItem *pLibraryTreeItem);
  void updateChildLibraryTreeItemClassText(LibraryTreeItem *pLibraryTreeItem, QString contents, QString fileName);
  void updateChildClasses(LibraryTreeItem *pLibraryTreeItem, bool isSaved = false);
  bool loadClassText(LibraryTreeItem *pLibraryTreeItem, const QString &classText, bool isSaved);
  void readLibraryTreeItemClassText(LibraryTreeItem *pLibraryTreeItem);
  LibraryTreeItem* getContainingFileParentLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  QList<LibraryTreeItem*> getLibraryTreeItemsInFile(LibraryTreeItem *pLibraryTreeItem);
  static LibraryTreeItem* getTopLevelLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  void loadLibraryTreeItemPixmap(LibraryTreeItem *pLibraryTreeItem);
  void loadDependentLibraries(QStringList libraries);
  LibraryTreeItem* getLibraryTreeItemFromFile(QString fileName, int lineNumber);
  void showModelWidget(LibraryTreeItem *pLibraryTreeItem, bool show = true);
  void showHideProtectedClasses();
  bool unloadClass(LibraryTreeItem *pLibraryTreeItem, bool askQuestion = true, bool doDeleteClass = true);
  bool reloadClass(LibraryTreeItem *pLibraryTreeItem, bool askQuestion = true);
  bool unloadTextFile(LibraryTreeItem *pLibraryTreeItem, bool askQuestion = true);
  bool unloadOMSModel(LibraryTreeItem *pLibraryTreeItem, bool doDelete = true, bool askQuestion = true);
  void getExpandedLibraryTreeItemsList(LibraryTreeItem *pLibraryTreeItem, QStringList *pExpandedLibraryTreeItemsList);
  void expandLibraryTreeItems(LibraryTreeItem *pLibraryTreeItem, QStringList expandedLibraryTreeItemsList);
  void reLoadOMSimulatorModel(const QString &modelName, const QString &editedCref, const QString &snapShot, const QString &oldEditedCref, const QString &newEditedCref);
  bool unloadLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool doDeleteClass);
  void removeLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool deleteFile);
  bool deleteTextFile(LibraryTreeItem *pLibraryTreeItem, bool askQuestion = true);
  void moveClassUpDown(LibraryTreeItem *pLibraryTreeItem, bool up);
  void moveClassTopBottom(LibraryTreeItem *pLibraryTreeItem, bool top);
  void updateBindings(LibraryTreeItem *pLibraryTreeItem);
  void generateVerificationScenarios(LibraryTreeItem *pLibraryTreeItem);
  QString getUniqueTopLevelItemName(QString name, int number = 1);
  void emitDataChanged(const QModelIndex &topLeft, const QModelIndex &bottomRight) {emit dataChanged(topLeft, bottomRight);}
  void createLibraryTreeItems(LibraryTreeItem *pLibraryTreeItem);
  void emitModelStateChanged(const QString &name, bool unload) {emit modelStateChanged(name, unload);}
private:
  LibraryWidget *mpLibraryWidget;
  LibraryTreeItem *mpRootLibraryTreeItem;

  LibraryTreeItem* getLibraryTreeItemFromFileHelper(LibraryTreeItem *pLibraryTreeItem, QString fileName, int lineNumber);
  void readLibraryTreeItemClassTextFromText(LibraryTreeItem *pLibraryTreeItem, QString contents);
  QString readLibraryTreeItemClassTextFromFile(LibraryTreeItem *pLibraryTreeItem);
  LibraryTreeItem* createLibraryTreeItemImpl(QString name, LibraryTreeItem *pParentLibraryTreeItem, bool isSaved = true,
                                             bool isSystemLibrary = false, bool load = false, int row = -1, bool activateAccessAnnotations = false,
                                             const OMCInterface::getClassInformation_res *pClassInformation = nullptr,
                                             const QSet<QString> *pExistingFiles = nullptr);
  void createLibraryTreeItemsImpl(QFileInfo fileInfo, LibraryTreeItem *pParentLibraryTreeItem, int row = -1);
  LibraryTreeItem* createLibraryTreeItemImpl(LibraryTreeItem::LibraryType type, QString name, QString nameStructure, QString path, bool isSaved, bool isInternal,
                                             LibraryTreeItem *pParentLibraryTreeItem, int row = -1);
  LibraryTreeItem* createOMSLibraryTreeItemImpl(QString name, QString nameStructure, QString path, bool isSaved,
                                                LibraryTreeItem *pParentLibraryTreeItem, OMSModel::Element* pOMSElement = 0, OMSModel::Connector *pOMSConnector = 0);

  void createLibraryTreeItemsFromOMSModel(const QVector<OMSModel::Element*> &elements, LibraryTreeItem *pParent);
  LibraryTreeItem* createLibraryTreeItemFromOMSModelElement(OMSModel::Element *pElement, LibraryTreeItem *pParent);
  LibraryTreeItem* createLibraryTreeItemFromOMSModelConnector(OMSModel::Connector *pConnector, LibraryTreeItem *pParent);
  void unloadClassChildren(LibraryTreeItem *pLibraryTreeItem, bool deleteFile);
  void unloadClassHelper(LibraryTreeItem *pLibraryTreeItem, bool deleteFile);
protected:
  Qt::DropActions supportedDropActions() const override;
signals:
  void modelStateChanged(const QString &name, bool unload);
};

class LibraryTreeView : public QTreeView
{
  Q_OBJECT
public:
  LibraryTreeView(LibraryWidget *pLibraryWidget);
  LibraryWidget* getLibraryWidget() {return mpLibraryWidget;}
private:
  LibraryWidget *mpLibraryWidget;
  QAction *mpOpenClassAction;
  QAction *mpInformationAction;
  QAction *mpNewModelicaClassAction;
  QAction *mpSaveAction;
  QAction *mpSaveAsAction;
  QAction *mpSaveTotalAction;
  QAction *mpCopyPathAction;
  QAction *mpMoveUpAction;
  QAction *mpMoveDownAction;
  QAction *mpMoveTopAction;
  QAction *mpMoveBottomAction;
  QMenu *mpOrderMenu;
  QAction *mpInstantiateModelAction;
  QAction *mpCheckModelAction;
  QAction *mpCheckAllModelsAction;
  QAction *mpSimulateAction;
  QAction *mpCallFunctionAction;
  QAction *mpSimulateWithTransformationalDebuggerAction;
  QAction *mpSimulateWithAlgorithmicDebuggerAction;
  QAction *mpTranslateCRMLAction;
  QAction *mpCRMLVerificationConfigurationAction;
  QAction *mpTranslateAsCRMLAction;
  QAction *mpRunScriptAction;
#if !defined(WITHOUT_ANIMATION)
  QAction *mpSimulateWithAnimationAction;
#endif
  QAction *mpSimulationSetupAction;
  QAction *mpFindUsageAction;
  QAction *mpClassDiagramAction;
  QAction *mpCRMLDiagramAction;
  QAction *mpDuplicateClassAction;
  QAction *mpUnloadClassAction;
  QAction *mpReloadClassAction;
  QAction *mpUnloadTextFileAction;
  QAction *mpNewFileAction;
  QAction *mpNewFileEmptyAction;
  QAction *mpNewFolderAction;
  QAction *mpNewFolderEmptyAction;
  QAction *mpRenameAction;
  QAction *mpDeleteAction;
  QAction *mpConvertClassUsesLibrariesAction;
  QAction *mpExportFMUAction;
  QAction *mpExportFMUWithSetupAction;
  QAction *mpExportReadonlyPackageAction;
  QAction *mpExportEncryptedPackageAction;
  QAction *mpExportXMLAction;
  QAction *mpExportFigaroAction;
  QAction *mpUpdateBindingsAction;
  QAction *mpGenerateVerificationScenariosAction;
  QAction *mpOMSRenameAction;
  QAction *mpUnloadOMSModelAction;
  QAction *mpOMSCalibrateAction;
  QAction *mpOMUQActivitiesAction;
  void createActions();
  LibraryTreeItem* getSelectedLibraryTreeItem();
  void libraryTreeItemExpanded(LibraryTreeItem *pLibraryTreeItem);
  void copyClassPathHelper(const QString &classPath);
public slots:
  void libraryTreeItemExpanded(const QModelIndex &index);
  void libraryTreeItemDoubleClicked(const QModelIndex &index);
  void showContextMenu(QPoint point);
  void openClass();
  void openInformationDialog();
  void createNewModelicaClass();
  void saveClass();
  void saveAsClass();
  void saveTotalClass();
  void copyClassPath();
  void moveClassUp();
  void moveClassDown();
  void moveClassTop();
  void moveClassBottom();
  void instantiateModel();
  void checkModel();
  void checkAllModels();
  void callFunction();
  void simulate();
  void simulateWithTransformationalDebugger();
  void simulateWithAlgorithmicDebugger();
  void simulateWithAnimation();
  void simulationSetup();
  void translateCRML();
  void newCRMLVerificationConfiguration();
  void translateAsCRML();
  void runScript();
  void findUsageOfClass();
  void showClassDiagram();
  void showCRMLDiagram();
  void duplicateClass();
  void unloadClass();
  void reloadClass();
  void unloadTextFile();
  void createNewFile();
  void createNewFileEmpty();
  void createNewFolder();
  void createNewFolderEmpty();
  void renameLibraryTreeItem();
  void deleteTextFile();
  void convertClassUsesLibraries();
  void exportModelFMU();
  void exportModelFMUWithSetup();
  void exportEncryptedPackage();
  void exportReadonlyPackage();
  void exportModelXML();
  void exportModelFigaro();
  void updateBindings();
  void generateVerificationScenarios();
  void OMSRename();
  void unloadOMSModel();
  void OMSCalibrate();
  void runOMUQActivities();
protected:
  virtual void startDrag(Qt::DropActions supportedActions) override;
  virtual void keyPressEvent(QKeyEvent *event) override;
};

class LibraryWidget : public QWidget
{
  Q_OBJECT
public:
  LibraryWidget(QWidget *pParent = 0);
  TreeSearchFilters* getTreeSearchFilters() {return mpTreeSearchFilters;}
  LibraryTreeModel* getLibraryTreeModel() {return mpLibraryTreeModel;}
  LibraryTreeProxyModel* getLibraryTreeProxyModel() {return mpLibraryTreeProxyModel;}
  LibraryTreeView* getLibraryTreeView() {return mpLibraryTreeView;}
  void openFile(QString fileName, QString encoding = Helper::utf8, bool showProgress = true, bool checkFileExists = false, bool loadExternalModel = false, bool skipAddRecentFile = false);
  void openModelicaFile(QString fileName, QString encoding = Helper::utf8, bool showProgress = true, bool secondAttempt = false, int row = -1, bool skipAddRecentFile = false);
  void openEncryptedModelicaLibrary(QString fileName, QString encoding = Helper::utf8, bool showProgress = true, bool skipAddRecentFile = false);
  void openTextFile(QFileInfo fileInfo, bool showProgress = true, bool skipAddRecentFile = false, int row = -1);

  void openDirectory(QFileInfo fileInfo, bool showProgress = true, bool skipAddRecentFile = false, int row = -1);
  void openOMSModelFile(QFileInfo fileInfo, bool showProgress = true, bool skipAddRecentFile = false);
  void parseAndLoadModelicaText(QString modelText);
  bool saveFile(QString fileName, QString contents);
  void ignoreFileChange(const QString &filePath);
  void resyncLibraryFileWatcher();
  bool saveLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool skipValidate = false);
  void saveAsLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  void saveTotalLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  void openLibraryTreeItem(QString nameStructure);
  void loadAutoLoadedLibrary(const QString &modelName);
  bool isLoadingLibraries() const {return mLoadingLibraries;}
  void setLoadingLibraries(bool loadingLibraries);
  bool isCreatingAutoLoadedLibrary() const {return mCreatingAutoLoadedLibrary;}
  void setCreatingAutoLoadedLibrary(bool creatingAutoLoadedLibrary);
  void setAutoSaving(bool autoSaving) {mAutoSaving = autoSaving;}
  void addModelToUpdate(const QString &model) {mModelsToUpdate.append(model);}
  enum FileReloadProblem {ReloadOptionOff, UnsavedChanges, LibraryFileDeleted, FileErrors};
  QList<QPair<QString, FileReloadProblem>> reloadChangedLibraryFiles();
protected:
  virtual bool eventFilter(QObject *pObject, QEvent *pEvent) override;
private:
  bool mLoadingLibraries = false;
  bool mCreatingAutoLoadedLibrary = false;
  bool mAutoSaving = false;
  QTimer mAutoLoadedLibrariesTimer;
  QStringList mAutoLoadedLibrariesList;
  QStringList mModelsToUpdate;
  TreeSearchFilters *mpTreeSearchFilters;
  LibraryTreeModel *mpLibraryTreeModel;
  LibraryTreeProxyModel *mpLibraryTreeProxyModel;
  LibraryTreeView *mpLibraryTreeView;
  LibraryFileWatcher *mpLibraryFileWatcher;
  QSet<QString> mExternallyChangedFiles;
  QStringList mPendingChangedFiles;
  QStringList mPendingDeletedFiles;
  bool mHandlingLibraryFileChanges = false;
  struct LibraryFileChanges {
    QStringList changedFiles;
    QStringList deletedFiles;
    bool rootFileDeleted = false;
    bool hasUnsavedChanges = false;
  };
  QList<LibraryTreeItem*> collectLibraryFileChanges(const QStringList &changedFiles, const QStringList &deletedFiles,
                                                    QHash<LibraryTreeItem*, LibraryFileChanges> *pLibraryChanges);
  bool multipleTopLevelClasses(const QStringList &classesList, const QString &fileName);
  void openModelicaFileHelper(QString fileName, QString encoding, bool showProgress, bool parse, int row);
  bool saveModelicaLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool saveAs);
  bool saveModelicaLibraryTreeItemHelper(LibraryTreeItem *pLibraryTreeItem, bool saveAs);
  bool saveModelicaLibraryTreeItemOneFile(LibraryTreeItem *pLibraryTreeItem, bool saveAs);
  void saveChildLibraryTreeItemsOneFile(LibraryTreeItem *pLibraryTreeItem);
  void saveChildLibraryTreeItemsOneFileHelper(LibraryTreeItem *pLibraryTreeItem);
  bool saveModelicaLibraryTreeItemFolder(LibraryTreeItem *pLibraryTreeItem);
  bool saveTextLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem, bool saveAs);
  bool saveOMSLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  void saveOMSLibraryTreeItemHelper(LibraryTreeItem *pLibraryTreeItem, QString fileName);
  bool saveAsOMSLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  void saveTotalLibraryTreeItemHelper(LibraryTreeItem *pLibraryTreeItem);
  bool isConflictWithLoadedLibraries(const QStringList &classes);
  bool resolveConflictWithLoadedLibraries(const QString &library, const QStringList classes);
  static void cancelLoadingLibraries(const QStringList classes);
  void reDrawModelsToUpdate();
  QString libraryFileWatcherRootForItem(LibraryTreeItem *pLibraryTreeItem) const;
  LibraryTreeItem* topLevelLibraryTreeItemForFile(const QString &filePath) const;
  bool libraryHasUnsavedChanges(LibraryTreeItem *pLibraryTreeItem);
  void clearExternallyChangedFilesForLibrary(LibraryTreeItem *pLibraryTreeItem);
  void reloadLibraryTreeItem(LibraryTreeItem *pLibraryTreeItem);
  void processPendingLibraryFileWatcherChanges();
private slots:
  void handleAutoLoadedLibrary();
  void handleLibraryFileWatcherChanges(const QStringList &changedFiles, const QStringList &createdFiles, const QStringList &deletedFiles);
public slots:
  void loadSystemLibrary();
  void loadSystemLibrary(const QString &library, QString version = QString("default"), bool secondAttempt = false);
  void scrollToActiveLibraryTreeItem();
  void searchClasses();
  void refreshLibraryFileWatcher();
signals:
  void fileSaved(const QString &fileName);
};

#endif // LIBRARYTREEWIDGET_H
