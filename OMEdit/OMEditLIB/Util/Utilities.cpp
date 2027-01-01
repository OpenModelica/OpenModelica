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

#include "Utilities.h"
#include "Style.h"
#include "Helper.h"
#if defined(__EMSCRIPTEN__)
#include "PersistentStorage.h"
// Defined in OMC/OMCProxy.cpp.
QList<qint64> omcWorkerFileSizes(const QStringList &paths);
#endif
#include "StringHandler.h"
#include "OMC/OMCProxy.h"
#include "Editors/BaseEditor.h"
#include "OMPlot.h"

#include <QApplication>
#include <QCryptographicHash>
#include <QByteArray>
#include <QGridLayout>
#include <QStylePainter>
#include <QPainter>
#include <QColorDialog>
#include <QDir>
#include <QRegularExpression>
#include <QDesktopServices>

extern "C" {
extern const char* System_openModelicaPlatform();
}

#if !defined(__EMSCRIPTEN__)
SplashScreen *SplashScreen::mpInstance = 0;

SplashScreen *SplashScreen::instance()
{
  if (!mpInstance) {
    mpInstance = new SplashScreen;
  }
  return mpInstance;
}
#else
#include <emscripten.h>
#include <QElapsedTimer>

// Return to the browser event loop for one frame so it composites the DOM
// mutations made just before. A nested QEventLoop cannot do this during startup:
// the splash runs before qApp->exec(), so there is no Qt loop to suspend and only
// a raw Asyncify suspend actually yields to the browser (this is exactly how omc's
// pre-exec worker wait paints its download bar). Safe only pre-exec, which the
// splash always is (finish() runs before exec()).
EM_ASYNC_JS(void, wasm_splash_yield, (), {
  await new Promise(function(resolve) {
    requestAnimationFrame(function() { setTimeout(resolve, 0); });
  });
});

namespace WasmSplash
{
  static bool sVisible = false;

  void show()
  {
    if (sVisible) {
      return;
    }
    // Pure HTML/DOM, no Qt at all: Qt drawing/resource access before the event
    // loop stalls the async library install on wasm. The image is referenced by
    // URL (served beside the page) rather than read through a Qt resource.
    // The colors are those of the page (assistant.css), which OMEditApplication
    // has already set to OMEdit's color scheme.
    sVisible = true;
    EM_ASM({
      if (document.getElementById('omedit-splash')) return;
      var style = document.createElement('style');
      style.id = 'omedit-splash-style';
      style.textContent =
        '#omedit-splash{position:fixed;inset:0;z-index:100000;display:flex;flex-direction:column;'
        + 'align-items:center;justify-content:center;background:var(--as-panel,#ffffff);font-family:sans-serif;'
        + 'transition:opacity .4s ease;}'
        + '#omedit-splash img{max-width:80%;max-height:60%;box-shadow:0 6px 28px rgba(0,0,0,.25);}'
        + '#omedit-splash .msg{margin-top:20px;font-size:15px;color:var(--as-text,#333);min-height:20px;text-align:center;}'
        + '#omedit-splash .bar{margin-top:16px;width:280px;height:6px;background:var(--as-hover,#e2e2e2);border-radius:3px;overflow:hidden;}'
        + '#omedit-splash .bar > div{height:100%;width:40%;background:#e87424;border-radius:3px;'
        + 'animation:omedit-splash-slide 1.2s ease-in-out infinite;}'
        // transform (not margin-left) so the compositor animates it smoothly even
        // while the main thread is blocked building the library tree.
        + '@keyframes omedit-splash-slide{0%{transform:translateX(-100%)}100%{transform:translateX(250%)}}';
      document.head.appendChild(style);
      var o = document.createElement('div');
      o.id = 'omedit-splash';
      var img = document.createElement('img');
      img.src = new URL('omedit_splashscreen.png', document.baseURI).href;
      img.onerror = function() { img.style.display = 'none'; };
      o.appendChild(img);
      var msg = document.createElement('div');
      msg.className = 'msg';
      msg.id = 'omedit-splash-msg';
      msg.textContent = 'Starting OMEdit…';
      o.appendChild(msg);
      var bar = document.createElement('div');
      bar.className = 'bar';
      bar.appendChild(document.createElement('div'));
      o.appendChild(bar);
      document.body.appendChild(o);
    });
  }

  void setMessage(const QString &message)
  {
    if (!sVisible) {
      return;
    }
    EM_ASM({
      var m = document.getElementById('omedit-splash-msg');
      if (m) m.textContent = UTF8ToString($0);
    }, message.toUtf8().constData());
  }

  void setProgress(int done, int total)
  {
    if (!sVisible || total <= 0) {
      return;
    }
    // Callers drive this once per item; painting/yielding every time would dominate
    // the actual work. Read a monotonic clock (no yield) and only touch the DOM
    // ~every 300 ms. The first and last step always paint, so a determinate bar
    // appears immediately (replacing the indeterminate slide) and lands on 100%.
    int pct = done < 0 ? 0 : (done > total ? 100 : (100 * done) / total);
    static QElapsedTimer sTimer;
    static int sLastPct = -1;
    const bool force = done <= 1 || done >= total;
    if (!force) {
      if (pct == sLastPct) {
        return;
      }
      if (sTimer.isValid() && sTimer.elapsed() < 300) {
        return;
      }
    }
    sTimer.restart();
    sLastPct = pct;
    EM_ASM({
      // Claim the bar: omc's __omcSetStatus fires on every worker reply and would
      // otherwise keep restoring the indeterminate slide, fighting this update.
      Module.__omeditSplashDeterminate = true;
      var f = document.querySelector('#omedit-splash .bar > div');
      if (f) { f.style.animation = 'none'; f.style.transform = 'none'; f.style.width = $0 + '%'; }
    }, pct);
    wasm_splash_yield();
  }

  void stepMessage(const QString &message)
  {
    if (!sVisible) {
      return;
    }
    setMessage(message);
    // The widget-creation steps are synchronous and never return to the event
    // loop, so the message above would not paint until the whole phase ends.
    wasm_splash_yield();
  }

  void finish()
  {
    if (!sVisible) {
      return;
    }
    sVisible = false;
    EM_ASM({
      var o = document.getElementById('omedit-splash');
      if (o) {
        o.style.opacity = '0';
        setTimeout(function() { if (o.parentNode) o.parentNode.removeChild(o); }, 450);
      }
      var s = document.getElementById('omedit-splash-style');
      if (s && s.parentNode) s.parentNode.removeChild(s);
    });
  }

  bool isVisible()
  {
    return sVisible;
  }
}
#endif

