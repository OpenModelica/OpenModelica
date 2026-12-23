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

#ifndef SIMULATIONOUTPUTWIDGET_H
#define SIMULATIONOUTPUTWIDGET_H

#include "SimulationOptions.h"
#include "Util/StringHandler.h"

#include <QTreeView>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QTextBrowser>
#include <QProcess>
#include <QDateTime>
#include <QElapsedTimer>
#include <QTreeWidget>
#include <QTcpServer>

class Label;
class OutputPlainTextEdit;
class SimulationOutputHandler;
class SimulationOutputWidget;
class SimulationMessage;
class ArchivedSimulationItem;

class SimulationOutputTree : public QTreeView
{
  Q_OBJECT
private:
  SimulationOutputWidget *mpSimulationOutputWidget;
  QAction *mpSelectAllAction;
  QAction *mpCopyAction;
  QAction *mpExpandAllAction;
  QAction *mpCollapseAllAction;
public:
  SimulationOutputTree(SimulationOutputWidget *pSimulationOutputWidget);
  SimulationOutputWidget* getSimulationOutputWidget() {return mpSimulationOutputWidget;}
  int getDepth(const QModelIndex &index) const;
public slots:
  void showContextMenu(QPoint point);
  void callLayoutChanged(int logicalIndex, int oldSize, int newSize);
  void selectAllMessages();
  void copyMessages();
protected:
  virtual void keyPressEvent(QKeyEvent *event) override;
};

class SimulationOutputWidget : public QWidget
{
  Q_OBJECT
public:
  enum SocketState {
    NotConnected,
    Connected,
    Disconnected
  };
  SimulationOutputWidget(SimulationOptions simulationOptions, QWidget *pParent = 0);
  ~SimulationOutputWidget();
  void start();
  void runWasmJitSimulation(const QString &simulationParameters);
  bool isWasmJit() const {return mIsWasmJit;}
  bool isWasmJitSimulationSucceeded() const {return mWasmJitSimulationSucceeded;}
  SimulationOptions getSimulationOptions() {return mSimulationOptions;}
  bool isDebugInfoAvailable() const {return mDebugInfoAvailable;}
  QProgressBar* getProgressBar() {return mpProgressBar;}
  QTabWidget* getGeneratedFilesTabWidget() {return mpGeneratedFilesTabWidget;}
  bool isOutputStructured() {return mIsOutputStructured;}
  bool isLogFileWrittenByOmc() {return mIsLogFileWrittenByOmc;}
  SimulationOutputTree* getSimulationOutputTree() {return mpSimulationOutputTree;}
  QTcpServer* getTcpServer() {return mpTcpServer;}
  QProcess* getCompilationProcess() {return mpCompilationProcess;}
  void setCompilationProcessKilled(bool killed) {mIsCompilationProcessKilled = killed;}
  bool isCompilationProcessKilled() {return mIsCompilationProcessKilled;}
  bool isCompilationProcessRunning() {return mIsCompilationProcessRunning;}
  QProcess* getPostCompilationProcess() {return mpPostCompilationProcess;}
  void setPostCompilationProcessKilled(bool killed) {mIsPostCompilationProcessKilled = killed;}
  bool isPostCompilationProcessKilled() {return mIsPostCompilationProcessKilled;}
  bool isPostCompilationProcessRunning() {return mIsPostCompilationProcessRunning;}
  QProcess* getSimulationProcess() {return mpSimulationProcess;}
  void setSimulationProcessKilled(bool killed) {mIsSimulationProcessKilled = killed;}
  bool isSimulationProcessKilled() {return mIsSimulationProcessKilled;}
  bool isSimulationProcessRunning() {return mIsSimulationProcessRunning;}
  bool isWasmJitSimulationRunning() const {return mIsWasmJitSimulationRunning;}
  QString getCompilationStandardError();
  QString getSimulationStandardOutput() {return mSimulationStandardOutput;}
  QString getSimulationStandardError() {return mSimulationStandardError;}
  void writeSimulationMessage(StringHandler::SimulationMessageType type, QString text, QString index);
  void embeddedServerInitialized();
  void updateMessageTab(const QString &text);
  void updateMessageTabProgress();
  void reSimulate(bool showSetup);
  void startSimulationAfterBuild();
private:
  SimulationOptions mSimulationOptions;
  Label *mpProgressLabel;
  QProgressBar *mpProgressBar;
  QPushButton *mpCancelButton;
  QToolButton *mpOpenTransformationalDebuggerButton;
  QPushButton *mpOpenOutputFileButton;
  QTabWidget *mpGeneratedFilesTabWidget;
  QList<QString> mGeneratedFilesList;
  OutputPlainTextEdit *mpCompilationOutputTextBox;
  QTreeWidget *mpTimesTreeWidget;
  QElapsedTimer mCompilationTimer;
  QElapsedTimer mSimulationTimer;
  // Seconds, -1 until known.
  double mCompilationTime = -1;
  double mSimulationTime = -1;
  QString mCompilationStandardError;
  QString mSimulationStandardOutput;
  QString mSimulationStandardError;
  SimulationOutputHandler *mpSimulationOutputHandler;
  bool mIsOutputStructured;
  QTextBrowser *mpSimulationOutputTextBrowser;
  SimulationOutputTree *mpSimulationOutputTree;
  ArchivedSimulationItem *mpArchivedSimulationItem;
  QTcpServer *mpTcpServer;
  QTcpSocket *mpTcpSocket;
  SocketState mSocketState;
  QProcess *mpCompilationProcess;
  bool mIsCompilationProcessKilled;
  bool mIsCompilationProcessRunning;
  QProcess *mpPostCompilationProcess;
  bool mIsPostCompilationProcessKilled;
  bool mIsPostCompilationProcessRunning;
  QProcess *mpSimulationProcess;
  bool mIsSimulationProcessKilled;
  bool mIsSimulationProcessRunning;
  // wasm-jit in-process run (no QProcess): whether simulate() is in flight, and
  // whether the user asked to cancel it (shared-flag cooperative cancel).
  bool mIsWasmJitSimulationRunning = false;
  bool mIsWslSimulation = false;
  bool mWasmJitCancelled = false;
  bool mIsWasmJit = false;
  bool mWasmJitSimulationSucceeded = false;
  QString mWasmJitSimulationParameters;
  // Whether <model>_info.json is there for "Debug more". A wasm-jit run writes it
  // only under -d=infoXmlOperations; the C target always does.
  bool mDebugInfoAvailable = true;
  // simulate() writes <prefix>.log itself; OMEdit must not truncate it or hold it open.
  bool mIsLogFileWrittenByOmc = false;
  QDateTime mResultFileLastModifiedDateTime;

