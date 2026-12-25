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

#include "SimulationOutputWidget.h"
#include "ArchivedSimulationsWidget.h"
#include "MainWindow.h"
#include "OMC/OMCProxy.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Modeling/ItemDelegate.h"
#include "Options/OptionsDialog.h"
#include "Util/OutputPlainTextEdit.h"
#include "Util/Style.h"
#include "SimulationOutputHandler.h"
#include "Editors/CEditor.h"
#include "Editors/TextEditor.h"
#include "SimulationDialog.h"
#include "TransformationalDebugger/TransformationsWidget.h"
#include "Plotting/VariablesWidget.h"
#include "omedit_config.h"

#include <QApplication>
#include <QObject>
#include <QHeaderView>
#include <QAction>
#include <QMenu>
#include <QTcpSocket>
#include <QMessageBox>
#include <QTextDocumentFragment>
#include <QClipboard>
#include <QDesktopServices>
#include <QTimer>

extern "C" {
extern const char* System_openModelicaPlatform();
#if defined(__EMSCRIPTEN__)
// Cooperative wasm-jit simulation cancel; defined as EM_JS in OMCProxy.cpp.
int omedit_cancel_available();
void omedit_cancel_sim();
void omedit_clear_cancel();
#endif
}

#if defined(__EMSCRIPTEN__)
// Copies a file of the omc worker to the page MEMFS; defined in OMCProxy.cpp.
bool omcWorkerStageFile(const char *path);
#endif

/*!
 * \class SimulationOutputTree
 * \brief A tree based structure for simulation output messages.
 */
/*!
 * \brief SimulationOutputTree::SimulationOutputTree
 * \param pSimulationOutputWidget
 */
SimulationOutputTree::SimulationOutputTree(SimulationOutputWidget *pSimulationOutputWidget)
  : QTreeView(pSimulationOutputWidget), mpSimulationOutputWidget(pSimulationOutputWidget)
{
  setItemDelegate(new ItemDelegate(this, true));
  setTextElideMode(Qt::ElideNone);
  setIndentation(Helper::treeIndentation);
  setExpandsOnDoubleClick(false);
  setHeaderHidden(true);
  setMouseTracking(true); /* important for Debug more links. */
  setSelectionMode(QAbstractItemView::ExtendedSelection);
  setContextMenuPolicy(Qt::CustomContextMenu);
  setFont(QFont(Helper::monospacedFontInfo.family()));
  connect(this, &SimulationOutputTree::customContextMenuRequested, this, &SimulationOutputTree::showContextMenu);
  connect(header(), &QHeaderView::sectionResized, this, &SimulationOutputTree::callLayoutChanged);
  // create actions
  mpSelectAllAction = new QAction(tr("Select All"), this);
  mpSelectAllAction->setShortcut(QKeySequence("Ctrl+a"));
  mpSelectAllAction->setStatusTip(tr("Selects all the Messages"));
  connect(mpSelectAllAction, &QAction::triggered, this, &SimulationOutputTree::selectAllMessages);
  mpCopyAction = new QAction(QIcon(":/Resources/icons/copy.svg"), Helper::copy, this);
  mpCopyAction->setShortcut(QKeySequence("Ctrl+c"));
  mpCopyAction->setStatusTip(tr("Copy the Message"));
  connect(mpCopyAction, &QAction::triggered, this, &SimulationOutputTree::copyMessages);
  mpExpandAllAction = new QAction(Helper::expandAll, this);
  mpExpandAllAction->setStatusTip(tr("Copy the Message"));
  connect(mpExpandAllAction, &QAction::triggered, this, &SimulationOutputTree::expandAll);
  mpCollapseAllAction = new QAction(Helper::collapseAll, this);
  mpCollapseAllAction->setStatusTip(tr("Copy the Message"));
  connect(mpCollapseAllAction, &QAction::triggered, this, &SimulationOutputTree::collapseAll);
}

/*!
 * \brief SimulationOutputTree::getDepth
 * Asks the model about the depth/level of QModelIndex.
 * \param index
 * \return
 */
int SimulationOutputTree::getDepth(const QModelIndex &index) const
{
  SimulationMessageModel *pSimulationMessageModel = qobject_cast<SimulationMessageModel*>(model());
  if (pSimulationMessageModel) {
    return pSimulationMessageModel->getDepth(index);
  } else {
    return 1;
  }
}

/*!
 * \brief SimulationOutputTree::showContextMenu
 * Shows a context menu when user right click on the Messages tree.
 * Slot activated when SimulationOutputTree::customContextMenuRequested() signal is raised.
 * \param point
 */
void SimulationOutputTree::showContextMenu(QPoint point)
{
  QMenu menu(this);
  menu.addAction(mpSelectAllAction);
  menu.addAction(mpCopyAction);
  menu.addSeparator();
  menu.addAction(mpExpandAllAction);
  menu.addAction(mpCollapseAllAction);
  menu.exec(viewport()->mapToGlobal(point));
}

/*!
 * \brief SimulationOutputTree::callLayoutChanged
 * Slot activated when QHeaderView sectionResized signal is raised.\n
 * Tells the model to emit layoutChanged signal.\n
 * \sa SimulationMessageModel::callLayoutChanged()
 * \param logicalIndex
 * \param oldSize
 * \param newSize
 */
void SimulationOutputTree::callLayoutChanged(int logicalIndex, int oldSize, int newSize)
{
  Q_UNUSED(logicalIndex);
  Q_UNUSED(oldSize);
  Q_UNUSED(newSize);
  SimulationMessageModel *pSimulationMessageModel = qobject_cast<SimulationMessageModel*>(model());
  if (pSimulationMessageModel) {
    pSimulationMessageModel->callLayoutChanged();
  }
}

/*!
 * \brief SimulationOutputTree::selectAllMessages
 * Selects all the Messages.
 * Slot activated when mpSelectAllAction triggered signal is raised.
 */
void SimulationOutputTree::selectAllMessages()
{
  selectAll();
}

/*!
 * \brief SimulationOutputTree::copyMessages
 * Copy the selected Messages to the clipboard.
 * Slot activated when mpCopyAction triggered signal is raised.
 */
void SimulationOutputTree::copyMessages()
{
  SimulationMessageModel *pSimulationMessageModel = qobject_cast<SimulationMessageModel*>(model());
  if (pSimulationMessageModel) {
    QStringList textToCopy;
    QModelIndexList modelIndexes = selectionModel()->selectedRows();

    // Use persistent indexes to avoid invalidation
    QList<QPersistentModelIndex> persistent;
    for (const QModelIndex &idx : modelIndexes) {
      persistent.append(idx);
    }

    // Sort in tree/model order so that we get the correct order since selectionModel()->selectedRows() changes the order.
    std::sort(persistent.begin(), persistent.end());

    for (const QPersistentModelIndex &modelIndex : persistent) {
      SimulationMessage *pSimulationMessage = static_cast<SimulationMessage*>(modelIndex.internalPointer());
      if (pSimulationMessage) {
        /* Ticket:4778 Remove HTML formatting. */
        // textToCopy.append(QString("%1 | %2 | %3")
        //                   .arg(pSimulationMessage->mStream)
        //                   .arg(StringHandler::getSimulationMessageTypeString(pSimulationMessage->mType))
        //                   .arg(pSimulationMessage->mText));
        textToCopy.append(QTextDocumentFragment::fromHtml(QString(pSimulationMessage->mText).remove("<p>").remove("</p>")).toPlainText());
      }
    }
    QApplication::clipboard()->setText(textToCopy.join("\n"));
  }
}

/*!
 * \brief SimulationOutputTree::keyPressEvent
 * Reimplementation of keypressevent.
 * Defines what to do for Ctrl+A, Ctrl+C and Del buttons.
 * \param event
 */
void SimulationOutputTree::keyPressEvent(QKeyEvent *event)
{
  bool controlModifier = event->modifiers().testFlag(Qt::ControlModifier);
  if (controlModifier && event->key() == Qt::Key_A) {
    selectAllMessages();
  } else if (controlModifier && event->key() == Qt::Key_C) {
    copyMessages();
  } else {
    QTreeView::keyPressEvent(event);
  }
}

/*!
 * \class SimulationOutputDialog
 * \brief Creates a dialog that shows the current simulation output.
 */
/*!
 * \brief SimulationOutputWidget::SimulationOutputWidget
 * \param simulationOptions
 * \param pParent
 */
