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

#include "MCP/MCPServer.h"
#include "OMEditApplication.h"
#include "Util/Utilities.h"
#include "Util/Style.h"
#include "Util/Helper.h"
#include "MainWindow.h"
#include "Modeling/LibraryTreeWidget.h"
#include "Options/OptionsDialog.h"
#include "PlotTranslator.h"

#include <locale.h>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QDialogButtonBox>
#include <QMessageBox>
#include <QTextCodec>
#include <QTimer>

#if defined(__EMSCRIPTEN__)
#include <emscripten.h>
#endif
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
#include <QStyleHints>
#endif // #if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)

#define QT_LIBRRY_INFO_PATH_OR_LOCATION QLibraryInfo::path
#define QT_LIBRRY_INFO_QMLIP QLibraryInfo::QmlImportsPath

void dumpQtPaths()
{
  fprintf(stdout, "Qt location/paths:\n");
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::PrefixPath) = \n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::PrefixPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::DocumentationPath) = \n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::DocumentationPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::HeadersPath) = \n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::HeadersPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::LibrariesPath) = \n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::LibrariesPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::LibraryExecutablesPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::LibraryExecutablesPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::BinariesPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::BinariesPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::PluginsPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::PluginsPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::QmlImportsPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QT_LIBRRY_INFO_QMLIP)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::ArchDataPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::ArchDataPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::DataPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::DataPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::TranslationsPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::TranslationsPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::ExamplesPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::ExamplesPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::TestsPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::TestsPath)));
  fprintf(stdout, "QLibraryInfo::location|path(QLibraryInfo::SettingsPath) =\n\t%s\n",
    qPrintable(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::SettingsPath)));
  fflush(NULL);
}

namespace {
  QString absolutePath(const QString &fileName)
  {
    QFileInfo fileInfo(fileName);
    QString absoluteFileName = fileName;
    if (fileInfo.isRelative()) {
      absoluteFileName = QString("%1/%2").arg(QDir::currentPath()).arg(fileName);
    }
    return absoluteFileName.replace("\\", "/");
  }

  bool styleSheetArgumentValue(const QString &argument, QString *pFileName)
  {
    const QString optionPrefix = "--StyleSheet=";
    if (argument.startsWith(optionPrefix)) {
      *pFileName = argument.mid(optionPrefix.length());
      return true;
    }
    return false;
  }

  bool darkModeArgumentValue(const QString &argument, bool *pEnabled)
  {
    const QString optionPrefix = "--DarkMode=";
    if (argument.startsWith(optionPrefix)) {
      *pEnabled = argument.mid(optionPrefix.length()) == "true";
      return true;
    }
    return false;
  }

  bool readStyleSheetFile(const QString &fileName, QString *pStyleSheet, QString *pErrorString)
  {
    QFile styleSheetFile(fileName);
    if (!styleSheetFile.open(QIODevice::ReadOnly | QIODevice::Text)) {
      *pErrorString = QString("Failed to load stylesheet file %1: %2").arg(fileName, styleSheetFile.errorString());
      return false;
    }
    *pStyleSheet = QString::fromUtf8(styleSheetFile.readAll());
    pErrorString->clear();
    return true;
  }

  void appendStyleSheet(QString *pStyleSheet, const QString &styleSheet)
  {
    if (!pStyleSheet->isEmpty()) {
      pStyleSheet->append("\n");
    }
    pStyleSheet->append(styleSheet);
  }
}

/*!
 * \class OMEditApplication
 * \brief It is a subclass for QApplication so that we can handle QFileOpenEvent sent by OSX at startup.
 */
/*!
 * \brief OMEditApplication::OMEditApplication
 * \param argc
 * \param argv
 * \param threadData
 */
