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

#include "DocumentationWidget.h"
#include "MainWindow.h"
#include "OMC/OMCProxy.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Modeling/Model.h"
#include "Modeling/ModelWidgetContainer.h"
#include "Util/Helper.h"
#include "Util/Style.h"
#include "Util/Utilities.h"
#include "Editors/HTMLEditor.h"
#include "Options/OptionsDialog.h"
#include "Modeling/Commands.h"

#include <QNetworkRequest>
#include <QNetworkReply>
#include <QMenu>
#include <QDesktopServices>
#include <QApplication>
#if defined(__EMSCRIPTEN__) || defined(OM_OMEDIT_NO_WEBENGINE)
// QtWebEngine stubs come in via DocumentationWidget.h on wasm.
#else
#include <QWebEnginePage>
#include <QWebEngineScript>
#include <QWebEngineScriptCollection>
#include <QWebEngineSettings>
#endif
#include <QWidgetAction>
#include <QButtonGroup>
#include <QInputDialog>
#include <QMessageBox>

/*!
 * \class DocumentationWidget
 * \brief Displays the model documentation.
 */
/*!
 * \brief DocumentationWidget::DocumentationWidget
 * \param pParent
 */
DocumentationWidget::DocumentationWidget(QWidget *pParent)
  : QWidget(pParent)
{
  setObjectName("DocumentationWidget");
  mDocumentationFile.setFileName(Utilities::tempDirectory() + "/DocumentationWidget.html");
  // documentation toolbar
  QToolBar *pDocumentationToolBar = new QToolBar;
  int toolbarIconSize = OptionsDialog::instance()->getGeneralSettingsPage()->getToolbarIconSizeSpinBox()->value();
  pDocumentationToolBar->setIconSize(QSize(toolbarIconSize, toolbarIconSize));
  // create the previous action
  mpPreviousAction = new QAction(QIcon(":/Resources/icons/previous.svg"), tr("Previous (backspace)"), this);
  mpPreviousAction->setStatusTip(tr("Moves to previous documentation"));
  mpPreviousAction->setDisabled(true);
  connect(mpPreviousAction, &QAction::triggered, this, &DocumentationWidget::previousDocumentation);
  // create the next action
  mpNextAction = new QAction(QIcon(":/Resources/icons/next.svg"), tr("Next (shift+backspace)"), this);
  mpNextAction->setStatusTip(tr("Moves to next documentation"));
  mpNextAction->setDisabled(true);
  connect(mpNextAction, &QAction::triggered, this, &DocumentationWidget::nextDocumentation);
  // create the edit info action
  mpEditInfoAction = new QAction(QIcon(":/Resources/icons/edit-info.svg"), tr("Edit Info Documentation"), this);
  mpEditInfoAction->setStatusTip(tr("Starts editing info documentation"));
  mpEditInfoAction->setDisabled(true);
  connect(mpEditInfoAction, &QAction::triggered, this, &DocumentationWidget::editInfoDocumentation);
  // create the edit revisions action
  mpEditRevisionsAction = new QAction(QIcon(":/Resources/icons/edit-revisions.svg"), tr("Edit Revisions Documentation"), this);
  mpEditRevisionsAction->setStatusTip(tr("Starts editing revisions documentation"));
  mpEditRevisionsAction->setDisabled(true);
  connect(mpEditRevisionsAction, &QAction::triggered, this, &DocumentationWidget::editRevisionsDocumentation);
  // create the edit infoHeader action
  mpEditInfoHeaderAction = new QAction(QIcon(":/Resources/icons/edit-info-header.svg"), tr("Edit __OpenModelica_infoHeader Documentation"), this);
  mpEditInfoHeaderAction->setStatusTip(tr("Starts editing __OpenModelica_infoHeader documentation"));
  mpEditInfoHeaderAction->setDisabled(true);
  connect(mpEditInfoHeaderAction, &QAction::triggered, this, &DocumentationWidget::editInfoHeaderDocumentation);
  // create the save action
  mpSaveAction = new QAction(QIcon(":/Resources/icons/save.svg"), Helper::save, this);
  mpSaveAction->setStatusTip(tr("Saves the edited documentation"));
  mpSaveAction->setDisabled(true);
  connect(mpSaveAction, &QAction::triggered, this, [this]() { saveDocumentation(); });
  // create the cancel action
  mpCancelAction = new QAction(QIcon(":/Resources/icons/delete.svg"), Helper::cancel, this);
  mpCancelAction->setStatusTip(tr("Cancels the documentation editing"));
  mpCancelAction->setDisabled(true);
  connect(mpCancelAction, &QAction::triggered, this, &DocumentationWidget::cancelDocumentation);
  // add actions to documentation toolbar
  pDocumentationToolBar->addAction(mpPreviousAction);
  pDocumentationToolBar->addAction(mpNextAction);
  pDocumentationToolBar->addSeparator();
  pDocumentationToolBar->addAction(mpEditInfoAction);
  pDocumentationToolBar->addAction(mpEditRevisionsAction);
  pDocumentationToolBar->addAction(mpEditInfoHeaderAction);
  pDocumentationToolBar->addSeparator();
  pDocumentationToolBar->addAction(mpSaveAction);
  pDocumentationToolBar->addAction(mpCancelAction);
  // create the documentation viewer
  mpDocumentationViewer = new DocumentationViewer(this, false);
  mpDocumentationViewerFrame = new QFrame;
  mpDocumentationViewerFrame->setContentsMargins(0, 0, 0, 0);
  mpDocumentationViewerFrame->setFrameStyle(QFrame::StyledPanel);
  QHBoxLayout *pDocumentationViewerLayout = new QHBoxLayout;
  pDocumentationViewerLayout->setContentsMargins(0, 0, 0, 0);
  pDocumentationViewerLayout->addWidget(mpDocumentationViewer);
  mpDocumentationViewerFrame->setLayout(pDocumentationViewerLayout);
  // create the editors tab widget
  mpEditorsWidget = new QWidget;
  mpEditorsWidget->hide();
  // create a tab bar
  mpTabBar = new QTabBar;
  mpTabBar->setContentsMargins(0, 0, 0, 0);
  mpTabBar->addTab("");
  mpTabBar->addTab("");
  connect(mpTabBar, &QTabBar::currentChanged, this, &DocumentationWidget::toggleEditor);
  // create the html editor widget
  mpHTMLEditorWidget = new QWidget;
  // editor toolbar
  mpEditorToolBar = new QToolBar;
  mpEditorToolBar->setIconSize(QSize(toolbarIconSize, toolbarIconSize));
  // create the html editor viewer
  mpHTMLEditor = new DocumentationViewer(this, true);
  mpHTMLEditorFrame = new QFrame;
  mpHTMLEditorFrame->setContentsMargins(0, 0, 0, 0);
  mpHTMLEditorFrame->setFrameStyle(QFrame::StyledPanel);
  QHBoxLayout *pHTMLEditorLayout = new QHBoxLayout;
  pHTMLEditorLayout->setContentsMargins(0, 0, 0, 0);
  pHTMLEditorLayout->addWidget(mpHTMLEditor);
  mpHTMLEditorFrame->setLayout(pHTMLEditorLayout);
  // editor actions
  // style combobox
  mpStyleComboBox = new QComboBox;
  mpStyleComboBox->setMinimumHeight(toolbarIconSize);
  mpStyleComboBox->setToolTip(tr("Style"));
  mpStyleComboBox->setStatusTip(tr("Sets the text style"));
  mpStyleComboBox->addItem(tr("Normal"), "p");
  mpStyleComboBox->addItem(tr("Heading 1"), "h1");
  mpStyleComboBox->addItem(tr("Heading 2"), "h2");
  mpStyleComboBox->addItem(tr("Heading 3"), "h3");
  mpStyleComboBox->addItem(tr("Heading 4"), "h4");
  mpStyleComboBox->addItem(tr("Heading 5"), "h5");
  mpStyleComboBox->addItem(tr("Heading 6"), "h6");
  mpStyleComboBox->addItem(tr("Preformatted"), "pre");
  connect(mpStyleComboBox, QOverload<int>::of(&QComboBox::currentIndexChanged), this, &DocumentationWidget::formatBlock);
  // font combobox
  mpFontComboBox = new QFontComboBox;
  mpFontComboBox->setMinimumHeight(toolbarIconSize);
  mpFontComboBox->setToolTip(tr("Font"));
  mpFontComboBox->setStatusTip(tr("Sets the text font"));
  connect(mpFontComboBox, &QFontComboBox::currentFontChanged, this, &DocumentationWidget::fontName);
  // font combobox
  mpFontSizeSpinBox = new QSpinBox;
  mpFontSizeSpinBox->setMinimumHeight(toolbarIconSize);
  mpFontSizeSpinBox->setToolTip(tr("Font Size"));
  mpFontSizeSpinBox->setStatusTip(tr("Sets the text font size"));
  mpFontSizeSpinBox->setMinimum(1);
  mpFontSizeSpinBox->setMaximum(7);
//  mpFontSizeSpinBox->setSpecialValueText(tr("(Default)"));
  connect(mpFontSizeSpinBox, QOverload<int>::of(&QSpinBox::valueChanged), this, &DocumentationWidget::fontSize);
  // bold action
  mpBoldAction = new QAction(QIcon(":/Resources/icons/bold-icon.svg"), Helper::bold, this);
  mpBoldAction->setStatusTip(tr("Make your text bold"));
  mpBoldAction->setShortcut(QKeySequence("Ctrl+b"));
  mpBoldAction->setCheckable(true);
  connect(mpBoldAction, &QAction::triggered, this, [this]() { mpHTMLEditor->triggerPageAction(QWebEnginePage::ToggleBold); });
  // italic action
  mpItalicAction = new QAction(QIcon(":/Resources/icons/italic-icon.svg"), Helper::italic, this);
  mpItalicAction->setStatusTip(tr("Italicize your text"));
  mpItalicAction->setShortcut(QKeySequence("Ctrl+i"));
  mpItalicAction->setCheckable(true);
  connect(mpItalicAction, &QAction::triggered, this, [this]() { mpHTMLEditor->triggerPageAction(QWebEnginePage::ToggleItalic); });
  // underline action
  mpUnderlineAction = new QAction(QIcon(":/Resources/icons/underline-icon.svg"), Helper::underline, this);
  mpUnderlineAction->setStatusTip(tr("Underline your text"));
  mpUnderlineAction->setShortcut(QKeySequence("Ctrl+u"));
  mpUnderlineAction->setCheckable(true);
  connect(mpUnderlineAction, &QAction::triggered, this, [this]() { mpHTMLEditor->triggerPageAction(QWebEnginePage::ToggleUnderline); });
  // strikethrough action
  mpStrikethroughAction = new QAction(QIcon(":/Resources/icons/strikethrough-icon.svg"), tr("Strikethrough"), this);
  mpStrikethroughAction->setStatusTip(tr("Cross something out by drawing a line through it"));
  mpStrikethroughAction->setCheckable(true);
  connect(mpStrikethroughAction, &QAction::triggered, this, [this]() { mpHTMLEditor->triggerPageAction(QWebEnginePage::ToggleStrikethrough); });
  // subscript superscript action group
  QActionGroup *pSubscriptSuperscriptActionGroup = new QActionGroup(this);
  pSubscriptSuperscriptActionGroup->setExclusive(true);
  // subscript action
  mpSubscriptAction = new QAction(QIcon(":/Resources/icons/subscript-icon.svg"), tr("Subscript"), pSubscriptSuperscriptActionGroup);
  mpSubscriptAction->setStatusTip(tr("Type very small letters just below the line of text"));
  mpSubscriptAction->setCheckable(true);
  connect(mpSubscriptAction, &QAction::triggered, this, &DocumentationWidget::subscript);
  // superscript action
  mpSuperscriptAction = new QAction(QIcon(":/Resources/icons/superscript-icon.svg"), tr("Superscript"), pSubscriptSuperscriptActionGroup);
  mpSuperscriptAction->setStatusTip(tr("Type very small letters just above the line of text"));
  mpSuperscriptAction->setCheckable(true);
  connect(mpSuperscriptAction, &QAction::triggered, this, &DocumentationWidget::superscript);
  // text color toobutton
  mTextColor = Qt::black;
  mpTextColorDialog = new QColorDialog;
  mpTextColorDialog->setWindowFlags(Qt::Widget);
  QMenu *pTextColorMenu = new QMenu;
  QWidgetAction *pTextColorWidgetAction = new QWidgetAction(this);
  pTextColorWidgetAction->setDefaultWidget(mpTextColorDialog);
  pTextColorMenu->addAction(pTextColorWidgetAction);
  connect(pTextColorMenu, &QMenu::aboutToShow, mpTextColorDialog, &QColorDialog::show);
  connect(pTextColorMenu, &QMenu::aboutToHide, mpTextColorDialog, &QColorDialog::hide);
  connect(mpTextColorDialog, &QColorDialog::colorSelected, pTextColorMenu, &QMenu::hide);
  connect(mpTextColorDialog, &QColorDialog::colorSelected, this, QOverload<QColor>::of(&DocumentationWidget::applyTextColor));
  connect(mpTextColorDialog, &QColorDialog::rejected, pTextColorMenu, &QMenu::hide);
  mpTextColorToolButton = new QToolButton;
  mpTextColorToolButton->setText(tr("Text Color"));
  mpTextColorToolButton->setToolTip(mpTextColorToolButton->text());
  mpTextColorToolButton->setStatusTip(tr("Change the color of your text"));
  mpTextColorToolButton->setMenu(pTextColorMenu);
  mpTextColorToolButton->setPopupMode(QToolButton::MenuButtonPopup);
  mpTextColorToolButton->setIcon(createPixmapForToolButton(mTextColor, QIcon(":/Resources/icons/text-color-icon.svg")));
  connect(mpTextColorToolButton, &QToolButton::clicked, this, QOverload<>::of(&DocumentationWidget::applyTextColor));
  // background color toolbutton
  mBackgroundColor = Qt::white;
  mpBackgroundColorDialog = new QColorDialog;
  mpBackgroundColorDialog->setWindowFlags(Qt::Widget);
  QMenu *pBackgroundColorMenu = new QMenu;
  QWidgetAction *pBackgroundColorWidgetAction = new QWidgetAction(this);
  pBackgroundColorWidgetAction->setDefaultWidget(mpBackgroundColorDialog);
  pBackgroundColorMenu->addAction(pBackgroundColorWidgetAction);
  connect(pBackgroundColorMenu, &QMenu::aboutToShow, mpBackgroundColorDialog, &QColorDialog::show);
  connect(pBackgroundColorMenu, &QMenu::aboutToHide, mpBackgroundColorDialog, &QColorDialog::hide);
  connect(mpBackgroundColorDialog, &QColorDialog::colorSelected, pBackgroundColorMenu, &QMenu::hide);
  connect(mpBackgroundColorDialog, &QColorDialog::colorSelected, this, QOverload<QColor>::of(&DocumentationWidget::applyBackgroundColor));
  connect(mpBackgroundColorDialog, &QColorDialog::rejected, pBackgroundColorMenu, &QMenu::hide);
  mpBackgroundColorToolButton = new QToolButton;
  mpBackgroundColorToolButton->setText(tr("Background Color"));
  mpBackgroundColorToolButton->setToolTip(mpBackgroundColorToolButton->text());
  mpBackgroundColorToolButton->setStatusTip(tr("Change the background color of your text"));
  mpBackgroundColorToolButton->setMenu(pBackgroundColorMenu);
  mpBackgroundColorToolButton->setPopupMode(QToolButton::MenuButtonPopup);
  mpBackgroundColorToolButton->setIcon(createPixmapForToolButton(mBackgroundColor, QIcon(":/Resources/icons/background-color-icon.svg")));
  connect(mpBackgroundColorToolButton, &QToolButton::clicked, this, QOverload<>::of(&DocumentationWidget::applyBackgroundColor));
  // align left toolbutton
  mpAlignLeftToolButton = new QToolButton;
  mpAlignLeftToolButton->setText(tr("Align Left"));
  mpAlignLeftToolButton->setToolTip(mpAlignLeftToolButton->text());
  mpAlignLeftToolButton->setStatusTip(tr("Aligns the text to the left"));
  mpAlignLeftToolButton->setIcon(QIcon(":/Resources/icons/align-left.svg"));
  mpAlignLeftToolButton->setCheckable(true);
  mpAlignLeftToolButton->setChecked(true);
  connect(mpAlignLeftToolButton, &QToolButton::clicked, this, &DocumentationWidget::alignLeft);
  // align center toolbutton
  mpAlignCenterToolButton = new QToolButton;
  mpAlignCenterToolButton->setText(tr("Align Center"));
  mpAlignCenterToolButton->setToolTip(mpAlignCenterToolButton->text());
  mpAlignCenterToolButton->setStatusTip(tr("Aligns the text to the center"));
  mpAlignCenterToolButton->setIcon(QIcon(":/Resources/icons/align-center.svg"));
  mpAlignCenterToolButton->setCheckable(true);
  connect(mpAlignCenterToolButton, &QToolButton::clicked, this, &DocumentationWidget::alignCenter);
  // align right toolbutton
  mpAlignRightToolButton = new QToolButton;
  mpAlignRightToolButton->setText(tr("Align Right"));
  mpAlignRightToolButton->setToolTip(mpAlignRightToolButton->text());
  mpAlignRightToolButton->setStatusTip(tr("Aligns the text to the right"));
  mpAlignRightToolButton->setIcon(QIcon(":/Resources/icons/align-right.svg"));
  mpAlignRightToolButton->setCheckable(true);
  connect(mpAlignRightToolButton, &QToolButton::clicked, this, &DocumentationWidget::alignRight);
  // justify toolbutton
  mpJustifyToolButton = new QToolButton;
  mpJustifyToolButton->setText(tr("Justify"));
  mpJustifyToolButton->setToolTip(mpJustifyToolButton->text());
  mpJustifyToolButton->setStatusTip(tr("Justifies the text evenly"));
  mpJustifyToolButton->setIcon(QIcon(":/Resources/icons/justify.svg"));
  mpJustifyToolButton->setCheckable(true);
  connect(mpJustifyToolButton, &QToolButton::clicked, this, &DocumentationWidget::justify);
  // alignment button group
  QButtonGroup *pAlignmentButtonGroup = new QButtonGroup(this);
  pAlignmentButtonGroup->setExclusive(true);
  pAlignmentButtonGroup->addButton(mpAlignLeftToolButton);
  pAlignmentButtonGroup->addButton(mpAlignCenterToolButton);
  pAlignmentButtonGroup->addButton(mpAlignRightToolButton);
  pAlignmentButtonGroup->addButton(mpJustifyToolButton);
  // decrease indent action
  mpDecreaseIndentAction = new QAction(QIcon(":/Resources/icons/decrease-indent.svg"), tr("Decrease Indent"), this);
  mpDecreaseIndentAction->setStatusTip(tr("Decreases the indent by moving left"));
  connect(mpDecreaseIndentAction, &QAction::triggered, this, [this]() { mpHTMLEditor->triggerPageAction(QWebEnginePage::Outdent); });
  // increase indent action
  mpIncreaseIndentAction = new QAction(QIcon(":/Resources/icons/increase-indent.svg"), tr("Increase Indent"), this);
  mpIncreaseIndentAction->setStatusTip(tr("Increases the indent by moving right"));
  connect(mpIncreaseIndentAction, &QAction::triggered, this, [this]() { mpHTMLEditor->triggerPageAction(QWebEnginePage::Indent); });
  // bullet list action
  mpBulletListAction = new QAction(QIcon(":/Resources/icons/bullet-list.svg"), tr("Bullet List"), this);
  mpBulletListAction->setStatusTip(tr("Creates a bulleted list"));
  mpBulletListAction->setCheckable(true);
  connect(mpBulletListAction, &QAction::triggered, this, &DocumentationWidget::bulletList);
  // numbered list action
  mpNumberedListAction = new QAction(QIcon(":/Resources/icons/numbered-list.svg"), tr("Numbered List"), this);
  mpNumberedListAction->setStatusTip(tr("Creates a numbered list"));
  mpNumberedListAction->setCheckable(true);
  connect(mpNumberedListAction, &QAction::triggered, this, &DocumentationWidget::numberedList);
  // link action
  mpLinkAction = new QAction(QIcon(":/Resources/icons/link.svg"), tr("Create Link"), this);
  mpLinkAction->setStatusTip(tr("Creates a link"));
  mpLinkAction->setEnabled(false);
  connect(mpLinkAction, &QAction::triggered, this, &DocumentationWidget::createLink);
  // unklink action
  mpUnLinkAction = new QAction(QIcon(":/Resources/icons/unlink.svg"), tr("Remove Link"), this);
  mpUnLinkAction->setStatusTip(tr("Removes a link"));
  mpUnLinkAction->setEnabled(false);
  connect(mpUnLinkAction, &QAction::triggered, this, &DocumentationWidget::removeLink);
  // add actions to editor toolbar
  mpEditorToolBar->addWidget(mpStyleComboBox);
  mpEditorToolBar->addWidget(mpFontComboBox);
  mpEditorToolBar->addWidget(mpFontSizeSpinBox);
  mpEditorToolBar->addAction(mpBoldAction);
  mpEditorToolBar->addAction(mpItalicAction);
  mpEditorToolBar->addAction(mpUnderlineAction);
  mpEditorToolBar->addAction(mpStrikethroughAction);
  mpEditorToolBar->addAction(mpSubscriptAction);
  mpEditorToolBar->addAction(mpSuperscriptAction);
  mpEditorToolBar->addSeparator();
  mpEditorToolBar->addWidget(mpTextColorToolButton);
  mpEditorToolBar->addWidget(mpBackgroundColorToolButton);
  mpEditorToolBar->addSeparator();
  mpEditorToolBar->addWidget(mpAlignLeftToolButton);
  mpEditorToolBar->addWidget(mpAlignCenterToolButton);
  mpEditorToolBar->addWidget(mpAlignRightToolButton);
  mpEditorToolBar->addWidget(mpJustifyToolButton);
  mpEditorToolBar->addSeparator();
  mpEditorToolBar->addAction(mpDecreaseIndentAction);
  mpEditorToolBar->addAction(mpIncreaseIndentAction);
  mpEditorToolBar->addSeparator();
  mpEditorToolBar->addAction(mpBulletListAction);
  mpEditorToolBar->addAction(mpNumberedListAction);
  mpEditorToolBar->addSeparator();
  mpEditorToolBar->addAction(mpLinkAction);
  mpEditorToolBar->addAction(mpUnLinkAction);
  // update the actions whenever the selectionChanged signal is raised.
  connect(mpHTMLEditor->page(), &QWebEnginePage::selectionChanged, this, &DocumentationWidget::updateActions);
  // Qt webengine editing works only when we have a selection.
  // Call updateActions() to disable all actions since there is not selection yet.
  updateActions();
  // add a layout to html editor widget
  QVBoxLayout *pHTMLWidgetLayout = new QVBoxLayout;
  pHTMLWidgetLayout->setAlignment(Qt::AlignTop);
  pHTMLWidgetLayout->setContentsMargins(0, 0, 0, 0);
  pHTMLWidgetLayout->setSpacing(0);
  pHTMLWidgetLayout->addWidget(mpEditorToolBar);
  pHTMLWidgetLayout->addWidget(mpHTMLEditorFrame, 1);
  mpHTMLEditorWidget->setLayout(pHTMLWidgetLayout);
  // create the HTMLEditor
  mpHTMLSourceEditor = new HTMLEditor(this);
  mpHTMLSourceEditor->hide();
  HTMLHighlighter *pHTMLHighlighter = new HTMLHighlighter(OptionsDialog::instance()->getHTMLEditorPage(), mpHTMLSourceEditor->getPlainTextEdit());
  connect(OptionsDialog::instance(), &OptionsDialog::HTMLEditorSettingsChanged, pHTMLHighlighter, &HTMLHighlighter::settingsChanged);
  // eidtors widget layout
  QVBoxLayout *pEditorsWidgetLayout = new QVBoxLayout;
  pEditorsWidgetLayout->setAlignment(Qt::AlignTop);
  pEditorsWidgetLayout->setContentsMargins(0, 0, 0, 0);
  pEditorsWidgetLayout->setSpacing(0);
  pEditorsWidgetLayout->addWidget(mpTabBar);
  pEditorsWidgetLayout->addWidget(mpHTMLEditorWidget);
  pEditorsWidgetLayout->addWidget(mpHTMLSourceEditor);
  mpEditorsWidget->setLayout(pEditorsWidgetLayout);
  mEditType = EditType::None;
  // navigation history list
  mpDocumentationHistoryList = new QList<DocumentationHistory>();
  mDocumentationHistoryPos = -1;
  setExecutingPreviousNextButtons(false);
  setScrollPosition(QPointF(0, 0));
  setPageLoaded(false);
  // Documentation viewer layout
  QGridLayout *pGridLayout = new QGridLayout;
  pGridLayout->setContentsMargins(0, 0, 0, 0);
  pGridLayout->addWidget(mpDocumentationViewerFrame);
  pGridLayout->addWidget(mpEditorsWidget);
  QVBoxLayout *pMainLayout = new QVBoxLayout;
  pMainLayout->setContentsMargins(0, 0, 0, 0);
  pMainLayout->setSpacing(0);
  pMainLayout->addWidget(pDocumentationToolBar);
  pMainLayout->addLayout(pGridLayout, 1);
  setLayout(pMainLayout);
}