SimulationOutputWidget::SimulationOutputWidget(SimulationOptions simulationOptions, QWidget *pParent)
  : QWidget(pParent), mSimulationOptions(simulationOptions)
{
  // progress label
  mpProgressLabel = new Label;
  mpProgressLabel->setElideMode(Qt::ElideMiddle);
  mpCancelButton = new QPushButton(tr("Cancel Compilation"));
  mpCancelButton->setEnabled(false);
  connect(mpCancelButton, &QPushButton::clicked, this, &SimulationOutputWidget::cancelCompilationOrSimulation);
  mpOpenTransformationalDebuggerButton = new QToolButton;
  mpOpenTransformationalDebuggerButton->setIcon(QIcon(":/Resources/icons/equational-debugger.svg"));
  mpOpenTransformationalDebuggerButton->setToolTip(tr("Open Transformational Debugger"));
  connect(mpOpenTransformationalDebuggerButton, &QToolButton::clicked, this, &SimulationOutputWidget::openTransformationalDebugger);
  mpOpenOutputFileButton = new QPushButton(tr("Open Output File"));
  mpOpenOutputFileButton->setEnabled(false);
  connect(mpOpenOutputFileButton, &QPushButton::clicked, this, &SimulationOutputWidget::openSimulationLogFile);
  mpProgressBar = new QProgressBar;
  mpProgressBar->setAlignment(Qt::AlignHCenter);
  // Generated Files tab widget
  mpGeneratedFilesTabWidget = new QTabWidget;
  mpGeneratedFilesTabWidget->setDocumentMode(true);
  mpGeneratedFilesTabWidget->setMovable(true);
  // Compilation Output TextBox
  mpCompilationOutputTextBox = new OutputPlainTextEdit;
  mpCompilationOutputTextBox->setFont(QFont(Helper::monospacedFontInfo.family()));
  mpGeneratedFilesTabWidget->addTab(mpCompilationOutputTextBox, tr("Compilation"));
  mCompilationStandardError.clear();
  mSimulationStandardOutput.clear();
  mSimulationStandardError.clear();
  // Simulation output handler
  mpSimulationOutputHandler = 0;
  // Simulation Output TextBox
  if (OptionsDialog::instance()->getSimulationPage()->getOutputMode().compare(Helper::structuredOutput) == 0) {
    mIsOutputStructured = true;
    // simulation output browser
    mpSimulationOutputTextBrowser = 0;
    // simulation output tree
    mpSimulationOutputTree = new SimulationOutputTree(this);
    mpGeneratedFilesTabWidget->addTab(mpSimulationOutputTree, Helper::output);
  } else {
    mIsOutputStructured = false;
    // simulation output browser
    mpSimulationOutputTextBrowser = new QTextBrowser;
    mpSimulationOutputTextBrowser->setFont(QFont(Helper::monospacedFontInfo.family()));
    mpSimulationOutputTextBrowser->setOpenLinks(false);
    mpSimulationOutputTextBrowser->setOpenExternalLinks(false);
    connect(mpSimulationOutputTextBrowser, &QTextBrowser::anchorClicked, this, &SimulationOutputWidget::openTransformationBrowser);
    // simulation output tree
    mpSimulationOutputTree = 0;
    mpGeneratedFilesTabWidget->addTab(mpSimulationOutputTextBrowser, Helper::output);
  }
  mpGeneratedFilesTabWidget->setTabEnabled(1, false);
  mpTimesTreeWidget = new QTreeWidget;
  mpTimesTreeWidget->setRootIsDecorated(false);
  mpTimesTreeWidget->setHeaderLabels({tr("Phase"), tr("Time [s]")});
  mpGeneratedFilesTabWidget->addTab(mpTimesTreeWidget, tr("Times"));
  updateTimes();
  mGeneratedFilesList << "%1.makefile" << "%1.lld.rsp";
  // cpp-runtime generated files
  if (simulationOptions.getTargetLanguage().compare("Cpp") == 0) {
    mGeneratedFilesList << "OMCpp%1.cpp"
                        << "OMCpp%1.h"
                        << "OMCpp%1.exp"
                        << "OMCpp%1.lib"
                        << "OMCpp%1AlgLoopMain.cpp"
                        << "OMCpp%1CalcHelperMain.cpp"
                        << "OMCpp%1CalcHelperMain.obj"
                        << "OMCpp%1CalcHelperMain.o"
                        << "OMCpp%1FactoryExport.cpp"
                        << "OMCpp%1Functions.cpp"
                        << "OMCpp%1Functions.h"
                        << "OMCpp%1Initialize.cpp"
                        << "OMCpp%1Initialize.h"
                        << "OMCpp%1Jacobian.cpp"
                        << "OMCpp%1Jacobian.h"
                        << "OMCpp%1Main.cpp"
                        << "OMCpp%1Main.obj"
                        << "OMCpp%1Mixed.cpp"
                        << "OMCpp%1Mixed.h"
                        << "OMCpp%1StateSelection.cpp"
                        << "OMCpp%1StateSelection.h"
                        << "OMCpp%1Types.h"
                        << "OMCpp%1WriteOutput.cpp"
                        << "OMCpp%1WriteOutput.h"
                        << "OMCpp%1Algloop*.h"
                        << "OMCpp%1Algloop*.cpp";
  } else {
    // c-runtime generated files
    mGeneratedFilesList << "%1.c"
                        << "%1.o"
                        << "%1_01exo*.c"
                        << "%1_01exo*.o"
                        << "%1_02nls*.c"
                        << "%1_02nls*.o"
                        << "%1_03lsy*.c"
                        << "%1_03lsy*.o"
                        << "%1_04set*.c"
                        << "%1_04set*.o"
                        << "%1_05evt*.c"
                        << "%1_05evt*.o"
                        << "%1_06inz*.c"
                        << "%1_06inz*.o"
                        << "%1_07dly*.c"
                        << "%1_07dly*.o"
                        << "%1_08bnd*.c"
                        << "%1_08bnd*.o"
                        << "%1_09alg*.c"
                        << "%1_09alg*.o"
                        << "%1_10asr*.c"
                        << "%1_10asr*.o"
                        << "%1_11mix*.c"
                        << "%1_11mix*.o"
                        << "%1_11mix*.h"
                        << "%1_12jac*.c"
                        << "%1_12jac*.o"
                        << "%1_12jac*.h"
                        << "%1_13opt*.c"
                        << "%1_13opt*.o"
                        << "%1_13opt*.h"
                        << "%1_14lnz*.c"
                        << "%1_14lnz*.o"
                        << "%1_15syn*.c"
                        << "%1_15syn*.o"
                        << "%1_16dae*.c"
                        << "%1_16dae*.o"
                        << "%1_16dae*.h"
                        << "%1_18spd*.c"
                        << "%1_18spd*.o"
                        << "%1_functions.c"
                        << "%1_functions.o"
                        << "%1_functions.h"
                        << "%1_records.c"
                        << "%1_records.o"
                        << "%1_includes.h"
                        << "%1_literals.h"
                        << "%1_model.h";
  }
  // replace %1 with the output file name in the generated files list.
  for (QString &file : mGeneratedFilesList) {
    file = file.arg(simulationOptions.getOutputFileName());
  }
  // if show generated files is enabled then open the generated files directory in file explorer.
  if (simulationOptions.getShowGeneratedFiles()) {
    QUrl dir (QString("file:///%1").arg(simulationOptions.getWorkingDirectory()));
    if (!QDesktopServices::openUrl(dir)) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, GUIMessages::getMessage(GUIMessages::UNABLE_TO_OPEN_FILE).arg(dir.toString()),
                                                            Helper::scriptingKind, Helper::errorLevel));
    }
  }
  // layout
  QGridLayout *pMainLayout = new QGridLayout;
  pMainLayout->setContentsMargins(5, 5, 5, 5);
  pMainLayout->addWidget(mpProgressLabel, 0, 0);
  pMainLayout->addWidget(mpProgressBar, 0, 1);
  pMainLayout->addWidget(mpCancelButton, 0, 2);
  pMainLayout->addWidget(mpOpenTransformationalDebuggerButton, 0, 3);
  pMainLayout->addWidget(mpOpenOutputFileButton, 0, 4);
  pMainLayout->addWidget(mpGeneratedFilesTabWidget, 1, 0, 1, 5);
  setLayout(pMainLayout);
  // create the ArchivedSimulationItem
  mpArchivedSimulationItem = new ArchivedSimulationItem(mSimulationOptions.getOutputFileName(), mSimulationOptions.getStartTime().toDouble(), mSimulationOptions.getStopTime().toDouble(), this);
  ArchivedSimulationsWidget::instance()->getArchivedSimulationsTreeWidget()->addTopLevelItem(mpArchivedSimulationItem);
  // start the tcp server (the wasm-jit in-process run has no socket-based progress
  // stream, and Qt for WebAssembly has no working sockets)
#if defined(__EMSCRIPTEN__)
  mpTcpServer = 0;
  mSocketState = SocketState::NotConnected;
#else
  mpTcpServer = new QTcpServer;
  mSocketState = SocketState::NotConnected;
  mpTcpServer->listen(QHostAddress(QHostAddress::LocalHost));
  connect(mpTcpServer, &QTcpServer::newConnection, this, &SimulationOutputWidget::createSimulationProgressSocket);
#endif
  mpCompilationProcess = 0;
  setCompilationProcessKilled(false);
  mIsCompilationProcessRunning = false;
  mpPostCompilationProcess = 0;
  setPostCompilationProcessKilled(false);
  mIsPostCompilationProcessRunning = false;
  mpSimulationProcess = 0;
  setSimulationProcessKilled(false);
  mIsSimulationProcessRunning = false;
}

/*!
 * \brief SimulationOutputWidget::~SimulationOutputWidget
 */