TreeSearchFilters::TreeSearchFilters(QWidget *pParent)
  : QWidget(pParent)
{
  // create the filter text box
  mpFilterTextBox = new LineEdit;
  connect(this, &TreeSearchFilters::clearFilter, mpFilterTextBox, &LineEdit::textEdited);
  // filter timer
  mpFilterTimer = new QTimer(this);
  mpFilterTimer->setSingleShot(true);
  mpScrollToActiveButton = new QToolButton;
  QString scrollToActiveButtonText = tr("Scroll to Active");
  mpScrollToActiveButton->setText(scrollToActiveButtonText);
  mpScrollToActiveButton->setIcon(QIcon(":/Resources/icons/step-into.svg"));
  mpScrollToActiveButton->setToolTip(scrollToActiveButtonText);
  mpScrollToActiveButton->setAutoRaise(true);
  mpScrollToActiveButton->hide();
  // expand all button
  mpExpandAllButton = new QToolButton;
  mpExpandAllButton->setText(Helper::expandAll);
  mpExpandAllButton->setIcon(QIcon(":/Resources/icons/bottom.svg"));
  mpExpandAllButton->setToolTip(Helper::expandAll);
  mpExpandAllButton->setAutoRaise(true);
  // collapse all button
  mpCollapseAllButton = new QToolButton;
  mpCollapseAllButton->setText(Helper::collapseAll);
  mpCollapseAllButton->setIcon(QIcon(":/Resources/icons/top.svg"));
  mpCollapseAllButton->setToolTip(Helper::collapseAll);
  mpCollapseAllButton->setAutoRaise(true);
  // show hide button
  mpShowHideButton = new QToolButton;
  QString showHideButtonText = tr("Filter Setup");
  mpShowHideButton->setText(showHideButtonText);
  mpShowHideButton->setIcon(QIcon(":/Resources/icons/settings.svg"));
  mpShowHideButton->setToolTip(showHideButtonText);
  mpShowHideButton->setAutoRaise(true);
  mpShowHideButton->setCheckable(true);
  connect(mpShowHideButton, &QToolButton::toggled, this, &TreeSearchFilters::showHideFilters);
  // filters widget
  mpFiltersWidget = new QWidget;
  // create the case sensitivity checkbox
  mpCaseSensitiveCheckBox = new QCheckBox(tr("Case Sensitive"));
  // create the search syntax combobox
  mpSyntaxComboBox = new QComboBox;
  QStringList syntaxDescriptions;
  syntaxDescriptions << tr("Fixed string matching.")
                      << tr("A simple pattern matching syntax similar to that used by shells (command interpreters) for \"file globbing\".")
                      << tr("A rich Perl-like pattern matching syntax.");
  mpSyntaxComboBox->addItem(tr("Fixed String"), TreeSearchFilters::FixedString);
  mpSyntaxComboBox->addItem(tr("Wildcard"), TreeSearchFilters::Wildcard);
  mpSyntaxComboBox->addItem(tr("Regular Expression"), TreeSearchFilters::Regexp);
  Utilities::setToolTip(mpSyntaxComboBox, "Filters", syntaxDescriptions);
  // filter help button, opens the users guide link for
  mpFiltersHelpButton = new QToolButton;
  mpFiltersHelpButton->setIcon(QIcon(":/Resources/icons/link-external.svg"));
  mpFiltersHelpButton->setToolTip(tr("Filters help"));
  connect(mpFiltersHelpButton, &QToolButton::clicked, this, &TreeSearchFilters::showFiltersHelp);
  // create the layout
  QGridLayout *pFiltersWidgetLayout = new QGridLayout;
  pFiltersWidgetLayout->setContentsMargins(0, 0, 0, 0);
  pFiltersWidgetLayout->setAlignment(Qt::AlignTop);
  pFiltersWidgetLayout->addWidget(mpCaseSensitiveCheckBox, 0, 0);
  pFiltersWidgetLayout->addWidget(mpSyntaxComboBox, 0, 1);
  pFiltersWidgetLayout->addWidget(mpFiltersHelpButton, 0, 2);
  mpFiltersWidget->setLayout(pFiltersWidgetLayout);
  mpFiltersWidget->hide();
  // create the layout
  QGridLayout *pMainLayout = new QGridLayout;
  pMainLayout->setContentsMargins(0, 0, 0, 0);
  pMainLayout->setSpacing(0);
  pMainLayout->setAlignment(Qt::AlignTop);
  pMainLayout->addWidget(mpFilterTextBox, 0, 0);
  pMainLayout->addWidget(mpScrollToActiveButton, 0, 1);
  pMainLayout->addWidget(mpExpandAllButton, 0, 2);
  pMainLayout->addWidget(mpCollapseAllButton, 0, 3);
  pMainLayout->addWidget(mpShowHideButton, 0, 4);
  pMainLayout->addWidget(mpFiltersWidget, 1, 0, 1, 5);
  setLayout(pMainLayout);
}

/*!
 * \brief TreeSearchFilters::showHideFilters
 * Shows or hides the filters widget.
 * \param On
 */
void TreeSearchFilters::showHideFilters(bool On)
{
  if (On) {
    mpFiltersWidget->show();
  } else {
    mpFiltersWidget->hide();
  }
}

/*!
 * \brief TreeSearchFilters::showFiltersHelp
 * Opens the OpenModelica Users Guide link for filters help.
 */
void TreeSearchFilters::showFiltersHelp()
{
  QUrl filtersHelpPath(QString("https://openmodelica.org/doc/OpenModelicaUsersGuide/%1/omedit.html#variables-browser").arg(Helper::OpenModelicaUsersGuideVersion));
  QDesktopServices::openUrl(filtersHelpPath);
}

/*!
 * \brief TreeSearchFilters::getFilterRegularExpression
 * Returns the QRegularExpression for the given filter text, case sensitivity and syntax.
 * \param filterText
 * \param caseSensitivity
 * \param syntax
 * \return
 */
QRegularExpression TreeSearchFilters::getFilterRegularExpression(const QString &filterText, Qt::CaseSensitivity caseSensitivity, TreeSearchFilters::FilterSyntax syntax)
{
  const QRegularExpression::PatternOptions options = (caseSensitivity == Qt::CaseSensitive) ? QRegularExpression::NoPatternOption : QRegularExpression::CaseInsensitiveOption;
  QRegularExpression regExp;
  switch (syntax) {
    case TreeSearchFilters::Wildcard: {
      regExp = QRegularExpression::fromWildcard(filterText, caseSensitivity, QRegularExpression::UnanchoredWildcardConversion);
      break;
    }
    case TreeSearchFilters::FixedString:
      regExp = QRegularExpression(QRegularExpression::escape(filterText), options);
      break;
    default:
      regExp = QRegularExpression(filterText, options);
      break;
  }
  // An invalid pattern (e.g. typing 'mass[') is treated as a literal string so that
  // QString::contains()/QSortFilterProxyModel do not warn about an invalid regex.
  if (!regExp.isValid()) {
    regExp = QRegularExpression(QRegularExpression::escape(filterText), options);
  }
  return regExp;
}

/*!
 * \class FileDataNotifier
 * \brief Looks for new data on file. When data is available emits bytesAvailable SIGNAL.
 * \brief FileDataNotifier::FileDataNotifier
 * \param fileName
 */
FileDataNotifier::FileDataNotifier(const QString fileName)
{
  mFile.setFileName(fileName);
  mStop = false;
}

/*!
 * \brief FileDataNotifier::exit
 * Reimplementation of QThread::exit()
 * Sets mStop to true.
 * \param retcode
 */
void FileDataNotifier::exit(int retcode)
{
  mStop = true;
  QThread::exit(retcode);
}

/*!
 * \brief FileDataNotifier::run
 * Reimplentation of QThread::run().
 * Looks for when is new data available for reading on file.
 * Emits the bytesAvailable SIGNAL.
 */
void FileDataNotifier::run()
{
  if (mFile.open(QIODevice::ReadOnly)) {
    while (!mStop) {
      // if file doesn't exist then break.
      if (!mFile.exists()) {
        break;
      }
      // if file has bytes available to read.
      if (mFile.bytesAvailable() > 0) {
        emit sendData(QString(mFile.readAll()));
      }
      Sleep::sleep(1);
    }
  }
}

/*!
 * \brief FileDataNotifier::start
 * Reimplementation of QThread::start()
 * Sets mStop to false.
 * \param priority
 */
void FileDataNotifier::start(Priority priority)
{
  mStop = false;
  QThread::start(priority);
}

Label::Label(QWidget *parent, Qt::WindowFlags flags)
  : QLabel(parent, flags), mElideMode(Qt::ElideNone), mText("")
{
  setTextInteractionFlags(Qt::TextSelectableByMouse);
}

Label::Label(const QString &text, QWidget *parent, Qt::WindowFlags flags)
  : QLabel(text, parent, flags), mElideMode(Qt::ElideNone), mText(text)
{
  setTextInteractionFlags(Qt::TextSelectableByMouse);
  setToolTip(text);
}

QSize Label::minimumSizeHint() const
{
  if (!pixmap(Qt::ReturnByValue).isNull() || mElideMode == Qt::ElideNone) {
    return QLabel::minimumSizeHint();
  }
  const QFontMetrics &fm = fontMetrics();
  QSize size(fm.horizontalAdvance("..."), fm.height()+5);
  return size;
}