/*!
 * \brief DocumentationWidget::~DocumentationWidget
 */
DocumentationWidget::~DocumentationWidget()
{
  mDocumentationFile.remove();
  delete mpDocumentationHistoryList;
}

/*!
 * \brief DocumentationWidget::showDocumentation
 * Shows the documentaiton annotation. If we are editing a documentation then it is saved before showing the annotation.
 * \param pLibraryTreeItem
 */
void DocumentationWidget::showDocumentation(LibraryTreeItem *pLibraryTreeItem)
{
  // We only support documentation of Modelica classes.
  if (!pLibraryTreeItem->isModelica()) {
    return;
  }
  // if documentation is proctected then do not show it.
  if (pLibraryTreeItem->getAccess() < LibraryTreeItem::documentation) {
    // Remove the class documentation if it is showed previously.
    updateDocumentationHistory(pLibraryTreeItem);
    return;
  }
  if (mEditType != EditType::None) {
    saveDocumentation(pLibraryTreeItem);
    return;
  }
  // write the scroll position
  if (!isExecutingPreviousNextButtons()) {
    saveScrollPosition();
  }
  // read the scroll position. The same page can be shown several times, e.g. when its window is activated.
  if (mDocumentationHistoryPos > -1 && mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem == pLibraryTreeItem) {
    setScrollPosition(mpDocumentationHistoryList->at(mDocumentationHistoryPos).mScrollPosition);
  } else {
    setScrollPosition(QPointF(0, 0));
  }
  setPageLoaded(false);
  // read documentation
  QString documentation = MainWindow::instance()->getOMCProxy()->getDocumentationAnnotation(pLibraryTreeItem);
#if defined(__EMSCRIPTEN__)
  // Main-thread QFile writes do not persist through the worker VFS on wasm, so feed
  // the HTML to the viewer directly instead of round-tripping through a temp file.
  mpDocumentationViewer->setHtml(documentation);
#else
  writeDocumentationFile(documentation);
  mpDocumentationViewer->setUrl(QUrl::fromLocalFile(mDocumentationFile.fileName()));
#endif

  if ((mDocumentationHistoryPos >= 0) && (pLibraryTreeItem == mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem)) {
    /* reload url */
  } else {
    /* new url */
    /* remove all following urls */
    while (mpDocumentationHistoryList->count() > (mDocumentationHistoryPos+1)) {
      mpDocumentationHistoryList->removeLast();
    }
    /* remove if url exists */
    removeDocumentationHistory(pLibraryTreeItem);
    /* append new url */
    mpDocumentationHistoryList->append(DocumentationHistory(pLibraryTreeItem));
    mDocumentationHistoryPos++;
  }

  updatePreviousNextButtons();
  mpEditInfoAction->setDisabled(pLibraryTreeItem->isSystemLibrary());
  mpEditRevisionsAction->setDisabled(pLibraryTreeItem->isSystemLibrary());
  mpEditInfoHeaderAction->setDisabled(pLibraryTreeItem->isSystemLibrary());
  mpSaveAction->setDisabled(true);
  mpCancelAction->setDisabled(true);
  mpDocumentationViewerFrame->show();
  mpEditorsWidget->hide();
}

