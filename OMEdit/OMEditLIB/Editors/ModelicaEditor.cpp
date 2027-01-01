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

#include "ModelicaEditor.h"
#include "MainWindow.h"
#include "LSP/LSPClient.h"
#include "OMC/OMCProxy.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Modeling/ModelWidgetContainer.h"
#include "Options/OptionsDialog.h"
#include "Debugger/Breakpoints/BreakpointMarker.h"
#include "Util/Helper.h"
#include "Util/NavigationManager.h"
#include "Options/NotificationsDialog.h"

#include <QAction>
#include <QCompleter>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QEvent>
#include <QHelpEvent>
#include <QIcon>
#include <QMenu>
#include <QMessageBox>
#include <QTextDocument>
#include <QTimer>
#include <QToolTip>
#include <QUrl>

namespace {
  // Debounce window before pushing the full document to the language server.
  const int kContentChangeDebounceMs = 300;
  // How long to wait for a go-to-definition reply before falling back to class-tree navigation.
  const int kDefinitionFallbackMs = 2000;
}

/*!
 * \class ModelicaEditor
 * \brief An editor for Modelica Text.
 */
/*!
 * \brief ModelicaEditor::ModelicaEditor
 * \param pParent
 */
ModelicaEditor::ModelicaEditor(QWidget *pParent)
  : BaseEditor(pParent), mLastValidText(""), mTextChanged(false),
    mPendingHoverRequestId(-1), mPendingDefinitionRequestId(-1),
    mConnectedLSPClient(nullptr), mLSPDocumentOpened(false),
    mpContentChangeTimer(nullptr), mpDefinitionFallbackTimer(nullptr)
{
  mpPlainTextEdit->setCanHaveBreakpoints(true);
  mpPlainTextEdit->setCompletionCharacters(".");
#if !defined(__EMSCRIPTEN__)
  /* set the document marker */
  if (isModelicaModelInPackageOneFile()) {
    mpDocumentMarker = new DocumentMarker(mpPlainTextEdit->document(), mpModelWidget->getLibraryTreeItem()->mClassInformation.lineNumberStart);
  } else {
    mpDocumentMarker = new DocumentMarker(mpPlainTextEdit->document());
  }
#endif
  // Install event filter for LSP hover support
  mpPlainTextEdit->viewport()->installEventFilter(this);
  // Coalesce rapid edits before pushing the full document to the language server.
  mpContentChangeTimer = new QTimer(this);
  mpContentChangeTimer->setSingleShot(true);
  mpContentChangeTimer->setInterval(kContentChangeDebounceMs);
  connect(mpContentChangeTimer, &QTimer::timeout, this, &ModelicaEditor::sendLanguageServerContentChange);
  // Falls back to basic navigation when the server does not answer go-to-definition in time.
  mpDefinitionFallbackTimer = new QTimer(this);
  mpDefinitionFallbackTimer->setSingleShot(true);
  mpDefinitionFallbackTimer->setInterval(kDefinitionFallbackMs);
  connect(mpDefinitionFallbackTimer, &QTimer::timeout, this, &ModelicaEditor::onDefinitionFallbackTimeout);
}

ModelicaEditor::~ModelicaEditor()
{
  // Use the reference-tracked client handle (auto-nulled if the client was
  // already destroyed) and a cached uri so teardown never touches a
  // half-destroyed MainWindow or ModelWidget.
  if (mConnectedLSPClient) {
    mConnectedLSPClient->disconnect(this);
    if (mLSPDocumentOpened && !mLSPDocumentUri.isEmpty() && mConnectedLSPClient->isRunning()) {
      mConnectedLSPClient->closeDocument(mLSPDocumentUri);
    }
  }
}

/*!
 * \brief ModelicaEditor::documentUri
 * Returns the LSP document URI for the current editor content.
 */
QString ModelicaEditor::documentUri() const
{
  if (mpModelWidget && mpModelWidget->getLibraryTreeItem() && mpModelWidget->getLibraryTreeItem()->isFilePathValid()) {
    QString fileName = mpModelWidget->getLibraryTreeItem()->getFileName();
    if (!fileName.isEmpty()) {
      return QUrl::fromLocalFile(fileName).toString();
    }
  }
  return QString();
}

/*!
 * \brief ModelicaEditor::documentText
 * Returns the full file content the language server should see. For a class
 * stored inside a one-file package the editor only shows the (de-indented) class
 * slice, so the surrounding file text is restored exactly as it is written back
 * on save.
 */
QString ModelicaEditor::documentText()
{
  LibraryTreeItem *pLibraryTreeItem = mpModelWidget ? mpModelWidget->getLibraryTreeItem() : nullptr;
  if (pLibraryTreeItem && pLibraryTreeItem->isInPackageOneFile()) {
    // For an unmodified class send the exact on-disk file so the server's
    // line/column numbers match the loaded class. Skip the disk read for
    // encrypted (.moc) classes, which are not plain text on disk; and reconstruct
    // from the slice (mirroring how OMEdit writes the class back) when there are
    // unsaved edits.
    const QString fileName = pLibraryTreeItem->getFileName();
    if (!isTextChanged() && QFileInfo(fileName).suffix().compare(QStringLiteral("moc"), Qt::CaseInsensitive) != 0) {
      QFile file(fileName);
      if (file.open(QIODevice::ReadOnly | QIODevice::Text)) {
        const QString contents = QString::fromUtf8(file.readAll());
        file.close();
        return contents;
      }
    }
    return pLibraryTreeItem->getClassTextBefore() + StringHandler::trimmedEnd(getPlainText()) + "\n"
           + pLibraryTreeItem->getClassTextAfter();
  }
  return mpPlainTextEdit->toPlainText();
}

/*!
 * \brief ModelicaEditor::leadingSpacesForBlock
 * Number of leading spaces stripped from this block when a one-file package
 * class was de-indented for display (mirrors getPlainText()), so editor columns
 * can be mapped back to file columns.
 */
int ModelicaEditor::leadingSpacesForBlock(const QTextBlock &block)
{
  TextBlockUserData *pTextBlockUserData = BaseEditorDocumentLayout::userData(block);
  if (!pTextBlockUserData) {
    return 0;
  }
  int leadingSpaces = pTextBlockUserData->getLeadingSpaces();
  if (leadingSpaces != -1) {
    return leadingSpaces;
  }
  // Lines typed after load carry no stored value; fall back like getPlainText().
  TextBlockUserData *pFirstBlockUserData = BaseEditorDocumentLayout::userData(mpPlainTextEdit->document()->firstBlock());
  if (pFirstBlockUserData && pFirstBlockUserData->getLeadingSpaces() != -1) {
    return pFirstBlockUserData->getLeadingSpaces();
  }
  return mpModelWidget->getLibraryTreeItem()->getNestedLevelInPackage();
}

/*!
 * \brief ModelicaEditor::lspPositionForCursor
 * Maps an editor cursor to a 0-based LSP (line, character) in file coordinates.
 * For a one-file package class the editor shows a de-indented slice, so the
 * class start line, the per-line leading spaces and (on the first line) the
 * class start column are added back.
 */
void ModelicaEditor::lspPositionForCursor(const QTextCursor &cursor, int &line, int &character)
{
  line = cursor.blockNumber();
  character = cursor.columnNumber();
  if (!isModelicaModelInPackageOneFile()) {
    return;
  }
  LibraryTreeItem *pLibraryTreeItem = mpModelWidget->getLibraryTreeItem();
  line += pLibraryTreeItem->mClassInformation.lineNumberStart - 1;
  character += leadingSpacesForBlock(cursor.block());
  if (cursor.blockNumber() == 0) {
    // The first slice line is trimmed at columnNumberStart only when the class
    // shares its first line with preceding code (then the kept text before the
    // class has no trailing newline).
    const QString before = pLibraryTreeItem->getClassTextBefore();
    if (!before.isEmpty() && !before.endsWith(QLatin1Char('\n'))) {
      character += pLibraryTreeItem->mClassInformation.columnNumberStart - 1;
    }
  }
}