QSize Label::sizeHint() const
{
  if (!pixmap(Qt::ReturnByValue).isNull() || mElideMode == Qt::ElideNone) {
    return QLabel::sizeHint();
  }
  const QFontMetrics& fm = fontMetrics();
  QSize size(fm.horizontalAdvance(mText), fm.height()+5);
  return size;
}

void Label::setText(const QString &text)
{
  mText = text;
  setToolTip(text);
  const QString text1 = elidedText();
  // if text is empty OR if we get "..." i.e., QChar(0x2026) as text
  if (text1.isEmpty() || text1.compare(QChar(0x2026)) == 0) {
    QLabel::setText(mText);
  } else {
    QLabel::setText(text1);
  }
}

QString Label::elidedText() const
{
  if (mElideMode != Qt::ElideNone) {
    return fontMetrics().elidedText(mText, mElideMode, size().width());
  } else {
    return mText;
  }
}

void Label::resizeEvent(QResizeEvent *event)
{
  QLabel::resizeEvent(event);
  QLabel::setText(elidedText());
}

/*!
 * \class LineEdit
 * \brief Subclass for QLineEdit with clear button enabled and ESC key support to clear the text.
 */
/*!
 * \brief LineEdit::LineEdit
 * Creates a LineEdit with clear button enabled.
 * \param parent
 */
LineEdit::LineEdit(QWidget *parent)
  : QLineEdit(parent)
{
  setClearButtonEnabled(true);
}

/*!
 * \brief LineEdit::keyPressEvent
 * Reimplementation of QLineEdit::keyPressEvent.\n
 * \param event
 */
void LineEdit::keyPressEvent(QKeyEvent *event)
{
  /* Ticket #3987
   * Clear contents of filter field by clicking ESC key.
   */
  if (event->key() == Qt::Key_Escape) {
    clear();
    /* Ticket #5998
     * Emit textEdited. Used by filter text box to reset filter.
     */
    emit textEdited("");
    event->accept();
  } else {
    QLineEdit::keyPressEvent(event);
  }
}

ComboBox::ComboBox(QWidget *parent)
  : QComboBox(parent)
{
  setFocusPolicy(Qt::StrongFocus);
}

/*!
 * \brief ComboBox::addItemWithToolTip
 * Adds an item with tooltip.
 * \param text
 * \param value
 * \param toolTip
 */
void ComboBox::addItemWithToolTip(const QString &text, const QString &value, const QString &toolTip)
{
  // Calculate the text size and set the minimum width accordingly.
  // We use qMax to retain the previous minimum width if it is greater.
  QFontMetrics fm = fontMetrics();
  int textWidth = fm.boundingRect(value).width() + 30; // add extra for dropdown arrow
  setMinimumWidth(qMax(textWidth, minimumWidth()));
  addItem(text, value);
  setItemData(count() - 1, toolTip, Qt::ToolTipRole);
}

void ComboBox::wheelEvent(QWheelEvent *event)
{
  if (!hasFocus()) {
    event->ignore();
  } else {
    QComboBox::wheelEvent(event);
  }
}

SpinBox::SpinBox(QWidget *parent)
  : QSpinBox(parent)
{
  setFocusPolicy(Qt::StrongFocus);
}

void SpinBox::wheelEvent(QWheelEvent *event)
{
  if (!hasFocus()) {
    event->ignore();
  } else {
    QSpinBox::wheelEvent(event);
  }
}

DoubleSpinBox::DoubleSpinBox(QWidget *parent)
  : QDoubleSpinBox(parent)
{
  setFocusPolicy(Qt::StrongFocus);
}

void DoubleSpinBox::wheelEvent(QWheelEvent *event)
{
  if (!hasFocus()) {
    event->ignore();
  } else {
    QDoubleSpinBox::wheelEvent(event);
  }
}

FixedCheckBox::FixedCheckBox(QWidget *parent)
 : QCheckBox(parent)
{
  setCheckable(false);
  mDefaultValue = false;
  mInheritedValue = false;
  mFixedState = false;
}

void FixedCheckBox::setTickState(bool defaultValue, bool fixedState)
{
  mDefaultValue = defaultValue;
  if (mDefaultValue) {
    mInheritedValue = fixedState;
  } else {
    mFixedState = fixedState;
  }
}

QString FixedCheckBox::getTickStateString() const
{
  if (mDefaultValue) {
    return "";
  } else if (mFixedState) {
    return "true";
  } else {
    return "false";
  }
}

/*!
  Reimplementation of QCheckBox::paintEvent.\n
  Draws a custom checkbox suitable for fixed modifier.
  */
void FixedCheckBox::paintEvent(QPaintEvent *event)
{
  Q_UNUSED(event);
  QStylePainter painter(this);
  QStyleOptionButton option;
  option.initFrom(this);
  // Draw only the checkbox indicator.
  option.rect = style()->subElementRect(QStyle::SE_CheckBoxIndicator, &option, this);

  bool checked = (!mDefaultValue && mFixedState) || (mDefaultValue && mInheritedValue);
  option.state |= checked ? QStyle::State_On : QStyle::State_Off;

  if (mDefaultValue) {
    painter.fillRect(option.rect.adjusted(1, 1, -1, -1), QColor(225, 225, 225));
  }

  painter.drawPrimitive(QStyle::PE_IndicatorCheckBox, option);
}

PreviewPlainTextEdit::PreviewPlainTextEdit(QWidget *parent)
 : QPlainTextEdit(parent)
{
  QTextDocument *pTextDocument = document();
  pTextDocument->setDocumentMargin(2);
  BaseEditorDocumentLayout *pModelicaTextDocumentLayout = new BaseEditorDocumentLayout(pTextDocument);
  pTextDocument->setDocumentLayout(pModelicaTextDocumentLayout);
  setDocument(pTextDocument);
  // parentheses matcher
  mParenthesesMatchFormat = Utilities::getParenthesesMatchFormat();
  mParenthesesMisMatchFormat = Utilities::getParenthesesMisMatchFormat();

  updateHighlights();
  connect(this, &PreviewPlainTextEdit::cursorPositionChanged, this, &PreviewPlainTextEdit::updateHighlights);
}

/*!
 * \brief PreviewPlainTextEdit::highlightCurrentLine
 * Hightlights the current line.
 */
void PreviewPlainTextEdit::highlightCurrentLine()
{
  Utilities::highlightCurrentLine(this);
}

/*!
 * \brief PreviewPlainTextEdit::highlightParentheses
 * Highlights the matching parentheses.
 */
void PreviewPlainTextEdit::highlightParentheses()
{
  Utilities::highlightParentheses(this, mParenthesesMatchFormat, mParenthesesMisMatchFormat);
}

void PreviewPlainTextEdit::updateHighlights()
{
  QList<QTextEdit::ExtraSelection> selections;
  setExtraSelections(selections);
  highlightCurrentLine();
  highlightParentheses();
}

ListWidgetItem::ListWidgetItem(QString text, QColor color, QListWidget *pParentListWidget)
  : QListWidgetItem(pParentListWidget)
{
  setText(text);
  mColor = color;
  setForeground(mColor);
}

#if QT_CONFIG(process)
/*!
 * \brief QDetachableProcess::QDetachableProcess
 * Implementation from https://stackoverflow.com/questions/42051405/qprocess-with-cmd-command-does-not-result-in-command-line-window
 * \param pParent
 */
QDetachableProcess::QDetachableProcess(QObject *pParent)
  : QProcess(pParent)
{
#ifdef Q_OS_WIN
  setCreateProcessArgumentsModifier([](QProcess::CreateProcessArguments *args) {
    args->flags |= CREATE_NEW_CONSOLE;
    args->startupInfo->dwFlags &=~ STARTF_USESTDHANDLES;
  });
#endif
}

/*!
 * \brief QDetachableProcess::start
 * Starts a process and detaches from it.
 * \param program
 * \param arguments
 * \param mode
 */
void QDetachableProcess::start(const QString &program, const QStringList &arguments, QIODevice::OpenMode mode)
{
  QProcess::start(program, arguments, mode);
  finishStart();
}