SimulationOutputWidget::~SimulationOutputWidget()
{
#if QT_CONFIG(process)
  // compilation process
  if (mpCompilationProcess && isCompilationProcessRunning()) {
    mpCompilationProcess->kill();
    mpCompilationProcess->deleteLater();
  }
  // post compilation process
  if (mpPostCompilationProcess && isPostCompilationProcessRunning()) {
    mpPostCompilationProcess->kill();
    mpPostCompilationProcess->deleteLater();
  }
  // simulation process
  if (mpSimulationProcess && isSimulationProcessRunning()) {
    mpSimulationProcess->kill();
    mpSimulationProcess->deleteLater();
  }
#endif
  /* Ticket:3788 comment:12 Delete the entire simulation folder. */
  if (OptionsDialog::instance()->getSimulationPage()->getDeleteEntireSimulationDirectoryCheckBox()->isChecked()) {
    Utilities::removeDirectoryRecursively(mSimulationOptions.getWorkingDirectory());
  }
  if (mpSimulationOutputHandler) {
    delete mpSimulationOutputHandler;
  }
#if !defined(__EMSCRIPTEN__)
  if (mpTcpServer) {
    mpTcpServer->deleteLater();
  }
#endif
}

QString SimulationOutputWidget::getCompilationStandardError()
{
  return mCompilationStandardError;
}

/*!
 * \brief SimulationOutputWidget::start
 * Starts the compilation/simulation.
 */
void SimulationOutputWidget::start()
{
#if QT_CONFIG(process)
  if (!mSimulationOptions.isReSimulate()) {
    compileModel();
  } else {
    runSimulationExecutable();
  }
#endif
}

/*!
 * \brief SimulationOutputWidget::runWasmJitSimulation
 * Runs an already-translated wasm-jit model in-process and shows omc's simulate()
 * output in this widget's log. The wasm-jit target has no simulation executable or
 * process pipeline (used by the web build and native builds without a C compiler),
 * so omc runs the JIT-compiled model itself and reports through the SimulationResult
 * record instead of a process' stdout. Surfacing that here means a failed run (e.g.
 * a non-converging nonlinear system) is visible instead of silently doing nothing.
 */
void SimulationOutputWidget::runWasmJitSimulation(const QString &simulationParameters)
{
  mIsWasmJit = true;
  mWasmJitSimulationParameters = simulationParameters;
  if (mSimulationOptions.getBuildOnly()) {
    mpProgressBar->setRange(0, 1);
    mpProgressBar->setValue(1);
    const QString progressStr = tr("Compilation of %1 finished.").arg(mSimulationOptions.getClassName());
    mpProgressLabel->setText(progressStr);
    updateMessageTab(progressStr);
    mpArchivedSimulationItem->setStatus(Helper::finished);
    return;
  }
  mResultFileLastModifiedDateTime = QDateTime::currentDateTime();
  mIsLogFileWrittenByOmc = true;
  mpProgressBar->setRange(0, 0);
  mpProgressLabel->setText(tr("Running simulation of %1.").arg(mSimulationOptions.getClassName()));
  writeCompilationOutput(tr("Model translated to the wasm-jit target; running in-process (no external compilation)."), OptionsDialog::instance()->getMessagesPage()->getNotificationColor());
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  // Run where the executable would (Ticket:4583), so the model finds its input files.
  pOMCProxy->changeDirectory(OptionsDialog::instance()->getGeneralSettingsPage()->getWorkingDirectory());
  // The runtime flags (-lv logging streams, solver options, …) are not part of
  // simulationParameters; pass them via simflags so the wasm-jit run honours them
  // (e.g. -lv=LOG_STATS), as the native executable would receive on its command line.
  // -logFormat=xml, as the native run's xmltcp, keeps the equation indexes a message
  // names; the "Debug more" links come from them. First, so a user's own wins.
  // omc splits simflags on whitespace outside quotes, e.g. in a -r path.
  QStringList simflagsList = QStringList() << "-logFormat=xml" << mSimulationOptions.getSimulationFlags();
  for (QString &flag : simflagsList) {
    if (flag.contains(QRegularExpression("\\s"))) {
      flag = QString("'%1'").arg(flag);
    }
  }
  const QString simflags = simflagsList.join(" ");
  const QString command = QString("simulate(%1, %2, resimulateExecutable=\"%3\", simflags=\"%4\")")
                              .arg(mSimulationOptions.getClassName(), simulationParameters,
                                   mSimulationOptions.getOutputFileName(), simflags);
  // Echo the flags in the compilation output (always visible) so the run is
  // debuggable even if the simulation-messages path has a problem.
  writeCompilationOutput(tr("Simulation flags: %1").arg(simflags.isEmpty() ? tr("(none)") : simflags), OptionsDialog::instance()->getMessagesPage()->getNotificationColor());
  mIsWasmJitSimulationRunning = true;
#if defined(__EMSCRIPTEN__)
  // Cooperative cancel: enable the button (sendCommand spins a nested QEventLoop, so
  // a click reaches cancelCompilationOrSimulation and sets the shared flag the omc
  // driver polls). Only when the shared buffer exists (cross-origin isolated).
  mWasmJitCancelled = false;
  if (omedit_cancel_available()) {
    omedit_clear_cancel();
    mpCancelButton->setText(tr("Cancel Simulation"));
    mpCancelButton->setEnabled(true);
  }
#endif
  {
    OMCLongOperation longOperation;
    QTimer progressTimer;
    connect(&progressTimer, &QTimer::timeout, this, [this]() {
      const int permille = OMCProxy::simulationProgress();
      if (permille >= 0) {
        mpProgressBar->setRange(0, 1000);
        mpProgressBar->setValue(permille);
      }
    });
    progressTimer.start(100);
    pOMCProxy->sendCommand(command);
  }
  mIsWasmJitSimulationRunning = false;
#if defined(__EMSCRIPTEN__)
  mpCancelButton->setEnabled(false);
#endif
  const QString simulationResult = pOMCProxy->getResult();
  pOMCProxy->printMessagesStringInternal();
  // The SimulationResult record carries the run's messages; an empty resultFile
  // means the run failed and the messages say why.
  const QString resultFile = QRegularExpression("resultFile = \"([^\"]*)\"").match(simulationResult).captured(1);
  QString messages = QRegularExpression("messages = \"(.*)\",\\s*\\n\\s*timeFrontend", QRegularExpression::DotMatchesEverythingOption)
                         .match(simulationResult).captured(1);
  messages.replace("\\\"", "\"");
  const bool ok = !resultFile.isEmpty();
  mWasmJitSimulationSucceeded = ok && !mWasmJitCancelled;
  mSimulationStandardOutput = messages;
  const QRegularExpressionMatch timeSimulation = QRegularExpression("timeSimulation = ([^,\\s]+)").match(simulationResult);
  if (timeSimulation.hasMatch()) {
    mSimulationTime = timeSimulation.captured(1).toDouble();
    updateTimes();
  }
  updateDebugInfoAvailable();
  // Enable + switch to the Output tab; on the native path this is done when the
  // simulation process starts, but that code is compiled out on wasm (no QProcess),
  // so the wasm-jit path must do it here or the messages land in a disabled tab.
  mpGeneratedFilesTabWidget->setTabEnabled(1, true);
  mpGeneratedFilesTabWidget->setCurrentIndex(1);
  const int xmlStart = messages.indexOf("<message ");
  if (xmlStart >= 0) {
    // The XML log, parsed as the native run's socket stream is. omc puts a failed
    // run's "Simulation execution failed ..." line in front of it as plain text.
    const QString prefix = messages.left(xmlStart).trimmed();
    if (!prefix.isEmpty()) {
      writeSimulationOutput(prefix, ok ? StringHandler::Unknown : StringHandler::Error, true);
    }
    writeSimulationOutput(messages.mid(xmlStart), StringHandler::Unknown, false);
  } else if (!messages.trimmed().isEmpty()) {
    // A run that failed before the runtime took -logFormat=xml logs plain text.
    // Write each log line as its own message: writeSimulationOutput wraps the text
    // in a <message text="…"/> element, and XML attribute-value normalization would
    // otherwise collapse the embedded newlines of a multi-line blob into spaces.
    const QStringList lines = messages.split('\n');
    for (const QString &line : lines) {
      if (!line.trimmed().isEmpty()) {
        writeSimulationOutput(line, ok ? StringHandler::Unknown : StringHandler::Error, true);
      }
    }
  } else if (!ok) {
    writeSimulationOutput(tr("Simulation of %1 failed.").arg(mSimulationOptions.getClassName()), StringHandler::Error, true);
  }
#if defined(__EMSCRIPTEN__)
  // -r puts the result in the model's directory in the worker VFS. Stage it into
  // the page MEMFS at the same path for OMPlot's .mat reader.
  omcWorkerStageFile(QString("%1/%2").arg(mSimulationOptions.getWorkingDirectory(), mSimulationOptions.getFullResultFileName()).toUtf8().constData());
#endif
  mpProgressBar->setRange(0, 100);
  mpProgressBar->setValue(100);
  const QString progressStr = mWasmJitCancelled ? tr("Simulation of %1 cancelled.").arg(mSimulationOptions.getClassName())
                            : ok ? tr("Simulation of %1 finished.").arg(mSimulationOptions.getClassName())
                                 : tr("Simulation of %1 failed.").arg(mSimulationOptions.getClassName());
  mpProgressLabel->setText(progressStr);
  updateMessageTab(progressStr);
  mpCancelButton->setEnabled(false);
  mpOpenOutputFileButton->setEnabled(true);
  MainWindow::instance()->getSimulationDialog()->simulationProcessFinished(mSimulationOptions, mResultFileLastModifiedDateTime);
  mpArchivedSimulationItem->setStatus(Helper::finished);
  emit simulationFinished();
}