/*!
 * \brief ModelicaEditor::eventFilter
 * Intercepts QEvent::ToolTip on the viewport to request LSP hover information.
 */
bool ModelicaEditor::eventFilter(QObject *pObject, QEvent *pEvent)
{
  if (pObject == mpPlainTextEdit->viewport() && pEvent->type() == QEvent::ToolTip) {
    QHelpEvent *pHelpEvent = static_cast<QHelpEvent*>(pEvent);
    LSPClient *pLSPClient = MainWindow::instance()->getLSPClient();
    if (pLSPClient && pLSPClient->isRunning()) {
      ensureLanguageServerConnected();
      flushPendingContentChange();
      QTextCursor cursor = mpPlainTextEdit->cursorForPosition(pHelpEvent->pos());
      mLastToolTipGlobalPos = pHelpEvent->globalPos();
      QString uri = documentUri();
      if (uri.isEmpty()) {
        // Nothing was asked, so let the default handling have the event rather
        // than swallowing it and showing nothing.
        return QWidget::eventFilter(pObject, pEvent);
      }
      int line, character;
      lspPositionForCursor(cursor, line, character);
      mPendingHoverRequestId = pLSPClient->requestHover(uri, line, character);
      // The reply is asynchronous. Hide whatever is on screen so a tooltip from
      // an earlier position does not linger over the new one while we wait.
      QToolTip::hideText();
      return true;
    }
  }
  return QWidget::eventFilter(pObject, pEvent);
}

/*!
 * \brief ModelicaEditor::onLSPHoverResult
 * Shows the LSP hover content as a tooltip if this editor made the request.
 */
void ModelicaEditor::onLSPHoverResult(int requestId, const QString &content)
{
  if (requestId != mPendingHoverRequestId) {
    return;
  }
  mPendingHoverRequestId = -1;
  if (content.isEmpty()) {
    QToolTip::hideText();
    return;
  }
  {
    // The LSP returns Markdown but QToolTip only renders rich text (HTML); convert so it displays formatted.
    QTextDocument document;
    document.setMarkdown(content, QTextDocument::MarkdownDialectGitHub);
    QToolTip::showText(mLastToolTipGlobalPos, document.toHtml(), mpPlainTextEdit);
  }
}

/*!
 * \brief ModelicaEditor::onLSPDefinitionResult
 * Navigates to the location returned by an LSP go-to-definition request if this editor made the request.
 * Opens the already-loaded class for the target file/line when available, otherwise opens the file as plain text.
 */
void ModelicaEditor::onLSPDefinitionResult(int requestId, const LSP::Location &location)
{
  if (requestId != mPendingDefinitionRequestId) {
    return;
  }
  mPendingDefinitionRequestId = -1;
  mpDefinitionFallbackTimer->stop();
  if (navigateToLSPLocation(location)) {
    mDefinitionFallbackWord.clear();
    return;
  }
  // The server could not resolve the symbol; fall back to class-tree navigation.
  navigateToClassFallback();
}

/*!
 * \brief findEnclosingLibraryRoot
 * Directory of the library a file belongs to, found by walking up while the
 * parent directory is also a Modelica package.
 *
 * OMC cannot load a file whose `within` clause names a package it does not
 * have, so navigating into a library it has not loaded means loading the
 * library, not the single file. This is the same walk the language server does
 * to find a library root.
 * \return absolute path of the library root, or an empty string when the file
 *     is not inside a package on disk
 */
static QString findEnclosingLibraryRoot(const QString &filePath)
{
  QDir directory = QFileInfo(filePath).absoluteDir();
  if (!directory.exists(QStringLiteral("package.mo"))) {
    return QString();
  }
  for (;;) {
    QDir parent = directory;
    if (!parent.cdUp() || !parent.exists(QStringLiteral("package.mo"))) {
      break;
    }
    directory = parent;
  }
  return directory.absolutePath();
}

/*!
 * \brief ModelicaEditor::navigateToLSPLocation
 * Opens the class/file the language server points at. Returns false when the
 * location cannot be resolved so the caller can fall back to basic navigation.
 */
bool ModelicaEditor::navigateToLSPLocation(const LSP::Location &location)
{
  if (!location.isValid()) {
    return false;
  }
  const int lineNumber = location.range.start.line + 1; // LSP positions are 0-based, OMEdit lines are 1-based
  const QString filePath = QUrl(location.uri).toLocalFile();
  if (filePath.isEmpty()) {
    if (location.uri == documentUri()) {
      mpPlainTextEdit->goToLineNumber(lineNumber);
      return true;
    }
    QString name = location.uri;
    LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(name);
    if (pLibraryTreeItem) {
      MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
      if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->getEditor()) {
        pLibraryTreeItem->getModelWidget()->getEditor()->getPlainTextEdit()->goToLineNumber(lineNumber);
      }
      return true;
    }
    return false;
  }
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  // Prefer the class already loaded for this file/line; reuse the shared open-at-line helper so navigation
  // does not re-run omc's grammar check on an isolated library file.
  if (pLibraryTreeModel->getLibraryTreeItemFromFile(filePath, lineNumber)) {
    MainWindow::instance()->findFileAndGoToLine(filePath, QString::number(lineNumber));
    return true;
  }
  // Not part of a loaded library. Load the library that contains it, so the file
  // is opened as the class it is rather than as plain text. Loading the file on
  // its own fails: OMC needs the package named in its `within` clause.
  const QString libraryRoot = findEnclosingLibraryRoot(filePath);
  if (!libraryRoot.isEmpty()) {
    MainWindow::instance()->getLibraryWidget()->openFile(libraryRoot + QStringLiteral("/package.mo"), Helper::utf8, true, true);
    if (pLibraryTreeModel->getLibraryTreeItemFromFile(filePath, lineNumber)) {
      MainWindow::instance()->findFileAndGoToLine(filePath, QString::number(lineNumber));
      return true;
    }
  }
  // A file that belongs to no library on disk, or a library OMC would not load:
  // show it as plain text rather than failing the navigation outright.
  MainWindow::instance()->getLibraryWidget()->openFile(filePath, Helper::utf8, true, true, true);
  LibraryTreeItem *pLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(filePath);
  if (pLibraryTreeItem) {
    pLibraryTreeModel->showModelWidget(pLibraryTreeItem);
    if (pLibraryTreeItem->getModelWidget() && pLibraryTreeItem->getModelWidget()->getEditor()) {
      pLibraryTreeItem->getModelWidget()->getTextViewToolButton()->setChecked(true);
      pLibraryTreeItem->getModelWidget()->getEditor()->getPlainTextEdit()->goToLineNumber(lineNumber);
    }
    return true;
  }
  return false;
}

/*!
 * \brief ModelicaEditor::navigateToClassFallback
 * OMEdit class-tree navigation for the identifier the user invoked navigation on.
 */
void ModelicaEditor::navigateToClassFallback()
{
  const QString word = mDefinitionFallbackWord;
  mDefinitionFallbackWord.clear();
  if (!word.isEmpty() && mpModelWidget) {
    mpModelWidget->navigateToClass(word);
  }
}

/*!
 * \brief ModelicaEditor::onDefinitionFallbackTimeout
 * The language server did not answer go-to-definition in time; navigate with the
 * basic class-tree resolver instead.
 */
void ModelicaEditor::onDefinitionFallbackTimeout()
{
  if (mPendingDefinitionRequestId == -1) {
    return; // already answered
  }
  mPendingDefinitionRequestId = -1;
  navigateToClassFallback();
}