void QDetachableProcess::finishStart()
{
  mStartupError = false;
  mStartupErrorString.clear();
  if (!waitForStarted()) {
    mStartupError = true;
    mStartupErrorString = errorString();
  } else if (waitForFinished(250) && (exitStatus() != QProcess::NormalExit || exitCode() != 0)) {
    mStartupError = true;
    mStartupErrorString = QString::fromLocal8Bit(readAllStandardError()).trimmed();
    if (mStartupErrorString.isEmpty()) {
      mStartupErrorString = tr("Process exited with code %1").arg(exitCode());
    }
  }
  setProcessState(QProcess::NotRunning);
}
#endif // QT_CONFIG(process)

JsonDocument::JsonDocument(QObject *pParent)
  : QObject(pParent)
{
  result.clear();
  errorString = "";
}

bool JsonDocument::parse(const QString &fileName)
{
  bool success = true;
  QFile file(fileName);
  if (file.exists()) {
    if (file.open(QIODevice::ReadOnly)) {
      QJsonParseError jsonParserError;
      QJsonDocument doc = QJsonDocument::fromJson(file.readAll(), &jsonParserError);
      if (doc.isNull()) {
        errorString = QString("Failed to parse file %1 with error %2").arg(file.fileName(), jsonParserError.errorString());
        success = false;
      } else {
        result = doc.toVariant();
      }
      file.close();
    } else {
      errorString = GUIMessages::getMessage(GUIMessages::ERROR_OPENING_FILE).arg(file.fileName(), file.errorString());
      success = false;
    }
  }
  return success;
}

bool JsonDocument::parse(const QByteArray &jsonData)
{
  bool success = true;
  QString msg("Failed to parse json %1 with error %2");
  QJsonParseError jsonParserError;
  QJsonDocument doc = QJsonDocument::fromJson(jsonData, &jsonParserError);
  if (doc.isNull()) {
    errorString = QString(msg).arg(jsonData, jsonParserError.errorString());
    success = false;
  } else {
    result = doc.toVariant();
  }
  return success;
}

VariableNode::VariableNode(const QVector<QVariant> &variableNodeData)
{
  mVariableNodeData = variableNodeData;
  mEditable = false;
  mVariability = "";
  mChildren.clear();
}

VariableNode::~VariableNode()
{
  qDeleteAll(mChildren);
  mChildren.clear();
}

VariableNode* VariableNode::findVariableNode(const QString &name, VariableNode *pParentVariableNode)
{
  VariableNode *pVariableNode = pParentVariableNode->mChildren.value(name, 0);
  if (pVariableNode) {
    return pVariableNode;
  } else {
    QHash<QString, VariableNode*>::const_iterator iterator = pParentVariableNode->mChildren.constBegin();
    while (iterator != pParentVariableNode->mChildren.constEnd()) {
      if (VariableNode *node = VariableNode::findVariableNode(name, iterator.value())) {
        return node;
      }
      ++iterator;
    }
  }
  return 0;
}

QString Utilities::escapeForHtmlNonSecure(const QString &str)
{
  return QString(str)
      .replace("& ", "&amp;") // should be the first replacement
      .replace("< ", "&lt;");
}

/*!
 * \brief Utilities::tempDirectory
 * Returns the application temporary directory.
 * \return
 */
QString& Utilities::tempDirectory()
{
  static int init = 0;
  static QString tmpPath;
  if (!init) {
    init = 1;
#if defined(_WIN32)
    tmpPath = QDir::tempPath() + "/OpenModelica/OMEdit/";
#else // UNIX environment
    char *user = getenv("USER");
    tmpPath = QDir::tempPath() + "/OpenModelica_" + QString(user ? user : "nobody") + "/OMEdit/";
#endif
    tmpPath.remove("\"");
  }
  // Recreate on every call if it has been removed (e.g. by tmpfiles cleanup on long-running sessions)
  if (!QDir().exists(tmpPath)) {
    if (!QDir().mkpath(tmpPath)) {
      qDebug() << "Failed to create the tempDirectory" << tmpPath
               << "will use" << QDir::tempPath() << "instead.";
      tmpPath = QDir::tempPath();
      tmpPath.remove("\"");
    }
  }
  return tmpPath;
}

/*!
 * \brief Utilities::existingFilePaths
 * Returns the file names that are absolute paths that exist.
 * On the web, this is one round-trip to the omc worker.
 * \param fileNames
 * \return
 */
QSet<QString> Utilities::existingFilePaths(const QStringList &fileNames)
{
  QStringList absoluteFileNames;
  for (const QString &fileName : fileNames) {
    if (!fileName.isEmpty() && !QFileInfo(fileName).isRelative()) {
      absoluteFileNames.append(fileName);
    }
  }
#if defined(__EMSCRIPTEN__)
  const QList<qint64> sizes = omcWorkerFileSizes(absoluteFileNames);
#endif
  QSet<QString> existingFileNames;
  for (int i = 0; i < absoluteFileNames.size(); ++i) {
    const QString &fileName = absoluteFileNames.at(i);
#if defined(__EMSCRIPTEN__)
    // A path that is not a file of the omc worker can still be a directory or a file of the page.
    if (sizes.value(i, -1) >= 0) {
      existingFileNames.insert(fileName);
      continue;
    }
#endif
    if (QFileInfo::exists(fileName)) {
      existingFileNames.insert(fileName);
    }
  }
  return existingFileNames;
}

/*
 * \brief Utilities::generateHash
 * hash the string input
 * \param input
 * \return hashprefix with first 4 chars
*/
QString Utilities::generateHash(const QString &input)
{
    // Convert the input string to a QByteArray
    QByteArray byteArray = input.toUtf8();
    // Create a QCryptographicHash object with the desired algorithm (SHA-256 in this case)
    QCryptographicHash hash(QCryptographicHash::Sha256);
    // Add the data to be hashed
    hash.addData(byteArray);
    // Obtain the resulting hash as a QByteArray
    QByteArray hashResult = hash.result();
    // Convert the hash result to a hex string for readability
    QString hashString = hashResult.toHex();
    // Extract the first 4 characters
    QString hashPrefix = hashString.left(4);

    return hashPrefix;
}

/*!
 * \brief Utilities::fmuPlatforms
 * The platforms of the nightly builds, for which cranelift and llvm link an FMU.
 */
const QList<Utilities::FmuPlatform>& Utilities::fmuPlatforms()
{
  static const QList<FmuPlatform> platforms = {
    {"x86_64-linux", "x86_64-linux-gnu", "x86_64-linux-gnu"},
    {"aarch64-linux", "aarch64-linux-gnu", "aarch64-linux-gnu"},
    {"x86_64-windows", "x86_64-w64-mingw32", "x86_64-windows-msvc"},
    {"x86_64-darwin", "x86_64-apple-darwin", "x86_64-apple-darwin"},
    {"aarch64-darwin", "aarch64-apple-darwin", "aarch64-apple-darwin"},
    {"x86_64-freebsd", "x86_64-freebsd", "x86_64-freebsd"},
  };
  return platforms;
}

/*!
 * \brief Utilities::nativeFmuPlatform
 * Returns the FMI 3.0 platform tuple of the platform OMEdit runs on, e.g. x86_64-linux.
 */
QString Utilities::nativeFmuPlatform()
{
#if defined(__aarch64__) || defined(_M_ARM64)
  const QString architecture = "aarch64";
#else
  const QString architecture = "x86_64";
#endif
#if defined(_WIN32)
  return architecture + "-windows";
#elif defined(__APPLE__)
  return architecture + "-darwin";
#else
  return architecture + "-linux";
#endif
}

/*!
 * \brief Utilities::isNativeFmuPlatform
 * Whether a platform tuple or a target triple, e.g. x86_64-linux-gnu, is the one OMEdit runs on.
 */
bool Utilities::isNativeFmuPlatform(const QString &platform)
{
  const QStringList native = nativeFmuPlatform().split('-');
  return platform.startsWith(native.first() + "-") && platform.contains(native.last());
}