/*!
 * \brief DocumentationWidget::execCommand
 * Calls the document.execCommand API.
 * \param commandName
 * \sa DocumentationWidget::execCommand(commandName, valueArgument)
 */
void DocumentationWidget::execCommand(const QString &commandName)
{
  QString javaScript = QString("document.execCommand(\"%1\", false, null)").arg(commandName);
  QWebEnginePage *pWebPage = mpHTMLEditor->page();
  pWebPage->runJavaScript(javaScript);
}

/*!
 * \brief DocumentationWidget::execCommand
 * Calls the document.execCommand API.
 * \param command
 * \param valueArgument
 * \sa DocumentationWidget::execCommand(commandName)
 */
void DocumentationWidget::execCommand(const QString &command, const QString &valueArgument)
{
  QString javaScript = QString("document.execCommand(\"%1\", false, \"%2\")").arg(command).arg(valueArgument);
  QWebEnginePage *pWebPage = mpHTMLEditor->page();
  pWebPage->runJavaScript(javaScript);
}

struct JavaScriptResult {
  QVariant result;
  bool finished;
  JavaScriptResult() : result(QVariant("")), finished(false) {}
  JavaScriptResult(JavaScriptResult *pJavaScriptResult) : result(pJavaScriptResult->result), finished(pJavaScriptResult->finished) {}
  ~JavaScriptResult() {}
  bool isFinished() {return finished;}
};