OMEditApplication::OMEditApplication(int &argc, char **argv, threadData_t* threadData, bool testsuiteRunning)
  : QApplication(argc, argv)
{
  setStyle("Fusion");
#if defined(__EMSCRIPTEN__)
  // Build stamp in the console (stale-artifact diagnosis).
  EM_ASM({ console.log("[OMEdit-wasm] build " + UTF8ToString($0) + " " + UTF8ToString($1)); }, __DATE__, __TIME__);
#endif
  const char *installationDirectoryPath = SettingsImpl__getInstallationDirectoryPath();
  if (!installationDirectoryPath) {
    QMessageBox::critical(0, QString("%1 - %2").arg(Helper::applicationName, Helper::error), GUIMessages::getMessage(GUIMessages::INSTALLATIONDIRECTORY_NOT_FOUND), QMessageBox::Ok);
    quit();
    exit(1);
  }
#ifdef Q_OS_WIN
  // currently the sandbox does not work with qt6-webengine
  qputenv("QTWEBENGINE_CHROMIUM_FLAGS", qgetenv("QTWEBENGINE_CHROMIUM_FLAGS") + " --no-sandbox");
  // make QtWebEngineProcess find the Qt dlls!
  // Qt6Core.dll lives in <install>/bin, so Qt computes its prefix as <install>/ and
  // looks for QtWebEngine resources/locales under <install>/...
  // We install those under <install>/bin/... instead, so override the
  // search paths here before any QtWebEngine subprocess is launched.
  // Chromium rejects a ".." segment in the resource path.
  qputenv("QTWEBENGINE_RESOURCES_PATH", QDir::cleanPath(QString::fromLocal8Bit(installationDirectoryPath) + "/bin/resources").toLocal8Bit());
  QString localesPath = QDir::cleanPath(QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::TranslationsPath) + "/qtwebengine_locales");
  qputenv("QTWEBENGINE_LOCALES_PATH", localesPath.toUtf8());
#endif // #ifdef Q_OS_WIN
#ifdef Q_OS_LINUX
  // WSL (/dev/dxg): Qt 6.11 reads the GPU vendor from a Vulkan probe, which here
  // is dzn naming the NVIDIA adapter behind D3D12, so QtWebEngine drops GBM and
  // renders through dzn, which cannot create a GrContext. GBM needs a render
  // node; without one the D3D12 EGL has no dma_buf import either and the
  // Documentation view stays blank. Render in software then: --disable-gpu would
  // also paint, but it turns off WebGL, which the omuq live view needs.
  // swiftshader-webgl keeps GPU compositing off (QtWebEngine warns about it on
  // Mesa llvmpipe) and only gives WebGL a software implementation.
  if (QFile::exists("/dev/dxg")) {
    if (!QDir("/dev/dri").entryList(QStringList("renderD*"), QDir::System).isEmpty()) {
      if (!qEnvironmentVariableIsSet("QTWEBENGINE_FORCE_USE_GBM")) {
        qputenv("QTWEBENGINE_FORCE_USE_GBM", "1");
      }
    } else if (!qEnvironmentVariableIsSet("QTWEBENGINE_CHROMIUM_FLAGS")) {
      qputenv("QTWEBENGINE_CHROMIUM_FLAGS", "--use-angle=swiftshader-webgl --enable-unsafe-swiftshader --disable-gpu-compositing");
    }
  }
#endif // #ifdef Q_OS_LINUX

  // The color scheme comes from the Options dialog setting: System (default,
  // see OptionsDefaults::GeneralSettings::colorSchemeIndex), Light or Dark.
  // System follows the platform color scheme on Qt 6.5 and later and is
  // light before that. The --DarkMode command line option overrides the
  // setting. The testsuite always runs in light mode.
  bool darkMode = false;
  int colorScheme = GeneralSettingsPage::SystemColorScheme;
  if (!testsuiteRunning) {
    colorScheme = Utilities::getApplicationSettings()->value("colorScheme", GeneralSettingsPage::SystemColorScheme).toInt();
    if (colorScheme == GeneralSettingsPage::DarkColorScheme) {
      darkMode = true;
    } else if (colorScheme == GeneralSettingsPage::SystemColorScheme) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
      darkMode = styleHints()->colorScheme() == Qt::ColorScheme::Dark;
#endif // #if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
#if defined(__EMSCRIPTEN__)
      // The scheme selected in the launcher of the web clients, if any.
      const int webColorScheme = EM_ASM_INT({
        try {
          const theme = localStorage.getItem('om-theme');
          return theme === 'dark' ? 2 : theme === 'light' ? 1 : 0;
        } catch (e) {
          return 0;
        }
      });
      if (webColorScheme != GeneralSettingsPage::SystemColorScheme) {
        darkMode = webColorScheme == GeneralSettingsPage::DarkColorScheme;
      }
#endif
    }
    for (int i = 1; i < arguments().size(); i++) {
      bool argumentDarkMode = false;
      if (darkModeArgumentValue(arguments().at(i), &argumentDarkMode)) {
        darkMode = argumentDarkMode;
      }
    }
  }
  setProperty("omeditDarkMode", darkMode);