  void compileModel();
  void runPostCompilation();
  void runSimulationExecutable();
  void writeCompilationOutput(QString output, QColor color);
  void updateTimes();
#if QT_CONFIG(process)
  void postCompilationProcessFinishedHelper(int exitCode, QProcess::ExitStatus exitStatus);
  void compilationProcessFinishedHelper(int exitCode, QProcess::ExitStatus exitStatus);
#endif
  bool usesEncryptedLibrary() const;
  void deleteIntermediateCompilationFiles(bool force = false);
  void writeSimulationOutput(QString output, StringHandler::SimulationMessageType type, bool textFormat);
  void simulationProcessFinishedHelper();
private slots:
  void openTransformationalDebugger();
  void openSimulationLogFile();
  void createSimulationProgressSocket();
  void readSimulationProgress();
  void socketDisconnected();
#if QT_CONFIG(process)
  void compilationProcessStarted();
  void readCompilationStandardOutput();
  void readCompilationStandardError();
  void compilationProcessError(QProcess::ProcessError error);
  void compilationProcessFinished(int exitCode, QProcess::ExitStatus exitStatus);
  void postCompilationProcessStarted();
  void readPostCompilationStandardOutput();
  void readPostCompilationStandardError();
  void postCompilationProcessError(QProcess::ProcessError error);
  void postCompilationProcessFinished(int exitCode, QProcess::ExitStatus exitStatus);
  void simulationProcessStarted();
  void readSimulationStandardOutput();
  void readSimulationStandardError();
  void simulationProcessError(QProcess::ProcessError error);
  void simulationProcessFinished(int exitCode, QProcess::ExitStatus exitStatus);
#endif
public slots:
  void cancelCompilationOrSimulation();
  void openTransformationBrowser(QUrl url);
signals:
  void simulationFinished();
  void updateText(const QString &text);
  void updateProgressBar(QProgressBar *pProgressBar);
};

#endif // SIMULATIONOUTPUTWIDGET_H