struct JavascriptResultFunctor {
  JavaScriptResult *mpJavaScriptResult;
  JavascriptResultFunctor(JavaScriptResult *pJavaScriptResult) : mpJavaScriptResult(pJavaScriptResult) {}
  void operator()(const QVariant &result) {
    mpJavaScriptResult->result.setValue(result);
    mpJavaScriptResult->finished = true;
  }
};

QVariant DocumentationWidget::runJavaScript(const QString &javaScript)
{
  JavaScriptResult *pJavaScriptResult = new JavaScriptResult();
  QDeadlineTimer deadline(10000); // 10 seconds
  QWebEnginePage *pWebPage = mpHTMLEditor->page();
  pWebPage->runJavaScript(javaScript, JavascriptResultFunctor(pJavaScriptResult));
  while (!pJavaScriptResult->isFinished() && !deadline.hasExpired()) {
    QCoreApplication::processEvents();
  }
  QVariant result = pJavaScriptResult->result;
  delete pJavaScriptResult;
  return result;
}

/*!
 * \brief DocumentationWidget::queryCommandState
 * Calls the document.queryCommandState API.\n
 * Returns true if the command is enabled e.g., if the text is bold then document.queryCommandState("bold", false, null) returns true.
 * \param commandName
 * \return
 */
bool DocumentationWidget::queryCommandState(const QString &commandName)
{
  QString javaScript = QString("document.queryCommandState(\"%1\")").arg(commandName);
  QVariant result;
  result = runJavaScript(javaScript);
  return result.toString().simplified().toLower() == "true";
}

/*!
 * \brief DocumentationWidget::queryCommandValue
 * Calls the document.queryCommandValue API.\n
 * Returns the command value e.g., if the text is heading 1 then document.queryCommandValue("formatBlock", false, null) returns h1.
 * \param commandName
 * \return
 */
QString DocumentationWidget::queryCommandValue(const QString &commandName)
{
  QString javaScript = QString("document.queryCommandValue(\"%1\")").arg(commandName);
  QVariant result;
  result = runJavaScript(javaScript);
  return result.toString();
}

/*!
 * \brief DocumentationWidget::saveScrollPosition
 * Saves the scroll position of the current page.
 * A page that is not loaded yet keeps its position.
 */
void DocumentationWidget::saveScrollPosition()
{
  if (mPageLoaded && mDocumentationHistoryPos > -1 && mpDocumentationHistoryList->size() > 0) {
    DocumentationHistory documentationHistory = mpDocumentationHistoryList->at(mDocumentationHistoryPos);
    // window.scrollTo needs the position without the zoom.
    documentationHistory.mScrollPosition = mpDocumentationViewer->page()->scrollPosition() / mpDocumentationViewer->zoomFactor();
    mpDocumentationHistoryList->replace(mDocumentationHistoryPos, documentationHistory);
  }
}

/*!
 * \brief DocumentationWidget::updateDocumentationHistory
 * \param pLibraryTreeItem
 * Removes the corresponding LibraryTreeItem from the DocumentationHistory.
 */
void DocumentationWidget::updateDocumentationHistory(LibraryTreeItem *pLibraryTreeItem)
{
  if (pLibraryTreeItem) {
    if (removeDocumentationHistory(pLibraryTreeItem)) {
      updatePreviousNextButtons();
      if (mDocumentationHistoryPos > -1) {
        cancelDocumentation();
        LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
        LibraryTreeItem *pCurrentLibraryTreeItem = mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem;
        /* if we are in the process of unloading a package then check if the class still exists before showing the documentation.
         * If the class does not exist then remove it from the documentation history.
         */
        if (MainWindow::instance()->getOMCProxy()->existClass(pCurrentLibraryTreeItem->getNameStructure())) {
          pLibraryTreeModel->showModelWidget(pCurrentLibraryTreeItem);
        } else {
          updateDocumentationHistory(pCurrentLibraryTreeItem);
        }
      } else {
        mpEditInfoAction->setDisabled(true);
        mpEditRevisionsAction->setDisabled(true);
        mpEditInfoHeaderAction->setDisabled(true);
        mpSaveAction->setDisabled(true);
        mpCancelAction->setDisabled(true);
        mpDocumentationViewer->setHtml(""); // clear if we don't have any documentation to show
        mpDocumentationViewerFrame->show();
        mpEditorsWidget->hide();
        mEditType = EditType::None;
      }
    }
  }
}

/*!
 * \brief DocumentationWidget::createPixmapForToolButton
 * Creates a new pixmap which contains the QIcon and the QColor in the bottom.
 * \param color
 * \param icon
 * \return
 */
QPixmap DocumentationWidget::createPixmapForToolButton(QColor color, QIcon icon)
{
  QSize size = mpEditorToolBar->iconSize();
  int height = (size.height() * 20) / 100;
  QPixmap upperPixmap = icon.pixmap(size.width(), size.height() - height);
  QPixmap collagePixmap(size);
  collagePixmap.fill(Qt::transparent);
  QPainter painter(&collagePixmap);
  painter.drawPixmap(upperPixmap.rect(), upperPixmap);
  QPixmap bottomPixmap(size.width(), height);
  bottomPixmap.fill(color);
  painter.drawPixmap(QRect(0, upperPixmap.height(), bottomPixmap.width(), bottomPixmap.height()), bottomPixmap);
  return collagePixmap;
}

/*!
 * \brief DocumentationWidget::updatePreviousNextButtons
 * Updates the previous and next button.
 */
void DocumentationWidget::updatePreviousNextButtons()
{
  // update previous button
  if (mDocumentationHistoryPos > 0) {
    mpPreviousAction->setDisabled(false);
  } else {
    mpPreviousAction->setDisabled(true);
  }
  // update next button
  if (mpDocumentationHistoryList->count() == (mDocumentationHistoryPos + 1)) {
    mpNextAction->setDisabled(true);
  } else {
    mpNextAction->setDisabled(false);
  }
}

/*!
 * \brief DocumentationWidget::writeDocumentationFile
 * \param documentation
 */
void DocumentationWidget::writeDocumentationFile(QString documentation)
{
  /* Create a local file with the html we want to view as otherwise JavaScript does not run properly. */
  if (mDocumentationFile.open(QIODevice::WriteOnly)) {
    QTextStream out(&mDocumentationFile);
    out.setEncoding(QStringConverter::Utf8);
    out << documentation;
    mDocumentationFile.close();
  }
}

/*!
 * \brief DocumentationWidget::isLinkSelected
 * Returns true if a link is selected.
 * \return
 */
bool DocumentationWidget::isLinkSelected()
{
  QString javaScript = QString("function isLinkSelected() {"
                               "  if (document.getSelection().anchorNode.parentNode.nodeName == 'A') {"
                               "    return true;"
                               "  } else {"
                               "    return false;"
                               "  }"
                               "}"
                               "isLinkSelected()");
  QVariant result;
  result = runJavaScript(javaScript);
  return result.toString().simplified().toLower() == "true";
}

/*!
 * \brief DocumentationWidget::removeDocumentationHistory
 * Removes the LibraryTreeItem from the documentation history.
 * \param pLibraryTreeItem
 * \return true if removed
 */
bool DocumentationWidget::removeDocumentationHistory(LibraryTreeItem *pLibraryTreeItem)
{
  int index = -1;
  bool removed = false;
  do {
    index = mpDocumentationHistoryList->indexOf(DocumentationHistory(pLibraryTreeItem));
    if (index > -1) {
      mpDocumentationHistoryList->removeOne(DocumentationHistory(pLibraryTreeItem));
      removed = true;
      if (index == mDocumentationHistoryPos) {
        if (!(index == 0 && !mpDocumentationHistoryList->isEmpty())) {
          mDocumentationHistoryPos--;
        }
      } else if (index < mDocumentationHistoryPos) {
        mDocumentationHistoryPos--;
      } else if (index > mDocumentationHistoryPos) {
        // do nothing
      }
    }
  } while (index > -1);

  return removed;
}

/*!
 * \brief DocumentationWidget::updateHTMLSourceEditor
 * Updates the contents of the HTML source editor.
 */