/*!
 * \brief ModelicaEditor::ensureLanguageServerConnected
 * Connects this editor to the active language server (once per client) and opens
 * the document on the server if it has not been opened yet.
 * \return true if the document was opened during this call
 */
bool ModelicaEditor::ensureLanguageServerConnected()
{
  LSPClient *pLSPClient = MainWindow::instance()->getLSPClient();
  if (!pLSPClient || !pLSPClient->isRunning()) {
    return false;
  }
  if (mConnectedLSPClient != pLSPClient) {
    connect(pLSPClient, &LSPClient::hoverResult, this, &ModelicaEditor::onLSPHoverResult);
    connect(pLSPClient, &LSPClient::definitionResult, this, &ModelicaEditor::onLSPDefinitionResult);
    // A server that crashes is restarted by the same client object, which drops
    // the documents it had open. Without this the editor would keep believing
    // its document is open and never send didOpen again, so every later request
    // would name a uri the new process has never seen.
    connect(pLSPClient, &LSPClient::initialized, this, &ModelicaEditor::onLanguageServerInitialized);
    mConnectedLSPClient = pLSPClient;
    mLSPDocumentOpened = false;
  }
  // The uri changes when a class that had no file is saved to one. Close the
  // document the server knows before opening the new uri, otherwise requests go
  // to one document while changes go to another.
  if (mLSPDocumentOpened && mLSPDocumentUri != documentUri()) {
    if (!mLSPDocumentUri.isEmpty()) {
      pLSPClient->closeDocument(mLSPDocumentUri);
    }
    mLSPDocumentOpened = false;
  }
  if (!mLSPDocumentOpened) {
    const QString uri = documentUri();
    if (!uri.isEmpty()) {
      pLSPClient->openDocument(uri, QStringLiteral("modelica"), documentText());
      mLSPDocumentOpened = true;
      mLSPDocumentUri = uri;
      return true;
    }
  }
  return false;
}

/*!
 * \brief ModelicaEditor::onLanguageServerInitialized
 * The server completed its handshake, which also happens after it was restarted
 * following a crash. A restarted server has no documents, so forget that this
 * one was opened and open it again.
 */
void ModelicaEditor::onLanguageServerInitialized()
{
  mLSPDocumentOpened = false;
  ensureLanguageServerConnected();
}

/*!
 * \brief ModelicaEditor::notifyLanguageServerContentChanged
 * Schedules a (debounced) full-document sync to the language server.
 */
void ModelicaEditor::notifyLanguageServerContentChanged()
{
  mpContentChangeTimer->start();
}

/*!
 * \brief ModelicaEditor::sendLanguageServerContentChange
 * Pushes the current full document to the language server once edits settle.
 */
void ModelicaEditor::sendLanguageServerContentChange()
{
  if (ensureLanguageServerConnected()) {
    return; // the didOpen already carried the latest content
  }
  LSPClient *pLSPClient = MainWindow::instance()->getLSPClient();
  if (pLSPClient && pLSPClient->isRunning() && !mLSPDocumentUri.isEmpty()) {
    pLSPClient->changeDocument(mLSPDocumentUri, documentText());
  }
}

/*!
 * \brief ModelicaEditor::flushPendingContentChange
 * Sends any debounced content change immediately so the server's document
 * matches the coordinates of a hover/definition request issued right after a typing burst.
 */
void ModelicaEditor::flushPendingContentChange()
{
  if (mpContentChangeTimer->isActive()) {
    mpContentChangeTimer->stop();
    sendLanguageServerContentChange();
  }
}

/*!
 * \brief ModelicaEditor::requestDefinitionAt
 * Sends a go-to-definition request for the symbol at pos and arms the fallback
 * timer. Assumes the language server is running.
 */
void ModelicaEditor::requestDefinitionAt(const QPoint &pos)
{
  LSPClient *pLSPClient = MainWindow::instance()->getLSPClient();
  if (!pLSPClient || !pLSPClient->isRunning()) {
    return;
  }
  /* Rapid repeated invocations (e.g. quick successive ctrl+clicks) must not pile up
     overlapping requests/timers on the same editor. */
  if (mPendingDefinitionRequestId != -1) {
    return;
  }
  ensureLanguageServerConnected();
  flushPendingContentChange();
  const QString uri = documentUri();
  if (uri.isEmpty()) {
    navigateToClassFallback();
    return;
  }
  QTextCursor cursor = mpPlainTextEdit->cursorForPosition(pos);
  int line, character;
  lspPositionForCursor(cursor, line, character);
  mPendingDefinitionRequestId = pLSPClient->requestDefinition(uri, line, character);
  if (mPendingDefinitionRequestId < 0) {
    navigateToClassFallback();
    return;
  }
  mpDefinitionFallbackTimer->start();
}

/*!
 * \brief ModelicaEditor::popUpCompleter()
 * show the popup for keywords and type for autocompletion
 */
void ModelicaEditor::popUpCompleter()
{
  QString word = wordUnderCursor();
  mpPlainTextEdit->clearCompleter();

  QList<CompleterItem> annotations;
  bool inAnnotation = ModelicaEditor::getCompletionAnnotations(stringAfterWord("annotation"), annotations);
  mpPlainTextEdit->insertCompleterSymbols(annotations, ":/Resources/icons/completerAnnotation.svg");

  bool startsWithUpperCase = !word.isEmpty() && word[0].isUpper();

  if (!word.contains('.') && !inAnnotation) {
    // Suppose if user specially entered an upper case first letter,
    // it is definitely not a keyword...
    if (!startsWithUpperCase) {
      QStringList keywords = ModelicaHighlighter::getKeywords();
      mpPlainTextEdit->insertCompleterKeywords(keywords);
      QList<CompleterItem> codesnippets = getCodeSnippets();
      mpPlainTextEdit->insertCompleterCodeSnippets(codesnippets);
    }
    QStringList types = ModelicaHighlighter::getTypes();
    mpPlainTextEdit->insertCompleterTypes(types);
  }
  if (!inAnnotation) {
    QList<CompleterItem> classes, components;
    ModelicaEditor::getCompletionSymbols(getModelWidget()->getLibraryTreeItem(), word, classes, components);

    mpPlainTextEdit->insertCompleterSymbols(classes, ":/Resources/icons/completerClass.svg");
    mpPlainTextEdit->insertCompleterSymbols(components, ":/Resources/icons/completerComponent.svg");
  }

  QCompleter *completer = mpPlainTextEdit->completer();
  QRect cr = mpPlainTextEdit->cursorRect();
  cr.setWidth(completer->popup()->sizeHintForColumn(0)+ completer->popup()->verticalScrollBar()->sizeHint().width());
  completer->complete(cr);
}

/*!
 * \brief ModelicaEditor::getCodeSnippets()
 * returns the list of CompleterItems to the autocompleter
 */
QList<CompleterItem> ModelicaEditor::getCodeSnippets()
{
  QList<CompleterItem> codesnippetslist;
  codesnippetslist << CompleterItem("function" ,"function name\n  \nend name;", "name")
                   << CompleterItem("block" ,"block name\n  \nend name;", "name")
                   << CompleterItem("model" ,"model name\n  \nend name;", "name")
                   << CompleterItem("class" ,"class name\n  \nend name;", "name")
                   << CompleterItem("connector" ,"connector name\n  \nend name;", "name")
                   << CompleterItem("package" ,"package name\n  \nend name;", "name")
                   << CompleterItem("record" ,"record name\n  \nend name;", "name")
                   << CompleterItem("while" ,"while condition loop\n  \nend while;", "condition")
                   << CompleterItem("if" ,"if condition then\n  \nend if;", "condition")
                   << CompleterItem("if" ,"if condition then\n  \nelseif condition then\n  \nelse\n  \nend if;", "condition")
                   << CompleterItem("for" ,"for condition loop\n  \nend for;", "condition")
                   << CompleterItem("when", "when condition then\n  \nend when;", "condition")
                   << CompleterItem("when", "when condition then\n  \nelsewhen condition then\n  \nend when;", "condition");
  return codesnippetslist;
}