/*!
 * \brief Utilities::getApplicationSettings
 * Returns the application settings object.
 * \return
 */
QSettings* Utilities::getApplicationSettings()
{
  static int init = 0;
  static QSettings *pSettings;
  if (!init) {
    init = 1;
#if defined(__EMSCRIPTEN__)
    // QSettings' own location is MEMFS, which the reload throws away. Put the ini
    // in the tree PersistentStorage mirrors to IndexedDB instead.
    pSettings = new QSettings(QString("%1/%2.ini").arg(PersistentStorage::root(), Helper::application), QSettings::IniFormat);
#else
    pSettings = new QSettings(QSettings::IniFormat, QSettings::UserScope, Helper::organization, Helper::application);
#endif
  }
  return pSettings;
}

/*!
 * \brief Utilities::convertUnit
 * Converts the value using the unit offset and scale factor.
 * \param value
 * \param offset
 * \param scaleFactor
 * \return
 */
qreal Utilities::convertUnit(qreal value, qreal offset, qreal scaleFactor)
{
  return (value - offset) / scaleFactor;
}

/*!
 * \brief Utilities::extractArrayParts
 * Parses the input string and extracts the parts of an array.
 * \param input
 * \return
 */
QStringList Utilities::extractArrayParts(const QString &input) {
  QString trimmed = input.trimmed();
  // if input is empty then return empty list
  if (trimmed.isEmpty()) {
    return QStringList();
  }
  // If input is NOT an array (doesn't start with { and end with }), return it as single element
  if (!trimmed.startsWith('{') || !trimmed.endsWith('}')) {
    return QStringList{ trimmed };
  }

  // Remove outer braces
  QString content = trimmed.mid(1, trimmed.length() - 2);
  // Regex matches:
  // 1) quoted strings in group 1
  // 2) numbers in group 2
  // 3) unquoted strings in group 3
  QRegularExpression regex("\"([^\"]*)\"|(-?\\d+(?:\\.\\d+)?(?:[eE][-+]?\\d+)?)|([a-zA-Z_][a-zA-Z0-9_]*)");

  QStringList parts;
  QRegularExpressionMatchIterator i = regex.globalMatch(content);

  while (i.hasNext()) {
    QRegularExpressionMatch match = i.next();
    if (!match.captured(1).isNull()) {
      parts << match.captured(1);  // quoted string without quotes
    } else if (!match.captured(2).isNull()) {
      parts << match.captured(2);  // number
    } else if (!match.captured(3).isNull()) {
      parts << match.captured(3);  // unquoted string
    }
  }

  return parts;
}

/*!
 * \brief Utilities::isValueLiteralConstant
 * \param value
 * \return
 */
bool Utilities::isValueLiteralConstant(QString value)
{
  /* Issue #11795. Allow setting negative values for parameters.
   * Issue #11840. Allow setting array of values.
   * The following regular expression allows decimal values and array of decimal values. The values can be negative.
   */
  QRegularExpression rx(QRegularExpression::anchoredPattern("\\{?\\s*-?(?:\\d+(?:\\.\\d*)?|\\.\\d+)(?:[eE][-+]?\\d+)?(?:\\s*,\\s*-?(?:\\d+(?:\\.\\d*)?|\\.\\d+)(?:[eE][-+]?\\d+)?)*\\s*\\}?"));
  return rx.match(value).hasMatch();
}

/*!
 * \brief Utilities::isValueScalarLiteralConstant
 * \param value
 * \return
 */
bool Utilities::isValueScalarLiteralConstant(QString value)
{
  /* Issue #13636
   * Check if value is scalar and literal constant.
   */
  QRegularExpression rx(QRegularExpression::anchoredPattern("\\s*-?\\d+(\\.\\d+)?([eE][-+]?\\d+)?"));
  return rx.match(value).hasMatch();
}

/*!
 * \brief Utilities::arrayExpressionUnitConversion
 * If the expression is like an array of constants see ticket:4840
 * \param pOMCProxy
 * \param value
 * \param fromUnit
 * \param toUnit
 * \return
 */
QString Utilities::arrayExpressionUnitConversion(OMCProxy *pOMCProxy, QString value, QString fromUnit, QString toUnit)
{
  QStringList values = Utilities::extractArrayParts(value);
  QStringList convertedValues;
  OMCInterface::convertUnits_res convertUnit;
  int i = 0;
  bool ok = true;
  foreach (QString value, values) {
    qreal realValue = value.toDouble(&ok);
    if (ok) {
      if (i == 0) {
        convertUnit = pOMCProxy->convertUnits(fromUnit, toUnit);
      }
      if (convertUnit.unitsCompatible) {
        realValue = Utilities::convertUnit(realValue, convertUnit.offset, convertUnit.scaleFactor);
        convertedValues.append(StringHandler::number(realValue));
      }
    } else {
      convertedValues.append(value);
    }
  }
  return convertedValues.isEmpty() ? "" : QString("{%1}").arg(convertedValues.join(","));
}

Label* Utilities::getHeadingLabel(QString heading)
{
  Label *pHeadingLabel = new Label(heading);
  pHeadingLabel->setFont(QFont(Helper::systemFontInfo.family(), Helper::headingFontSize));
  return pHeadingLabel;
}

QFrame* Utilities::getHeadingLine()
{
  QFrame *pHeadingLine = new QFrame();
  pHeadingLine->setFrameShape(QFrame::HLine);
  pHeadingLine->setFrameShadow(QFrame::Sunken);
  return pHeadingLine;
}

/*!
 * \brief Utilities::detectBOM
 * Detects if the file has byte order mark (BOM) or not.
 * \param fileName
 * \return
 */
bool Utilities::detectBOM(QString fileName)
{
  QFile file(fileName);
  if (file.exists()) {
    if (file.open(QIODevice::ReadOnly)) {
      QByteArray data = file.readAll();
      const int bytesRead = data.size();
      const unsigned char *buf = reinterpret_cast<const unsigned char *>(data.constData());
      // code taken from qtextstream
      if (bytesRead >= 3 && ((buf[0] == 0xef && buf[1] == 0xbb) && buf[2] == 0xbf)) {
        return true;
      } else {
        return false;
      }
      file.close();
    } else {
      qDebug() << QString("Failed to detect byte order mark. Unable to open file %1.").arg(fileName);
    }
  }
  return false;
}

QTextCharFormat Utilities::getParenthesesMatchFormat()
{
  QTextCharFormat parenthesesMatchFormat;
  parenthesesMatchFormat.setForeground(Qt::red);
  parenthesesMatchFormat.setBackground(QColor(160, 238, 160));
  return parenthesesMatchFormat;
}

QTextCharFormat Utilities::getParenthesesMisMatchFormat()
{
  QTextCharFormat parenthesesMisMatchFormat;
  parenthesesMisMatchFormat.setBackground(Qt::red);
  return parenthesesMisMatchFormat;
}

void Utilities::highlightCurrentLine(QPlainTextEdit *pPlainTextEdit)
{
  QList<QTextEdit::ExtraSelection> selections = pPlainTextEdit->extraSelections();
  QTextEdit::ExtraSelection selection;
  selection.format.setBackground(Style::currentLineHighlightColor());
  selection.format.setProperty(QTextFormat::FullWidthSelection, true);
  selection.cursor = pPlainTextEdit->textCursor();
  selection.cursor.clearSelection();
  selections.append(selection);
  pPlainTextEdit->setExtraSelections(selections);
}