void DocumentationWidget::updateHTMLSourceEditor()
{
  QEventLoop eventLoop;
  QTimer timer;
  connect(&timer, &QTimer::timeout, &eventLoop, &QEventLoop::quit);
  PlainTextEdit *textEdit = mpHTMLSourceEditor->getPlainTextEdit();
  mpHTMLEditor->page()->toHtml([&](const QString &result){
    textEdit->setPlainText(result);
    eventLoop.quit();
  });
  /* Just in case toHtml response doesn't arrive for some reason we don't want to stay in blocked state.
   * So we start a timer which will quit the event loop after 5 secs.
   */
  timer.start(5000);
  eventLoop.exec();
  // Remove contenteditable="true".
  QString contents = textEdit->toPlainText();
  contents.remove(" contenteditable=\"true\"");
  // The editor writes <b> and <i>. The conventions of the Modelica Standard Library ask for <strong> and <em>.
  static const QRegularExpression boldTag("<(/?)b(?=[\\s>])");
  static const QRegularExpression italicTag("<(/?)i(?=[\\s>])");
  contents.replace(boldTag, "<\\1strong");
  contents.replace(italicTag, "<\\1em");
  textEdit->setPlainText(contents);
}

/*!
 * \brief DocumentationWidget::updateActionsHelper
 * Helper function for DocumentationWidget::updateActions
 */
void DocumentationWidget::updateActionsHelper()
{
  bool state = mpStyleComboBox->blockSignals(true);
  QString format = queryCommandValue("formatBlock");
  int currentIndex = mpStyleComboBox->findData(format);
  if (currentIndex > -1) {
    mpStyleComboBox->setCurrentIndex(currentIndex);
  } else {
    mpStyleComboBox->setCurrentIndex(0);
  }
  mpStyleComboBox->blockSignals(state);
  state = mpFontComboBox->blockSignals(true);
  QString fontName = queryCommandValue("fontName");
  // Remove quotes around the font name.
  fontName = StringHandler::removeFirstLastQuotes(fontName);
  currentIndex = mpFontComboBox->findText(fontName, Qt::MatchExactly);
  if (currentIndex > -1) {
    mpFontComboBox->setCurrentIndex(currentIndex);
  }
  mpFontComboBox->blockSignals(state);
  bool ok;
  int fontSize = queryCommandValue("fontSize").toInt(&ok);
  if (ok) {
    state = mpFontSizeSpinBox->blockSignals(true);
    mpFontSizeSpinBox->setValue(fontSize);
    mpFontSizeSpinBox->blockSignals(state);
  }
  mpBoldAction->setChecked(queryCommandState("bold"));
  mpItalicAction->setChecked(queryCommandState("italic"));
  mpUnderlineAction->setChecked(queryCommandState("underline"));
  mpStrikethroughAction->setChecked(queryCommandState("strikeThrough"));
  mpSubscriptAction->setChecked(queryCommandState("subscript"));
  mpSuperscriptAction->setChecked(queryCommandState("superscript"));
  mpAlignLeftToolButton->setChecked(queryCommandState("justifyLeft"));
  mpAlignCenterToolButton->setChecked(queryCommandState("justifyCenter"));
  mpAlignRightToolButton->setChecked(queryCommandState("justifyRight"));
  mpJustifyToolButton->setChecked(queryCommandState("justifyFull"));
  mpBulletListAction->setChecked(queryCommandState("insertUnorderedList"));
  mpNumberedListAction->setChecked(queryCommandState("insertOrderedList"));
  mpLinkAction->setEnabled(!mpHTMLEditor->page()->selectedText().isEmpty());
  mpUnLinkAction->setEnabled(!mpHTMLEditor->page()->selectedText().isEmpty() && isLinkSelected());
}

/*!
 * \brief DocumentationWidget::previousDocumentation
 * Moves to the previous documentation.\n
 * Slot activated when clicked signal of mpPreviousToolButton is raised.
 */
void DocumentationWidget::previousDocumentation()
{
  if (mDocumentationHistoryPos > 0) {
    saveScrollPosition();
    mDocumentationHistoryPos--;
    setExecutingPreviousNextButtons(true);
    LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
    pLibraryTreeModel->showModelWidget(mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem);
    setExecutingPreviousNextButtons(false);
  }
}

/*!
 * \brief DocumentationWidget::nextDocumentation
 * Moves to the next documentation.\n
 * Slot activated when clicked signal of mpNextToolButton is raised.
 */
void DocumentationWidget::nextDocumentation()
{
  if ((mDocumentationHistoryPos + 1) < mpDocumentationHistoryList->count()) {
    saveScrollPosition();
    mDocumentationHistoryPos++;
    setExecutingPreviousNextButtons(true);
    LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
    pLibraryTreeModel->showModelWidget(mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem);
    setExecutingPreviousNextButtons(false);
  }
}

/*!
 * \brief DocumentationWidget::editInfoDocumentation
 * Starts editing the info section of documentation annotation.\n
 * Slot activated when clicked signal of mpEditInfoToolButton is raised.
 */
void DocumentationWidget::editInfoDocumentation()
{
  if (mDocumentationHistoryPos >= 0) {
    LibraryTreeItem *pLibraryTreeItem = mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem;
    if (pLibraryTreeItem) {
      // get the info documentation
      QList<QString> info = MainWindow::instance()->getOMCProxy()->getDocumentationAnnotationInClass(pLibraryTreeItem);
      writeDocumentationFile(info.at(0));
      mpHTMLEditor->setUrl(QUrl::fromLocalFile(mDocumentationFile.fileName()));
      // put the info documentation in the source editor
      mpHTMLSourceEditor->getPlainTextEdit()->setPlainText(info.at(0));
      mpTabBar->setTabText(0, tr("Info Editor"));
      mpTabBar->setTabText(1, tr("Info Source"));
      mEditType = EditType::Info;
      // update the buttons
      mpPreviousAction->setDisabled(true);
      mpNextAction->setDisabled(true);
      mpEditInfoAction->setDisabled(true);
      mpEditRevisionsAction->setDisabled(true);
      mpEditInfoHeaderAction->setDisabled(true);
      mpSaveAction->setDisabled(false);
      mpCancelAction->setDisabled(false);
      mpDocumentationViewerFrame->hide();
      mpEditorsWidget->show();
      mpTabBar->setCurrentIndex(0);
      mpHTMLEditor->setFocusInternal();
    }
  }
}

/*!
 * \brief DocumentationWidget::editRevisionsDocumentation
 * Starts editing the revisions section of the documentation annotation.\n
 * Slot activated when clicked signal of mpEditRevisionsToolButton is raised.
 */
void DocumentationWidget::editRevisionsDocumentation()
{
  if (mDocumentationHistoryPos >= 0) {
    LibraryTreeItem *pLibraryTreeItem = mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem;
    if (pLibraryTreeItem) {
      // get the revision documentation
      QList<QString> revisions = MainWindow::instance()->getOMCProxy()->getDocumentationAnnotationInClass(pLibraryTreeItem);
      writeDocumentationFile(revisions.at(1));
      mpHTMLEditor->setUrl(QUrl::fromLocalFile(mDocumentationFile.fileName()));
      // put the info documentation in the source editor
      mpHTMLSourceEditor->getPlainTextEdit()->setPlainText(revisions.at(1));
      mpTabBar->setTabText(0, tr("Revisions Editor"));
      mpTabBar->setTabText(1, tr("Revisions Source"));
      mEditType = EditType::Revisions;
      // update the buttons
      mpPreviousAction->setDisabled(true);
      mpNextAction->setDisabled(true);
      mpEditInfoAction->setDisabled(true);
      mpEditRevisionsAction->setDisabled(true);
      mpEditInfoHeaderAction->setDisabled(true);
      mpSaveAction->setDisabled(false);
      mpCancelAction->setDisabled(false);
      mpDocumentationViewerFrame->hide();
      mpEditorsWidget->show();
      mpTabBar->setCurrentIndex(0);
      mpHTMLEditor->setFocusInternal();
    }
  }
}

/*!
 * \brief DocumentationWidget::editInfoHeaderDocumentation
 * Starts editing the __OpenModelica_infoHeader section of the documentation annotation.\n
 * Slot activated when clicked signal of mpEditInfoHeaderToolButton is raised.
 */
void DocumentationWidget::editInfoHeaderDocumentation()
{
  if (mDocumentationHistoryPos >= 0) {
    LibraryTreeItem *pLibraryTreeItem = mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem;
    if (pLibraryTreeItem) {
      // get the __OpenModelica_infoHeader documentation annotation
      QList<QString> infoHeader = MainWindow::instance()->getOMCProxy()->getDocumentationAnnotationInClass(pLibraryTreeItem);
      writeDocumentationFile(infoHeader.at(2));
      mpHTMLEditor->setUrl(QUrl::fromLocalFile(mDocumentationFile.fileName()));
      // put the info documentation in the source editor
      mpHTMLSourceEditor->getPlainTextEdit()->setPlainText(infoHeader.at(2));
      mpTabBar->setTabText(0, tr("__OpenModelica_infoHeader Editor"));
      mpTabBar->setTabText(1, tr("__OpenModelica_infoHeader Source"));
      mEditType = EditType::InfoHeader;
      // update the buttons
      mpPreviousAction->setDisabled(true);
      mpNextAction->setDisabled(true);
      mpEditInfoAction->setDisabled(true);
      mpEditRevisionsAction->setDisabled(true);
      mpEditInfoHeaderAction->setDisabled(true);
      mpSaveAction->setDisabled(false);
      mpCancelAction->setDisabled(false);
      mpDocumentationViewerFrame->hide();
      mpEditorsWidget->show();
      mpTabBar->setCurrentIndex(0);
      mpHTMLEditor->setFocusInternal();
    }
  }
}