LibraryTreeItem *ModelicaEditor::deepResolve(LibraryTreeItem *pItem, QStringList nameComponents)
{
  LibraryTreeItem *pCurrentItem = pItem;
  for (int i = 0; i < nameComponents.size(); ++i) {
    pCurrentItem = pCurrentItem->getComponentsClass(nameComponents[i]);
    if (!pCurrentItem)
      return 0;
  }
  return pCurrentItem;
}

/*!
 * \brief ModelicaEditor::getCandidateContexts
 * \param pLibraryTreeItem
 * \param nameComponents
 * \return
 */
QList<LibraryTreeItem*> ModelicaEditor::getCandidateContexts(LibraryTreeItem *pLibraryTreeItem, QStringList nameComponents)
{
  QList<LibraryTreeItem*> result;
  QList<LibraryTreeItem*> roots;

  while (pLibraryTreeItem) {
    roots.append(pLibraryTreeItem->getInheritedClassesDeepList());
    pLibraryTreeItem = pLibraryTreeItem->parent();
  }

  for (int i = 0; i < roots.size(); ++i) {
    LibraryTreeItem *pResolved = ModelicaEditor::deepResolve(roots[i], nameComponents);
    if (pResolved)
      result.append(pResolved);
  }
  return result;
}

/*!
 * \brief ModelicaEditor::wordUnderCursor
 * \return
 */
QString ModelicaEditor::wordUnderCursor()
{
  int end = mpPlainTextEdit->textCursor().position();
  int begin = end - 1;
  while (begin >= 0) {
    QChar ch = mpPlainTextEdit->document()->characterAt(begin);
    if (!(ch.isLetterOrNumber() || ch == '.' || ch == '_'))
      break;
    begin--;
  }
  begin++;
  return mpPlainTextEdit->document()->toPlainText().mid(begin, end - begin);
}

/*!
 * \brief ModelicaEditor::symbolAtPosition
 * Navigate to the Modelica class at position.
 * \param pos
 */
void ModelicaEditor::symbolAtPosition(const QPoint &pos)
{
  if (!mpModelWidget) {
    return;
  }
  // The dotted identifier under pos. It is the basic-navigation target and also
  // the fallback when the language server cannot resolve the position.
  QTextCursor cursor = mpPlainTextEdit->cursorForPosition(pos);
  cursor.select(QTextCursor::WordUnderCursor);

  int mid = cursor.position();
  int end = mid;

  // Absolute document offsets, so the bound is the block's end in the document.
  // Comparing against the block length alone stops the scan immediately on any
  // line but the first, truncating "Modelica.Blocks.Math.Add" to "Modelica".
  const int blockEnd = cursor.block().position() + cursor.block().length();
  while (end < blockEnd) {
    QChar ch = mpPlainTextEdit->document()->characterAt(end);
    if (!(ch.isLetterOrNumber() || ch == '.' || ch == '_'))
      break;
    end++;
  }

  int begin = mid - 1;
  while (begin >= 0) {
    QChar ch = mpPlainTextEdit->document()->characterAt(begin);
    if (!(ch.isLetterOrNumber() || ch == '.' || ch == '_'))
      break;
    begin--;
  }
  begin++;

  mDefinitionFallbackWord = mpPlainTextEdit->document()->toPlainText().mid(begin, end - begin);

  // Prefer the language server; fall back to class-tree navigation when it is not
  // running (or, asynchronously, when it cannot resolve the symbol).
  LSPClient *pLSPClient = MainWindow::instance()->getLSPClient();
  if (pLSPClient && pLSPClient->isRunning()) {
    requestDefinitionAt(pos);
    return;
  }
  navigateToClassFallback();
}

/*!
 * \brief Returns the substring from the last occurrence of `word` to the cursor position
 * \param word Starting word of the substring
 * \return Resulting substring or Null QString if no `word` occurrence found up to the cursor position
 */
QString ModelicaEditor::stringAfterWord(const QString &word)
{
  int pos = mpPlainTextEdit->textCursor().position();
  QString plainText = mpPlainTextEdit->document()->toPlainText();
  int index = plainText.lastIndexOf(word, pos);
  if (index == -1)
    return QString();
  else
    return plainText.mid(index, pos - index);
}

/*!
 * \brief ModelicaEditor::getCompletionSymbols
 * \param pLibraryTreeItem
 * \param word
 * \param classes
 * \param components
 */
void ModelicaEditor::getCompletionSymbols(LibraryTreeItem *pLibraryTreeItem, QString word, QList<CompleterItem> &classes, QList<CompleterItem> &components)
{
  QStringList nameComponents = word.split('.');
  QString lastPart;
  if (!nameComponents.empty()) {
    lastPart = nameComponents.last();
    nameComponents.removeLast();
  } else {
    lastPart = "";
  }

  QList<LibraryTreeItem*> contexts = ModelicaEditor::getCandidateContexts(pLibraryTreeItem, nameComponents);

  for (int i = 0; i < contexts.size(); ++i) {
    contexts[i]->tryToComplete(classes, components, lastPart);
  }

  std::sort(classes.begin(), classes.end());
  classes.erase(std::unique(classes.begin(), classes.end()), classes.end());

  std::sort(components.begin(), components.end());
  components.erase(std::unique(components.begin(), components.end()), components.end());
}

/*!
 * \brief Looks up the root for annotation auto completion information
 */
LibraryTreeItem *ModelicaEditor::getAnnotationCompletionRoot()
{
  LibraryTreeItem *pLibraryRoot = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItemOneLevel(Helper::OMEditInternal);
  LibraryTreeItem *pModelicaReference = 0;

  for (int i = 0; i < pLibraryRoot->childrenSize(); ++i) {
    if (pLibraryRoot->childAt(i)->getName() == "OpenModelica") {
      pModelicaReference = pLibraryRoot->childAt(i);
      break;
    }
  }

  if (pModelicaReference) {
    return deepResolve(pModelicaReference, QStringList() << "AutoCompletion" << "Annotations");
  } else {
    return 0;
  }
}

/*!
 * \brief Returns a collection of completion items for the parsed `stack` of nested annotations
 * \param stack A stack of nested annotations (f.e. "annotation(uses(Modelica(ver|" becomes ["uses", "Modelica"]
 * \param annotations Resulting collection of compeltion items
 */
void ModelicaEditor::getCompletionAnnotations(const QStringList &stack, QList<CompleterItem> &annotations)
{
  LibraryTreeItem *pReference = ModelicaEditor::getAnnotationCompletionRoot();
  if (pReference) {
    LibraryTreeItem *pAnnotation = deepResolve(pReference, stack);
    if (pAnnotation) {
      for (int i = 0; i < pAnnotation->childrenSize(); ++i) {
        QString name = pAnnotation->childAt(i)->getName();
        annotations << CompleterItem(name, name + "(", name, pAnnotation->childAt(i)->getHTMLDescription());
      }
      QList<ElementInfo> components = pAnnotation->getComponentsList();
      for (int i = 0; i < components.size(); ++i) {
        QString componentName = components[i].getName();
        QString componentValue = components[i].getParameterValue(MainWindow::instance()->getOMCProxy(), pAnnotation->getNameStructure());
        annotations << CompleterItem(componentName, QString("%1 = %2").arg(componentName, componentValue), componentName, components[i].getHTMLDescription());
      }
    }
  }
}

/*!
 * \brief Resolves the annotation under cursor as a stack of nested names and returns completions
 * \param str A string starting with the "annotation" word up to the cursor position
 * \param annotations Resulting collection of completion items
 * \return Whether current cursor position is considered inside an annotation
 */