/*!
 * \brief SimulationOutputWidget::writeSimulationMessage
 * Writes the simulation output in a formatted text form.\n
 * \param type
 * \param text
 * \param index
 */
void SimulationOutputWidget::writeSimulationMessage(StringHandler::SimulationMessageType type, QString text, QString index)
{
  /* move the cursor down before adding to the logger. */
  QTextCursor textCursor = mpSimulationOutputTextBrowser->textCursor();
  textCursor.movePosition(QTextCursor::End);
  mpSimulationOutputTextBrowser->setTextCursor(textCursor);
  /* set the text color */
  QTextCharFormat charFormat = mpSimulationOutputTextBrowser->currentCharFormat();
  charFormat.setForeground(OptionsDialog::instance()->getMessagesPage()->getColor(type));
  mpSimulationOutputTextBrowser->setCurrentCharFormat(charFormat);
  /* append the output */
  /* write the error message */
  if (text.compare(Helper::displayLimit) == 0) {
    QString simulationLogFilePath = QString("%1/%2.log").arg(mSimulationOptions.getWorkingDirectory()).arg(mSimulationOptions.getOutputFileName());
    mpSimulationOutputTextBrowser->insertHtml(Helper::displayLimitMsg.arg(simulationLogFilePath));
  } else {
    mpSimulationOutputTextBrowser->insertPlainText(text);
  }
  /* write the error link */
  if (!index.isEmpty() && mDebugInfoAvailable) {
    mpSimulationOutputTextBrowser->insertHtml("&nbsp;<a href=\"omedittransformationsbrowser://" + QUrl::fromLocalFile(mSimulationOptions.getWorkingDirectory() + "/" + mSimulationOptions.getOutputFileName() + "_info.json").path() + "?index=" + index + "\">Debug more</a><br />");
  } else {
    mpSimulationOutputTextBrowser->insertPlainText("\n");
  }
}

/*!
 * \brief SimulationOutputWidget::embeddedServerInitialized
 * Calls a function for creating an OpcUaClient object.
 */
void SimulationOutputWidget::embeddedServerInitialized()
{
  QString errorString;
  if (!MainWindow::instance()->getSimulationDialog()->createOpcUaClient(mSimulationOptions, &errorString)) {
    writeSimulationOutput(errorString, StringHandler::Error, true);
  }
}

#if QT_CONFIG(process)
/*!
 * \brief SimulationOutputWidget::compileModel
 * Compiles the simulation model.
 */
void SimulationOutputWidget::compileModel()
{
#if defined(_WIN32)
  const QString exeSuffix(".exe"), lldFlavor("link");
#elif defined(__APPLE__)
  const QString exeSuffix, lldFlavor("darwin");
#else
  const QString exeSuffix, lldFlavor("gnu");
#endif
  const QString lldResponseFile = mSimulationOptions.getOutputFileName() + ".lld.rsp";
  const bool linkWithLld = mSimulationOptions.isLinkedWithLld()
                           && QFile::exists(QString("%1/%2").arg(mSimulationOptions.getWorkingDirectory(), lldResponseFile));
  const QString libDir = QString("%1/lib/%2/omc").arg(Helper::OpenModelicaHome, HOST_SHORT);
  if (linkWithLld) {
    // The executable is a launcher that loads the shared library lld writes.
    QFile launcher(QString("%1/omc_launcher%2").arg(libDir, exeSuffix));
    const QString executable = QString("%1/%2%3").arg(mSimulationOptions.getWorkingDirectory(), mSimulationOptions.getOutputFileName(), exeSuffix);
    QFile::remove(executable);
    if (!launcher.copy(executable)) {
      writeCompilationOutput(QString("%1: %2\n").arg(launcher.fileName(), launcher.errorString()), OptionsDialog::instance()->getMessagesPage()->getErrorColor());
      compilationProcessFinishedHelper(1, QProcess::NormalExit);
      return;
    }
  }
  mpCompilationProcess = new QProcess;
  mpCompilationProcess->setWorkingDirectory(mSimulationOptions.getWorkingDirectory());
  connect(mpCompilationProcess, &QProcess::started, this, &SimulationOutputWidget::compilationProcessStarted);
  connect(mpCompilationProcess, &QProcess::readyReadStandardOutput, this, &SimulationOutputWidget::readCompilationStandardOutput);
  connect(mpCompilationProcess, &QProcess::readyReadStandardError, this, &SimulationOutputWidget::readCompilationStandardError);
  connect(mpCompilationProcess, &QProcess::errorOccurred, this, &SimulationOutputWidget::compilationProcessError);
  connect(mpCompilationProcess, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this, &SimulationOutputWidget::compilationProcessFinished);
  if (linkWithLld) {
#if defined(_WIN32)
    const QString lld = QString("%1/bin/lld.exe").arg(Helper::OpenModelicaHome);
#else
    const QString lld = QString("%1/lld").arg(libDir);
#endif
    const QStringList args{"-flavor", lldFlavor, "@" + lldResponseFile};
    writeCompilationOutput(QString("%1 %2\n").arg(lld, args.join(" ")), Style::messagesCommandColor());
    mpCompilationProcess->start(lld, args);
    return;
  }
  QString numProcs, linkType("dynamic");
  if (mSimulationOptions.getNumberOfProcessors() == 0) {
    numProcs = QString::number(mSimulationOptions.getNumberOfProcessors());
  } else {
    numProcs = QString::number(mSimulationOptions.getNumberOfProcessors());
  }
  QStringList args;
#if defined(_WIN32)
  if (OptionsDialog::instance()->getSimulationPage()->getUseStaticLinkingCheckBox()->isChecked()) {
    linkType = "static";
  }
  SimulationPage *pSimulationPage = OptionsDialog::instance()->getSimulationPage();
  args << mSimulationOptions.getOutputFileName()
       << pSimulationPage->getTargetBuildComboBox()->itemData(pSimulationPage->getTargetBuildComboBox()->currentIndex()).toString()
       << System_openModelicaPlatform() << "parallel" << linkType << numProcs << "0";
  QString compilationProcessPath = QString(Helper::OpenModelicaHome) + "/share/omc/scripts/Compile.bat";
  writeCompilationOutput(QString("%1 %2\n").arg(compilationProcessPath).arg(args.join(" ")), Style::messagesCommandColor());
  mpCompilationProcess->start(compilationProcessPath, args);
#else
  int numProcsInt = numProcs.toInt();
  if (numProcsInt > 1) {
    args << "-j" + numProcs;
  }
  args << "-f" << mSimulationOptions.getOutputFileName() + ".makefile";
#  if !defined(__FreeBSD__)
  writeCompilationOutput(QString("%1 %2\n").arg("make").arg(args.join(" ")), Style::messagesCommandColor());
  mpCompilationProcess->start("make", args);
#  else
  writeCompilationOutput(QString("%1 %2\n").arg("gmake").arg(args.join(" ")), Style::messagesCommandColor());
  mpCompilationProcess->start("gmake", args);
#  endif
#endif
}


/*!
 * \brief SimulationOutputWidget::runPostCompilation
 * Runs the post compilation command after the compilation of the model.
 */
void SimulationOutputWidget::runPostCompilation()
{
  const QString postCompilationCommand = OptionsDialog::instance()->getSimulationPage()->getPostCompilationCommand();
  if (postCompilationCommand.size()) {
    mpPostCompilationProcess = new QProcess;
    mpPostCompilationProcess->setWorkingDirectory(mSimulationOptions.getWorkingDirectory());
    connect(mpPostCompilationProcess, &QProcess::started, this, &SimulationOutputWidget::postCompilationProcessStarted);
    connect(mpPostCompilationProcess, &QProcess::readyReadStandardOutput, this, &SimulationOutputWidget::readPostCompilationStandardOutput);
    connect(mpPostCompilationProcess, &QProcess::readyReadStandardError, this, &SimulationOutputWidget::readPostCompilationStandardError);
    connect(mpPostCompilationProcess, &QProcess::errorOccurred, this, &SimulationOutputWidget::postCompilationProcessError);
    connect(mpPostCompilationProcess, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this, &SimulationOutputWidget::postCompilationProcessFinished);
    writeCompilationOutput(QString("%1\n").arg(postCompilationCommand), Style::messagesCommandColor());
    QStringList args(QProcess::splitCommand(postCompilationCommand));
    const QString program(args.takeFirst());
    mpPostCompilationProcess->start(program, args);
  } else {
    // no post-compilation step, run directly the simulation
    if (!mSimulationOptions.getBuildOnly() && !mSimulationOptions.getLaunchAlgorithmicDebugger()) {
      runSimulationExecutable();
    }
  }
}