/*!
 * \brief DocumentationWidget::saveDocumentation
 * Saves the documentaiton annotation. If pLibraryTreeItem is 0 then the documentation of the editing class is shown after save.\n
 * Otherwise the documentation of pLibraryTreeItem is shown.
 * Slot activated when clicked signal of mpSaveToolButton is raised.
 * \param pNextLibraryTreeItem
 */
void DocumentationWidget::saveDocumentation(LibraryTreeItem *pNextLibraryTreeItem)
{
  // fail safe check
  if (mDocumentationHistoryPos < 0) {
    return;
  }

  LibraryTreeItem *pLibraryTreeItem = mpDocumentationHistoryList->at(mDocumentationHistoryPos).mpLibraryTreeItem;
  if (!pLibraryTreeItem) {
    return;
  }

  // if we are on html editor tab then update the source before saving the documentation
  if (mpTabBar->currentIndex() == 0) {
    updateHTMLSourceEditor();
  }

  ModelWidget *pModelWidget = pLibraryTreeItem->getModelWidget();
  if (!pModelWidget || !pModelWidget->getModelInstance()) {
    QMessageBox::warning(this, QString("%1 - %2").arg(Helper::applicationName, tr("Warning")),
                         tr("The model instance for %1 is not available; the documentation changes were not saved.")
                         .arg(pLibraryTreeItem->getNameStructure()), QMessageBox::Ok);
    return;
  }
  ModelInstance::Model *pModelInstance = pModelWidget->getModelInstance();
  const ModelInstance::DocumentationAnnotation *pDocumentationAnnotation = pModelInstance->getAnnotation()->getDocumentationAnnotation();
  if (pDocumentationAnnotation && pDocumentationAnnotation->hasInvalidFigures()) {
    QMessageBox::critical(this, QString("%1 - %2").arg(Helper::applicationName, Helper::error),
                          tr("The Documentation annotation of %1 has a figure with errors; the documentation changes were not saved. "
                             "Correct or remove that figure first.").arg(pLibraryTreeItem->getNameStructure()), QMessageBox::Ok);
    return;
  }

  const QString currentText = mpHTMLSourceEditor->getPlainTextEdit()->toPlainText();
  const ModelInstance::DocumentationAnnotation emptyDocumentation;
  const ModelInstance::DocumentationAnnotation &documentation = pDocumentationAnnotation
                                                                ? *pDocumentationAnnotation : emptyDocumentation;
  const QString oldAnnotation = QString("annotate=%1").arg(documentation.toString());
  const QString newAnnotation = QString("annotate=%1").arg(documentation.toString(
                                                             mEditType == EditType::Info ? currentText : documentation.getInfo(),
                                                             mEditType == EditType::Revisions ? currentText : documentation.getRevisions(),
                                                             mEditType == EditType::InfoHeader ? currentText : documentation.getInfoHeader()));
  // Put the change on the undo stack.
  pModelWidget->getUndoStack()->push(new UpdateClassAnnotationCommand(pLibraryTreeItem, oldAnnotation, newAnnotation));
  // Keep the loaded model-instance annotation in sync with the undoable OMC update.
  pModelInstance->getOrCreateAnnotation()->getOrCreateDocumentationAnnotation()->setDocumentation(
        mEditType == EditType::Info ? currentText : documentation.getInfo(),
        mEditType == EditType::Revisions ? currentText : documentation.getRevisions(),
        mEditType == EditType::InfoHeader ? currentText : documentation.getInfoHeader());
  pModelWidget->updateModelText();
  // ticket:5190 - Save the class when documentation save button is hit
  MainWindow::instance()->getLibraryWidget()->saveLibraryTreeItem(pLibraryTreeItem);
  mEditType = EditType::None;
  showDocumentation(pNextLibraryTreeItem ? pNextLibraryTreeItem : pLibraryTreeItem);
}

/*!
 * \brief DocumentationWidget::cancelDocumentation
 * Cancels the editing of documentation annotation.
 * Slot activated when clicked signal of mpCancelToolButton is raised.
 */
void DocumentationWidget::cancelDocumentation()
{
  updatePreviousNextButtons();
  mpEditInfoAction->setDisabled(false);
  mpEditRevisionsAction->setDisabled(false);
  mpEditInfoHeaderAction->setDisabled(false);
  mpSaveAction->setDisabled(true);
  mpCancelAction->setDisabled(true);
  mpDocumentationViewerFrame->show();
  mpEditorsWidget->hide();
  mEditType = EditType::None;
}

/*!
 * \brief DocumentationWidget::toggleEditor
 * Slot activated when mpTabBar currentIndexChanged SIGNAL is raised.\n
 * Switches between editor and source.
 * \param tabIndex
 */
void DocumentationWidget::toggleEditor(int tabIndex)
{
  switch (tabIndex) {
    case 1:
      updateHTMLSourceEditor();
      mpHTMLEditorWidget->hide();
      mpHTMLSourceEditor->show();
      mpHTMLSourceEditor->getPlainTextEdit()->setFocus(Qt::ActiveWindowFocusReason);
      break;
    case 0:
    default:
      if (mpHTMLSourceEditor->getPlainTextEdit()->document()->isModified()) {
        writeDocumentationFile(mpHTMLSourceEditor->getPlainTextEdit()->toPlainText());
        mpHTMLEditor->setUrl(QUrl::fromLocalFile(mDocumentationFile.fileName()));
        updateActions();
      }
      mpHTMLSourceEditor->hide();
      mpHTMLEditorWidget->show();
      mpHTMLEditor->setFocusInternal();
      break;
  }
}

/*!
 * \brief DocumentationWidget::updateActions
 * Slot activated when QWebView::page() selecionChanged SIGNAL is raised.\n
 * Updates the actions according to the cursor position.
 */
void DocumentationWidget::updateActions()
{
  if (!mpHTMLEditor->page()->hasSelection()) {
    mpStyleComboBox->setEnabled(false);
    mpFontComboBox->setEnabled(false);
    mpFontSizeSpinBox->setEnabled(false);
    mpBoldAction->setEnabled(false);
    mpBoldAction->setChecked(false);
    mpItalicAction->setEnabled(false);
    mpItalicAction->setChecked(false);
    mpUnderlineAction->setEnabled(false);
    mpUnderlineAction->setChecked(false);
    mpStrikethroughAction->setEnabled(false);
    mpStrikethroughAction->setChecked(false);
    mpSubscriptAction->setEnabled(false);
    mpSubscriptAction->setChecked(false);
    mpSuperscriptAction->setEnabled(false);
    mpSuperscriptAction->setChecked(false);
    mpTextColorToolButton->setEnabled(false);
    mpBackgroundColorToolButton->setEnabled(false);
    mpAlignLeftToolButton->setEnabled(false);
    mpAlignLeftToolButton->setChecked(false);
    mpAlignCenterToolButton->setEnabled(false);
    mpAlignCenterToolButton->setChecked(false);
    mpAlignRightToolButton->setEnabled(false);
    mpAlignRightToolButton->setChecked(false);
    mpJustifyToolButton->setEnabled(false);
    mpJustifyToolButton->setChecked(false);
    mpDecreaseIndentAction->setEnabled(false);
    mpIncreaseIndentAction->setEnabled(false);
    mpBulletListAction->setEnabled(false);
    mpBulletListAction->setChecked(false);
    mpNumberedListAction->setEnabled(false);
    mpNumberedListAction->setChecked(false);
    mpLinkAction->setEnabled(false);
    mpLinkAction->setChecked(false);
    mpUnLinkAction->setEnabled(false);
    mpUnLinkAction->setChecked(false);
  } else {
    mpStyleComboBox->setEnabled(true);
    mpFontComboBox->setEnabled(true);
    mpFontSizeSpinBox->setEnabled(true);
    mpBoldAction->setEnabled(true);
    mpItalicAction->setEnabled(true);
    mpUnderlineAction->setEnabled(true);
    mpStrikethroughAction->setEnabled(true);
    mpSubscriptAction->setEnabled(true);
    mpSuperscriptAction->setEnabled(true);
    mpTextColorToolButton->setEnabled(true);
    mpBackgroundColorToolButton->setEnabled(true);
    mpAlignLeftToolButton->setEnabled(true);
    mpAlignCenterToolButton->setEnabled(true);
    mpAlignRightToolButton->setEnabled(true);
    mpJustifyToolButton->setEnabled(true);
    mpDecreaseIndentAction->setEnabled(true);
    mpIncreaseIndentAction->setEnabled(true);
    mpBulletListAction->setEnabled(true);
    mpNumberedListAction->setEnabled(true);
    mpLinkAction->setEnabled(true);
    mpUnLinkAction->setEnabled(true);
    updateActionsHelper();
  }
}

/*!
 * \brief DocumentationWidget::formatBlock
 * SLOT activated when style combobox is changed.
 * \param index
 */
void DocumentationWidget::formatBlock(int index)
{
  QString format = mpStyleComboBox->itemData(index).toString();
  execCommand("formatBlock", format);
}

/*!
 * \brief DocumentationWidget::fontName
 * Sets the text font name.
 * \param font
 */
void DocumentationWidget::fontName(QFont font)
{
//  execCommand("styleWithCSS", "true");
  execCommand("fontName", font.family());
//  execCommand("styleWithCSS", "false");
}

/*!
 * \brief DocumentationWidget::fontSize
 * Sets the text font size.
 * \param size
 */
void DocumentationWidget::fontSize(int size)
{
//  execCommand("styleWithCSS", "true");
  execCommand("fontSize", QString::number(size));
//  execCommand("styleWithCSS", "false");
}