bool ModelicaEditor::getCompletionAnnotations(const QString &str, QList<CompleterItem> &annotations)
{
  QStringList stack;
  int lastWordStart = 0;
  bool insideWord = false;

  if (str.isEmpty())
    return false;

  for (int i = 0; i < str.size(); ++i) {
    QChar ch = str[i];

    // do not prevent other completions in case of unrelated unfinished annotation
    if (ch == ';')
      return false;

    // First, handle string literals
    if (ch == '"') {
      ++i;
      while (i < str.size()) {
        if (str[i] == '\\') {
          ++i; // skip escaped character
        } else if (str[i] == '"') {
          break; // end of quoted string
        }
        ++i;
      }
      continue; // don't treat quoted string contents as syntax
    }

    // Now, handle the stack of annotations
    if (ch == '(') {
      stack << str.mid(lastWordStart, i - lastWordStart).trimmed();
    }
    if (ch == ')') {
      if (stack.isEmpty()) {
        return false; // not in an annotation at all
      }
      stack.pop_back();
    }

    // Last, account for boundaries of words to be placed in stack
    bool partOfLiteral = ch.isLetterOrNumber() || ch == '_';
    if (!insideWord && partOfLiteral) {
      lastWordStart = i;
    }
    insideWord = partOfLiteral;
  }

  if (stack.isEmpty()) {
    return false;
  }
  stack.pop_front(); // pop 'annotation'
  ModelicaEditor::getCompletionAnnotations(stack, annotations);
  return true;
}

/*!
 * \brief ModelicaEditor::getClassNames
 * Uses the OMC parseString API to check the class names inside the Modelica Text
 * \param errorString
 * \return QStringList a list of class names
 * \sa ModelWidget::modelicaEditorTextChanged()
 */
QStringList ModelicaEditor::getClassNames(QString *errorString)
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  QStringList classNames;
  LibraryTreeItem *pLibraryTreeItem = mpModelWidget->getLibraryTreeItem();
  if (mpPlainTextEdit->toPlainText().isEmpty()) {
    *errorString = tr("Start and End modifiers are different");
    return QStringList();
  } else {
    QString modelicaText = mpPlainTextEdit->toPlainText();
    QString stringToParse = modelicaText;
    if (!modelicaText.startsWith("within")) {
      if (pLibraryTreeItem->isInPackageOneFile()) {
        stringToParse = pLibraryTreeItem->getClassTextBefore() + modelicaText + pLibraryTreeItem->getClassTextAfter();
        // first we try to parse whole string so that we get correct line numbers for errors if any (see Ticket #3969).
        classNames = pOMCProxy->parseString(stringToParse, pLibraryTreeItem->getFileName());
        // if the whole string parses successfully then parse the subset for just this class.
        if (classNames.size() > 0) {
          stringToParse = QString("within %1;%2").arg(pLibraryTreeItem->parent()->getNameStructure()).arg(modelicaText);
          classNames = pOMCProxy->parseString(stringToParse, pLibraryTreeItem->getFileName());
        }
      } else {
        stringToParse = QString("within %1;%2").arg(pLibraryTreeItem->parent()->getNameStructure()).arg(modelicaText);
        classNames = pOMCProxy->parseString(stringToParse, pLibraryTreeItem->getFileName());
      }
    } else {
      classNames = pOMCProxy->parseString(stringToParse, pLibraryTreeItem->getFileName());
    }
  }
  // if user is defining multiple top level classes.
  if (classNames.size() > 1) {
    *errorString = QString(GUIMessages::getMessage(GUIMessages::MULTIPLE_TOP_LEVEL_CLASSES)).arg(pLibraryTreeItem->getNameStructure())
        .arg(classNames.join(","));
    return QStringList();
  }
  bool existModel = false;
  QStringList existingmodelsList;
  // check if the class already exists
  foreach(QString className, classNames) {
    if (pLibraryTreeItem->getNameStructure().compare(className) != 0) {
      if (MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(className)) {
        existingmodelsList.append(className);
        existModel = true;
      }
    }
  }
  // check if existModel is true
  if (existModel) {
    *errorString = QString(GUIMessages::getMessage(GUIMessages::REDEFINING_EXISTING_CLASSES)).arg(existingmodelsList.join(",")).append("\n")
        .append(GUIMessages::getMessage(GUIMessages::DELETE_AND_LOAD).arg(""));
    return QStringList();
  }
  return classNames;
}

/*!
 * \brief ModelicaEditor::validateText
 * When user make some changes in the ModelicaEditor text then this method validates the text and show text correct options.
 * \param pLibraryTreeItem
 * \return
 */
bool ModelicaEditor::validateText(LibraryTreeItem **pLibraryTreeItem)
{
  if (isTextChanged()) {
    // if the user makes few mistakes in the text then dont let him change the perspective
    if (!mpModelWidget->modelicaEditorTextChanged(pLibraryTreeItem)) {
      QSettings *pSettings = Utilities::getApplicationSettings();
      int answer = -1;
      if (pSettings->contains("textEditor/revertPreviousOrFixErrorsManually")) {
        answer = pSettings->value("textEditor/revertPreviousOrFixErrorsManually").toInt();
      }
      if (answer < 0 || OptionsDialog::instance()->getNotificationsPage()->getAlwaysAskForTextEditorErrorCheckBox()->isChecked()) {
        NotificationsDialog *pNotificationsDialog = new NotificationsDialog(NotificationsDialog::RevertPreviousOrFixErrorsManually,
                                                                            NotificationsDialog::CriticalIcon,
                                                                            MainWindow::instance());
        pNotificationsDialog->setNotificationLabelString(GUIMessages::getMessage(GUIMessages::ERROR_IN_TEXT).arg("Modelica")
                                                         .append(GUIMessages::getMessage(GUIMessages::CHECK_MESSAGE_BROWSER))
                                                         .append(GUIMessages::getMessage(GUIMessages::REVERT_PREVIOUS_OR_FIX_ERRORS_MANUALLY))
                                                         .append("<br /><br />")
                                                         .append(tr("You can save to file with errors, it will reopen class in text mode.")));
        pNotificationsDialog->getOkButton()->setText(Helper::revertToLastCorrectVersion);
        pNotificationsDialog->getCancelButton()->setText(Helper::fixErrorsManually);
        pNotificationsDialog->getCancelButton()->setAutoDefault(true);
        pNotificationsDialog->getSaveWithErrorsButton()->setText(Helper::saveWithErrors);
        pNotificationsDialog->getButtonBox()->removeButton(pNotificationsDialog->getOkButton());
        pNotificationsDialog->getButtonBox()->removeButton(pNotificationsDialog->getCancelButton());
        pNotificationsDialog->getButtonBox()->removeButton(pNotificationsDialog->getSaveWithErrorsButton());
        pNotificationsDialog->getButtonBox()->addButton(pNotificationsDialog->getCancelButton(), QDialogButtonBox::ActionRole);
        pNotificationsDialog->getButtonBox()->addButton(pNotificationsDialog->getOkButton(), QDialogButtonBox::ActionRole);
        pNotificationsDialog->getButtonBox()->addButton(pNotificationsDialog->getSaveWithErrorsButton(), QDialogButtonBox::ActionRole);
        // we set focus to this widget here so when the error dialog is closed Qt gives back the focus to this widget.
        mpPlainTextEdit->setFocus(Qt::ActiveWindowFocusReason);
        answer = pNotificationsDialog->exec();
      }
      switch (answer) {
        case 2: { // save with errors
            // for package saved in one file update the containing package text
            LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
            LibraryTreeItem *pContainingLibraryTreeItem = pLibraryTreeModel->getContainingFileParentLibraryTreeItem(*pLibraryTreeItem);
            if (pContainingLibraryTreeItem && pContainingLibraryTreeItem != *pLibraryTreeItem) {
              const QString stringToLoad = (*pLibraryTreeItem)->getClassTextBefore() + StringHandler::trimmedEnd(getPlainText()) + "\n" + (*pLibraryTreeItem)->getClassTextAfter();
              pContainingLibraryTreeItem->setClassText(stringToLoad);
              pContainingLibraryTreeItem->setIsSaved(false);
            }
            // save and reload
            LibraryTreeItem *pTopLevelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(*pLibraryTreeItem);
            if (pTopLevelLibraryTreeItem) {
              if (MainWindow::instance()->getLibraryWidget()->saveLibraryTreeItem(pTopLevelLibraryTreeItem, true)) {
                pLibraryTreeModel->reloadClass(pTopLevelLibraryTreeItem, false);
                setTextChanged(false);
                return false;
              }
            }
            setTextChanged(true);
            return false;
          }
        case QMessageBox::RejectRole: // revert to last correct version
          setTextChanged(false);
          // revert back to last correct version
          setPlainText(mLastValidText);
          return true;
        case QMessageBox::AcceptRole: // fix errors manually
          return false;
        default:
          setTextChanged(true);
          return false;
      }
    } else {
      setTextChanged(false);
      mLastValidText = mpPlainTextEdit->toPlainText();
    }
  }
  /* Update the Library Browser when Modelica text change is done
   * See discussion #10728
   */
  MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->showHideProtectedClasses();
  return true;
}