void Utilities::highlightParentheses(QPlainTextEdit *pPlainTextEdit, QTextCharFormat parenthesesMatchFormat,
                                     QTextCharFormat parenthesesMisMatchFormat)
{
  if (pPlainTextEdit->isReadOnly()) {
    return;
  }

  QTextCursor backwardMatch = pPlainTextEdit->textCursor();
  QTextCursor forwardMatch = pPlainTextEdit->textCursor();
  if (pPlainTextEdit->overwriteMode()) {
    backwardMatch.movePosition(QTextCursor::Right);
  }

  const TextBlockUserData::MatchType backwardMatchType = TextBlockUserData::matchCursorBackward(&backwardMatch);
  const TextBlockUserData::MatchType forwardMatchType = TextBlockUserData::matchCursorForward(&forwardMatch);
  QList<QTextEdit::ExtraSelection> selections = pPlainTextEdit->extraSelections();

  if (backwardMatchType == TextBlockUserData::NoMatch && forwardMatchType == TextBlockUserData::NoMatch) {
    pPlainTextEdit->setExtraSelections(selections);
    return;
  }

  if (backwardMatch.hasSelection()) {
    QTextEdit::ExtraSelection selection;
    if (backwardMatchType == TextBlockUserData::Mismatch) {
      selection.cursor = backwardMatch;
      selection.format = parenthesesMisMatchFormat;
      selections.append(selection);
    } else {
      selection.cursor = backwardMatch;
      selection.format = parenthesesMatchFormat;

      selection.cursor.setPosition(backwardMatch.selectionStart());
      selection.cursor.setPosition(selection.cursor.position() + 1, QTextCursor::KeepAnchor);
      selections.append(selection);

      selection.cursor.setPosition(backwardMatch.selectionEnd());
      selection.cursor.setPosition(selection.cursor.position() - 1, QTextCursor::KeepAnchor);
      selections.append(selection);
    }
  }

  if (forwardMatch.hasSelection()) {
    QTextEdit::ExtraSelection selection;
    if (forwardMatchType == TextBlockUserData::Mismatch) {
      selection.cursor = forwardMatch;
      selection.format = parenthesesMisMatchFormat;
      selections.append(selection);
    } else {
      selection.cursor = forwardMatch;
      selection.format = parenthesesMatchFormat;

      selection.cursor.setPosition(forwardMatch.selectionStart());
      selection.cursor.setPosition(selection.cursor.position() + 1, QTextCursor::KeepAnchor);
      selections.append(selection);

      selection.cursor.setPosition(forwardMatch.selectionEnd());
      selection.cursor.setPosition(selection.cursor.position() - 1, QTextCursor::KeepAnchor);
      selections.append(selection);
    }
  }
  pPlainTextEdit->setExtraSelections(selections);
}

/*!
 * \brief Utilities::getProcessId
 * Returns the process id.
 * \param pProcess
 * \return
 */
qint64 Utilities::getProcessId(QProcess *pProcess)
{
  qint64 processId = 0;
#if !QT_CONFIG(process)
  Q_UNUSED(pProcess); /* no QProcess on wasm */
#else
  processId = pProcess->processId();
#endif
  return processId;
}

/*!
 * \brief Utilities::formatExitCode
 * Returns the given process exit code as a string in an OS appropriate format.
 * \param code
 * \return
 */
QString Utilities::formatExitCode(int code)
{
#if defined(_WIN32)
  // Use 0xXXXXXXXX format on Windows.
  return QStringLiteral("0x%1").arg(code, 8, 16, QChar('0'));
#else
  // Use normal decimal on other OS.
  return QString::number(code);
#endif
}

#if defined(_WIN32)
/* adrpo: found this on http://stackoverflow.com/questions/1173342/terminate-a-process-tree-c-for-windows
 * thanks go to: mjmarsh & Firas Assaad
 * adapted to recurse on children ids
 */
void Utilities::killProcessTreeWindows(DWORD myprocID)
{
  PROCESSENTRY32 pe;
  HANDLE hSnap = NULL, hProc = NULL;

  memset(&pe, 0, sizeof(PROCESSENTRY32));
  pe.dwSize = sizeof(PROCESSENTRY32);

  hSnap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);

  if (Process32First(hSnap, &pe))
  {
    BOOL bContinue = TRUE;

    // kill child processes
    while (bContinue)
    {
      // only kill child processes
      if (pe.th32ParentProcessID == myprocID)
      {
        HANDLE hChildProc = NULL;

        // recurse
        killProcessTreeWindows(pe.th32ProcessID);

        hChildProc = OpenProcess(PROCESS_ALL_ACCESS, FALSE, pe.th32ProcessID);

        if (hChildProc)
        {
          TerminateProcess(hChildProc, 1);
          CloseHandle(hChildProc);
        }
      }

      bContinue = Process32Next(hSnap, &pe);
    }

    // kill the main process
    hProc = OpenProcess(PROCESS_ALL_ACCESS, FALSE, myprocID);

    if (hProc)
    {
      TerminateProcess(hProc, 1);
      CloseHandle(hProc);
    }
  }
}
#endif

/*!
 * \brief Utilities::isCFile
 * Returns true if extension is of C file.
 * \param extension
 * \return
 */
bool Utilities::isCFile(QString extension)
{
  if (extension.compare("c") == 0 ||
      extension.compare("cpp") == 0 ||
      extension.compare("cc") == 0 ||
      extension.compare("h") == 0 ||
      extension.compare("hpp") == 0) {
    return true;
  } else {
    return false;
  }
}

/*!
 * \brief Utilities::isModelicaFile
 * Returns true if extension is of Modelica file.
 * \param extension
 * \return
 */
bool Utilities::isModelicaFile(QString extension)
{
  if (extension.compare("mo") == 0) {
    return true;
  } else {
    return false;
  }
}

QString Utilities::getGDBPath()
{
#if defined(_WIN32)
  const char *OMDEV = getenv("OMDEV");
  const char* msysEnv = System_openModelicaPlatform(); /* "ucrt64" or "mingw64" */

  // OMDEV is set: <OMDEV>/tools/msys/<CONFIG_OPENMODELICA_SPEC_PLATFORM>/bin/gdb.exe
  if (!QString(OMDEV).isEmpty()) {
    QString qOMDEV = QString(OMDEV).replace("\\", "/");
    return QString(qOMDEV) + QString("/tools/msys/") + QString(msysEnv) + QString("/bin/gdb.exe");
  }

  // Default: <OPENMODELICAHOME>/tools/msys/<CONFIG_OPENMODELICA_SPEC_PLATFORM>/bin/gdb.exe
  return QString(Helper::OpenModelicaHome) + QString("/tools/msys/") + QString(msysEnv) + QString("/bin/gdb.exe");
#else
  return "gdb";
#endif
}

Utilities::FileIconProvider::FileIconProviderImplementation *instance()
{
  static Utilities::FileIconProvider::FileIconProviderImplementation theInstance;
  return &theInstance;
}

QFileIconProvider* Utilities::FileIconProvider::iconProvider()
{
  return instance();
}

Utilities::FileIconProvider::FileIconProviderImplementation::FileIconProviderImplementation()
   : mUnknownFileIcon(qApp->style()->standardIcon(QStyle::SP_FileIcon))
{

}

QIcon Utilities::FileIconProvider::FileIconProviderImplementation::icon(const QFileInfo &fileInfo)
{
  // Check for cached overlay icons by file suffix.
  bool isDir = fileInfo.isDir();
  QString suffix = !isDir ? fileInfo.suffix() : QString();
  if (!mIconsHash.isEmpty() && !isDir && !suffix.isEmpty()) {
    if (mIconsHash.contains(suffix)) {
      return mIconsHash.value(suffix);
    }
  }
  // Get icon from OS.
  QIcon icon;
  // File icons are unknown on linux systems.
#if defined(Q_OS_UNIX)
  icon = isDir ? QFileIconProvider::icon(fileInfo) : mUnknownFileIcon;
#else
  icon = QFileIconProvider::icon(fileInfo);
#endif
  if (!isDir && !suffix.isEmpty()) {
    mIconsHash.insert(suffix, icon);
  }
  return icon;
}

/*!
 * \brief icon
 * Returns the icon associated with the file suffix in fileInfo. If there is none,
 * the default icon of the operating system is returned.
 * \param info
 * \return
 */
QIcon Utilities::FileIconProvider::icon(const QFileInfo &info)
{
  return instance()->icon(info);
}