/*!
 * \brief SimulationOutputWidget::postCompilationProcessStarted
* Slot activated when mpPostCompilationProcess started signal is raised.\n
 * Updates the progress label, bar and button controls.
 */
void SimulationOutputWidget::postCompilationProcessStarted()
{
  mIsPostCompilationProcessRunning = true;
  const QString progressStr = tr("Post compiling %1.").arg(mSimulationOptions.getClassName());
  mpProgressLabel->setText(progressStr);
  mpProgressBar->setRange(0, 0);
  mpProgressBar->setTextVisible(false);
  updateMessageTab(progressStr);
  mpCancelButton->setText(tr("Cancel Compilation"));
  mpCancelButton->setEnabled(true);
}

/*!
 * \brief SimulationOutputWidget::readPostCompilationStandardOutput
 * Slot activated when mpPostCompilationProcess readyReadStandardOutput signal is raised.\n
 */
void SimulationOutputWidget::readPostCompilationStandardOutput()
{
  writeCompilationOutput(QString(mpPostCompilationProcess->readAllStandardOutput()), OptionsDialog::instance()->getMessagesPage()->getNotificationColor());
}

/*!
 * \brief SimulationOutputWidget::readPostCompilationStandardError
 * Slot activated when mpPostCompilationProcess readyReadStandardError signal is raised.\n
 */