/*!
 * \brief ModelicaEditor::storeLeadingSpaces
 * Stores the leading spaces information in the text block user data.
 * \param leadingSpacesMap
 */
void ModelicaEditor::storeLeadingSpaces(QMap<int, int> leadingSpacesMap)
{
  QTextBlock block = mpPlainTextEdit->document()->firstBlock();
  while (block.isValid()) {
    TextBlockUserData *pTextBlockUserData = BaseEditorDocumentLayout::userData(block);
    if (pTextBlockUserData) {
      pTextBlockUserData->setLeadingSpaces(leadingSpacesMap.value(block.blockNumber() + 1, -1));
    }
    block = block.next();
  }
}

/*!
 * \brief ModelicaEditor::getPlainText
 * Reads the leading spaces information from the text block user data and inserts them to the actual string.
 * \return
 */
QString ModelicaEditor::getPlainText()
{
  LibraryTreeItem *pLibraryTreeItem = mpModelWidget->getLibraryTreeItem();
  if (pLibraryTreeItem->isInPackageOneFile()) {
    QString text;
    QTextBlock block = mpPlainTextEdit->document()->firstBlock();
    while (block.isValid()) {
      TextBlockUserData *pTextBlockUserData = BaseEditorDocumentLayout::userData(block);
      if (pTextBlockUserData) {
        if (pTextBlockUserData->getLeadingSpaces() == -1) {
          TextBlockUserData *pFirstBlockUserData = BaseEditorDocumentLayout::userData(mpPlainTextEdit->document()->firstBlock());
          if (pFirstBlockUserData) {
            if (pFirstBlockUserData->getLeadingSpaces() == -1) {
              pTextBlockUserData->setLeadingSpaces(pLibraryTreeItem->getNestedLevelInPackage());
            } else {
              pTextBlockUserData->setLeadingSpaces(pFirstBlockUserData->getLeadingSpaces());
            }
          } else {
            pTextBlockUserData->setLeadingSpaces(0);
          }
        }
        text += QString(pTextBlockUserData->getLeadingSpaces(), ' ');
      }
      text += block.text();
      block = block.next();
      if (block.isValid()) { // not last block
        text += "\n";
      }
    }
    return text;
  } else {
    return mpPlainTextEdit->toPlainText();
  }
}

/*!
 * \brief ModelicaEditor::fileTextForGitDiff
 * A class in a one-file package shows only a part of the file. Returns the whole file, as it is written on save.
 * \param lineOffset
 * \return
 */
QString ModelicaEditor::fileTextForGitDiff(int &lineOffset)
{
  if (isModelicaModelInPackageOneFile()) {
    LibraryTreeItem *pLibraryTreeItem = mpModelWidget->getLibraryTreeItem();
    const QString before = pLibraryTreeItem->getClassTextBefore();
    lineOffset = before.count(QLatin1Char('\n'));
    return before + StringHandler::trimmedEnd(getPlainText()) + "\n" + pLibraryTreeItem->getClassTextAfter();
  }
  lineOffset = 0;
  return getPlainText();
}

/*!
 * \brief ModelicaEditor::showContextMenu
 * Create a context menu.
 * \param point
 */
void ModelicaEditor::showContextMenu(QPoint point)
{
  QMenu *pMenu = BaseEditor::createStandardContextMenu();
  pMenu->addSeparator();
  // Single navigation entry (reuses the base "Open Class" action). The language
  // server icon marks when navigation is backed by the server; otherwise it falls
  // back to class-tree navigation. The action triggers BaseEditor::openClass(),
  // which routes to ModelicaEditor::symbolAtPosition() (LSP-first with fallback).
  LSPClient *pLSPClient = MainWindow::instance()->getLSPClient();
  mpOpenClassAction->setText(tr("Go to Definition"));
  mpOpenClassAction->setStatusTip(tr("Go to the definition of the class under the cursor"));
  mpOpenClassAction->setIcon(pLSPClient && pLSPClient->isRunning()
                             ? QIcon(QStringLiteral(":/Resources/icons/language-server.svg")) : QIcon());
  pMenu->addAction(mpOpenClassAction);
  pMenu->addSeparator();
  pMenu->addAction(mpToggleCommentSelectionAction);
  pMenu->addSeparator();
  pMenu->addAction(mpFoldAllAction);
  pMenu->addAction(mpUnFoldAllAction);
  mContextMenuStartPosition = point;
  mContextMenuStartPositionValid = true;
  pMenu->exec(mapToGlobal(point));
  mContextMenuStartPositionValid = false;
  delete pMenu;
}

/*!
 * \brief ModelicaEditor::setPlainText
 * Reimplementation of QPlainTextEdit::setPlainText method.
 * Makes sure we dont update if the passed text is same.
 * \param text the string to set.
 * \param useInserText
 */
void ModelicaEditor::setPlainText(const QString &text, bool useInserText)
{
  QMap<int, int> leadingSpacesMap;
  QString contents = text;
  // store and remove leading spaces
  if (mpModelWidget->getLibraryTreeItem()->isInPackageOneFile()) {
    leadingSpacesMap = StringHandler::getLeadingSpaces(contents);
    contents = StringHandler::removeLeadingSpaces(contents);
  }
  // Only set the text when it is really new
  if (contents != mpPlainTextEdit->toPlainText()) {
    mForceSetPlainText = true;
    if (!useInserText) {
      mpPlainTextEdit->setPlainText(contents);
    } else {
      QTextCursor textCursor (mpPlainTextEdit->document());
      textCursor.beginEditBlock();
      textCursor.select(QTextCursor::Document);
      textCursor.insertText(contents);
      textCursor.endEditBlock();
      mpPlainTextEdit->setTextCursor(textCursor);
    }
    if (mpModelWidget->getLibraryTreeItem()->isInPackageOneFile()) {
      storeLeadingSpaces(leadingSpacesMap);
    }
    setTextChanged(false);
    mForceSetPlainText = false;
    mLastValidText = contents;
    /* ticket:4409 Object moving in block diagram unfolds all annotations in text view.
     * Make sure ModelicaHighlighter::highlightBlock is called before calling foldAll.
     */
    OptionsDialog::instance()->emitModelicaEditorSettingsChanged();
    mpPlainTextEdit->foldAll();
    // Notify LSP server of the new document content
    notifyLanguageServerContentChanged();
    NavigationManager::instance()->clearNavigationHistory(mpPlainTextEdit);
  }
}