bool Utilities::containsWord(QString text, int index, QString keyword, bool checkParenthesis)
{
  if (index + keyword.length() > text.length()) {
    return false;
  }
  QString textToMatch = text.mid(index, keyword.length());
  QRegularExpression keywordRegExp("\\b" + keyword + "\\b");
  if (keywordRegExp.match(textToMatch).hasMatch() && (index + keyword.length() == text.length() ||
                                                      text[index + keyword.length()].isSpace() ||
                                                      (checkParenthesis && text[index + keyword.length()] == '('))) {
    return true;
  }
  return false;
}

/*!
 * \brief Utilities::endOfQuotedIdentifier
 * Finds the end of a quoted Modelica identifier, e.g. 'a"b'. It can't span several lines.
 * \param text
 * \param index - the position of the opening quote.
 * \return the position of the closing quote or -1 if there is none.
 */
int Utilities::endOfQuotedIdentifier(const QString &text, int index)
{
  for (int i = index + 1; i < text.length(); ++i) {
    if (text[i] == '\\') {
      ++i;
    } else if (text[i] == '\'') {
      return i;
    }
  }
  return -1;
}

/*!
 * \brief Utilities::maxi
 * This function gives the maximum
 * \param arr
 * \param n
 * \return
 */
float Utilities::maxi(float arr[],int n) {
  float m = 0;
  for (int i = 0; i < n; ++i)
    if (m < arr[i])
      m = arr[i];
  return m;
}

/*!
 * \brief Utilities::mini
 * This function gives the minimum
 * \param arr
 * \param n
 * \return
 */
float Utilities::mini(float arr[], int n) {
  float m = 1;
  for (int i = 0; i < n; ++i)
    if (m > arr[i])
      m = arr[i];
  return m;
}

/*!
 * \brief liang_barsky_clipper
 * Liang–Barsky algorithm to find the intersection point.
 * Returns a list of points. The first point is when line is coming from outside and intersects the rectangle.
 * The second point in the list is when line is comming from inside and intersects the rectangle.
 * \param xmin
 * \param ymin
 * \param xmax
 * \param ymax
 * \param x1
 * \param y1
 * \param x2
 * \param y2
 * \return
 */
QList<QPointF> Utilities::liangBarskyClipper(float xmin, float ymin, float xmax, float ymax, float x1, float y1, float x2, float y2) {
  // defining variables
  float p1 = -(x2 - x1);
  float p2 = -p1;
  float p3 = -(y2 - y1);
  float p4 = -p3;

  float q1 = x1 - xmin;
  float q2 = xmax - x1;
  float q3 = y1 - ymin;
  float q4 = ymax - y1;

  float posarr[5], negarr[5];
  int posind = 1, negind = 1;
  posarr[0] = 1;
  negarr[0] = 0;

  if ((p1 == 0 && q1 < 0) || (p3 == 0 && q3 < 0)) {
      qDebug() << "Line is parallel to clipping window!";
      return QList<QPointF>();
  }
  if (p1 != 0) {
    float r1 = q1 / p1;
    float r2 = q2 / p2;
    if (p1 < 0) {
      negarr[negind++] = r1; // for negative p1, add it to negative array
      posarr[posind++] = r2; // and add p2 to positive array
    } else {
      negarr[negind++] = r2;
      posarr[posind++] = r1;
    }
  }
  if (p3 != 0) {
    float r3 = q3 / p3;
    float r4 = q4 / p4;
    if (p3 < 0) {
      negarr[negind++] = r3;
      posarr[posind++] = r4;
    } else {
      negarr[negind++] = r4;
      posarr[posind++] = r3;
    }
  }

  float xn1, yn1, xn2, yn2;
  float rn1, rn2;
  rn1 = maxi(negarr, negind); // maximum of negative array
  rn2 = mini(posarr, posind); // minimum of positive array

  xn1 = x1 + p2 * rn1;
  yn1 = y1 + p4 * rn1; // computing new points

  xn2 = x1 + p2 * rn2;
  yn2 = y1 + p4 * rn2;

//  qDebug() << x1 << y1 << xn1 << yn1 << x2 << y2 << xn2 << yn2;
  return QList<QPointF>() << QPointF(xn1, yn1) << QPointF(xn2, yn2);
}

/*!
 * \brief Utilities::removeDirectoryRecursively
 * Removes the directory recursively.
 * \param path
 */
void Utilities::removeDirectoryRecursively(QString path)
{
  QFileInfo fileInfo(path);
  if (fileInfo.isDir()) {
    QDir dir(path);
    QStringList filesList = dir.entryList(QDir::AllDirs | QDir::Files | QDir::NoSymLinks | QDir::NoDotAndDotDot | QDir::Writable | QDir::CaseSensitive);
    for (int i = 0 ; i < filesList.count() ; ++i) {
      removeDirectoryRecursively(QString("%1/%2").arg(path, filesList.at(i)));
    }
    QDir().rmdir(path);
  } else {
    QFile::remove(path);
  }
}

/*!
 * \brief Utilities::mapToCoordinateSystem
 * If you have numbers x in the range [a,b] and you want to transform them to numbers y in the range [c,d].\n
 * y = ((x−a) * ((d−c)/(b−a))) + c
 * \param value
 * \param startA
 * \param endA
 * \param startB
 * \param endB
 * \return
 */
qreal Utilities::mapToCoordinateSystem(qreal value, qreal startA, qreal endA, qreal startB, qreal endB)
{
  return ((value - startA) * ((endB - startB) / (endA - startA))) + startB;
}

QStringList Utilities::variantListToStringList(const QVariantList lst)
{
  QStringList strs;
  foreach(QVariant v, lst) {
    strs << v.toString().trimmed();
  }
  return strs;
}

/*!
 * \brief Utilities::addDefaultDisplayUnit
 * \param unit
 * \param displayUnit
 */
void Utilities::addDefaultDisplayUnit(const QString &unit, QStringList &displayUnit)
{
  /* Issue #5447
   * For angular speeds always add in the menu in the unit column, in addition to the standard "rad/s" also "rpm"
   * For energies always add in the menu in the Unit column, in addition to standard "J", also "Wh" (prefixes such as kWh, MWh, GWh will be obtained automatically)
   */
  if (unit.compare(QStringLiteral("rad/s")) == 0) {
    displayUnit << "rpm";
  } else if (unit.compare(QStringLiteral("rad")) == 0) {
    /* Issue #4801
     * An output of a block has unit = "rad" but no displayUnit.
     */
    displayUnit << "deg";
  } else if (unit.compare(QStringLiteral("J")) == 0) {
    displayUnit << "Wh";
  } else if (unit.compare(QStringLiteral("K")) == 0) {
    /* Issue #8758
     * Whenever unit = "K", we also add "degC" even if it is not defined as displayUnits.
     */
    displayUnit << "degC";
  } else if (unit.compare(QStringLiteral("m/s")) == 0) {
    /* Issue #12340
     * Whenever unit = "m/s", we also add "km/h" even if it is not defined as displayUnits.
     */
    displayUnit << "km/h";
  } else if (unit.compare(QStringLiteral("m3/s")) == 0) {
    /* Issue #13379
     * For volume flow rate it would be good to have extra display units l/s, which is 0.001 m3/s, and maybe also m3/h, which is 1/3600 m3/s.
     * Whenever unit = "m3/s", we also add "l/s" and "m3/h" even if it is not defined as displayUnits.
     */
    displayUnit << "l/s" << "m3/h";
  } else if (unit.compare(QStringLiteral("s")) == 0) {
    /* Issue #15242
     * For time it would be good to have extra display units min, h, d.
     * Whenever unit = "s", we also add "min", "h" and "d" even if it is not defined as displayUnits.
     */
    displayUnit << Helper::timeDisplayUnits;
  }

  // add prefixes if unit is prefixable
  QStringList newDisplayUnits = displayUnit;
  foreach (auto newDisplayUnit, newDisplayUnits) {
    if (OMPlot::Plot::prefixableUnit(newDisplayUnit)) {
      displayUnit << QString("k%1").arg(newDisplayUnit)
                  << QString("M%1").arg(newDisplayUnit)
                  << QString("G%1").arg(newDisplayUnit)
                  << QString("T%1").arg(newDisplayUnit)
                  << QString("m%1").arg(newDisplayUnit)
                  << QString("u%1").arg(newDisplayUnit)
                  << QString("n%1").arg(newDisplayUnit)
                  << QString("p%1").arg(newDisplayUnit);
    }
  }
  // remove duplicates
  displayUnit.removeDuplicates();
}