#if defined(__EMSCRIPTEN__)
  // The page around the application (OMEdit-qt.html) takes the same scheme.
  // It reads omedit-theme before the next start, when OMEdit sets the scheme.
  EM_ASM({
    const theme = $0 ? 'dark' : 'light';
    document.documentElement.dataset.theme = theme;
    try {
      if ($1) localStorage.setItem('omedit-theme', theme);
      else localStorage.removeItem('omedit-theme');
    } catch (e) {}
  }, darkMode, colorScheme != GeneralSettingsPage::SystemColorScheme);
#endif

/* Qt 6.8 defaults to the system color scheme. Pin the scheme to the mode
 * resolved above so the built-in stylesheets remain deterministic.
 */
#if QT_VERSION >= QT_VERSION_CHECK(6, 8, 0)
  styleHints()->setColorScheme(darkMode ? Qt::ColorScheme::Dark : Qt::ColorScheme::Light);  // must be before setStyleSheet
#endif // #if QT_VERSION >= QT_VERSION_CHECK(6, 8, 0)
  if (darkMode) {
    setPalette(Style::darkPalette());  // must be before setStyleSheet
  }
  // set the stylesheet
  QString applicationStyleSheet;
  QStringList styleSheetLoadErrors;
  QString defaultStyleSheetLoadError;
  const bool defaultStyleSheetLoaded = readStyleSheetFile(":/Resources/css/stylesheet.qss", &applicationStyleSheet, &defaultStyleSheetLoadError);
  if (!defaultStyleSheetLoaded) {
    styleSheetLoadErrors.append(defaultStyleSheetLoadError);
  }
  if (defaultStyleSheetLoaded && darkMode) {
    QString darkStyleSheet;
    QString darkStyleSheetLoadError;
    if (readStyleSheetFile(":/Resources/css/stylesheet-dark.qss", &darkStyleSheet, &darkStyleSheetLoadError)) {
      appendStyleSheet(&applicationStyleSheet, darkStyleSheet);
    } else {
      styleSheetLoadErrors.append(darkStyleSheetLoadError);
    }
  }
  if (defaultStyleSheetLoaded && arguments().size() > 1 && !testsuiteRunning) {
    for (int i = 1; i < arguments().size(); i++) {
      QString styleSheetFileName;
      if (styleSheetArgumentValue(arguments().at(i), &styleSheetFileName)) {
        const QString absoluteStyleSheetFileName = absolutePath(styleSheetFileName);
        QString customStyleSheet;
        QString customStyleSheetLoadError;
        if (readStyleSheetFile(absoluteStyleSheetFileName, &customStyleSheet, &customStyleSheetLoadError)) {
          appendStyleSheet(&applicationStyleSheet, customStyleSheet);
        } else {
          styleSheetLoadErrors.append(customStyleSheetLoadError);
        }
      }
    }
  }
  if (defaultStyleSheetLoaded) {
#if defined(__EMSCRIPTEN__)
    // Applying it here pumps the wasm event dispatcher during early startup (like
    // SplashScreen below), stalling the async library install. Defer to the loop.
    QTimer::singleShot(0, this, [this, applicationStyleSheet]() { setStyleSheet(applicationStyleSheet); });
#else
    setStyleSheet(applicationStyleSheet);
#endif
  }
#ifndef WIN32
  QTextCodec::setCodecForLocale(QTextCodec::codecForName(Helper::utf8.toUtf8().constData()));
#endif // #ifndef WIN32
  setAttribute(Qt::AA_DontShowIconsInMenus, false);
  // Localization
  //*a.severin/ add localization
#if defined(__EMSCRIPTEN__)
  extern void omeditInstallWebAssetFileEngine(const QString &installationDirectory);
  omeditInstallWebAssetFileEngine(QString::fromLocal8Bit(installationDirectoryPath));