//! Slot activated when ModelicaTextEdit's QTextDocument contentsChanged SIGNAL is raised.
//! Sets the model as modified so that user knows that his current model is not saved.
void ModelicaEditor::contentsHasChanged(int position, int charsRemoved, int charsAdded)
{
  Q_UNUSED(position);
  if (mpModelWidget->isVisible()) {
    if (charsRemoved == 0 && charsAdded == 0) {
      return;
    }
    /* if user is changing the system library class. */
    if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() && !mForceSetPlainText) {
      mpInfoBar->showMessage(tr("<b>Warning: </b>You are changing a system library class. System libraries are always read-only. Your changes will not be saved."));
    } else if (mpModelWidget->isElementMode() && !mForceSetPlainText) {
      mpInfoBar->showMessage(tr("<b>Warning: </b>Cannot modify the text in the element mode. Your changes will not be saved."));
    } else if (mpModelWidget->getLibraryTreeItem()->isReadOnly() && !mForceSetPlainText) {
      /* if user is changing the read-only class. */
      mpInfoBar->showMessage(tr("<b>Warning: </b>You are changing a read-only class."));
    } else {
      /* if user is changing, the normal class. */
      if (!mForceSetPlainText) {
        contentsChanged();
        setTextChanged(true);
        // Notify LSP server of content change
        notifyLanguageServerContentChanged();
      }
#if !defined(__EMSCRIPTEN__)
      /* Keep the line numbers and the block information for the line breakpoints updated */
      if (charsRemoved != 0) {
        mpDocumentMarker->updateBreakpointsLineNumber();
        mpDocumentMarker->updateBreakpointsBlock(mpPlainTextEdit->document()->findBlock(position));
      } else {
        const QTextBlock posBlock = mpPlainTextEdit->document()->findBlock(position);
        const QTextBlock nextBlock = mpPlainTextEdit->document()->findBlock(position + charsAdded);
        if (posBlock != nextBlock) {
          mpDocumentMarker->updateBreakpointsLineNumber();
          mpDocumentMarker->updateBreakpointsBlock(posBlock);
          mpDocumentMarker->updateBreakpointsBlock(nextBlock);
        } else {
          mpDocumentMarker->updateBreakpointsBlock(posBlock);
        }
      }
#endif
    }
  }
}

/*!
 * \brief ModelicaEditor::toggleCommentSelection
 */
void ModelicaEditor::toggleCommentSelection()
{
  BaseEditor::toggleCommentSelection();
}

//! @class ModelicaTextHighlighter
//! @brief A syntax highlighter for ModelicaEditor.

//! Constructor
ModelicaHighlighter::ModelicaHighlighter(ModelicaEditorPage *pModelicaEditorPage, QPlainTextEdit *pPlainTextEdit)
  : QSyntaxHighlighter(pPlainTextEdit->document())
{
  mpModelicaEditorPage = pModelicaEditorPage;
  mpPlainTextEdit = pPlainTextEdit;
  initializeSettings();
}

//! Initialized the syntax highlighter with default values.
void ModelicaHighlighter::initializeSettings()
{
  const QFont font = mpPlainTextEdit->font();
  mpPlainTextEdit->setTabStopDistance((qreal)(mpModelicaEditorPage->getOptionsDialog()->getTextEditorPage()->getTabSizeSpinBox()->value() * QFontMetrics(font).horizontalAdvance(QLatin1Char(' '))));
  // set color highlighting
  mHighlightingRules.clear();
  HighlightingRule rule;
  mTextFormat.setForeground(mpModelicaEditorPage->getColor("Text"));
  mKeywordFormat.setForeground(mpModelicaEditorPage->getColor("Keyword"));
  mTypeFormat.setForeground(mpModelicaEditorPage->getColor("Type"));
  mSingleLineCommentFormat.setForeground(mpModelicaEditorPage->getColor("Comment"));
  mMultiLineCommentFormat.setForeground(mpModelicaEditorPage->getColor("Comment"));
  mFunctionFormat.setForeground(mpModelicaEditorPage->getColor("Function"));
  mQuotationFormat.setForeground(mpModelicaEditorPage->getColor("Quotes"));
  // Priority: keyword > func() > ident > number. Yes, the order matters :)
  mNumberFormat.setForeground(mpModelicaEditorPage->getColor("Number"));
  rule.mPattern = QRegularExpression("[0-9][0-9]*([.][0-9]*)?([eE][+-]?[0-9]*)?");
  rule.mFormat = mNumberFormat;
  mHighlightingRules.append(rule);
  rule.mPattern = QRegularExpression("\\b[A-Za-z_][A-Za-z0-9_]*");
  rule.mFormat = mTextFormat;
  mHighlightingRules.append(rule);
  // functions
  rule.mPattern = QRegularExpression("\\b[A-Za-z0-9_]+(?=\\()");
  rule.mFormat = mFunctionFormat;
  mHighlightingRules.append(rule);
  // keywords
  QStringList keywordPatterns = getKeywords();
  foreach (const QString &pattern, keywordPatterns) {
    QString newPattern = QString("\\b%1\\b").arg(pattern);
    rule.mPattern = QRegularExpression(newPattern);
    rule.mFormat = mKeywordFormat;
    mHighlightingRules.append(rule);
  }
  // Modelica types
  QStringList typePatterns = getTypes();
  foreach (const QString &pattern, typePatterns) {
    QString newPattern = QString("\\b%1\\b").arg(pattern);
    rule.mPattern = QRegularExpression(newPattern);
    rule.mFormat = mTypeFormat;
    mHighlightingRules.append(rule);
  }
}

// Function which returns list of keywords for the highlighter
QStringList ModelicaHighlighter::getKeywords()
{
  QStringList keywordsList;
  keywordsList   << "algorithm"
                 << "and"
                 << "annotation"
                 << "assert"
                 << "block"
                 << "break"
                 << "class"
                 << "connect"
                 << "connector"
                 << "constant"
                 << "constrainedby"
                 << "der"
                 << "discrete"
                 << "each"
                 << "else"
                 << "elseif"
                 << "elsewhen"
                 << "encapsulated"
                 << "end"
                 << "enumeration"
                 << "equation"
                 << "expandable"
                 << "extends"
                 << "external"
                 << "false"
                 << "final"
                 << "flow"
                 << "for"
                 << "function"
                 << "if"
                 << "import"
                 << "impure"
                 << "in"
                 << "initial"
                 << "inner"
                 << "input"
                 << "loop"
                 << "model"
                 << "not"
                 << "operator"
                 << "or"
                 << "outer"
                 << "output"
                 << "optimization"
                 << "package"
                 << "parameter"
                 << "partial"
                 << "protected"
                 << "public"
                 << "pure"
                 << "record"
                 << "redeclare"
                 << "replaceable"
                 << "return"
                 << "stream"
                 << "then"
                 << "true"
                 << "type"
                 << "when"
                 << "while"
                 << "within";
  return keywordsList;
}

// Function which returns list of types for the highlighter
QStringList ModelicaHighlighter::getTypes()
{
  QStringList typesList;
  typesList << "String"
            << "Integer"
            << "Boolean"
            << "Real";
  return typesList;
}

namespace {
// Block state bit that is set while an annotation is open.
const int FoldingStateFlag = 0x100;
}

/*!
 * \brief ModelicaTextHighlighter::highlightMultiLine
 * Highlights the multilines text.
 * Quoted text or multiline comments.
 * \param text
 */