/*!
 * \brief DocumentationWidget::subscript
 * Subscript the text by executing command subscript.
 */
void DocumentationWidget::subscript()
{
  execCommand("subscript");
}

/*!
 * \brief DocumentationWidget::superscript
 * Superscript the text by executing command superscript.
 */
void DocumentationWidget::superscript()
{
  execCommand("superscript");
}

/*!
 * \brief DocumentationWidget::applyTextColor
 * SLOT activated when text color button is clicked.\n
 * \sa DocumentationWidget::applyTextColor(QColor color)
 */
void DocumentationWidget::applyTextColor()
{
  applyTextColor(mTextColor);
}

/*!
 * \brief DocumentationWidget::applyTextColor
 * SLOT activated when user selects a text color.\n
 * Applies the text color by executing command foreColor.
 * \param color
 */
void DocumentationWidget::applyTextColor(QColor color)
{
  mTextColor = color;
  mpTextColorToolButton->setIcon(createPixmapForToolButton(mTextColor, QIcon(":/Resources/icons/text-color-icon.svg")));
  execCommand("foreColor", color.name());
}

/*!
 * \brief DocumentationWidget::applyBackgroundColor
 * SLOT activated when background color button is clicked.\n
 * \sa DocumentationWidget::applyBackgroundColor(QColor color)
 */
void DocumentationWidget::applyBackgroundColor()
{
  applyBackgroundColor(mBackgroundColor);
}

/*!
 * \brief DocumentationWidget::applyBackgroundColor
 * SLOT activated when user selects a baclground color.\n
 * Applies the text color by executing command hiliteColor.
 * \param color
 */
void DocumentationWidget::applyBackgroundColor(QColor color)
{
  mBackgroundColor = color;
  mpBackgroundColorToolButton->setIcon(createPixmapForToolButton(mBackgroundColor, QIcon(":/Resources/icons/background-color-icon.svg")));
  execCommand("hiliteColor", color.name());
}

/*!
 * \brief DocumentationWidget::alignLeft
 * Aligns the text left by executing command justifyLeft.
 */
void DocumentationWidget::alignLeft()
{
  execCommand("justifyLeft");
}

/*!
 * \brief DocumentationWidget::alignCenter
 * Aligns the text center by executing command justifyCenter.
 */
void DocumentationWidget::alignCenter()
{
  execCommand("justifyCenter");
}

/*!
 * \brief DocumentationWidget::alignRight
 * Aligns the text right by executing command justifyRight.
 */
void DocumentationWidget::alignRight()
{
  execCommand("justifyRight");
}

/*!
 * \brief DocumentationWidget::justify
 * Justifies the text by executing command justifyFull.
 */
void DocumentationWidget::justify()
{
  execCommand("justifyFull");
}

/*!
 * \brief DocumentationWidget::bulletList
 * Inserts the unordered list.
 */
void DocumentationWidget::bulletList()
{
  execCommand("insertUnorderedList");
}

/*!
 * \brief DocumentationWidget::numberedList
 * Inserts the ordered list.
 */
void DocumentationWidget::numberedList()
{
  execCommand("insertOrderedList");
}

/*!
 * \brief DocumentationWidget::createLink
 * Creates a link.
 */
void DocumentationWidget::createLink()
{
  QString javaScript = QString("function getLinkHref() {"
                               "  if (document.getSelection().anchorNode.parentNode.nodeName == 'A') {"
                               "    if (document.getSelection().anchorNode.parentNode.hasAttribute('href')) {"
                               "      return document.getSelection().anchorNode.parentNode.getAttribute('href');"
                               "    }"
                               "  }"
                               "  return '';"
                               "}"
                               "getLinkHref()");
  QString href;
  href = runJavaScript(javaScript).toString();
  href = QInputDialog::getText(this, tr("Create Link"), tr("URL:"), QLineEdit::Normal, href);
  execCommand("createLink", href);
}

/*!
 * \brief DocumentationWidget::removeLink
 * Removes the link.
 */
void DocumentationWidget::removeLink()
{
  execCommand("unlink");
}

DocumentationPage::DocumentationPage(QObject *parent)
  : QWebEnginePage(parent)
{

}

/*!
 * \brief DocumentationPage::acceptNavigationRequest
 * Reimplementation of acceptNavigationRequest.
 * Because you can not delegate all links in QtWebEngine we must override
 * here and generate our own link requests

 * BUT a loadStarted signal is emitted by this page **before** this is called
 * Even **before** it knows how we want to handle it!
 * Once we "return false" from this a loadFinished with okay **false** is generated.

 * These false loadStart and LoadFinished greatly confuse our model

 * Therefore do NOT emit a signal from this method as it can create huge delays in when
 * loadFinished(okay) returns (with okay as false)
 */
bool DocumentationPage::acceptNavigationRequest(const QUrl &url, NavigationType type, bool isMainFrame)
{
  if ((type == QWebEnginePage::NavigationTypeLinkClicked) || (type == QWebEnginePage::NavigationTypeOther)) {
    // qDebug() << "acceptNavigationRequest " << url.toString() << " , " << type << " , " << isMainFrame;
    if (isMainFrame) {
        mUrl = url;
        QTimer::singleShot(20, this, &DocumentationPage::emitLinkClicked);
        return false;
    }
    // allow secondary frames such as iframes to be loaded automatically
    return true;
  }
  if (type == QWebEnginePage::NavigationTypeTyped) {
    // qDebug() << "acceptNavigationRequest from scheme handler load" << url.toString();
    return true;
  }
  if (type == QWebEnginePage::NavigationTypeRedirect) {
    // qDebug() << "acceptNavigationRequest from scheme handler redirect" << url.toString();
    return true;
  }
  qDebug() << " Unhandled acceptNavigationRequest with type: " << type;
  return true;
}

void DocumentationPage::emitLinkClicked()
{
  emit linkClicked(mUrl);
}

/*!
 * \class DocumentationViewer
 * \brief A webview for displaying the html documentation.
 */
/*!
 * \brief DocumentationViewer::DocumentationViewer
 * \param pDocumentationWidget
 * \param isContentEditable
 */
DocumentationViewer::DocumentationViewer(DocumentationWidget *pDocumentationWidget, bool isContentEditable)
  : QWebEngineView(pDocumentationWidget)
  , mIsContentEditable(isContentEditable)
{
  mpDocumentationWidget = pDocumentationWidget;
  setContextMenuPolicy(Qt::CustomContextMenu);
  connect(this, &DocumentationViewer::customContextMenuRequested, this, &DocumentationViewer::showContextMenu);
  resetZoom();
  // set DocumentationViewer settings
  // create a new QWebEnginePage so we can handle link clicks
  mpDocumentationPage = new DocumentationPage(this);
  setPage(mpDocumentationPage);
  settings()->setFontFamily(QWebEngineSettings::StandardFont, Helper::systemFontInfo.family());
  settings()->setAttribute(QWebEngineSettings::LocalStorageEnabled, true);
#if !defined(__EMSCRIPTEN__) && !defined(OM_OMEDIT_NO_WEBENGINE)
  // Documentation is loaded from a local file and may reference remote scripts such as MathJax. See issue #17291.
  if (!mIsContentEditable) {
    settings()->setAttribute(QWebEngineSettings::LocalContentCanAccessRemoteUrls, true);
    // Qt 6.12 turns off LocalContentCanAccessFileUrls when LocalContentCanAccessRemoteUrls is set.
    settings()->setAttribute(QWebEngineSettings::LocalContentCanAccessFileUrls, true);
  }
#endif
  settings()->setDefaultTextEncoding(Helper::utf8.toUtf8().constData());
#if QT_VERSION >= QT_VERSION_CHECK(6, 7, 0) && !defined(__EMSCRIPTEN__) && !defined(OM_OMEDIT_NO_WEBENGINE)
  /* The application palette and stylesheet do not reach the web content. Let
   * Chromium render the documentation dark; the document itself is untouched.
   * The editor keeps the light canvas, so the colors its tools write are the
   * colors the user sees.
   */
  if (!mIsContentEditable && Style::isDarkMode()) {
    settings()->setAttribute(QWebEngineSettings::ForceDarkMode, true);
    page()->setBackgroundColor(Style::documentationPageBackgroundColor());
    /* Chromium darkens a white page to almost black. Give the page the colors
     * of the dark palette; Chromium leaves colors that are already dark alone.
     * The rule goes first so the colors of the document win over it.
     */
    QWebEngineScript script;
    script.setName("omeditDarkMode");
    script.setInjectionPoint(QWebEngineScript::DocumentCreation);
    script.setWorldId(QWebEngineScript::ApplicationWorld);
    script.setSourceCode(QString("(function() {"
                                 "  function addStyle() {"
                                 "    var style = document.createElement('style');"
                                 "    style.textContent = ':root { background-color: %1; color: %2; }';"
                                 "    var parent = document.head || document.documentElement;"
                                 "    parent.insertBefore(style, parent.firstChild);"
                                 "  }"
                                 "  if (document.documentElement) {"
                                 "    addStyle();"
                                 "  } else {"
                                 "    document.addEventListener('DOMContentLoaded', addStyle);"
                                 "  }"
                                 "})();")
                         .arg(Style::documentationPageBackgroundColor().name(), Style::documentationPageTextColor().name()));
    page()->scripts().insert(script);
  }
#endif // #if QT_VERSION >= QT_VERSION_CHECK(6, 7, 0) && !defined(__EMSCRIPTEN__) && !defined(OM_OMEDIT_NO_WEBENGINE)
  // set DocumentationViewer web page policy
  // Set the contenteditable="true" in pageLoaded()
  /* Qt WebEngine doesn't support DelegateAllLinks, linkClicked
   * We created an object of QWebEnginePage which overrides acceptNavigationRequest to handle link clicks
   */
  connect(mpDocumentationPage, &DocumentationPage::linkClicked, this, &DocumentationViewer::processLinkClick);
  connect(page(), &QWebEnginePage::linkHovered, this, QOverload<QString>::of(&DocumentationViewer::processLinkHover));
#if QT_VERSION >= QT_VERSION_CHECK(6, 2, 0)
  connect(page(), &QWebEnginePage::newWindowRequested, this, &DocumentationViewer::newWindowRequested);
#endif
  createActions();
  connect(this, &DocumentationViewer::loadFinished, this, &DocumentationViewer::pageLoaded);
}