#endif
  QSettings *pSettings = Utilities::getApplicationSettings();
  QLocale settingsLocale = QLocale(pSettings->value("language").toString());
  QString locale = settingsLocale.name() == "C" ? QLocale::system().name() : settingsLocale.name();
  // Set OMEdit locale to C so that we get dot as decimal separator instead of comma.
  QLocale::setDefault(QLocale::c());

  QString qtTranslatorLoadError, translatorLoadError;
  QMap<QString, QLocale> languagesMap = Utilities::supportedLanguages();
  for (auto i = languagesMap.cbegin(), end = languagesMap.cend(); i != end; ++i) {
    if (i.value().name() == locale) {
#if defined(__EMSCRIPTEN__)
      QString qtTranslationsLocation = installationDirectoryPath + QString("/share/qt6/translations");
#else
      QString qtTranslationsLocation = QT_LIBRRY_INFO_PATH_OR_LOCATION(QLibraryInfo::TranslationsPath);
#endif
      // install Qt's default translations
      if (mQtTranslator.load("qt_" + locale, qtTranslationsLocation)) {
        installTranslator(&mQtTranslator);
      } else {
        qtTranslatorLoadError = QString("Failed to load Qt translation file %1 from location %2").arg("qt_" + locale, qtTranslationsLocation);
      }
      // install application translations
      QString translationsLocation = installationDirectoryPath + QString("/share/omedit/nls");
      // skip loading OMEdit translation file if locale is en_US. We don't have any OMEdit_en*.qm file.
      if (locale != "en_US") {
        if (mTranslator.load("OMEdit_" + locale, translationsLocation)) {
          installTranslator(&mTranslator);
        } else {
          translatorLoadError = QString("Failed to load translation file %1 from location %2").arg("OMEdit_" + locale, translationsLocation);
        }
        // install the translations of the OMPlot widgets, they are maintained in OMPlot
        if (OMPlot::loadTranslation(mPlotTranslator, QString::fromLocal8Bit(installationDirectoryPath), locale)) {
          installTranslator(&mPlotTranslator);
        }
      }
      break;
    }
  }
  // Splash Screen. On wasm QSplashScreen is compiled out (its repaint pumps the
  // Qt-for-WebAssembly event dispatcher during early startup, which traps); an HTML
  // overlay drawn straight into the DOM stands in for it instead.
#if !defined(__EMSCRIPTEN__)
  QPixmap pixmap(":/Resources/icons/omedit_splashscreen.png");
  SplashScreen *pSplashScreen = SplashScreen::instance();
  pSplashScreen->setPixmap(pixmap);
  if (!testsuiteRunning) {
    pSplashScreen->show();
  }
#else
  if (!testsuiteRunning) {
    WasmSplash::show();
  }