void ModelicaHighlighter::highlightMultiLine(const QString &text)
{
  /* Hand-written recognizer beats the crap known as QRegEx ;) */
  int index = 0, startIndex = 0;
  int blockState = previousBlockState() & ~FoldingStateFlag;
  bool foldingState = false;
  QTextBlock previousTextBlck = currentBlock().previous();
  TextBlockUserData *pPreviousTextBlockUserData = BaseEditorDocumentLayout::userData(previousTextBlck);
  if (pPreviousTextBlockUserData) {
    foldingState = pPreviousTextBlockUserData->foldingState();
  }
  QRegularExpression annotationRegExp("\\bannotation\\b");
  QRegularExpressionMatch annotationMatch = annotationRegExp.match(text);
  int annotationIndex = annotationMatch.hasMatch() ? annotationMatch.capturedStart() : -1;
  // store parentheses info
  Parentheses parentheses;
  TextBlockUserData *pTextBlockUserData = BaseEditorDocumentLayout::userData(currentBlock());
  if (pTextBlockUserData) {
    pTextBlockUserData->clearParentheses();
    pTextBlockUserData->setFoldingIndent(0);
    pTextBlockUserData->setFoldingEndIncluded(false);
  }
  while (index < text.length()) {
    switch (blockState) {
      /* if the block already has single line comment then don't check for multi line comment and quotes. */
      case 1:
        if (text[index] == '/' && index+1<text.length() && text[index+1] == '/') {
          index++;
          blockState = 1; /* don't change the blockstate. */
        }
        break;
      case 2:
        if (text[index] == '*' && index+1<text.length() && text[index+1] == '/') {
          index++;
          setFormat(startIndex, index-startIndex+1, mMultiLineCommentFormat);
          blockState = 0;
        }
        break;
      case 3:
        if (text[index] == '\\') {
          index++;
        } else if (text[index] == '"') {
          setFormat(startIndex, index-startIndex+1, mQuotationFormat);
          blockState = 0;
        }
        break;
      default:
        /* check if single line comment then set the blockstate to 1. */
        if (text[index] == '/' && index+1<text.length() && text[index+1] == '/') {
          startIndex = index++;
          setFormat(startIndex, text.length(), mSingleLineCommentFormat);
          blockState = 1;
        } else if (text[index] == '/' && index+1<text.length() && text[index+1] == '*') {
          startIndex = index++;
          blockState = 2;
        } else if (text[index] == '"') {
          startIndex = index;
          blockState = 3;
        } else if (text[index] == '\'') {
          const int endIndex = Utilities::endOfQuotedIdentifier(text, index);
          if (endIndex > index) {
            setFormat(index, endIndex-index+1, mTextFormat);
            index = endIndex;
          }
        }
    }
    // if no single line comment, no multi line comment and no quotes then store the parentheses
    if (pTextBlockUserData && (blockState < 1 || blockState > 3 || mpModelicaEditorPage->getOptionsDialog()->getTextEditorPage()->getMatchParenthesesCommentsQuotesCheckBox()->isChecked())) {
      if (text[index] == '(' || text[index] == '{' || text[index] == '[') {
        parentheses.append(Parenthesis(Parenthesis::Opened, text[index], index));
      } else if (text[index] == ')' || text[index] == '}' || text[index] == ']') {
        parentheses.append(Parenthesis(Parenthesis::Closed, text[index], index));
      }
    }
    if (pTextBlockUserData && foldingState) {
      // if no single line comment, no multi line comment and no quotes then check for annotation end
      if (blockState < 1 || blockState > 3) {
        if (text[index] == ';') {
          if (pTextBlockUserData) {
            QString endText = text.mid(index + 1);
            /* if we have some text after closing the annotation then we don't want to fold it.
             * ticket:4310 But if the ending text is just white space then fold it.
             */
            if (index == text.length() - 1 || TabSettings::firstNonSpace(endText) == endText.length()) {
              if (annotationIndex < 0) { // if we have one line annotation, we don't want to fold it.
                pTextBlockUserData->setFoldingIndent(1);
              }
              pTextBlockUserData->setFoldingEndIncluded(true);
            } else {
              pTextBlockUserData->setFoldingIndent(0);
            }
          }
          foldingState = false;
        } else if (pTextBlockUserData && annotationIndex < 0) { // if we have one line annotation, we don't want to fold it.
          pTextBlockUserData->setFoldingIndent(1);
        }
      } else if (pTextBlockUserData && annotationIndex < 0) { // if we have one line annotation, we don't want to fold it.
        pTextBlockUserData->setFoldingIndent(1);
      } else if (pTextBlockUserData && startIndex < annotationIndex) {  // if we have annotation word before quote or comment block is starting then fold.
        pTextBlockUserData->setFoldingIndent(1);
      }
    } else {
      // if no single line comment, no multi line comment and no quotes then check for annotation start
      if (blockState < 1 || blockState > 3) {
        if (text[index] == 'a' && index+9<text.length() && text[index+1] == 'n' && text[index+2] == 'n' && text[index+3] == 'o'
            && text[index+4] == 't' && text[index+5] == 'a' && text[index+6] == 't' && text[index+7] == 'i' && text[index+8] == 'o'
            && text[index+9] == 'n') {
          if (index+9 == text.length() - 1) { // if we just have annotation keyword in the line
            index = index + 8;
            foldingState = true;
          } else if (index+10<text.length() && (text[index+10] == '(' || text[index+10] == ' ')) { // if annotation keyword is followed by '(' or space.
            index = index + 9;
            foldingState = true;
          }
        }
      }
    }
    index++;
  }
  if (pTextBlockUserData) {
    pTextBlockUserData->setParentheses(parentheses);
    if (foldingState) {
      pTextBlockUserData->setFoldingState(true);
      // Hanldle empty blocks inside annotaiton section
      if (text.isEmpty() && foldingState) {
        pTextBlockUserData->setFoldingIndent(1);
      }
    }
    // set text block user data
    setCurrentBlockUserData(pTextBlockUserData);
  }
  switch (blockState) {
    case 2:
      setFormat(startIndex, text.length()-startIndex, mMultiLineCommentFormat);
      setCurrentBlockState(2);
      break;
    case 3:
      setFormat(startIndex, text.length()-startIndex, mQuotationFormat);
      setCurrentBlockState(3);
      break;
  }
  /* The folding state is part of the block state so that QSyntaxHighlighter also highlights the next blocks when it changes,
   * e.g., when the line that starts an annotation is commented out.
   * See #15243.
   */
  if (foldingState) {
    setCurrentBlockState(currentBlockState() | FoldingStateFlag);
  }
}

//! Reimplementation of QSyntaxHighlighter::highlightBlock
void ModelicaHighlighter::highlightBlock(const QString &text)
{
  /* Only highlight the text if user has enabled the syntax highlighting */
  if (!mpModelicaEditorPage->getOptionsDialog()->getTextEditorPage()->getSyntaxHighlightingGroupBox()->isChecked()) {
    return;
  }
  // set text block state
  setCurrentBlockState(0);
  TextBlockUserData *pTextBlockUserData = BaseEditorDocumentLayout::userData(currentBlock());
  if (pTextBlockUserData) {
    pTextBlockUserData->setFoldingState(false);
  }
  setFormat(0, text.length(), mpModelicaEditorPage->getColor("Text"));
  foreach (const HighlightingRule &rule, mHighlightingRules) {
    QRegularExpression expression(rule.mPattern);
    QRegularExpressionMatch match = expression.match(text);
    while (match.hasMatch()) {
      int index = match.capturedStart();
      int length = match.capturedLength();
      setFormat(index, length, rule.mFormat);
      match = expression.match(text, index + length);
    }
  }
  highlightMultiLine(text);
}

/*!
 * \brief ModelicaHighlighter::settingsChanged
 * Slot activated whenever ModelicaEditor text settings changes.
 */
void ModelicaHighlighter::settingsChanged()
{
  initializeSettings();
  rehighlight();
}