/*!
 * \brief DocumentationViewer::setFocusInternal
 * Sets the focus on QWebView.\n
 * QWebView need an initial mouse click to show the cursor.
 */
void DocumentationViewer::setFocusInternal()
{
  setFocus(Qt::ActiveWindowFocusReason);
  QPoint center = QPoint(0, 0);
  QMouseEvent *pMouseEvent1 = new QMouseEvent(QEvent::MouseButtonPress, center, center, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
  QMouseEvent *pMouseEvent2 = new QMouseEvent(QEvent::MouseButtonRelease, center, center, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
  QApplication::postEvent(this, pMouseEvent1);
  QApplication::postEvent(this, pMouseEvent2);
}

/*!
 * \brief DocumentationViewer::createActions
 */
void DocumentationViewer::createActions()
{
#if defined(__EMSCRIPTEN__) || defined(OM_OMEDIT_NO_WEBENGINE)
  // QWebEnginePage shim has no page actions (action() returns nullptr).
#else
  page()->action(QWebEnginePage::SelectAll)->setShortcut(QKeySequence("Ctrl+a"));
  page()->action(QWebEnginePage::Copy)->setShortcut(QKeySequence("Ctrl+c"));
#endif
}

/*!
 * \brief DocumentationViewer::resetZoom
 * Resets the zoom.
 */
void DocumentationViewer::resetZoom()
{
  setZoomFactor(1.0);
}

/*!
 * \brief DocumentationViewer::processLinkClick
 * \param url
 * Slot activated when linkClicked signal of webview is raised.
 * Handles the link processing. Sends all the http starting links to the QDesktopServices and process all Modelica starting links.
 */
void DocumentationViewer::processLinkClick(QUrl url)
{
  if (mIsContentEditable) {
    return;
  }
  // Send all http requests to desktop services for now.
  // if url contains http or mailto: send it to desktop services
  if ((url.toString().startsWith("http")) || (url.toString().startsWith("mailto:"))) {
    QDesktopServices::openUrl(url);
  } else if (url.scheme().compare("modelica") == 0) { // if the user has clicked on some Modelica Links like modelica://
    // remove modelica:/// from Qurl
    QString resourceLink = url.toString().mid(12);
    /* if the link is a resource e.g .html, .txt or .pdf */
    if (resourceLink.endsWith(".html") || resourceLink.endsWith(".txt") || resourceLink.endsWith(".pdf")) {
      QString resourceAbsoluteFileName = MainWindow::instance()->getOMCProxy()->uriToFilename("modelica://" + resourceLink);
      QDesktopServices::openUrl("file:///" + resourceAbsoluteFileName);
    } else {
      LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(resourceLink);
      // send the new className to DocumentationWidget
      if (pLibraryTreeItem) {
        MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
      }
    }
  } else { // if it is normal http request then check if its not redirected to https
    // TODO: QNetworkAccessManager
  }
}

/*!
 * \brief DocumentationViewer::requestFinished
 * Slot activated when QNetworkReply finished signal is raised.\n
 * Handles the link redirected to https.
 */
void DocumentationViewer::requestFinished()
{
  QNetworkReply *reply = qobject_cast<QNetworkReply*>(const_cast<QObject*>(sender()));
  QUrl possibleRedirectedUrl = reply->attribute(QNetworkRequest::RedirectionTargetAttribute).toUrl();
  //if the url contains https
  if (possibleRedirectedUrl.toString().contains("https")) {
    QDesktopServices::openUrl(possibleRedirectedUrl);
  } else {
    load(reply->url());
  }
  reply->deleteLater();
}

/*!
 * \brief DocumentationViewer::processLinkHover
 * Slot activated when linkHovered signal of web view is raised.\n
 * Writes the url to the status bar.
 * \param link
 * \param title
 * \param textContent
 */
void DocumentationViewer::processLinkHover(QString link)
{
  if (link.isEmpty()) {
    MainWindow::instance()->getStatusBar()->clearMessage();
  } else {
    MainWindow::instance()->getStatusBar()->showMessage(link);
  }
}

void DocumentationViewer::processLinkHover(QString link, QString title, QString textContent)
{
  Q_UNUSED(title);
  Q_UNUSED(textContent);
  processLinkHover(link);
}


/*!
 * \brief DocumentationViewer::showContextMenu
 * Shows a context menu when user right click on the Messages tree.\n
 * Slot activated when DocumentationViewer::customContextMenuRequested() signal is raised.
 * \param point
 */
void DocumentationViewer::showContextMenu(QPoint point)
{
  QMenu menu(this);
  // add QWebPage default actions
#if defined(__EMSCRIPTEN__) || defined(OM_OMEDIT_NO_WEBENGINE)
  // QWebEnginePage shim has no page actions.
#else
  menu.addAction(page()->action(QWebEnginePage::SelectAll));
  menu.addAction(page()->action(QWebEnginePage::Copy));
#endif
  menu.exec(mapToGlobal(point));
}

/*!
 * \brief DocumentationViewer::pageLoaded
 * Scrolls the page after its finished loading.
 * \param ok
 */
void DocumentationViewer::pageLoaded(bool ok)
{
  if (!mIsContentEditable) {
    // The load is not ok if it was replaced by a newer one.
    if (ok) {
      const QPointF scrollPosition = mpDocumentationWidget->getScrollPosition();
      page()->runJavaScript(QString("window.scrollTo(%1, %2);").arg(scrollPosition.x()).arg(scrollPosition.y()));
      mpDocumentationWidget->setPageLoaded(true);
    }
  } else {
    page()->runJavaScript("document.documentElement.contentEditable = true");
  }
}

#if QT_VERSION >= QT_VERSION_CHECK(6, 2, 0)
/*!
 * \brief DocumentationViewer::newWindowRequested
 * Slot activated when the newWindowRequested signal is raised.\n
 * target="_blank" links and window.open() requests arrive here with the requested URL.
 * Route the URL through processLinkClick and do not create a new window (do not call
 * openIn()), so the current documentation remains untouched.
 * See #16234
 * \param request
 */
void DocumentationViewer::newWindowRequested(QWebEngineNewWindowRequest &request)
{
  processLinkClick(request.requestedUrl());
}
#endif

/*!
 * \brief DocumentationViewer::keyPressEvent
 * Reimplementation of keypressevent.
 * Defines what to do for backspace and shift+backspace buttons.
 * \param event
 */
void DocumentationViewer::keyPressEvent(QKeyEvent *event)
{
  bool shiftModifier = event->modifiers().testFlag(Qt::ShiftModifier);
  bool controlModifier = event->modifiers().testFlag(Qt::ControlModifier);
  // if editable QWebView
  if (mIsContentEditable) {
    if (!shiftModifier && (event->key() == Qt::Key_Enter || event->key() == Qt::Key_Return)) {
//      mpDocumentationWidget->execCommand("insertHTML", "<p><br></p>");
      QWebEngineView::keyPressEvent(event);
    } else {
      QWebEngineView::keyPressEvent(event);
    }
  } else { // if non-editable QWebView
    if (shiftModifier && !controlModifier && event->key() == Qt::Key_Backspace) {
      if (mpDocumentationWidget->getNextAction()->isEnabled()) {
        mpDocumentationWidget->nextDocumentation();
      }
    } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Backspace) {
      if (mpDocumentationWidget->getPreviousAction()->isEnabled()) {
        mpDocumentationWidget->previousDocumentation();
      }
    } else if (controlModifier && event->key() == Qt::Key_A) {
      page()->triggerAction(QWebEnginePage::SelectAll);
    } else {
      QWebEngineView::keyPressEvent(event);
    }
  }
}

/*!
 * \brief DocumentationViewer::wheelEvent
 * Reimplementation of wheelevent.
 * Defines what to do for control+scrolling the wheel
 * \param event
 */
void DocumentationViewer::wheelEvent(QWheelEvent *event)
{
  if (event->angleDelta().y() != 0 && event->modifiers().testFlag(Qt::ControlModifier)) {
    qreal zf = zoomFactor();
    /* ticket:4349 Take smaller steps for zooming.
     * Also set the minimum zoom to readable size.
     */
  if (event->angleDelta().y() > 0) {
      zf += 0.1;
      zf = zf > 5 ? 5 : zf;
    } else {
      zf -= 0.1;
      zf = zf < 0.5 ? 0.5 : zf;
    }
    setZoomFactor(zf);
  } else {
    QWebEngineView::wheelEvent(event);
  }
}

/*!
 * \brief DocumentationViewer::mouseDoubleClickEvent
 * Reimplementation of mousedoubleclickevent.
 * Defines what to do for control+doubleclick
 * \param event
 */
void DocumentationViewer::mouseDoubleClickEvent(QMouseEvent *event)
{
  if (event->modifiers().testFlag(Qt::ControlModifier)) {
    resetZoom();
  } else {
    QWebEngineView::mouseDoubleClickEvent(event);
  }
}