#endif
  Helper::initHelperVariables();
  installEventFilter(this);
  /* Force C-style doubles */
  setlocale(LC_NUMERIC, "C");
  // if user has requested to open the file by passing it in argument then,
  bool debug = false;
  bool newApiProfiling = false;
  bool newApiNoJson = false;
  QString fileName = "";
  QStringList fileNames, invalidFlags;
  if (arguments().size() > 1 && !testsuiteRunning) {
    for (int i = 1; i < arguments().size(); i++) {
      QString styleSheetFileName;
      bool darkModeEnabled = false;
      if (strncmp(arguments().at(i).toUtf8().constData(), "--Debug=",8) == 0) {
        QString debugArg = arguments().at(i);
        debugArg.remove("--Debug=");
        if (0 == strcmp("true", debugArg.toUtf8().constData())) {
          debug = true;
        }
      } else if (strncmp(arguments().at(i).toUtf8().constData(), "--NAPIProfiling=",16) == 0) {
        QString napiProfilingArg = arguments().at(i);
        napiProfilingArg.remove("--NAPIProfiling=");
        if (0 == strcmp("true", napiProfilingArg.toUtf8().constData())) {
          newApiProfiling = true;
        }
      } else if (strncmp(arguments().at(i).toUtf8().constData(), "--NAPINoJson=",13) == 0) {
        QString napiNoJsonArg = arguments().at(i);
        napiNoJsonArg.remove("--NAPINoJson=");
        if (0 == strcmp("true", napiNoJsonArg.toUtf8().constData())) {
          newApiNoJson = true;
        }
      } else if (strncmp(arguments().at(i).toUtf8().constData(), "--paths",7) == 0) {
        dumpQtPaths();
      } else if (styleSheetArgumentValue(arguments().at(i), &styleSheetFileName)) {
        // The stylesheet option is handled before MainWindow initialization.
      } else if (darkModeArgumentValue(arguments().at(i), &darkModeEnabled)) {
        // The dark mode option is handled before MainWindow initialization.
      } else {
        fileName = arguments().at(i);
        if (!fileName.isEmpty()) {
          // if path is relative make it absolute
          const QString absoluteFileName = absolutePath(fileName);
          if (QFile::exists(absoluteFileName)) {
            fileNames << absoluteFileName;
          } else {
            invalidFlags.append(fileName);
          }
        }
      }
    }
  }
  // MainWindow Initialization
  MainWindow *pMainwindow = MainWindow::instance();
  pMainwindow->setDebug(debug);
  pMainwindow->setNewApiProfiling(newApiProfiling);
  pMainwindow->setNewApiNoJson(newApiNoJson);
  pMainwindow->setTestsuiteRunning(testsuiteRunning);

  // The rest of startup makes blocking omc calls (setUpMainWindow loads libraries,
  // queries the version, builds the library tree). On wasm omc lives in a Web
  // Worker reached over Asyncify, and those blocking calls are only safe once Qt's
  // event loop is running: a raw suspend during construction corrupts Qt's wasm
  // event pump (QWasmSuspendResumeControl). So defer this whole block to the first
  // event-loop tick on wasm; run it inline everywhere else.
  auto initMainWindow = [=]() {
#if defined(__EMSCRIPTEN__)
  extern void omcInstallWorkerVfsFileEngine();
  omcInstallWorkerVfsFileEngine();
#endif
  pMainwindow->setUpMainWindow(threadData);
  if (pMainwindow->getExitApplicationStatus()) {        // if there is some issue in running the application.
    quit();
    exit(1);
  }
  // show error of invalid flags
  if (!invalidFlags.isEmpty()) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, QString("Invalid command line argument(s): %1").arg(invalidFlags.join(", ")),
                                                          Helper::scriptingKind, Helper::errorLevel));
  }
  // show stylesheet load error
  if (!styleSheetLoadErrors.isEmpty()) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, styleSheetLoadErrors.join("\n"), Helper::scriptingKind, Helper::errorLevel));
  }
  // show qt translator load error
  if (!qtTranslatorLoadError.isEmpty()) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, qtTranslatorLoadError, Helper::scriptingKind, Helper::warningLevel));
  }
  // show translator load error
  if (!translatorLoadError.isEmpty()) {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, translatorLoadError, Helper::scriptingKind, Helper::warningLevel));
  }
  // open the files passed as command line arguments
  foreach (QString fileName, fileNames) {
    pMainwindow->getLibraryWidget()->openFile(fileName);
  }
  // open the files recieved by QFileOpenEvent
  if (!testsuiteRunning) {
    foreach (QString fileToOpen, mFilesToOpenList) {
      pMainwindow->getLibraryWidget()->openFile(fileToOpen);
    }
  }

#if !defined(__EMSCRIPTEN__)
  if (pSettings->contains("modelContextProtocol/enabled") && pSettings->value("modelContextProtocol/enabled").toBool()) {
    QString hostAddress = "localhost";
    int port = 3000;
    bool enableAdminTools = false;
    if (pSettings->contains("modelContextProtocol/hostAddress")) {
      hostAddress = pSettings->value("modelContextProtocol/hostAddress").toString();
    }
    if (pSettings->contains("modelContextProtocol/port")) {
      port = pSettings->value("modelContextProtocol/port").toInt();
    }
    if (pSettings->contains("modelContextProtocol/enableAdminTools")) {
      enableAdminTools = pSettings->value("modelContextProtocol/enableAdminTools").toBool();
    }
    MCPServer *pMCPServer = new MCPServer(pMainwindow->getOMCProxy(), enableAdminTools, pMainwindow);
    pMCPServer->listen(hostAddress, port);
  }
#else
  startMCPWebBridge(new MCPServer(pMainwindow->getOMCProxy(), pSettings->value("modelContextProtocol/enableAdminTools", false).toBool(), pMainwindow));