void SimulationOutputWidget::readPostCompilationStandardError()
{
  QString output = QString(mpPostCompilationProcess->readAllStandardError());
  mCompilationStandardError += output;
  writeCompilationOutput(output, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
}

/*!
 * \brief SimulationOutputWidget::postCompilationProcessError
 * Slot activated when mpPostCompilationProcess errorOccurred signal is raised.\n
 * \param error
 */
void SimulationOutputWidget::postCompilationProcessError(QProcess::ProcessError error)
{
  Q_UNUSED(error);
  mIsPostCompilationProcessRunning = false;
  /* this signal is raised when we kill the compilation process forcefully. */
  if (isPostCompilationProcessKilled()) {
    return;
  }
  QString errorString = mpPostCompilationProcess->errorString();
  mCompilationStandardError += errorString;
  writeCompilationOutput(errorString, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
}

/*!
 * \brief SimulationOutputWidget::postCompilationProcessFinished
 * Slot activated when mpPostCompilationProcess finished signal is raised.\n
 * If the mpPostCompilationProcess finished normally then run the simulation executable.\n
 * \param exitCode
 * \param exitStatus
 */
void SimulationOutputWidget::postCompilationProcessFinished(int exitCode, QProcess::ExitStatus exitStatus)
{
  mIsPostCompilationProcessRunning = false;
  QString exitCodeStr = tr("Post compilation process failed. Exited with code %1.").arg(Utilities::formatExitCode(exitCode));
  if (exitStatus == QProcess::NormalExit && exitCode == 0) {
    writeCompilationOutput(tr("Post compilation process finished successfully.\n"), Style::messagesCommandColor());
    postCompilationProcessFinishedHelper(exitCode, exitStatus);
    // if not build only and launch the algorithmic debugger is false then run the simulation process.
    if (!mSimulationOptions.getBuildOnly() && !mSimulationOptions.getLaunchAlgorithmicDebugger()) {
      runSimulationExecutable();
    }
  } else if (mpCompilationProcess->error() == QProcess::UnknownError) {
    writeCompilationOutput(exitCodeStr, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
    postCompilationProcessFinishedHelper(exitCode, exitStatus);
  } else {
    writeCompilationOutput(mpCompilationProcess->errorString() + "\n" + exitCodeStr, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
    postCompilationProcessFinishedHelper(exitCode, exitStatus);
  }
}

void SimulationOutputWidget::postCompilationProcessFinishedHelper(int exitCode, QProcess::ExitStatus exitStatus)
{
  QString progressStr;
  mpProgressBar->setRange(0, 1);
  mpCancelButton->setEnabled(false);
  if (exitStatus == QProcess::NormalExit && exitCode == 0) {
    mpProgressBar->setValue(1);
    progressStr = tr("Post compilation of %1 finished.").arg(mSimulationOptions.getClassName());
  } else {
    mpProgressBar->setValue(0);
    progressStr = tr("Post compilation of %1 failed.").arg(mSimulationOptions.getClassName());
  }
  mpProgressLabel->setText(progressStr);
  updateMessageTab(progressStr);
}
#endif // QT_CONFIG(process)

/*!
 * \brief SimulationOutputWidget::updateMessageTab
 * Updates the corresponsing MessageTab.
 */
void SimulationOutputWidget::updateMessageTab(const QString &text)
{
  emit updateText(text);
  emit updateProgressBar(mpProgressBar);
}

/*!
 * \brief SimulationOutputWidget::updateMessageTabProgress
 * Updates the progress bar of MessageTab
 */
void SimulationOutputWidget::updateMessageTabProgress()
{
  emit updateProgressBar(mpProgressBar);
}

/*!
 * \brief SimulationOutputWidget::reSimulate
 * Calls VariablesWidget::reSimulate which shows the re-simulation setup dialog.
 * \param showSetup indicates whether to show the re-simulation setup dialog or not.
 */
void SimulationOutputWidget::reSimulate(bool showSetup)
{
  VariablesTreeItem *pVariablesTreeItem = MainWindow::instance()->getVariablesWidget()->getVariablesTreeModel()->findVariablesTreeItemOneLevel(mSimulationOptions.getFullResultFileName());
  MainWindow::instance()->getVariablesWidget()->reSimulate(mSimulationOptions, pVariablesTreeItem, showSetup);
}

/*!
 * \brief SimulationOutputWidget::startSimulationAfterBuild
 * Resumes execution by launching the simulation executable after a successful
 * build-only compilation phase.  Clears the build-only flag so the simulation
 * process is allowed to run and intermediate files are cleaned up correctly
 * when it finishes.
 *
 * This is used by the MCP server to implement a two-phase workflow: compile
 * first (build-only), inspect the generated artefacts, then run — all without
 * a second compilation pass.
 */
void SimulationOutputWidget::startSimulationAfterBuild()
{
  mSimulationOptions.setBuildOnly(false);
  if (mIsWasmJit) {
    runWasmJitSimulation(mWasmJitSimulationParameters);
    return;
  }
#if QT_CONFIG(process)
  runSimulationExecutable();
#endif
}

#if QT_CONFIG(process)

/*!
 * \brief SimulationOutputWidget::runSimulationExecutable
 * Runs the simulation executable.
 */
void SimulationOutputWidget::runSimulationExecutable()
{
  updateDebugInfoAvailable();
  mpSimulationProcess = new QProcess;
  /* Ticket:4583
   * Use the OMEdit working directory so users can put their input files there.
   */
//  mpSimulationProcess->setWorkingDirectory(simulationOptions.getWorkingDirectory());
  mpSimulationProcess->setWorkingDirectory(OptionsDialog::instance()->getGeneralSettingsPage()->getWorkingDirectory());
  connect(mpSimulationProcess, &QProcess::started, this, &SimulationOutputWidget::simulationProcessStarted);
  connect(mpSimulationProcess, &QProcess::readyReadStandardOutput, this, &SimulationOutputWidget::readSimulationStandardOutput);
  connect(mpSimulationProcess, &QProcess::readyReadStandardError, this, &SimulationOutputWidget::readSimulationStandardError);
  connect(mpSimulationProcess, &QProcess::errorOccurred, this, &SimulationOutputWidget::simulationProcessError);
  connect(mpSimulationProcess, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this, &SimulationOutputWidget::simulationProcessFinished);
  QStringList args(QString("-port=").append(QString::number(mpTcpServer->serverPort())));
  args << "-logFormat=xmltcp" << mSimulationOptions.getSimulationFlags();
  // start the executable
  QString fileName = QString(mSimulationOptions.getWorkingDirectory()).append("/").append(mSimulationOptions.getOutputFileName());
  fileName = fileName.replace("//", "/");
  // run the simulation executable to create the result file
#if defined(_WIN32)
  SimulationPage *pSimulationPage = OptionsDialog::instance()->getSimulationPage();
  mIsWslSimulation = pSimulationPage->getTargetBuildComboBox()->currentData().toString() == "wsl";
  if (mIsWslSimulation) {
    // The Linux executable runs in WSL. Under its default NAT networking it cannot
    // reach the TCP port, so the XML log comes on stdout.
    args = QStringList() << "--cd" << QDir::toNativeSeparators(QString(Helper::OpenModelicaHome) + "/share/omc/scripts")
                         << "--exec" << "sh" << "wsl-run.sh"
                         << QDir::toNativeSeparators(OptionsDialog::instance()->getGeneralSettingsPage()->getWorkingDirectory())
                         << fileName << "-logFormat=xml" << mSimulationOptions.getSimulationFlags();
    fileName = "wsl.exe";
  } else {
    QString errorMsg;
    QProcessEnvironment processEnvironment = StringHandler::modelicaSimulationProcessEnvironment(fileName + ".bat", &errorMsg);
    if (!errorMsg.isEmpty()) {
      writeSimulationOutput(errorMsg, StringHandler::Error, true);
    }
    fileName = fileName.append(".exe");
    QFileInfo fileInfo(mSimulationOptions.getFileName());
    processEnvironment.insert("PATH", fileInfo.absoluteDir().absolutePath() + ";" + processEnvironment.value("PATH"));
    mpSimulationProcess->setProcessEnvironment(processEnvironment);
  }
#endif
  // make the output tab enabled and current
  mpGeneratedFilesTabWidget->setTabEnabled(1, true);
  mpGeneratedFilesTabWidget->setCurrentIndex(1);
  writeSimulationOutput(QString("%1 %2").arg(fileName).arg(args.join(" ")), StringHandler::OMEditInfo, true);
  mpSimulationProcess->start(fileName, args);
}
#endif // QT_CONFIG(process)

/*!
 * \brief SimulationOutputWidget::writeCompilationOutput
 * Writes the compilation standard output to the compilation output text box.
 * \param output
 * \param color
 */
void SimulationOutputWidget::writeCompilationOutput(QString output, QColor color)
{
  QTextCharFormat format;
  format.setForeground(color);
  mpCompilationOutputTextBox->appendOutput(output, format);
}

/*!
 * \brief SimulationOutputWidget::updateTimes
 * Shows the times of the phases that are known in the times tab.
 */
void SimulationOutputWidget::updateTimes()
{
  const TranslationTimes translation = mSimulationOptions.getTranslationTimes();
  const double compilation = translation.compile >= 0 && mCompilationTime >= 0 ? translation.compile + mCompilationTime
                                                                               : qMax(translation.compile, mCompilationTime);
  const QList<QPair<QString, double>> times{{tr("Frontend"), translation.frontend}, {tr("Backend"), translation.backend},
                                            {tr("SimCode"), translation.simCode}, {tr("Templates"), translation.templates},
                                            {tr("Compilation"), compilation}, {Helper::simulation, mSimulationTime}};
  mpTimesTreeWidget->clear();
  double total = 0;
  auto addTime = [this](const QString &phase, double seconds) {
    QTreeWidgetItem *pItem = new QTreeWidgetItem({phase, QString::number(seconds, 'f', 3)});
    pItem->setTextAlignment(1, Qt::AlignRight | Qt::AlignVCenter);
    mpTimesTreeWidget->addTopLevelItem(pItem);
  };
  for (const auto &time : times) {
    if (time.second >= 0) {
      total += time.second;
      addTime(time.first, time.second);
    }
  }
  addTime(tr("Total"), total);
}

#if QT_CONFIG(process)
void SimulationOutputWidget::compilationProcessFinishedHelper(int exitCode, QProcess::ExitStatus exitStatus)
{
  QString progressStr;
  mpProgressBar->setRange(0, 1);
  mpCancelButton->setEnabled(false);
  const bool encrypted = usesEncryptedLibrary();
  if (exitStatus == QProcess::NormalExit && exitCode == 0) {
    mpProgressBar->setValue(1);
    bool profiling = mSimulationOptions.getProfiling().compare(QStringLiteral("none")) != 0;
    if (!encrypted && mSimulationOptions.getBuildOnly() &&
        (OptionsDialog::instance()->getDebuggerPage()->getAlwaysShowTransformationsCheckBox()->isChecked() ||
         mSimulationOptions.getLaunchTransformationalDebugger() || profiling)) {
      MainWindow::instance()->showTransformationsWidget(mSimulationOptions.getWorkingDirectory() + "/" + mSimulationOptions.getOutputFileName() + "_info.json", profiling, false);
    }
    MainWindow::instance()->getSimulationDialog()->showAlgorithmicDebugger(mSimulationOptions);
    progressStr = tr("Compilation of %1 finished.").arg(mSimulationOptions.getClassName());
  } else {
    mpProgressBar->setValue(0);
    progressStr = tr("Compilation of %1 failed.").arg(mSimulationOptions.getClassName());
  }
  mpProgressLabel->setText(progressStr);
  updateMessageTab(progressStr);
  mpArchivedSimulationItem->setStatus(Helper::finished);
  // remove the generated files
  if (encrypted) {
    // the generated code and the equations of an encrypted library must not stay on disk
    deleteIntermediateCompilationFiles(true);
    QFile::remove(QString("%1/%2_info.json").arg(mSimulationOptions.getWorkingDirectory(), mSimulationOptions.getOutputFileName()));
    mpOpenTransformationalDebuggerButton->setEnabled(false);
  } else if (mSimulationOptions.getBuildOnly()) {
    deleteIntermediateCompilationFiles();
  }
}
#endif // QT_CONFIG(process)

/*!
 * \brief SimulationOutputWidget::usesEncryptedLibrary
 * Returns true if the simulated class uses an encrypted library.
 */
bool SimulationOutputWidget::usesEncryptedLibrary() const
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  LibraryTreeItem *pRootLibraryTreeItem = pLibraryTreeModel->getRootLibraryTreeItem();
  bool encryptedLibraryLoaded = false;
  for (int i = 0; i < pRootLibraryTreeItem->childrenSize(); i++) {
    if (pRootLibraryTreeItem->childAt(i)->isEncryptedClass()) {
      encryptedLibraryLoaded = true;
      break;
    }
  }
  if (!encryptedLibraryLoaded) {
    return false;
  }
  const QList<QString> usedClassNames = MainWindow::instance()->getOMCProxy()->getUsedClassNames(mSimulationOptions.getClassName());
  // omc could not tell which classes are used, so assume the encrypted library is one of them
  if (usedClassNames.isEmpty()) {
    return true;
  }
  foreach (const QString &usedClassName, usedClassNames) {
    LibraryTreeItem *pLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItemOneLevel(StringHandler::getFirstWordBeforeDot(usedClassName));
    if (pLibraryTreeItem && pLibraryTreeItem->isEncryptedClass()) {
      return true;
    }
  }
  return false;
}

/*!
 * \brief SimulationOutputWidget::deleteIntermediateCompilationFiles
 * Deletes the intermediate compilation files
 * \param force - delete the files even if the user wants to keep them.
 */
void SimulationOutputWidget::deleteIntermediateCompilationFiles(bool force)
{
  if (force || OptionsDialog::instance()->getSimulationPage()->getDeleteIntermediateCompilationFilesCheckBox()->isChecked()) {
    const QString workingDirectory = mSimulationOptions.getWorkingDirectory();

    QStringList filesList = QDir(workingDirectory).entryList(mGeneratedFilesList, QDir::Files | QDir::NoSymLinks |
                                                             QDir::NoDotAndDotDot | QDir::Writable | QDir::CaseSensitive);
    foreach (QString fileName, filesList) {
      if (QFile::exists(QString("%1/%2").arg(workingDirectory, fileName))) {
        QFile::remove(QString("%1/%2").arg(workingDirectory, fileName));
      }
    }
  }
}

/*!
 * \brief SimulationOutputWidget::writeSimulationOutput
 * Writes the simulation standard output to the simulation output text box.
 * \param output
 * \param type
 * \param textFormat
 */
void SimulationOutputWidget::writeSimulationOutput(QString output, StringHandler::SimulationMessageType type, bool textFormat)
{
  if (textFormat) {
    QString escaped = QString(output).toHtmlEscaped();
    output = QString("<message stream=\"stdout\" type=\"%1\" text=\"%2\" />")
        .arg(StringHandler::getSimulationMessageTypeString(type))
        .arg(escaped);
  }

  if (!mpSimulationOutputHandler) {
    mpSimulationOutputHandler = new SimulationOutputHandler(this, output);
    if (isOutputStructured()) {
      mpSimulationOutputTree->setModel(mpSimulationOutputHandler->getSimulationMessageModel());
    }
  } else {
    mpSimulationOutputHandler->parseSimulationOutput(output);
  }
}

#if QT_CONFIG(process)
/*!
 * \brief SimulationOutputWidget::simulationProcessFinishedHelper
 * Helper function for socketDisconnected and simulationProcessFinished
 */
void SimulationOutputWidget::simulationProcessFinishedHelper()
{
  if (mSimulationTime < 0 && mSimulationTimer.isValid()) {
    mSimulationTime = mSimulationTimer.elapsed() / 1000.0;
    updateTimes();
  }
  /* We first read all the data from the socket and then read the stdout and stderr
   * Otherwise the mixed data is sent to the parser which leads to issues like issue #7245
   */
  if (!mSimulationStandardOutput.isEmpty()) {
    writeSimulationOutput(mSimulationStandardOutput, StringHandler::Unknown, true);
    mSimulationStandardOutput.clear();
  }
  if (!mSimulationStandardError.isEmpty()) {
    writeSimulationOutput(mSimulationStandardError, StringHandler::Error, true);
    mSimulationStandardError.clear();
  }

  int exitCode = mpSimulationProcess->exitCode();
  QProcess::ExitStatus exitStatus = mpSimulationProcess->exitStatus();
  QString exitCodeStr = tr("Simulation process failed. Exited with code %1.").arg(Utilities::formatExitCode(exitCode));
  QString progressStr;
  if (exitStatus == QProcess::NormalExit && exitCode == 0) {
    /* Ticket:4486
     * Don't print the success message since omc now outputs the success information.
     */
    //writeSimulationOutput(tr("Simulation process finished successfully."), StringHandler::OMEditInfo, true);
    progressStr = tr("Simulation of %1 finished.").arg(mSimulationOptions.getClassName());
  } else {
    if (mpSimulationOutputHandler) {
      SimulationMessage *pSimulationMessage;
      if (isOutputStructured()) {
        pSimulationMessage = new SimulationMessage(mpSimulationOutputHandler->getSimulationMessageModel()->getRootSimulationMessage());
      } else {
        pSimulationMessage = new SimulationMessage;
      }
      pSimulationMessage->mStream = "LOG_STDOUT";
      pSimulationMessage->mType = StringHandler::Error;
      pSimulationMessage->mLevel = 0;

      if (mpSimulationProcess->error() == QProcess::UnknownError) {
        pSimulationMessage->mText = exitCodeStr;
      } else {
        pSimulationMessage->mText = mpSimulationProcess->errorString() + "\n" + exitCodeStr;
      }

      mpSimulationOutputHandler->addSimulationMessage(pSimulationMessage);
    }
    progressStr = tr("Simulation of %1 failed.").arg(mSimulationOptions.getClassName());
  }
  mpProgressLabel->setText(progressStr);
  updateMessageTab(progressStr);
  mpCancelButton->setEnabled(false);
  MainWindow::instance()->getSimulationDialog()->simulationProcessFinished(mSimulationOptions, mResultFileLastModifiedDateTime);
  mpArchivedSimulationItem->setStatus(Helper::finished);
  if (mpSimulationOutputHandler) {
    mpSimulationOutputHandler->simulationProcessFinished();
  }
  // remove the generated files
  if (!mSimulationOptions.getBuildOnly()) {
    deleteIntermediateCompilationFiles();
  }
  // this signal is used by testsuite to know that the simulation is finished.
  emit simulationFinished();
}
#endif // QT_CONFIG(process)

/*!
 * \brief SimulationOutputWidget::updateDebugInfoAvailable
 * Checks if omc wrote <model>_info.json. Call it before the messages are written,
 * which is when their "Debug more" links are made.
 */
void SimulationOutputWidget::updateDebugInfoAvailable()
{
  const QString fileName = QString("%1/%2_info.json").arg(mSimulationOptions.getWorkingDirectory(), mSimulationOptions.getOutputFileName());
#if defined(__EMSCRIPTEN__)
  // The transformational debugger reads the file from the page MEMFS.
  mDebugInfoAvailable = omcWorkerStageFile(fileName.toUtf8().constData());
#else
  mDebugInfoAvailable = QFile::exists(fileName);
#endif
}

/*!
 * \brief SimulationOutputWidget::openTransformationalDebugger
 * Slot activated when mpOpenTransformationalDebuggerButton clicked SIGNAL is raised.\n
 * Opens the transformational debugger.
 */
void SimulationOutputWidget::openTransformationalDebugger()
{
  QString fileName = QString("%1/%2_info.json").arg(mSimulationOptions.getWorkingDirectory(), mSimulationOptions.getOutputFileName());
  /* open the model_info.json file */
  if (QFileInfo(fileName).exists()) {
    MainWindow::instance()->showTransformationsWidget(fileName, mSimulationOptions.getProfiling().compare(QStringLiteral("none")) != 0, false);
  } else {
    QMessageBox::critical(this, QString("%1 - %2").arg(Helper::applicationName, Helper::error), GUIMessages::getMessage(GUIMessages::FILE_NOT_FOUND).arg(fileName), QMessageBox::Ok);
  }
}

/*!
 * \brief SimulationOutputWidget::openSimulationLogFile
 * Slot activated when mpOpenOutputFileButton clicked SIGNAL is raised.\n
 * Opens the simulation log file.
 */
void SimulationOutputWidget::openSimulationLogFile()
{
  QUrl logFile (QString("file:///%1/%2.log").arg(mSimulationOptions.getWorkingDirectory(), mSimulationOptions.getOutputFileName()));
  if (!QDesktopServices::openUrl(logFile)) {
    QMessageBox::critical(this, QString("%1 - %2").arg(Helper::applicationName, Helper::error),
                          GUIMessages::getMessage(GUIMessages::UNABLE_TO_OPEN_FILE).arg(logFile.toString()), QMessageBox::Ok);
  }
}

/*!
 * \brief SimulationOutputWidget::createSimulationProgressSocket
 * Slot activated when QTcpServer newConnection SIGNAL is raised.\n
 * Accepts the incoming connection and connects to readyRead SIGNAL of QTcpSocket.
 */
void SimulationOutputWidget::createSimulationProgressSocket()
{
#if !defined(__EMSCRIPTEN__)
  if (sender()) {
    QTcpServer *pTcpServer = qobject_cast<QTcpServer*>(const_cast<QObject*>(sender()));
    if (pTcpServer && pTcpServer->hasPendingConnections()) {
      QTcpSocket *pTcpSocket = pTcpServer->nextPendingConnection();
      mSocketState = SocketState::Connected;
      connect(pTcpSocket, &QTcpSocket::readyRead, this, &SimulationOutputWidget::readSimulationProgress);
      connect(pTcpSocket, &QTcpSocket::disconnected, this, &SimulationOutputWidget::socketDisconnected);
      connect(pTcpSocket, &QTcpSocket::disconnected, pTcpSocket, &QTcpSocket::deleteLater);
      disconnect(pTcpServer, &QTcpServer::newConnection, this, &SimulationOutputWidget::createSimulationProgressSocket);
    }
  }
#endif
}

/*!
 * \brief SimulationOutputWidget::readSimulationProgress
 * Slot activated when QTcpSocket readyRead SIGNAL is raised.\n
 * Sends the recieved data to xml parser.
 */
void SimulationOutputWidget::readSimulationProgress()
{
#if !defined(__EMSCRIPTEN__)
  if (sender()) {
    QTcpSocket *pTcpSocket = qobject_cast<QTcpSocket*>(const_cast<QObject*>(sender()));
    if (pTcpSocket) {
      QString output = QString(pTcpSocket->readAll());
      if (!output.isEmpty()) {
        writeSimulationOutput(output, StringHandler::Unknown, false);
      }
    }
  }
#endif
}

/*!
 * \brief SimulationOutputWidget::socketDisconnected
 * Slot activated when QTcpSocket disconnected SIGNAL is raised.\n
 */
void SimulationOutputWidget::socketDisconnected()
{
#if QT_CONFIG(process)
  mSocketState = SocketState::Disconnected;
  if (!mIsSimulationProcessRunning) {
    simulationProcessFinishedHelper();
  }
#endif
}

#if QT_CONFIG(process)
/*!
 * \brief SimulationOutputWidget::compilationProcessStarted
* Slot activated when mpCompilationProcess started signal is raised.\n
 * Updates the progress label, bar and button controls.
 */
void SimulationOutputWidget::compilationProcessStarted()
{
  mCompilationTimer.start();
  mIsCompilationProcessRunning = true;
  const QString progressStr = tr("Compiling %1. Please wait for a while.").arg(mSimulationOptions.getClassName());
  mpProgressLabel->setText(progressStr);
  mpProgressBar->setRange(0, 0);
  mpProgressBar->setTextVisible(false);
  updateMessageTab(progressStr);
  mpCancelButton->setText(tr("Cancel Compilation"));
  mpCancelButton->setEnabled(true);
}

/*!
 * \brief SimulationOutputWidget::readCompilationStandardOutput
 * Slot activated when mpCompilationProcess readyReadStandardOutput signal is raised.\n
 */
void SimulationOutputWidget::readCompilationStandardOutput()
{
  writeCompilationOutput(QString(mpCompilationProcess->readAllStandardOutput()), OptionsDialog::instance()->getMessagesPage()->getNotificationColor());
}

/*!
 * \brief SimulationOutputWidget::readCompilationStandardError
 * Slot activated when mpCompilationProcess readyReadStandardError signal is raised.\n
 */
void SimulationOutputWidget::readCompilationStandardError()
{
  QString output = QString(mpCompilationProcess->readAllStandardError());
  mCompilationStandardError += output;
  writeCompilationOutput(output, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
}

/*!
 * \brief SimulationOutputWidget::compilationProcessError
 * Slot activated when mpCompilationProcess errorOccurred signal is raised.\n
 * \param error
 */
void SimulationOutputWidget::compilationProcessError(QProcess::ProcessError error)
{
  Q_UNUSED(error);
  mIsCompilationProcessRunning = false;
  /* this signal is raised when we kill the compilation process forcefully. */
  if (isCompilationProcessKilled()) {
    return;
  }
  QString errorString = mpCompilationProcess->errorString();
  mCompilationStandardError += errorString;
  writeCompilationOutput(errorString, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
}

/*!
 * \brief SimulationOutputWidget::compilationProcessFinished
 * Slot activated when mpCompilationProcess finished signal is raised.\n
 * If the mpCompilationProcess finished normally then run the simulation executable.\n
 * Calls the Transformational Debugger or Algorithmic Debugger depending on the user selections.
 * \param exitCode
 * \param exitStatus
 */
void SimulationOutputWidget::compilationProcessFinished(int exitCode, QProcess::ExitStatus exitStatus)
{
  mIsCompilationProcessRunning = false;
  if (mCompilationTimer.isValid()) {
    mCompilationTime = mCompilationTimer.elapsed() / 1000.0;
    updateTimes();
  }
  QString exitCodeStr = tr("Compilation process failed. Exited with code %1.").arg(Utilities::formatExitCode(exitCode));
  if (exitStatus == QProcess::NormalExit && exitCode == 0) {
    writeCompilationOutput(tr("Compilation process finished successfully.\n"), Style::messagesCommandColor());
    compilationProcessFinishedHelper(exitCode, exitStatus);
    runPostCompilation();
  } else if (mpCompilationProcess->error() == QProcess::UnknownError) {
    writeCompilationOutput(exitCodeStr, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
    compilationProcessFinishedHelper(exitCode, exitStatus);
  } else {
    writeCompilationOutput(mpCompilationProcess->errorString() + "\n" + exitCodeStr, OptionsDialog::instance()->getMessagesPage()->getErrorColor());
    compilationProcessFinishedHelper(exitCode, exitStatus);
  }
}
#endif // QT_CONFIG(process)

#if QT_CONFIG(process)
/*!
 * \brief SimulationOutputWidget::simulationProcessStarted
 * Slot activated when mpSimulationProcess started signal is raised.\n
 * Updates the progress label, bar and button controls.
 */
void SimulationOutputWidget::simulationProcessStarted()
{
  mSimulationTimer.start();
  mIsSimulationProcessRunning = true;
  QString progressStr;
  if (mSimulationOptions.isInteractiveSimulation()) {
    progressStr = tr("Running interactive simulation of %1.").arg(mSimulationOptions.getClassName());
  } else {
    progressStr = tr("Running simulation of %1. Please wait for a while.").arg(mSimulationOptions.getClassName());
  }
  mpProgressLabel->setText(progressStr);
  if (mIsWslSimulation) {
    mpProgressBar->setRange(0, 0);
    mpProgressBar->setTextVisible(false);
  } else {
    mpProgressBar->setRange(0, 100);
    mpProgressBar->setValue(0);
    mpProgressBar->setTextVisible(true);
  }
  updateMessageTab(progressStr);
  mpCancelButton->setText(Helper::cancelSimulation);
  mpCancelButton->setEnabled(true);
  mpOpenOutputFileButton->setEnabled(true);
  // save the current datetime as last modified datetime for result file.
  mResultFileLastModifiedDateTime = QDateTime::currentDateTime();
  mpArchivedSimulationItem->setStatus(Helper::running);
}

/*!
 * \brief SimulationOutputWidget::readSimulationStandardOutput
 * Slot activated when mpSimulationProcess readyReadStandardOutput signal is raised.
 */
void SimulationOutputWidget::readSimulationStandardOutput()
{
  /* The remote embedded server does not currently disconnect connected clients when a simulation finishes.
   * This check hides the mazy network message of an open connection at shutdown.
   */
  QRegularExpression rx("info/network");
  QString stdOutput = mpSimulationProcess->readAllStandardOutput();
  if (mIsWslSimulation) {
    writeSimulationOutput(stdOutput, StringHandler::Unknown, false);
  } else if (!stdOutput.contains(rx)) {
    mSimulationStandardOutput.append(stdOutput);
  }
}

/*!
 * \brief SimulationOutputWidget::readSimulationStandardError
 * Slot activated when mpSimulationProcess readyReadStandardError signal is raised.
 */
void SimulationOutputWidget::readSimulationStandardError()
{
  mSimulationStandardError.append(mpSimulationProcess->readAllStandardError());
}

/*!
 * \brief SimulationOutputWidget::simulationProcessError
 * Slot activated when mpSimulationProcess errorOccurred signal is raised.
 * \param error
 */
void SimulationOutputWidget::simulationProcessError(QProcess::ProcessError error)
{
  mIsSimulationProcessRunning = false;
  /* this signal is raised when we kill the simulation process forcefully. */
  if (!isSimulationProcessKilled()) {
    writeSimulationOutput(mpSimulationProcess->errorString(), StringHandler::Error, true);
  }
  if (error == QProcess::FailedToStart) {
    simulationProcessFinished(0, QProcess::NormalExit);
  }
}

/*!
 * \brief SimulationOutputWidget::simulationProcessFinished
 * Slot activated when mpSimulationProcess finished signal is raised.\n
 * Reads the result variables, populates the variables browser and shows the plotting view.
 * \param exitCode
 * \param exitStatus
 */
void SimulationOutputWidget::simulationProcessFinished(int exitCode, QProcess::ExitStatus exitStatus)
{
  Q_UNUSED(exitCode);
  Q_UNUSED(exitStatus);
  mIsSimulationProcessRunning = false;
  // We are relying on QTcpSocket that it will always send disconnected() SIGNAL.
  if (mSocketState != SocketState::Connected) {
    simulationProcessFinishedHelper();
  }
  MainWindow::instance()->getSimulationDialog()->stopInteractiveSimulationSampling(mSimulationOptions);
}
#endif // QT_CONFIG(process)

/*!
 * \brief SimulationOutputWidget::cancelCompilationOrSimulation
 * Slot activated when mpCancelButton clicked signal is raised.\n
 * Cancels a running compilaiton/simulation by killing the compilation/simulation process.
 */
void SimulationOutputWidget::cancelCompilationOrSimulation()
{
#if QT_CONFIG(process)
  QString progressStr;
  if (isCompilationProcessRunning()) {
    setCompilationProcessKilled(true);
    mpCompilationProcess->kill();
    mIsCompilationProcessRunning = false;
    progressStr = tr("Compilation of %1 is cancelled.").arg(mSimulationOptions.getClassName());
    mpProgressBar->setRange(0, 1);
    mpProgressBar->setValue(0);
  } else if (isPostCompilationProcessRunning()) {
    setPostCompilationProcessKilled(true);
    mpPostCompilationProcess->kill();
    mIsPostCompilationProcessRunning = false;
    progressStr = tr("Post compilation of %1 is cancelled.").arg(mSimulationOptions.getClassName());
    mpProgressBar->setRange(0, 1);
    mpProgressBar->setValue(0);
  } else if (isSimulationProcessRunning()) {
    setSimulationProcessKilled(true);
    mpSimulationProcess->kill();
    mIsSimulationProcessRunning = false;
    progressStr = tr("Simulation of %1 is cancelled.").arg(mSimulationOptions.getClassName());
  }
  mpCancelButton->setEnabled(false);
  mpArchivedSimulationItem->setStatus(Helper::finished);
  mpProgressLabel->setText(progressStr);
  updateMessageTab(progressStr);
#endif // QT_CONFIG(process)
#if defined(__EMSCRIPTEN__)
  // wasm-jit run: no QProcess to kill — set the shared flag; the blocking simulate()
  // aborts and runWasmJitSimulation reports it.
  if (mIsWasmJitSimulationRunning && omedit_cancel_available()) {
    omedit_cancel_sim();
    mWasmJitCancelled = true;
    mpCancelButton->setEnabled(false);
    mpProgressLabel->setText(tr("Cancelling simulation of %1…").arg(mSimulationOptions.getClassName()));
  }
#endif
}

/*!
 * \brief SimulationOutputWidget::openTransformationBrowser
 * Slot activated when a link is clicked from simulation output.\n
 * Parses the url and loads the TransformationsWidget with the used equation.
 * \param url - the url that is clicked
 */
/*
 * <a href="omedittransformationsbrowser://model_info.json?index=4></a>"
 */
void SimulationOutputWidget::openTransformationBrowser(QUrl url)
{
  if (url.scheme().compare("omedittransformationsbrowser") == 0) {
    /* read the file name */
    QString fileName = url.path();
#if defined(_WIN32)
    if (fileName.startsWith("/")) fileName.remove(0, 1);
#endif
    /* open the model_info.json file */
    if (QFileInfo(fileName).exists()) {
      bool profiling = mSimulationOptions.getProfiling().compare(QStringLiteral("none")) != 0;
      TransformationsWidget *pTransformationsWidget = MainWindow::instance()->showTransformationsWidget(fileName, profiling, false);
      QUrlQuery query(url);
      int equationIndex = query.queryItemValue("index").toInt();
      pTransformationsWidget->selectEquation(equationIndex);
      pTransformationsWidget->fetchEquationData(equationIndex);
    } else {
      QMessageBox::critical(this, QString("%1 - %2").arg(Helper::applicationName, Helper::error), QString("%1<br />%2")
                            .arg(GUIMessages::getMessage(GUIMessages::FILE_NOT_FOUND).arg(fileName))
                            .arg(tr("URL is <b>%1</b>").arg(url.toString())), QMessageBox::Ok);
    }
  } else if (url.scheme().compare("file") == 0) {
    // we know that file link is always simulation log file.
    openSimulationLogFile();
  } else {
    /* TODO: Write error-message?! */
  }
}