/*!
 * \brief Utilities::adjustRectangle
 * Adjusts the scene rectangle.
 * \param rectangle
 * \param factor
 * \return
 */
QRectF Utilities::adjustSceneRectangle(const QRectF sceneRectangle, const qreal factor)
{
  // Yes the top of the rectangle is bottom for us since the coordinate system is inverted.
  qreal left = sceneRectangle.left();
  qreal bottom = sceneRectangle.top();
  qreal right = sceneRectangle.right();
  qreal top = sceneRectangle.bottom();
  QRectF rectangle(left, bottom, qFabs(left - right), qFabs(bottom - top));
  /* Ticket:4340 Extend vertical space
   * Make the drawing area 25% bigger than the actual size. So we can better use the panning feature.
   */
  const qreal widthFactor = sceneRectangle.width() * factor;
  const qreal heightFactor = sceneRectangle.width() * factor;
  rectangle.adjust(-widthFactor, -heightFactor, widthFactor, heightFactor);
  return rectangle;
}

/*!
 * \brief Utilities::setToolTip
 * Sets the tooltip for Combobox and its items.
 * \param pComboBox
 * \param description
 * \param optionsDescriptions
 */
void Utilities::setToolTip(QComboBox *pComboBox, const QString &description, const QStringList &optionsDescriptions)
{
  QString itemsToolTip;
  for (int i = 0; i < pComboBox->count(); ++i) {
    // skip empty items
    if (!pComboBox->itemText(i).isEmpty()) {
      itemsToolTip.append(QString("<li><i>%1</i>").arg(pComboBox->itemText(i)));
      if (optionsDescriptions.size() > i && !optionsDescriptions.at(i).isEmpty()) {
        itemsToolTip.append(QString(": %1").arg(optionsDescriptions.at(i)));
        pComboBox->setItemData(i, optionsDescriptions.at(i), Qt::ToolTipRole);
      }
      itemsToolTip.append("</li>");
    }
  }
  pComboBox->setToolTip(QString("<html><head/><body><p>%1</p><ul>%2</ul></body></html>").arg(description, itemsToolTip));
}

/*!
 * \brief Utilities::isMultiline
 * Returns true if the text containts \n.
 * \param text
 * \return
 */
bool Utilities::isMultiline(const QString &text)
{
  return text.indexOf('\n') >= 0;
}

/*!
 * \brief Utilities::supportedLanguages
 * Returns the map of languages that OMEdit support.
 * \return
 */
QMap<QString, QLocale> Utilities::supportedLanguages()
{
  static int init = 0;
  static QMap<QString, QLocale> languagesMap;
  if (!init) {
    init = 1;
    languagesMap.insert(QObject::tr("Chinese").append(" (zh_CN)"), QLocale(QLocale::Chinese));
    languagesMap.insert(QObject::tr("English").append(" (en)"), QLocale(QLocale::English));
    languagesMap.insert(QObject::tr("French").append(" (fr)"), QLocale(QLocale::French));
    languagesMap.insert(QObject::tr("German").append(" (de)"), QLocale(QLocale::German));
    languagesMap.insert(QObject::tr("Italian").append(" (it)"), QLocale(QLocale::Italian));
    languagesMap.insert(QObject::tr("Japanese").append(" (ja)"), QLocale(QLocale::Japanese));
    languagesMap.insert(QObject::tr("Romanian").append(" (ro)"), QLocale(QLocale::Romanian));
    languagesMap.insert(QObject::tr("Russian").append(" (ru)"), QLocale(QLocale::Russian));
    languagesMap.insert(QObject::tr("Spanish").append(" (es)"), QLocale(QLocale::Spanish));
    languagesMap.insert(QObject::tr("Swedish").append(" (sv)"), QLocale(QLocale::Swedish));
  }
  return languagesMap;
}

/*!
 * \brief Utilities::buildVariableNodeTree
 * Builds the variable node tree for the given variable name and its parts.
 * \param pRootNode
 * \param prefix
 * \param fullVariableName
 * \param parts
 * \param makeData
 * \param postCreate
 */
void Utilities::buildVariableNodeTree(VariableNode *pRootNode,
                                      const QString &prefix,
                                      const QString &fullVariableName,
                                      const QStringList &parts,
                                      std::function<QVector<QVariant>(const QString &, const QString &, bool)> makeData,
                                      std::function<void(VariableNode*)> postCreate)
{
  // Precompile regex once (static inside function)
  static const QRegularExpression arrayIndexRegex(QRegularExpression::anchoredPattern(Helper::arrayIndexRegularExpression));

  const bool isDer = fullVariableName.startsWith("der(");
  const bool isPrevious = fullVariableName.startsWith("previous(");

  VariableNode *pParentNode = pRootNode;
  QString parentVar;
  int count = 1;

  foreach (const QString &part, parts) {
    const bool isLast = (parts.size() == count);
    const bool isSecondLastBeforeArrayIndex = (parts.size() - 1 == count) && parts.last().startsWith('[');
    const bool isLastOrSecondLastArray = isLast || isSecondLastBeforeArrayIndex;

    // Compute findVariable
    QString findVariable;
    // if last item of array
    if (isLast && arrayIndexRegex.match(part).hasMatch()) {
      findVariable = prefix % fullVariableName;
    } else if (isDer && isLastOrSecondLastArray) {
      QString inner;
      if (parentVar.isEmpty()) {
        inner = part;
      } else {
        inner = parentVar % "." % part;
      }
      findVariable = prefix % StringHandler::joinDerivativeAndPreviousVariable(fullVariableName, inner, "der(");
    } else if (isPrevious && isLastOrSecondLastArray) {
      QString inner;
      if (parentVar.isEmpty()) {
        inner = part;
      } else {
        inner = parentVar % "." % part;
      }
      findVariable = prefix % StringHandler::joinDerivativeAndPreviousVariable(fullVariableName, inner, "previous(");
    } else {
      if (parentVar.isEmpty()) {
        findVariable = prefix % part;
      } else {
        findVariable = prefix % parentVar % "." % part;
      }
    }

    // For non-last parts: reuse existing node if found
    if (!isLast) {
      if (VariableNode *found = VariableNode::findVariableNode(findVariable, pParentNode)) {
        pParentNode = found;
        if (parentVar.isEmpty()) {
          parentVar = part;
        } else {
          parentVar = parentVar % "." % part;
        }
        ++count;
        continue;
      }
    }

    // Compute display name:
    // der/previous last or 2nd-last-before-array → joined derivative name
    // everything else (plain, intermediate, array index) → part as-is
    QString displayName;
    if (isDer && isLastOrSecondLastArray) {
      displayName = StringHandler::joinDerivativeAndPreviousVariable(fullVariableName, part, "der(");
    } else if (isPrevious && isLastOrSecondLastArray) {
      displayName = StringHandler::joinDerivativeAndPreviousVariable(fullVariableName, part, "previous(");
    } else {
      displayName = part;
    }

    // isMainArray: true when this node is the parent of an array index node
    const bool isMainArray = isSecondLastBeforeArrayIndex;

    QVector<QVariant> nodeData = makeData(findVariable, displayName, isMainArray);
    VariableNode *pNewNode = new VariableNode(nodeData);
    if (postCreate) {
      postCreate(pNewNode);
    }
    pParentNode->mChildren.insert(findVariable, pNewNode);
    pParentNode = pNewNode;

    if (parentVar.isEmpty()) {
      parentVar = part;
    } else {
      parentVar = parentVar % "." % part;
    }
    ++count;
  }
}