#endif

  // On unless the user has turned it off; the same default the options page reads.
  if (!testsuiteRunning && pSettings->value("languageServer/enabled", true).toBool()) {
    pMainwindow->startLanguageServer();
  }

  if (!testsuiteRunning) {
    // finally show the main window
    pMainwindow->show();
    // hide the splash screen
#if !defined(__EMSCRIPTEN__)
    SplashScreen::instance()->finish(pMainwindow);
#else
    WasmSplash::finish();
#endif
  }
  }; // initMainWindow
#if defined(__EMSCRIPTEN__)
  QTimer::singleShot(0, this, initMainWindow);
#else
  initMainWindow();
#endif
}

/*!
 * \brief OMEditApplication::event
 * Handles the QFileOpenEvent. Since the event is sent at startup and we don't have MainWindow created.
 * So we put the file name information in mFilesToOpenList and
 * open it later in the OMEditApplication constructor when MainWindow is available.
 * When OMEdit is already running and this event is sent then it is handled in ModelWidgetContainer::eventFilter().
 * \param pEvent
 * \return
 * \sa ModelWidgetContainer::eventFilter()
 */
bool OMEditApplication::event(QEvent *pEvent)
{
  /* Ticket:4164
   * Open the file passed as an argument to OSX.
   * QFileOpenEvent is only available in OSX.
   */
  switch (pEvent->type()) {
    case QEvent::FileOpen: {
      QFileOpenEvent *pFileOpenEvent = static_cast<QFileOpenEvent*>(pEvent);
      if (pFileOpenEvent && !pFileOpenEvent->file().isEmpty()) {
        // if path is relative make it absolute
        QFileInfo fileInfo (pFileOpenEvent->file());
        QString fileName = pFileOpenEvent->file();
        if (fileInfo.isRelative()) {
          fileName = QString("%1/%2").arg(QDir::currentPath()).arg(fileName);
        }
        fileName = fileName.replace("\\", "/");
        mFilesToOpenList.append(fileName);
        return true;
      }
      break;
    }
    default:
      break;
  }
  return QApplication::event(pEvent);
}

/*!
 * \brief OMEditApplication::eventFilter
 * Replaces the platform specific texts and icons of the standard buttons of QDialogButtonBox with the texts of Helper,
 * so that the buttons look the same on all platforms. QMessageBox uses QDialogButtonBox for its buttons.
 * A text set by the code is kept.
 * \param pObject
 * \param pEvent
 * \return
 */
bool OMEditApplication::eventFilter(QObject *pObject, QEvent *pEvent)
{
  if (pEvent->type() == QEvent::Show) {
    if (QDialogButtonBox *pDialogButtonBox = qobject_cast<QDialogButtonBox*>(pObject)) {
      static QHash<int, QString> platformTexts;
      const QList<QAbstractButton*> buttons = pDialogButtonBox->buttons();
      for (QAbstractButton *pButton : buttons) {
        const QDialogButtonBox::StandardButton standardButton = pDialogButtonBox->standardButton(pButton);
        QString text;
        switch (standardButton) {
          case QDialogButtonBox::Ok:
            text = Helper::ok;
            break;
          case QDialogButtonBox::Cancel:
            text = Helper::cancel;
            break;
          case QDialogButtonBox::Yes:
            text = Helper::yes;
            break;
          case QDialogButtonBox::No:
            text = Helper::no;
            break;
          case QDialogButtonBox::Close:
            text = Helper::close;
            break;
          case QDialogButtonBox::Save:
            text = Helper::save;
            break;
          case QDialogButtonBox::Apply:
            text = Helper::apply;
            break;
          case QDialogButtonBox::Reset:
            text = Helper::reset;
            break;
          default:
            continue;
        }
        if (!platformTexts.contains(standardButton)) {
          QDialogButtonBox dialogButtonBox(standardButton);
          platformTexts.insert(standardButton, dialogButtonBox.button(standardButton)->text());
        }
        if (pButton->text() == platformTexts.value(standardButton)) {
          pButton->setText(text);
          pButton->setIcon(QIcon());
        }
      }
    }
  }
  return QApplication::eventFilter(pObject, pEvent);
}
