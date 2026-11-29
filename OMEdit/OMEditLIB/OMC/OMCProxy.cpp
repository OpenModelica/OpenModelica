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

#include <stdlib.h>
#include <cstring>

#include "OMCProxy.h"
#include "MainWindow.h"
#include "Util/OutputPlainTextEdit.h"
#include "Element/Element.h"
#include "Options/OptionsDialog.h"
#include "Modeling/MessagesWidget.h"
#include "util/simulation_options.h"
#ifdef OMC_RUST_ABI
// Rust omc port in-process: the self-contained MMC-replacement (mmc_mk_*,
// MMC_STRINGDATA, the MMC_TRY no-op control flow, the full threadData_t with the
// callback fields, printStacktraceMessages) plus the JSON walker, with no OMC
// MMC runtime / Boehm GC. omc_error.h would otherwise pull in the real MMC ABI.
#include "omc_rust_embedding.h"
#else
#include "util/omc_error.h"
#endif
#include "FlatModelica/Expression.h"

extern "C" {
int omc_Main_handleCommand(void *threadData, void *imsg, void **omsg);
void* omc_Main_init(void *threadData, void *args);
void omc_System_initGarbageCollector(void *threadData);
#if defined(_WIN32)
void omc_Main_setWindowsPaths(threadData_t *threadData, void* _inOMHome);
#endif
#if !defined(__EMSCRIPTEN__) && defined(OMC_RUST_ABI)
void omc_compiler_clear_cancel();                       // Rust in-process: reset the cancel flag per op
void omc_compiler_set_pump_callback(void (*cb)(void));  // register the event-pump callback
int omc_compiler_progress_permille();                   // 0..1000, or <0 for indeterminate
int omc_compiler_progress_phase();                      // PHASE_* (0 idle)
#elif !defined(__EMSCRIPTEN__)
void System_clearCancel();                              // classic C omc runtime
void System_setPumpCallback(void (*cb)(void));
int System_progressPermille();
int System_progressPhase();
const char* System_progressMessage();                   // label of the step in progress, "" if none
#endif
}

#include <QMessageBox>
#include <QStringBuilder>
#include <QCoreApplication>
#include <QRegularExpression>

// Progress phase (compiler PHASE_* / metamodelica::cancel) → user-facing label.
// Shared by the wasm worker-wait UI and the native pump-driven progress bar.
static QString omcPhaseLabel(int phase) {
  switch (phase) {
    case 1: return QObject::tr("Downloading…");
    case 2: return QObject::tr("Parsing…");
    case 3: return QObject::tr("Instantiating…");
    case 4: return QObject::tr("Compiling model…");
    case 5: return QObject::tr("Simulating…");
    default: return QString();
  }
}

#if defined(__EMSCRIPTEN__)
#include <cstdlib>
#include <emscripten.h>
#include <emscripten/em_js.h>
#include <emscripten/val.h>
#include <QEventLoop>
#include <QJsonDocument>
#include <QTimer>
#include <QVarLengthArray>
#include <QPair>
#include <QtCore/private/qwasmsuspendresumecontrol_p.h>

// Defined in the generated OpenModelicaScriptingAPIQtBridge.cpp.
void omcBridgePrefetch(const char *fn, const QList<QJsonArray> &argsList);
void omcBridgeDropPrefetched();

// omc runs in the shared omc_worker.js Web Worker. Calls are posted without
// suspending; the reply is stashed by id and the C++ side waits for it. A raw
// Asyncify suspend is only safe before Qt's loop runs (it corrupts Qt's wasm
// event pump mid-event), so once running we suspend a nested QEventLoop instead.
bool g_omcMainLoopRunning = false;

EM_JS(void, omedit_worker_setup, (const char *ver), {
  if (Module.__omcWorker) return;
  // Cache-bust the worker URL with the build id (workers cache past a hard-reload).
  const url = new URL("../omc_worker.js", document.baseURI);
  url.search = "v=" + UTF8ToString(ver);
  const w = new Worker(url, { type: "module" });
  Module.__omcWorker = w;
  // Cooperative cancel + live progress: a shared "control block" the omc worker
  // polls/writes (needs cross-origin isolation for SharedArrayBuffer). A long omc
  // call blocks the worker, so cancel can't be a message — the main thread writes
  // control[0], the worker reads it; the worker writes progress into control[1]/[2].
  // Layout (Int32Array): [0] cancel, [1] progress permille, [2] phase, [3] generation.
  Module.__omcControlView = null;
  try {
    if (typeof SharedArrayBuffer !== "undefined" && self.crossOriginIsolated) {
      const cbuf = new SharedArrayBuffer(16);
      Module.__omcControlView = new Int32Array(cbuf);
      w.postMessage({ cmd: "controlBuf", buf: cbuf });
      // The FMU native-platform compiler is a sibling worker; see wasm/fmu-aot.js.
      const aotUrl = new URL("../fmu-aot-worker.js", document.baseURI);
      aotUrl.search = url.search;
      const aot = new Worker(aotUrl, { type: "module" });
      const channel = new MessageChannel();
      aot.postMessage({ port: channel.port1 }, [channel.port1]);
      w.postMessage({ cmd: "fmuAotPort", port: channel.port2 }, [channel.port2]);
    }
  } catch (e) { Module.__omcControlView = null; }
  Module.__omcPending = null;
  Module.__omcMsgId = 0;
  Module.__omcCallId = 0;
  Module.__omcReplies = {};
  Module.__omcCallPromises = {};
  Module.__omcLoadedModels = [];
  Module.__omcQueue = Promise.resolve();
  Module.__omcSend = (msg) => {
    const run = () => new Promise((resolve) => {
      Module.__omcPending = resolve;
      w.postMessage(msg);
    });
    const p = Module.__omcQueue.then(run);
    Module.__omcQueue = p.catch(() => {});
    return p;
  };
  // Post a worker message, returning a fresh call id; when the reply arrives it is
  // stashed in __omcReplies[id] for the C++ side to poll/take. id-keyed so a
  // reentrant call made while another's nested loop is spinning stays unambiguous.
  // Resume the suspended nested loop the instant a reply lands (vs polling).
  Module.__omcWake = () => {
    const i = Module.__omcWakeIndex;
    if (i === undefined) return;
    const c = Module.qtSuspendResumeControl;
    const h = c && c.eventHandlers && c.eventHandlers[i];
    if (h) h();
  };
  Module.__omcPostCall = (msg) => {
    const id = ++Module.__omcCallId;
    Module.__omcCallPromises[id] = Module.__omcSend(msg).then((reply) => {
      Module.__omcReplies[id] = reply || {};
      if (reply && reply.loaded) Module.__omcLoadedModels.push(...reply.loaded);
      Module.__omcWake();
    }).catch((e) => {
      Module.__omcReplies[id] = { __bridgeError: String(e) };
      Module.__omcWake();
    });
    return id;
  };
  Module.__omcSetStatus = (p) => {
    const amt = p ? (p.total > 0 ? Math.round(100 * p.done / p.total) + "%"
                                 : Math.round(p.done / 1024) + " KiB") : "";
    // Drive the HTML startup splash bar with the real download progress, if it is
    // up and the library-tree pass has not yet claimed it (once it has, this fires
    // on every worker reply and would keep resetting the determinate bar).
    const sfill = Module.__omeditSplashDeterminate ? null : document.querySelector("#omedit-splash .bar > div");
    const smsg = Module.__omeditSplashDeterminate ? null : document.getElementById("omedit-splash-msg");
    if (sfill) {
      if (p && p.total > 0) {
        sfill.style.animation = "none";
        sfill.style.transform = "none";
        sfill.style.width = (100 * p.done / p.total) + "%";
      } else {
        // finished or unknown size: restore the indeterminate slide
        sfill.style.animation = "";
        sfill.style.transform = "";
        sfill.style.width = "40%";
      }
    }
    if (smsg && p) smsg.textContent = "Downloading libraries… " + amt;
    let el = document.getElementById("omcStatus");
    if (!el) {
      el = document.createElement("div");
      el.id = "omcStatus";
      el.style.cssText = "position:fixed;left:0;right:0;bottom:0;z-index:99999;"
        + "font:12px sans-serif;padding:3px 8px;background:#2b2b2b;color:#e0e0e0;";
      document.body.appendChild(el);
    }
    if (!p) { el.style.display = "none"; return; }
    el.textContent = "Downloading " + p.file + "  " + amt;
    el.style.display = "block";
  };
  w.onmessage = (e) => {
    const m = e.data;
    if (m && m.kind === "progress") { Module.__omcSetStatus(m); return; }
    Module.__omcSetStatus(null);
    const resolve = Module.__omcPending;     // serialised queue → one in flight
    Module.__omcPending = null;
    if (resolve) resolve(m);
  };
});

// Non-suspending posts; replies collected via __omcReplies[id]. omedit_post_abi
// is called by the generated bridge (OpenModelicaScriptingAPIQtBridge.cpp).
EM_JS(int, omedit_post_init, (), {
  return Module.__omcPostCall({ cmd: "init", installMsl: false });
});
EM_JS(char *, omedit_take_init_result, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  Module.__omcFmuPlatforms = (r && r.fmuPlatforms) || [];
  Module.__omcFmuCsSolvers = (r && r.fmuCsSolvers) || [];
  if (r && r.ok) return stringToNewUTF8("");
  return stringToNewUTF8((r && (r.error || r.__bridgeError)) || "omc worker init failed");
});
EM_JS(char *, omedit_fmu_platforms, (), {
  return stringToNewUTF8((Module.__omcFmuPlatforms || []).join("\n"));
});
EM_JS(char *, omedit_fmu_cs_solvers, (), {
  return stringToNewUTF8((Module.__omcFmuCsSolvers || []).join("\n"));
});

static QStringList takeLines(char *p)
{
  QStringList out = QString::fromUtf8(p).split('\n', Qt::SkipEmptyParts);
  free(p);
  return out;
}

// Those with a precompiled driver in the bundle, and none unless the page is
// cross-origin isolated.
QStringList omcWorkerFmuPlatforms()
{
  return takeLines(omedit_fmu_platforms());
}

QStringList omcWorkerFmuCsSolvers()
{
  return takeLines(omedit_fmu_cs_solvers());
}
EM_JS(int, omedit_post_eval, (const char *src), {
  // keepErrors: OMEdit reads diagnostics itself (printMessagesStringInternal),
  // so the worker must not drain omc's Error buffer into the reply.
  return Module.__omcPostCall({ cmd: "eval", src: UTF8ToString(src), keepErrors: true });
});
EM_JS(int, omedit_post_abi, (const char *req), {
  return Module.__omcPostCall({ cmd: "abi", request: UTF8ToString(req), id: ++Module.__omcMsgId });
});
EM_JS(int, omedit_post_abi_batch, (const char *reqs), {
  return Module.__omcPostCall({ cmd: "abiBatch", requests: UTF8ToString(reqs) });
});
EM_JS(char *, omedit_take_abi_batch_result, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  return stringToNewUTF8(((r && r.responses) || []).join("\n"));
});
EM_JS(int, omedit_call_ready, (int id), {
  return Object.prototype.hasOwnProperty.call(Module.__omcReplies, id) ? 1 : 0;
});
EM_JS(char *, omedit_take_eval_result, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  // A worker-level failure (omc trapped, or the bridge threw) is the only error
  // signal for these cases — omc's Error buffer is unreadable after a trap. Stash
  // it so sendCommand can surface it; normal diagnostics still flow via the ABI.
  Module.__omcLastEvalError = (r && (r.error || r.__bridgeError)) || "";
  return stringToNewUTF8((r && r.result) || "");
});
EM_JS(char *, omedit_take_last_eval_error, (), {
  const e = Module.__omcLastEvalError || "";
  Module.__omcLastEvalError = "";
  return stringToNewUTF8(e);
});
EM_JS(char *, omedit_take_abi_result, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  if (r && typeof r.response === "string") return stringToNewUTF8(r.response);
  if (r && r.__bridgeError) return stringToNewUTF8(JSON.stringify({ error: "omc bridge call failed: " + r.__bridgeError }));
  return stringToNewUTF8('{"error":"no response from omc worker"}');
});

/*!
 * The pre-main-loop wait, which suspends this stack through Asyncify.
 *
 * Qt's DOM event handlers must be told to *only queue* while that is the case.
 * Left alone they take the else branch of
 *
 *   if (control.resume) resume(); else if (control.asyncifyEnabled) {} else
 *     Module.qtSendPendingEvents();
 *
 * and call synchronously into a module whose stack is unwound, which corrupts the
 * pending-event replay - the intermittent "Cannot read properties of undefined
 * (reading 'index')" in QWasmSuspendResumeControl::sendPendingEvents() during
 * startup. Qt sets that flag around its own suspends but cannot know about ours.
 * Whether it fires depends on a DOM event landing in the window, which is why it
 * looks random and why anything that lengthens startup makes it more likely.
 */
EM_ASYNC_JS(void, omedit_await_call, (int id), {
  const control = Module.qtSuspendResumeControl;
  const wasEnabled = control ? control.asyncifyEnabled : false;
  if (control) control.asyncifyEnabled = true;
  try {
    const p = Module.__omcCallPromises[id];
    if (p) { try { await p; } catch (e) {} }
  } finally {
    if (control) control.asyncifyEnabled = wasEnabled;
  }
});

EM_JS(void, omedit_wake_now, (), { if (Module.__omcWake) Module.__omcWake(); });

/*!
 * Work around a re-entrancy bug in Qt's WebAssembly event replay.
 *
 * QWasmSuspendResumeControl::sendPendingEvents() reads the queue length once and
 * then shifts that many entries:
 *
 *   int count = pendingEvents["length"].as<int>();
 *   while (count-- > 0) {
 *       val event = pendingEvents.call<val>("shift");
 *       auto it = m_eventHandlers.find(event["index"].as<int>());
 *
 * If anything drains the queue while that loop is running, shift() starts
 * returning undefined and event["index"] throws - the intermittent "Cannot read
 * properties of undefined (reading 'index')" that hangs startup. A DOM event
 * arriving whenever the stack yields calls Module.qtSendPendingEvents()
 * synchronously, which is exactly such a drain.
 *
 * The guard makes a nested call a no-op. Nothing is lost: entries queued during
 * the outer loop stay in the array (its count was fixed before they arrived) and
 * are replayed on the dispatcher's next pass.
 *
 * A property setter is used because Qt assigns Module.qtSendPendingEvents itself,
 * after this runs.
 */
#if QT_VERSION < QT_VERSION_CHECK(6, 11, 0)
EM_JS(void, omedit_guard_pending_events, (), {
  if (Module.__omeditPendingEventsGuard) return;
  Module.__omeditPendingEventsGuard = true;
  let real = null;
  let draining = false;
  const wrapper = function () {
    if (draining || !real) return;
    draining = true;
    try {
      return real.apply(this, arguments);
    } finally {
      draining = false;
    }
  };
  try {
    Object.defineProperty(Module, "qtSendPendingEvents", {
      configurable: true,
      get() { return wrapper; },
      set(fn) { real = fn; }
    });
  } catch (e) {
    console.warn("[OMEdit] could not guard qtSendPendingEvents", e);
  }
});

/*!
 * Make an over-run of that loop harmless.
 *
 * The guard above only closes the JS route into a nested drain; one starting
 * inside wasm - a handler that pumps events, reaching sendPendingEvents() through
 * processEvents() - is invisible from there, and that is evidently what happens.
 * So instead of preventing the over-run, make it survivable: shift() on an
 * exhausted queue returns an entry pointing at a handler that does nothing,
 * rather than undefined. The extra iterations then run a no-op instead of
 * dereferencing undefined.
 *
 * Fixed in Qt 6.11: the loop there re-evaluates pendingEvents["length"] in its
 * condition and splices at a bounds-checked index instead of blindly shifting.
 * The 6.10 branch still has the old form and the fix was not backported (it comes
 * with an m_eventFilter member 6.10.2 does not have). DELETE THIS, and
 * omedit_guard_pending_events() with it, when the wasm kit moves to 6.11 - it
 * compiles out there already, so nothing breaks in the meantime; this is only
 * dead weight to be removed.
 */
EM_JS(void, omedit_patch_pending_shift, (int noopIndex), {
  const control = Module.qtSuspendResumeControl;
  if (!control || !Array.isArray(control.pendingEvents)) return;
  const queue = control.pendingEvents;
  if (queue.__omeditPatchedShift) return;
  const realShift = Array.prototype.shift;
  Object.defineProperty(queue, "__omeditPatchedShift", { value: true });
  queue.shift = function () {
    if (this.length > 0) {
      return realShift.call(this);
    }
    return { index: noopIndex, arg: undefined };
  };
});
#endif // Qt < 6.11

void omcInstallPendingEventsGuard()
{
#if QT_VERSION < QT_VERSION_CHECK(6, 11, 0)
  omedit_guard_pending_events();
#endif
}

void omcInstallPendingEventsShiftGuard()
{
#if QT_VERSION < QT_VERSION_CHECK(6, 11, 0)
  QWasmSuspendResumeControl *pControl = QWasmSuspendResumeControl::get();
  if (!pControl) {
    return;
  }
  // Registered once; its index is what an exhausted shift() hands back.
  static const uint32_t noopHandler = pControl->registerEventHandler([](emscripten::val) {});
  omedit_patch_pending_shift(int(noopHandler));
#endif
}

// Cooperative cancel + progress control block (shared with the omc worker).
// Available only when cross-origin isolated (SharedArrayBuffer);
// omedit_cancel_available reports it. Indices: 0 cancel, 1 progress, 2 phase,
// 3 generation.
EM_JS(int, omedit_cancel_available, (), {
  return Module.__omcControlView ? 1 : 0;
});
EM_JS(void, omedit_cancel_sim, (), {
  if (Module.__omcControlView) Atomics.store(Module.__omcControlView, 0, 1);
});
// Clear the cancel flag and reset progress at the start of a new op; bump the
// generation so a late progress write from the previous op is ignored.
EM_JS(void, omedit_clear_cancel, (), {
  const v = Module.__omcControlView;
  if (v) {
    Atomics.store(v, 0, 0);
    Atomics.store(v, 1, -1);
    Atomics.store(v, 2, 0);
    Atomics.add(v, 3, 1);
  }
});
// Read current progress permille (-1 indeterminate) / phase for the UI timer.
EM_JS(int, omedit_progress_permille, (), {
  return Module.__omcControlView ? Atomics.load(Module.__omcControlView, 1) : -1;
});
EM_JS(int, omedit_progress_phase, (), {
  return Module.__omcControlView ? Atomics.load(Module.__omcControlView, 2) : 0;
});

EM_JS(char *, omedit_take_loaded_models, (), {
  const names = Module.__omcLoadedModels || [];
  Module.__omcLoadedModels = [];
  return stringToNewUTF8(names.join("\n"));
});

// The worker replies carry what the native loadModel callback reports.
static void omcDeliverLoadedModels() {
  MainWindow *w = MainWindow::instance();
  if (!w || !w->isLibraryWidgetReady()) return;
  for (const QString &name : takeLines(omedit_take_loaded_models())) {
    MainWindow::LoadModelCallbackFunction(w, name.toUtf8().constData());
  }
}

static QVarLengthArray<QEventLoop *> g_omcWaitStack;
static bool g_omcWakeInstalled = false;

static void ensureWakeInstalled() {
  if (g_omcWakeInstalled) return;
  QWasmSuspendResumeControl *ctl = QWasmSuspendResumeControl::get();
  if (!ctl) return;
  uint32_t idx = ctl->registerEventHandler([](emscripten::val) {
    if (!g_omcWaitStack.isEmpty()) g_omcWaitStack.last()->quit();
  });
  EM_ASM({ Module.__omcWakeIndex = $0; }, idx);
  g_omcWakeInstalled = true;
}

// Read the worker's progress control block and reflect it on the main-window
// status bar while a blocking call is in flight. Sets ownsBar when it is the
// one that made the bar visible, so the wait can restore it on completion.
static void omcDriveProgressUi(bool &ownsBar, bool &ownsCancel) {
  int phase = omedit_progress_phase();
  if (phase == 0) return; // PHASE_IDLE — nothing running to report
  MainWindow *w = MainWindow::instance();
  // The status bar / progress bar are built partway through MainWindow's
  // constructor, but omc commands (getVersion, …) run before that from the
  // OMCProxy constructor — and the wait's QTimer can fire during them. Bail
  // until they exist so we never make a virtual call on an uninitialised member.
  if (!w || !w->getProgressBar() || !w->getStatusBar()) return;
  QProgressBar *bar = w->getProgressBar();
  if (!bar->isVisible()) {
    ownsBar = true;
    w->showProgressBar();
  }
  int permille = omedit_progress_permille();
  if (permille < 0) {
    bar->setRange(0, 0); // indeterminate spinner
  } else {
    bar->setRange(0, 1000);
    bar->setValue(permille);
  }
  ownsCancel = true;
  w->showCancelOperationButton(true);
  w->getStatusBar()->showMessage(omcPhaseLabel(phase));
}

// Restore whatever this wait made visible. The bar and cancel button are
// tracked separately: a wait may show the Cancel button while another widget
// already owns the progress bar, and must still hide the button on completion.
static void omcClearProgressUi(bool ownsBar, bool ownsCancel) {
  MainWindow *w = MainWindow::instance();
  if (!w || !w->getProgressBar() || !w->getStatusBar()) return;
  if (ownsCancel) w->showCancelOperationButton(false);
  if (ownsBar) {
    w->hideProgressBar();
    w->getProgressBar()->setRange(0, 100);
    w->getStatusBar()->clearMessage();
  }
}

static void omcWaitForReply(int id) {
  if (omedit_call_ready(id)) return;
  if (!g_omcMainLoopRunning) {
    omedit_await_call(id);
    return;
  }
  ensureWakeInstalled();
  QEventLoop loop;
  if (!g_omcWakeInstalled) {
    QTimer poll;
    QObject::connect(&poll, &QTimer::timeout, &loop, [&loop, id]() {
      if (omedit_call_ready(id)) loop.quit();
    });
    poll.start(1);
    loop.exec();
    return;
  }
  // Only the outermost wait drives the progress UI (nested calls would fight
  // over the same status bar) and only when the shared control block exists
  // (cross-origin isolated); a quick call finishes before the 100 ms tick, so
  // the bar never flashes for trivial requests.
  bool outermost = g_omcWaitStack.isEmpty();
  g_omcWaitStack.append(&loop);
  QTimer progressTimer;
  bool ownsBar = false;
  bool ownsCancel = false;
  if (outermost && omedit_cancel_available()) {
    QObject::connect(&progressTimer, &QTimer::timeout, &loop, [&ownsBar, &ownsCancel]() {
      omcDriveProgressUi(ownsBar, ownsCancel);
    });
    progressTimer.start(100);
  }
  while (!omedit_call_ready(id)) loop.exec();
  progressTimer.stop();
  g_omcWaitStack.removeLast();
  if (ownsBar || ownsCancel) omcClearProgressUi(ownsBar, ownsCancel);
  if (!g_omcWaitStack.isEmpty()) omedit_wake_now();
}

void omcWorkerWaitReply(int id) {
  omcWaitForReply(id);
  omcDeliverLoadedModels();
}

bool omcWorkerCallInFlight() {
  return !g_omcWaitStack.isEmpty();
}

// Spawn + initialise the worker (replaces the in-process GC + omc_Main_init).
// installMsl=false: OMEdit loads libraries itself as ordinary commands. Returns
// "" on success or an error string (caller frees with free()).
static char *omedit_worker_init() {
  omedit_worker_setup(__DATE__ "T" __TIME__); // spawn worker, cache-busted by build id
  int id = omedit_post_init();
  omcWorkerWaitReply(id);
  return omedit_take_init_result(id);
}

// String command path (replaces omc_Main_handleCommand). Returns the reply
// string (caller frees with free()).
static char *omedit_worker_eval(const char *src) {
  int id = omedit_post_eval(src);
  omcWorkerWaitReply(id);
  return omedit_take_eval_result(id);
}

EM_JS(int, omedit_post_fmi_guide, (const char *req), {
  return Module.__omcPostCall({ cmd: "fmiGuide", request: UTF8ToString(req), id: ++Module.__omcMsgId });
});

// The reply of the FMI settings guide of omc to a JSON request.
QString omcWorkerFmiGuide(const QString &request)
{
  int id = omedit_post_fmi_guide(request.toUtf8().constData());
  omcWorkerWaitReply(id);
  char *pReply = omedit_take_abi_result(id);
  const QString reply = QString::fromUtf8(pReply);
  free(pReply);
  return reply;
}

// Worker-VFS file read, backing the QAbstractFileEngine (wasm/worker_vfs_engine.cpp).
EM_JS(int, omedit_worker_ready, (), {
  return (Module.__omcWorker && Module.__omcSend) ? 1 : 0;
});
EM_JS(int, omedit_post_vfs_get, (const char *path), {
  return Module.__omcPostCall({ cmd: "vfsGet", path: UTF8ToString(path) });
});
EM_JS(char *, omedit_take_vfs_bytes, (int id, int *outLen), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  const bytes = r && r.bytes;
  if (!bytes) { HEAP32[outLen >> 2] = -1; return 0; }
  const len = bytes.length;
  const ptr = _malloc(len || 1);
  HEAPU8.set(bytes, ptr);
  HEAP32[outLen >> 2] = len;
  return ptr;
});

EM_JS(int, omedit_post_vfs_stat_many, (const char *paths), {
  return Module.__omcPostCall({ cmd: "vfsStatMany", paths: JSON.parse(UTF8ToString(paths)) });
});
EM_JS(char *, omedit_take_vfs_sizes, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  return stringToNewUTF8(JSON.stringify((r && r.sizes) || []));
});

// The sizes of worker-VFS files in one round-trip, -1 for a path that is not a file.
// Empty if the worker did not answer.
QList<qint64> omcWorkerFileSizes(const QStringList &paths) {
  QList<qint64> sizes;
  if (paths.isEmpty() || !omedit_worker_ready()) return sizes;
  int id = omedit_post_vfs_stat_many(QJsonDocument(QJsonArray::fromStringList(paths)).toJson(QJsonDocument::Compact).constData());
  omcWorkerWaitReply(id);
  char *p = omedit_take_vfs_sizes(id);
  const QJsonArray array = QJsonDocument::fromJson(QByteArray(p)).array();
  free(p);
  if (array.size() != paths.size()) return sizes;
  sizes.reserve(array.size());
  for (const QJsonValue &size : array) {
    sizes.append(qint64(size.toDouble(-1)));
  }
  return sizes;
}

QByteArray omcWorkerReadFile(const char *path) {
  if (!omedit_worker_ready()) return QByteArray();
  int id = omedit_post_vfs_get(path);
  omcWorkerWaitReply(id);
  int len = -1;
  char *p = omedit_take_vfs_bytes(id, &len);
  if (!p || len < 0) { if (p) free(p); return QByteArray(); }
  QByteArray data(p, len);
  free(p);
  return data;
}

// Worker-VFS file write, backing the QAbstractFileEngine's write side; entries are
// overwritten, there is no remove. Deliberately does NOT wait for the reply: files
// get written from anywhere (a QSettings sync, a destructor, code before exec()) and
// blocking on the worker there corrupts Qt's pending-event machinery. Ordering holds
// anyway — Module.__omcSend is one serialised queue.
EM_JS(void, omedit_post_vfs_put, (const char *path, const char *bytes, int len), {
  Module.__omcSend({ cmd: "vfsPut", path: UTF8ToString(path),
                     bytes: HEAPU8.slice(bytes, bytes + len) })
    .then((r) => { if (!r || !r.ok) console.error("[OMEdit-wasm] vfsPut refused", UTF8ToString(path)); })
    .catch((e) => console.error("[OMEdit-wasm] vfsPut failed", e));
});

bool omcWorkerWriteFile(const char *path, const QByteArray &data)
{
  if (!omedit_worker_ready()) return false;
  omedit_post_vfs_put(path, data.constData(), data.size());
  return true;
}

// Remove and rename, for the cloud sync engine. Unlike the write above these do
// wait for the reply: they only run from sync code (post-exec, event loop up), and
// a delete whose outcome is unknown cannot be reconciled against the manifest.
EM_JS(int, omedit_post_vfs_remove, (const char *path), {
  return Module.__omcPostCall({ cmd: "vfsRemove", path: UTF8ToString(path) });
});
EM_JS(int, omedit_post_vfs_rename, (const char *from, const char *to), {
  return Module.__omcPostCall({ cmd: "vfsRename", from: UTF8ToString(from), to: UTF8ToString(to) });
});
EM_JS(int, omedit_take_vfs_ok, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  return r && r.ok ? 1 : 0;
});

bool omcWorkerRemoveFile(const char *path)
{
  if (!omedit_worker_ready()) return false;
  int id = omedit_post_vfs_remove(path);
  omcWorkerWaitReply(id);
  return omedit_take_vfs_ok(id) != 0;
}

bool omcWorkerRenameFile(const char *from, const char *to)
{
  if (!omedit_worker_ready()) return false;
  int id = omedit_post_vfs_rename(from, to);
  omcWorkerWaitReply(id);
  return omedit_take_vfs_ok(id) != 0;
}

// Bulk write: restoring a cached package tree in one round trip. Returns how many
// files the worker actually wrote, so the caller can verify the restore is complete
// before it trusts the working copy (see CloudMount::workingCopyComplete).
EM_JS(int, omedit_post_vfs_put_many, (), {
  const entries = Module.__omeditVfsBatch || [];
  Module.__omeditVfsBatch = null;
  return Module.__omcPostCall({ cmd: "vfsPutMany", entries });
});
EM_JS(void, omedit_vfs_batch_add, (const char *path, const char *bytes, int len), {
  if (!Module.__omeditVfsBatch) Module.__omeditVfsBatch = [];
  Module.__omeditVfsBatch.push({ path: UTF8ToString(path),
                                 bytes: HEAPU8.slice(bytes, bytes + len) });
});
EM_JS(int, omedit_take_vfs_written, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  return (r && typeof r.written === "number") ? r.written : -1;
});

int omcWorkerWriteFiles(const QList<QPair<QString, QByteArray> > &files)
{
  if (!omedit_worker_ready()) return -1;
  for (const auto &file : files) {
    omedit_vfs_batch_add(file.first.toUtf8().constData(), file.second.constData(), file.second.size());
  }
  int id = omedit_post_vfs_put_many();
  omcWorkerWaitReply(id);
  return omedit_take_vfs_written(id);
}

// Expand a zip into the worker store (omc_vfs_load_zip), so a library picked as an
// archive lands with its directory structure. Returns the file count, -1 on failure.
EM_JS(int, omedit_post_vfs_load_zip, (const char *mount, const char *bytes, int len), {
  return Module.__omcPostCall({ cmd: "vfsLoadZip", mount: UTF8ToString(mount),
                                bytes: HEAPU8.slice(bytes, bytes + len) });
});

int omcWorkerLoadZip(const char *mount, const QByteArray &data)
{
  if (!omedit_worker_ready()) return -1;
  int id = omedit_post_vfs_load_zip(mount, data.constData(), data.size());
  omcWorkerWaitReply(id);
  return omedit_take_vfs_written(id);
}

// Worker-VFS directory listing (WASI fd_readdir), backing QDir over worker paths.
// Returns the immediate child names of dir; directories carry a trailing '/'.
EM_JS(int, omedit_post_vfs_list, (const char *path), {
  return Module.__omcPostCall({ cmd: "vfsList", path: UTF8ToString(path) });
});
EM_JS(char *, omedit_take_vfs_list, (int id), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  const entries = (r && r.entries) || [];
  const s = entries.map(e => e.name + (e.isDir ? "/" : "")).join("\n");
  const len = lengthBytesUTF8(s) + 1;
  const ptr = _malloc(len);
  stringToUTF8(s, ptr, len);
  return ptr;
});

QStringList omcWorkerListDir(const char *path) {
  QStringList out;
  if (!omedit_worker_ready()) return out;
  int id = omedit_post_vfs_list(path);
  omcWorkerWaitReply(id);
  char *p = omedit_take_vfs_list(id);
  if (!p) return out;
  QString s = QString::fromUtf8(p);
  free(p);
  if (!s.isEmpty()) out = s.split('\n', Qt::SkipEmptyParts);
  return out;
}

// Copy a worker-VFS file into the page MEMFS at the same path, for readers that
// use raw C stdio (fopen) instead of QFile — e.g. OMPlot's .mat/.csv readers,
// which the QAbstractFileEngine cannot intercept. Returns true if staged.
EM_JS(int, omedit_stage_into_memfs, (int id, const char *path), {
  const r = Module.__omcReplies[id] || {};
  delete Module.__omcReplies[id];
  delete Module.__omcCallPromises[id];
  const bytes = r && r.bytes;
  if (!bytes) return 0;
  const p = UTF8ToString(path);
  try {
    const slash = p.lastIndexOf("/");
    if (slash > 0) FS.mkdirTree(p.substring(0, slash));
    FS.writeFile(p, bytes);
    return 1;
  } catch (e) { return 0; }
});

bool omcWorkerStageFile(const char *path) {
  if (!omedit_worker_ready()) return false;
  int id = omedit_post_vfs_get(path);
  omcWorkerWaitReply(id);
  return omedit_stage_into_memfs(id, path) != 0;
}
#endif // __EMSCRIPTEN__

#if !defined(__EMSCRIPTEN__)
// omc runs in-process on the UI thread, so a long compile would freeze the GUI.
// omc invokes this at every cancel check (System.checkCancel); it hands the
// thread back to Qt so the Cancel click is delivered (flipping the flag omc then
// reads) and progress repaints. Rate-limited — checkCancel fires per class.
// Reentering omc is prevented by OMCLongOperation disabling all UI but Cancel.
// Reflect the compiler's last-reported progress (read via the backend getters)
// on the status bar while an in-process op is in flight. Tracks whether it was
// the one that made the bar visible so the scope can restore it on completion.
static bool g_omcNativeOwnsBar = false;
static void omcDriveNativeProgress()
{
  MainWindow *w = MainWindow::instance();
  if (!w || !w->getProgressBar() || !w->getStatusBar()) return;
#if defined(OMC_RUST_ABI)
  int phase = omc_compiler_progress_phase();
  int permille = omc_compiler_progress_permille();
  // The Rust runtime has no message channel yet, so the phase label is all there is.
  const QString label = omcPhaseLabel(phase);
#else
  int phase = System_progressPhase();
  int permille = System_progressPermille();
  // A step that names itself, e.g. which FMU platform is being built, says more
  // than the generic phase label.
  const char *message = System_progressMessage();
  const QString label = (message && *message) ? QString::fromUtf8(message) : omcPhaseLabel(phase);
#endif
  if (phase == 0) return; // nothing reported yet
  QProgressBar *bar = w->getProgressBar();
  if (!bar->isVisible()) {
    g_omcNativeOwnsBar = true;
    w->showProgressBar();
  }
  if (permille < 0) {
    bar->setRange(0, 0); // indeterminate spinner
  } else {
    bar->setRange(0, 1000);
    bar->setValue(permille);
  }
  w->getStatusBar()->showMessage(label);
}

static void omcClearNativeProgress()
{
  if (!g_omcNativeOwnsBar) return;
  g_omcNativeOwnsBar = false;
  MainWindow *w = MainWindow::instance();
  if (!w || !w->getProgressBar() || !w->getStatusBar()) return;
  w->hideProgressBar();
  w->getProgressBar()->setRange(0, 100);
  w->getStatusBar()->clearMessage();
}

extern "C" void omedit_pump_events()
{
  static QElapsedTimer sLastPump;
  if (sLastPump.isValid() && sLastPump.elapsed() < 40) {
    return;
  }
  sLastPump.restart();
  omcDriveNativeProgress();
  QCoreApplication::processEvents();
}

static void omedit_set_pump(bool install)
{
#if defined(OMC_RUST_ABI)
  omc_compiler_set_pump_callback(install ? omedit_pump_events : nullptr);
#else
  System_setPumpCallback(install ? omedit_pump_events : nullptr);
#endif
}
#endif // !__EMSCRIPTEN__

static int g_omcLongOperationDepth = 0;

/*!
 * \brief OMCLongOperation::OMCLongOperation
 */
OMCLongOperation::OMCLongOperation()
{
  g_omcLongOperationDepth++;
#if !defined(__EMSCRIPTEN__)
  if (g_omcLongOperationDepth > 1) {
    return;
  }
#if defined(OMC_RUST_ABI)
  omc_compiler_clear_cancel();
#else
  System_clearCancel();
#endif
  omedit_set_pump(true);
  if (MainWindow::instance()) {
    MainWindow::instance()->setOmcOperationRunning(true);
  }
  // Delayed so a quick operation never flashes the button. The UI-disable above
  // is immediate — the pump can fire before this fires.
  mShowCancelButtonTimer.setSingleShot(true);
  QObject::connect(&mShowCancelButtonTimer, &QTimer::timeout, []() {
    if (MainWindow::instance()) MainWindow::instance()->showCancelOperationButton(true);
  });
  mShowCancelButtonTimer.start(100);
#endif
}

/*!
 * \brief OMCLongOperation::~OMCLongOperation
 */
OMCLongOperation::~OMCLongOperation()
{
  g_omcLongOperationDepth--;
#if !defined(__EMSCRIPTEN__)
  if (g_omcLongOperationDepth > 0) {
    return;
  }
  mShowCancelButtonTimer.stop();
  omedit_set_pump(false);
  omcClearNativeProgress();
  if (MainWindow::instance()) {
    MainWindow::instance()->setOmcOperationRunning(false);
  }
#endif
}

/*!
 * \brief OMCProxy::simulationProgress
 * \return The in-process simulation's progress in permille, or -1 when no simulation reports it.
 */
int OMCProxy::simulationProgress()
{
#if defined(__EMSCRIPTEN__)
  const int phase = omedit_progress_phase();
  const int permille = omedit_progress_permille();
#elif defined(OMC_RUST_ABI)
  const int phase = omc_compiler_progress_phase();
  const int permille = omc_compiler_progress_permille();
#else
  const int phase = System_progressPhase();
  const int permille = System_progressPermille();
#endif
  return phase == 5 ? permille : -1;
}

/*!
 * \class OMCProxy
 * \brief Interface to send commands to OpenModelica Compiler.
 */
/*!
 * \brief OMCProxy::OMCProxy
 * \param threadData
 * \param pParent
 */
OMCProxy::OMCProxy(threadData_t* threadData, QWidget *pParent)
  : QObject(pParent), mHasInitialized(false), mResult(""), mTotalOMCCallsTime(0.0)
{
  mCurrentCommandIndex = -1;
  // OMC Commands Logger Widget
  mpOMCLoggerWidget = new QWidget;
  mpOMCLoggerWidget->resize(640, 480);
  mpOMCLoggerWidget->setWindowIcon(QIcon(":/Resources/icons/console.svg"));
  mpOMCLoggerWidget->setWindowTitle(QString(Helper::applicationName).append(" - ").append(Helper::OpenModelicaCompilerCLI));
  // OMC Logger textbox
  mpOMCLoggerTextBox = new OutputPlainTextEdit;
  mpOMCLoggerTextBox->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOn);
  mpOMCLoggerTextBox->setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOn);
  mpOMCLoggerTextBox->setReadOnly(true);
  mpOMCLoggerTextBox->setLineWrapMode(QPlainTextEdit::WidgetWidth);
  mpOMCLoggerTextBox->setUseTimer(false);
  mpOMCLoggerTextBox->setFont(QFont(Helper::monospacedFontInfo.family()));
  mpExpressionTextBox = new CustomExpressionBox(this);
  connect(mpExpressionTextBox, &CustomExpressionBox::returnPressed, this, &OMCProxy::sendCustomExpression);
  mpOMCLoggerSendButton = new QPushButton(Helper::send);
  connect(mpOMCLoggerSendButton, &QPushButton::clicked, this, &OMCProxy::sendCustomExpression);
  // Set the OMC Logger widget Layout
  QHBoxLayout *pHorizontalLayout = new QHBoxLayout;
  pHorizontalLayout->setContentsMargins(0, 0, 0, 0);
  pHorizontalLayout->addWidget(mpExpressionTextBox);
  pHorizontalLayout->addWidget(mpOMCLoggerSendButton);
  QVBoxLayout *pVerticalalLayout = new QVBoxLayout;
  pVerticalalLayout->setContentsMargins(1, 1, 1, 1);
  pVerticalalLayout->addWidget(mpOMCLoggerTextBox);
  pVerticalalLayout->addLayout(pHorizontalLayout);
  mpOMCLoggerWidget->setLayout(pVerticalalLayout);
  mpOMCLoggerWidget->installEventFilter(this);
  if (MainWindow::instance()->isDebug()) {
    // OMC Diff widget
    mpOMCDiffWidget = new QWidget;
    mpOMCDiffWidget->resize(640, 480);
    mpOMCDiffWidget->setWindowIcon(QIcon(":/Resources/icons/console.svg"));
    mpOMCDiffWidget->setWindowTitle(QString(Helper::applicationName).append(" - ").append(tr("OMC Diff")));
    mpOMCDiffBeforeLabel = new Label(tr("Before"));
    mpOMCDiffBeforeTextBox = new QPlainTextEdit;
    mpOMCDiffAfterLabel = new Label(tr("After"));
    mpOMCDiffAfterTextBox = new QPlainTextEdit;
    mpOMCDiffMergedLabel = new Label(tr("Merged"));
    mpOMCDiffMergedTextBox = new QPlainTextEdit;
    // Set the OMC Diff widget Layout
    QGridLayout *pOMCDiffWidgetLayout = new QGridLayout;
    pOMCDiffWidgetLayout->addWidget(mpOMCDiffBeforeLabel, 0, 0);
    pOMCDiffWidgetLayout->addWidget(mpOMCDiffAfterLabel, 0, 1);
    pOMCDiffWidgetLayout->addWidget(mpOMCDiffBeforeTextBox, 1, 0);
    pOMCDiffWidgetLayout->addWidget(mpOMCDiffAfterTextBox, 1, 1);
    pOMCDiffWidgetLayout->addWidget(mpOMCDiffMergedLabel, 2, 0, 1, 2);
    pOMCDiffWidgetLayout->addWidget(mpOMCDiffMergedTextBox, 3, 0, 1, 2);
    mpOMCDiffWidget->setLayout(pOMCDiffWidgetLayout);
  }
  mUnitConversionList.clear();
  mDerivedUnitsMap.clear();
  setLoggingEnabled(true);
  mLibrariesBrowserAdditionCommandsList << "loadFile"
                                      << "loadFiles"
                                      << "loadEncryptedPackage"
                                      << "loadString"
                                      << "loadFileInteractive"
                                      << "loadFileInteractiveQualified"
                                      << "loadModel"
                                      << "newModel"
                                      << "createModel";
  mLibrariesBrowserDeletionCommandsList << "deleteClass"
                                      << "clear"
                                      << "clearProgram";
  mLoadModelError = false;
  //start the server
  if(!initializeOMC(threadData)) {  // if we are unable to start OMC. Exit the application.
    MainWindow::instance()->setExitApplicationStatus(true);
    return;
  }
}

/*!
 * \brief OMCProxy::~OMCProxy
 * Deletes the OMSC logger widget and OMC diff widget if there is any.
 */
OMCProxy::~OMCProxy()
{
  // delete the logger widget
  delete mpOMCLoggerWidget;
  if (MainWindow::instance()->isDebug()) {
    delete mpOMCDiffWidget;
  }
}

/*!
 * \brief OMCProxy::eventFilter
 * Handles the close event of OMC logger widget and saves its geometry.
 * \param pObject
 * \param pEvent
 * \return
 */
bool OMCProxy::eventFilter(QObject *pObject, QEvent *pEvent)
{
  if (pObject != mpOMCLoggerWidget) {
    return QObject::eventFilter(pObject, pEvent);
  }

  QWidget *pOMCLoggerWidget = qobject_cast<QWidget*>(pObject);
  if (pOMCLoggerWidget && pEvent->type() == QEvent::Close) {
    // save the geometry
    if (OptionsDialog::instance()->getGeneralSettingsPage()->getPreserveUserCustomizations()) {
      Utilities::getApplicationSettings()->setValue("OMCLoggerWidget/geometry", pOMCLoggerWidget->saveGeometry());
    }
    return true;
  }
  return QObject::eventFilter(pObject, pEvent);
}

/*!
  Puts the previous send OMC command in the send command text box.\n
  Invoked by the up arrow key.
  */
void OMCProxy::getPreviousCommand()
{
  if (mCommandsList.isEmpty()) {
    return;
  }

  mCurrentCommandIndex -= 1;
  if (mCurrentCommandIndex > -1) {
    mpExpressionTextBox->setText(mCommandsList.at(mCurrentCommandIndex));
  } else {
    mCurrentCommandIndex += 1;
  }
}

/*!
  Puts the most recently send OMC command in the send command text box.
  Invoked by the down arrow key.
  */
void OMCProxy::getNextCommand()
{
  if (mCommandsList.isEmpty()) {
    return;
  }

  mCurrentCommandIndex += 1;
  if (mCurrentCommandIndex < mCommandsList.count()) {
    mpExpressionTextBox->setText(mCommandsList.at(mCurrentCommandIndex));
  } else {
    mCurrentCommandIndex -= 1;
  }
}

/*!
  Initializes the OpenModelica Compiler binary.\n
  Creates the omeditcommunication.log & omeditcommands.mos files.
  \return status - returns true if initialization is successful otherwise false.
  */
bool OMCProxy::initializeOMC(threadData_t *threadData)
{
  /* create the tmp path */
  QString& tmpPath = Utilities::tempDirectory();
  // On the web nothing can read the log files, so do not write them.
#if !defined(__EMSCRIPTEN__)
  /* create a file to write OMEdit communication log */
  QString communicationLogFilePath = QString("%1omeditcommunication.log").arg(tmpPath);
#ifdef Q_OS_WIN
  mpCommunicationLogFile = _wfopen((wchar_t*)communicationLogFilePath.utf16(), L"w");
#else
  mpCommunicationLogFile = fopen(communicationLogFilePath.toUtf8().constData(), "w");
#endif
  /* create a file to write OMEdit commands */
  QString commandsLogFilePath = QString("%1omeditcommands.mos").arg(tmpPath);
#ifdef Q_OS_WIN
  mpCommandsLogFile = _wfopen((wchar_t*)commandsLogFilePath.utf16(), L"w");
#else
  mpCommandsLogFile = fopen(commandsLogFilePath.toUtf8().constData(), "w");
#endif
  // Unbuffered: a crash mid-startup still leaves the last command on disk.
  if (mpCommunicationLogFile) setvbuf(mpCommunicationLogFile, NULL, _IONBF, 0);
  if (mpCommandsLogFile) setvbuf(mpCommandsLogFile, NULL, _IONBF, 0);
#endif
  // read the locale
  QSettings *pSettings = Utilities::getApplicationSettings();
  QLocale settingsLocale = QLocale(pSettings->value("language").toString());
  settingsLocale = settingsLocale.name() == "C" ? QLocale::system() : settingsLocale;
#if defined(__EMSCRIPTEN__)
  // omc runs in the Web Worker: spawn + initialise it instead of an in-process
  // MMC runtime. The loadModel callback comes with the worker replies (see
  // omcWorkerWaitReply); the plot callback is a TODO. threadData is null here.
  (void) settingsLocale;
  {
    char *initErr = omedit_worker_init();
    QString initError = QString::fromUtf8(initErr);
    free(initErr);
    if (!initError.isEmpty()) {
      fprintf(stderr, "OMEdit: omc worker init failed: %s\n", initError.toUtf8().constData());
      return false;
    }
  }
  mpOMCInterface = new OMCInterface(threadData);
#else
  void *args = mmc_mk_nil();
  QString locale = "+locale=" + settingsLocale.name();
  args = mmc_mk_cons(mmc_mk_scon(locale.toUtf8().constData()), args);
  // initialize garbage collector
  omc_System_initGarbageCollector(NULL);
  MMC_TRY_TOP_INTERNAL()
  omc_Main_init(threadData, args);
  threadData->plotClassPointer = MainWindow::instance();
  threadData->plotCB = MainWindow::PlotCallbackFunction;
  threadData->loadModelClassPointer = MainWindow::instance();
  threadData->loadModelCB = MainWindow::LoadModelCallbackFunction;
  MMC_CATCH_TOP(return false;)
  mpOMCInterface = new OMCInterface(threadData);
#endif
  connect(mpOMCInterface, &OMCInterface::logCommand, this, QOverload<QString>::of(&OMCProxy::logCommand));
  connect(mpOMCInterface, &OMCInterface::logResponse, this, [this](QString command, QString response, double elapsed) { logResponse(command, response, elapsed); });
  connect(mpOMCInterface, &OMCInterface::throwException, this, &OMCProxy::showException);
  mHasInitialized = true;
  setOMEditDebugFlag();
  // get OpenModelica version
  QString version = getVersion();
  Helper::OpenModelicaVersion = version;
  // set users guide version
  QString versionShort;
  int dots = 0;
  for (int i=0; i < version.length(); i++) {
    if (version.at(i).isDigit()) {
      versionShort.append(version.at(i));
    } else if (version.at(i) == '.') {
      dots++;
      if (dots > 1) {
        break;
      }
      versionShort.append(version.at(i));
    }
  }
  Helper::OpenModelicaUsersGuideVersion = versionShort;
  // set OpenModelicaHome variable
  Helper::OpenModelicaHome = mpOMCInterface->getInstallationDirectoryPath().replace("\\", "/");
  // set ModelicaPath variale
  Helper::ModelicaPath = getModelicaPath();
#if defined(_WIN32)
  MMC_TRY_TOP_INTERNAL()
  omc_Main_setWindowsPaths(threadData, mmc_mk_scon(Helper::OpenModelicaHome.toUtf8().constData()));
  MMC_CATCH_TOP()
#endif
  /* set the tmp directory as the working directory */
  changeDirectory(tmpPath);
  // set the user home directory variable.
  Helper::userHomeDirectory = getHomeDirectoryPath();
#if defined(__EMSCRIPTEN__)
  // wasm-jit is the worker's simulation target; MSL isn't bundled, so fetch it
  // before loadSystemLibraries runs.
  setCommandLineOptions("--simCodeTarget=wasm-jit");
  updatePackageIndex();
  installPackage("Modelica", "", false);
#endif
  return true;
}

/*!
 * \brief OMCProxy::quitOMC
 * Quits the OpenModelica Compiler.\n
 * Closes the log files.
 * \see startServer
 */
void OMCProxy::quitOMC()
{
  sendCommand("quit()");
  if (mpCommunicationLogFile) {
    fclose(mpCommunicationLogFile);
  }
  if (mpCommandsLogFile) {
    fclose(mpCommandsLogFile);
  }
}

/*!
 * \brief OMCProxy::sendCommand
 * Sends the user commands to OMC.
 * \param expression - is used to send command as a string.
 */
void OMCProxy::sendCommand(const QString expression, bool saveToHistory)
{
  // write command to the commands log.
  QElapsedTimer commandTime;
  commandTime.start();
  logCommand(expression, saveToHistory);
  // TODO: Call this in a thread that loops over received messages? Avoid MMC_TRY_TOP all the time, etc
  void *reply_str = NULL;
  threadData_t *threadData = mpOMCInterface->threadData;

  MMC_TRY_TOP_INTERNAL()

  MMC_TRY_STACK()

#if defined(__EMSCRIPTEN__)
  // String command path routed to the omc Web Worker (no in-process MMC).
  (void) reply_str;
  (void) threadData;
  {
    char *r = omedit_worker_eval(expression.toUtf8().constData());
    mResult = QString::fromUtf8(r);
    free(r);
    // Surface a worker-level failure (omc trapped, or the bridge threw). omc's
    // stderr is invisible on the web and its Error buffer is unreadable after a
    // trap, so this is the only place these reach the user.
    char *werr = omedit_take_last_eval_error();
    QString workerError = QString::fromUtf8(werr);
    free(werr);
    if (!workerError.isEmpty()) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, workerError, Helper::scriptingKind, Helper::errorLevel));
    }
    if (expression == "quit()") {
      return;
    }
  }
#else
  if (!omc_Main_handleCommand(threadData, mmc_mk_scon(expression.toUtf8().constData()), &reply_str)) {
    if (expression == "quit()") {
      return;
    }
    exitApplication();
  }
  mResult = MMC_STRINGDATA(reply_str);
#endif
  double elapsed = (double)commandTime.elapsed() / 1000.0;
  logResponse(expression, mResult.trimmed(), elapsed, saveToHistory);

  /* Check if any custom command updates the program.
   * saveToHistory is true for custom commands.
   * Fixes issue #8052
   */
  if (saveToHistory) {
    try {
      FlatModelica::Expression exp = FlatModelica::Expression::parse(expression);

      if (mLibrariesBrowserAdditionCommandsList.contains(exp.functionName())) {
        MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->loadDependentLibraries(getClassNames());
      } else if (mLibrariesBrowserDeletionCommandsList.contains(exp.functionName())) {
        if (exp.functionName().compare(QStringLiteral("deleteClass")) == 0) {
          if (exp.args().size() > 0) {
            LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(exp.arg(0).toQString());
            if (pLibraryTreeItem) {
              MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->unloadClass(pLibraryTreeItem, false, false);
            }
          }
        } else {
          int i = 0;
          while (i < MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->getRootLibraryTreeItem()->childrenSize()) {
            LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->getRootLibraryTreeItem()->child(i);
            if (pLibraryTreeItem && pLibraryTreeItem->isModelica()) {
              MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->unloadClass(pLibraryTreeItem, false, false);
              i = 0;  //Restart iteration
            } else {
              i++;
            }
          }
        }
      }
    } catch (const std::exception &e) {
      showException(QString("Error parsing expression: %1.").arg(e.what()));
    }
  }

  MMC_ELSE()
    mResult = "";
    fprintf(stderr, "Stack overflow detected and was not caught.\nSend us a bug report at https://trac.openmodelica.org/OpenModelica/newticket\n    Include the following trace:\n");
    printStacktraceMessages();
    fflush(NULL);
  MMC_CATCH_STACK()

  MMC_CATCH_TOP(mResult = "");
}

/*!
  Sets the command result.
  \param value the command result.
  */
void OMCProxy::setResult(QString value)
{
  mResult = value;
}

/*!
  Returns the result obtained from OMC.
  \return the command result.
  */
QString OMCProxy::getResult()
{
  return mResult.trimmed();
}

/*!
 * \brief OMCProxy::logCommand
 * Writes OMC command in OMC Logger window.
 * Writes the command to the omeditcommunication.log file.
 * Writes the command to the omeditcommands.mos file.
 * \param command - the command to write
 * \param saveToHistory
 */
void OMCProxy::logCommand(QString command, bool saveToHistory)
{
  if (isLoggingEnabled()) {
    if (saveToHistory || MainWindow::instance()->isDebug()) {
      // insert the command to the logger window.
      QFont font = mpOMCLoggerTextBox->font();
      font.setBold(true);
      QTextCharFormat format;
      format.setFont(font);
      mpOMCLoggerTextBox->appendOutput(command + "\n", format);
      if (saveToHistory) {
        // add the expression to commands list
        mCommandsList.append(command);
        // set the current command index.
        mCurrentCommandIndex = mCommandsList.count();
        mpExpressionTextBox->setText("");
      }
    }
    // write the log to communication log file
    if (mpCommunicationLogFile) {
      fputs(QString("%1 %2\n").arg(command, QTime::currentTime().toString("hh:mm:ss:zzz")).toUtf8().constData(), mpCommunicationLogFile);
    }
    // write commands mos file
    if (mpCommandsLogFile) {
      if (command.compare("quit()") == 0) {
        fputs(QString("%1;\n").arg(command).toUtf8().constData(), mpCommandsLogFile);
      } else {
        fputs(QString("%1; getErrorString();\n").arg(command).toUtf8().constData(), mpCommandsLogFile);
      }
    }
    // flush the logs if --Debug=true
    if (MainWindow::instance()->isDebug()) {
      fflush(NULL);
    }
  }
}

/*!
 * \brief OMCProxy::logResponse
 * Writes OMC response in OMC Logger window.
 * Writes the response to the omeditcommunication.log file.
 * \param response - the response to write
 * \param elapsed - the elapsed time in seconds.
 * \param customCommand - true makes sure the response is logged regardless of debug flag.
 */
void OMCProxy::logResponse(QString command, QString response, double elapsed, bool customCommand)
{
  if (isLoggingEnabled()) {
    if (customCommand || MainWindow::instance()->isDebug()) {
      // insert the response to the logger window.
      mpOMCLoggerTextBox->appendOutput(response + "\n\n");
    }
    // write the log to communication log file
    if (mpCommunicationLogFile) {
      const QString firstLine = command.left(command.indexOf('\n'));
      mTotalOMCCallsTime += elapsed;
      fputs(QString("%1 %2\n").arg(response).arg(QTime::currentTime().toString("hh:mm:ss:zzz")).toUtf8().constData(), mpCommunicationLogFile);
      fputs(QString("#s#; %1; %2; \'%3\'\n\n").arg(QString::number(elapsed, 'f', 6)).arg(QString::number(mTotalOMCCallsTime, 'f', 6)).arg(firstLine).toUtf8().constData(), mpCommunicationLogFile);
    }
    // flush the logs if --Debug=true
    if (MainWindow::instance()->isDebug()) {
      fflush(NULL);
    }
  }
}

/*!
 * \brief Writes the exception to MessagesWidget.
 * \param exception
 */
void OMCProxy::showException(QString exception)
{
  MessageItem messageItem(MessageItem::Modelica, exception, Helper::scriptingKind, Helper::errorLevel);
  MessagesWidget::instance()->addGUIMessage(messageItem);
  printMessagesStringInternal();
}

/*!
  Opens the OMC Logger widget.
  */
void OMCProxy::openOMCLoggerWidget()
{
  mpExpressionTextBox->setFocus(Qt::ActiveWindowFocusReason);
  /* restore the window geometry. */
  if (OptionsDialog::instance()->getGeneralSettingsPage()->getPreserveUserCustomizations()
      && Utilities::getApplicationSettings()->contains("OMCLoggerWidget/geometry")) {
    mpOMCLoggerWidget->restoreGeometry(Utilities::getApplicationSettings()->value("OMCLoggerWidget/geometry").toByteArray());
  }
  mpOMCLoggerWidget->show();
  mpOMCLoggerWidget->raise();
  mpOMCLoggerWidget->activateWindow();
  mpOMCLoggerWidget->setWindowState(mpOMCLoggerWidget->windowState() & (~Qt::WindowMinimized | Qt::WindowActive));
}

/*!
  Sends the command written in the OMC Logger textbox.
  */
void OMCProxy::sendCustomExpression()
{
  if (mpExpressionTextBox->text().isEmpty())
    return;

  sendCommand(mpExpressionTextBox->text(), true);
  mpExpressionTextBox->setText("");
}

/*!
 * \brief OMCProxy::openOMCDiffWidget
 * Opens the OMC Diff widget.
 */
void OMCProxy::openOMCDiffWidget()
{
  if (MainWindow::instance()->isDebug()) {
    mpOMCDiffBeforeTextBox->setFocus(Qt::ActiveWindowFocusReason);
    mpOMCDiffWidget->show();
    mpOMCDiffWidget->raise();
    mpOMCDiffWidget->activateWindow();
    mpOMCDiffWidget->setWindowState(mpOMCDiffWidget->windowState() & (~Qt::WindowMinimized | Qt::WindowActive));
  }
}

/*!
  Removes the OMC object reference file. We only call this method when we are unable to connect to OMC.\n
  In normal case OMCProxy::stopServer will delete that file.
  */
void OMCProxy::removeObjectRefFile()
{
  QFile::remove(mObjectRefFile);
}

/*!
  Removes the OMC object reference file.\n
  Shows an error message that OMEdit connection with OMC is lost and exit the application.
  \see OMCProxy::removeObjectRefFile()
  */
void OMCProxy::exitApplication()
{
  removeObjectRefFile();
  QMessageBox::critical(MainWindow::instance(), QString(Helper::applicationName).append(" - ").append(Helper::error),
                        QString(tr("Connection with the OpenModelica Compiler has been lost."))
                        .append("\n\n").append(Helper::applicationName).append(" will close."), QMessageBox::Ok);
  exit(EXIT_FAILURE);
}

/*!
 * \brief OMCProxy::getErrorString
 * Returns the OMC error string.\n
 * \param warningsAsErrors
 * \return the error string.
 * \deprecated Use printMessagesStringInternal(). Now used where we want to consume the error message without showing it to user.
 */
QString OMCProxy::getErrorString(bool warningsAsErrors)
{
  return mpOMCInterface->getErrorString(warningsAsErrors);
}

/*!
 * \brief OMCProxy::evaluateConstant
 * Evaluates a fully qualified name in the scripting environment and returns its value,
 * e.g. Modelica.Constants.eps gives 2.220446049250313e-16.
 * Used for names that are not elements of the model at hand, like a constant declared
 * somewhere else in the library.
 * \param name
 * \return the value as a Modelica literal, or an empty string if the name has no value.
 */
QString OMCProxy::evaluateConstant(const QString &name)
{
  /* Only a dotted sequence of identifiers is evaluated so that the scripting environment
   * is never handed anything but a name.
   */
  static QRegularExpression qualifiedName("^[A-Za-z_][A-Za-z0-9_]*(\\.[A-Za-z_][A-Za-z0-9_]*)*$");
  if (!qualifiedName.match(name).hasMatch()) {
    return "";
  }
  sendCommand(name);
  const QString result = getResult().trimmed();
  if (result.isEmpty()) {
    /* A name that has no value leaves an error behind. Consume it since the caller
     * handles the name as unknown instead of showing the error to the user.
     */
    getErrorString();
  }
  return result;
}

/*!
 * \brief OMCProxy::printMessagesStringInternal
 * Gets the errors by using the getMessagesStringInternal API.
 * Reads all the errors and add them to the Messages Browser.
 * \see MessagesWidget::addGUIMessage
 * \return true if there are any errors otherwise false.
 */
bool OMCProxy::printMessagesStringInternal()
{
  MainWindow::instance()->printStandardOutAndErrorFilesMessages();
  // read errors
  int errorsSize = getMessagesStringInternal();
  bool returnValue = errorsSize > 0 ? true : false;

  /* Loop in reverse order since getMessagesStringInternal returns error messages in reverse order. */
  for (int i = errorsSize; i > 0 ; i--) {
    setCurrentError(i);
    const int errorId = getErrorId();
    if (errorId == 371 || errorId == 372 || errorId == 373) {
      mLoadModelError = true;
    }
    MessageItem messageItem(MessageItem::Modelica, getErrorFileName(), getErrorReadOnly(), getErrorLineStart(), getErrorColumnStart(), getErrorLineEnd(),
                            getErrorColumnEnd(), getErrorMessage(), getErrorKind(), getErrorLevel());
    MessagesWidget::instance()->addGUIMessage(messageItem);
  }
  return returnValue;
}

/*!
  Retrieves the list of errors from OMC
  \return size of errors
  */
int OMCProxy::getMessagesStringInternal()
{
  // getMessagesStringInternal() is quite slow, check if there are any messages first.
  auto res = mpOMCInterface->countMessages();

  if (res.numMessages || res.numErrors || res.numWarnings) {
    sendCommand("errors:=getMessagesStringInternal()");
    sendCommand("size(errors,1)");
    return getResult().toInt();
  }

  return 0;
}

/*!
  Sets the current error.
  \param int the error index
  */
void OMCProxy::setCurrentError(int errorIndex)
{
  sendCommand("currentError:=errors[" + QString::number(errorIndex) + "]");
}

/*!
  Gets the error file name from current error.
  \return the error file name
  */
QString OMCProxy::getErrorFileName()
{
  // Older omc versions name the field filename, newer ones fileName.
  // Reading the whole record avoids an error for the other name.
  static const QRegularExpression fileNameField("\\bfile[nN]ame = (\"(?:[^\"\\\\]|\\\\.)*\")");
  sendCommand("currentError.info");
  QString file = StringHandler::unparse(fileNameField.match(getResult()).captured(1));
  if (file.compare("<interactive>") == 0)
    return "";
  else
    return file;
}

/*!
  Gets the error read only state from current error.
  \return the error read only state
  */
bool OMCProxy::getErrorReadOnly()
{
  sendCommand("currentError.info.readonly");
  return StringHandler::unparseBool(StringHandler::unparse(getResult()));
}

/*!
  Gets the error line start index from current error.
  \return the error line start index
  */
int OMCProxy::getErrorLineStart()
{
  sendCommand("currentError.info.lineStart");
  return getResult().toInt();
}

/*!
  Gets the error column start index from current error.
  \return the error column start index
  */
int OMCProxy::getErrorColumnStart()
{
  sendCommand("currentError.info.columnStart");
  return getResult().toInt();
}

/*!
  Gets the error line end index from current error.
  \return the error line end index
  */
int OMCProxy::getErrorLineEnd()
{
  sendCommand("currentError.info.lineEnd");
  return getResult().toInt();
}

/*!
  Gets the error column end index from current error.
  \return the error column end index
  */
int OMCProxy::getErrorColumnEnd()
{
  sendCommand("currentError.info.columnEnd");
  return getResult().toInt();
}

/*!
  Gets the error message from current error.
  \return the error message
  */
QString OMCProxy::getErrorMessage()
{
  sendCommand("currentError.message");
  return StringHandler::unparse(getResult());
}

/*!
  Gets the error kind from current error.
  \return the error kind
  */
QString OMCProxy::getErrorKind()
{
  sendCommand("currentError.kind");
  return getResult();
}

/*!
  Gets the error level from current error.
  \return the error level
  */
QString OMCProxy::getErrorLevel()
{
  sendCommand("currentError.level");
  return getResult();
}

/*!
 * \brief OMCProxy::getErrorId
 * Gets the current error id.
 * \return
 */
int OMCProxy::getErrorId()
{
  sendCommand("currentError.id");
  return getResult().toInt();
}

/*!
  Gets the OMC version. On Linux it also return the revision number as well.
  \return the version
  */
QString OMCProxy::getVersion(QString className)
{
  return mpOMCInterface->getVersion(className);
}

/*!
 * \brief OMCProxy::loadSystemLibraries
 * Loads the Modelica System Libraries.\n
 * Reads the omedit.ini file to get the libraries to load.
 * \param libraries
 */
void OMCProxy::loadSystemLibraries(const QVector<QPair<QString, QString> > libraries)
{
  if (MainWindow::instance()->isTestsuiteRunning()) {
    QPair<QString, QString> library;
    foreach (library, libraries) {
      loadModel(library.first, library.second, true, "", true);
    }
  } else {
    const bool loadLatestModelica = OptionsDialog::instance()->getLibrariesPage()->getLoadLatestModelicaCheckbox()->isChecked();
    if (loadLatestModelica) {
      loadModel("Modelica", "default");
    }
    QSettings *pSettings = Utilities::getApplicationSettings();
    pSettings->beginGroup("libraries");
    const QStringList librariesList = pSettings->childKeys();
    pSettings->endGroup();
    foreach (QString lib, librariesList) {
      QString version = pSettings->value("libraries/" + lib).toString();
      if (loadLatestModelica && (lib.compare(QStringLiteral("Modelica")) == 0 || lib.compare(QStringLiteral("ModelicaServices")) == 0 || lib.compare(QStringLiteral("Complex")) == 0)) {
        QString msg = tr("Skip loading <b>%1</b> version <b>%2</b> since latest version is already loaded because of the setting <b>Load latest Modelica version on startup</b>.").arg(lib, version);
        MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::notificationLevel);
        MessagesWidget::instance()->addGUIMessage(messageItem);
      } else {
        if (lib.compare(QStringLiteral("OpenModelica")) == 0) {
          LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
          LibraryTreeItem *pLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(lib);
          if (!pLibraryTreeItem) {
#if !defined(__EMSCRIPTEN__)
            SplashScreen::instance()->showMessage(QString("%1 %2").arg(Helper::loading, lib), Qt::AlignRight, Qt::white);
#endif
            pLibraryTreeModel->createLibraryTreeItem(lib, pLibraryTreeModel->getRootLibraryTreeItem(), true, true, true);
          }
        } else {
          loadModel(lib, version, true, "", true);
        }
      }
    }
    OptionsDialog::instance()->readLibrariesSettings();
  }
}

/*!
 * \brief OMCProxy::loadUserLibraries
 * Loads the Modelica User Libraries.
 * Reads the omedit.ini file to get the libraries to load.
 */
void OMCProxy::loadUserLibraries()
{
  if (!MainWindow::instance()->isTestsuiteRunning()) {
    QSettings *pSettings = Utilities::getApplicationSettings();
    pSettings->beginGroup("userlibraries");
    QStringList libraries = pSettings->childKeys();
    pSettings->endGroup();
    foreach (QString lib, libraries) {
      QString encoding = pSettings->value("userlibraries/" + lib).toString();
      QString fileName = QUrl::fromPercentEncoding(QByteArray(lib.toUtf8().constData()));
      MainWindow::instance()->getLibraryWidget()->openFile(fileName, encoding);
    }
  }
}

/*!
 * \brief OMCProxy::getClassNames
 * Gets the list of classes from OMC.
 * \param className - is the name of the class whose sub classes are retrieved.
 * \param recursive - recursively retrieve all the sub classes.
 * \param qualified - returns the class names as qualified path.
 * \param sort
 * \param builtin
 * \param showProtected - returns the protected classes as well.
 * \return
 */
QStringList OMCProxy::getClassNames(QString className, bool recursive, bool qualified, bool sort, bool builtin, bool showProtected, bool includeConstants)
{
  return mpOMCInterface->getClassNames(className, recursive, qualified, sort, builtin, showProtected, includeConstants);
}

/*!
  Searches the list of classes from OMC.
  \param searchText - is the text to search for.
  \param findInText - tells to look for the searchText inside Modelica Text also.
  \return the list of searched classes.
  */
QStringList OMCProxy::searchClassNames(QString searchText, bool findInText)
{
  return mpOMCInterface->searchClassNames(searchText, findInText);
}

/*!
  Gets the information about the class.
  \param className - is the name of the class whose information is retrieved.
  \return the class information list.
  */
OMCInterface::getClassInformation_res OMCProxy::getClassInformation(QString className)
{
  OMCInterface::getClassInformation_res classInformation = mpOMCInterface->getClassInformation(className);
  QString comment = classInformation.comment.replace("\\\"", "\"");
  comment = makeDocumentationUriToFileName(comment);
  // since tooltips can't handle file:// scheme so we have to remove it in order to display images and make links work.
#if defined(_WIN32)
  comment.replace("src=\"file:///", "src=\"");
#else
  comment.replace("src=\"file://", "src=\"");
#endif
  classInformation.comment = comment;
  return classInformation;
}

/*!
 * \brief OMCProxy::getClassInformation
 * Gets the class information of many classes. On the web, this is one round-trip to omc.
 * \param classNames
 * \return the class information in the order of classNames
 */
QList<OMCInterface::getClassInformation_res> OMCProxy::getClassInformation(const QStringList &classNames)
{
#if defined(__EMSCRIPTEN__)
  QList<QJsonArray> argsList;
  argsList.reserve(classNames.size());
  for (const QString &className : classNames) {
    argsList.append(QJsonArray{className});
  }
  omcBridgePrefetch("getClassInformation", argsList);
#endif
  QList<OMCInterface::getClassInformation_res> classInformations;
  classInformations.reserve(classNames.size());
  for (const QString &className : classNames) {
    classInformations.append(getClassInformation(className));
  }
#if defined(__EMSCRIPTEN__)
  omcBridgeDropPrefetched();
#endif
  return classInformations;
}

/*!
  Checks whether the class is a package or not.
  \param className - is the name of the class which is checked.
  \return true if the class is a pacakge otherwise false
  */
bool OMCProxy::isPackage(QString className)
{
  return mpOMCInterface->isPackage(className);
}

/*!
 * \brief OMCProxy::isBuiltinType
 * Returns true if the given type is one of the predefined types in Modelica.
 * \param typeName
 * \return
 */
bool OMCProxy::isBuiltinType(QString typeName)
{
  return (typeName == "Real" ||
          typeName == "Integer" ||
          typeName == "String" ||
          typeName == "Boolean" ||
          typeName == "ExternalObject");
}

/*!
  Returns true if the given type is one of the predefined types in Modelica.
  Returns also the name of the predefined type.
  */
QString OMCProxy::getBuiltinType(QString typeName)
{
  QString result = "";
  result = mpOMCInterface->getBuiltinType(typeName);
  getErrorString();
  return result;
}

/*!
  Checks the class type.
  \param type - the type to check.
  \param className - the class to check.
  \return true if the class is a specified type
  */
bool OMCProxy::isWhat(StringHandler::ModelicaClasses type, QString className)
{
  bool result = false;
  switch (type) {
    case StringHandler::Model:
      result = mpOMCInterface->isModel(className);
      break;
    case StringHandler::Class:
      result = mpOMCInterface->isClass(className);
      break;
    case StringHandler::Connector:
      result = mpOMCInterface->isConnector(className);
      break;
    case StringHandler::Record:
      result = mpOMCInterface->isRecord(className);
      break;
    case StringHandler::Block:
      result = mpOMCInterface->isBlock(className);
      break;
    case StringHandler::Function:
      result = mpOMCInterface->isFunction(className);
      break;
    case StringHandler::Package:
      result = mpOMCInterface->isPackage(className);
      break;
    case StringHandler::Type:
      result = mpOMCInterface->isType(className);
      break;
    case StringHandler::Operator:
      result = mpOMCInterface->isOperator(className);
      break;
    case StringHandler::OperatorRecord:
      result = mpOMCInterface->isOperatorRecord(className);
      break;
    case StringHandler::OperatorFunction:
      result = mpOMCInterface->isOperatorFunction(className);
      break;
    case StringHandler::Optimization:
      result = mpOMCInterface->isOptimization(className);
      break;
    case StringHandler::Enumeration:
      result = mpOMCInterface->isEnumeration(className);
      break;
    default:
      result = false;
  }
  return result;
}

/*!
  Checks whether the nested class is protected or not.
  \param className - is the name of the class.
  \param nestedClassName - is the nested class to check.
  \return true if the nested class is protected otherwise false
  */
bool OMCProxy::isProtectedClass(QString className, QString nestedClassName)
{
  if (className.isEmpty()) {
    return false;
  } else {
    return mpOMCInterface->isProtectedClass(className, nestedClassName);
  }
}

/*!
  Checks whether the class is partial or not.
  \param className - is the name of the class.
  \return true if the class is partial otherwise false
  */
bool OMCProxy::isPartial(QString className)
{
  return mpOMCInterface->isPartial(className);
}

/*!
 * \brief OMCProxy::isReplaceable
 * Returns true if the elementName is replaceable.
 * \param elementName
 * \return
 */
bool OMCProxy::isReplaceable(QString elementName)
{
  return mpOMCInterface->isReplaceable(elementName);
}

/*!
 * \brief OMCProxy::isRedeclare
 * Returns true if the elementName is a redeclare.
 * \param elementName
 * \return
 */
bool OMCProxy::isRedeclare(QString elementName)
{
  return mpOMCInterface->isRedeclare(elementName);
}

/*!
  Gets the class type.
  \param className - is the name of the class to check.
  \return the class type.
  */
StringHandler::ModelicaClasses OMCProxy::getClassRestriction(QString className)
{
  QString result = mpOMCInterface->getClassRestriction(className);

  if (result.toLower().contains("model"))
    return StringHandler::Model;
  else if (result.toLower().contains("class"))
    return StringHandler::Class;
  //! @note Also handles the expandable connectors i.e we return StringHandler::CONNECTOR for expandable connectors.
  else if (result.toLower().contains("connector"))
    return StringHandler::Connector;
  else if (result.toLower().contains("record"))
    return StringHandler::Record;
  else if (result.toLower().contains("block"))
    return StringHandler::Block;
  else if (result.toLower().contains("function"))
    return StringHandler::Function;
  else if (result.toLower().contains("package"))
    return StringHandler::Package;
  else if (result.toLower().contains("type"))
    return StringHandler::Type;
  else if (result.toLower().contains("operator"))
    return StringHandler::Operator;
  else if (result.toLower().contains("operator record"))
    return StringHandler::OperatorRecord;
  else if (result.toLower().contains("operator function"))
    return StringHandler::OperatorFunction;
  else if (result.toLower().contains("optimization"))
    return StringHandler::Optimization;
  else
    return StringHandler::Model;
}

/*!
 * \brief OMCProxy::setParameterValue
 * Sets the parameter value.
 * \param className
 * \param parameter
 * \param value
 * \return
 */
bool OMCProxy::setParameterValue(const QString &className, const QString &parameter, const QString &value)
{
  QString expression = QString("setParameterValue(%1, %2, %3)").arg(className, parameter, value);
  sendCommand(expression);
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    QString msg = tr("Unable to set the parameter value using command <b>%1</b>").arg(expression);
    MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::errorLevel);
    MessagesWidget::instance()->addGUIMessage(messageItem);
    return false;
  }
}

/*!
  Gets the parameter value.
  \param className - is the name of the class whose parameter value is retrieved.
  \return the parameter value.
  */
QString OMCProxy::getParameterValue(const QString &className, const QString &parameter)
{
  return mpOMCInterface->getParameterValue(className, parameter);
}

/*!
  Gets the list of element modifier names.
  \param className - is the name of the class whose modifier names are retrieved.
  \param name - is the name of the element.
  \return the list of modifier names
  */
QStringList OMCProxy::getElementModifierNames(QString className, QString name)
{
  return mpOMCInterface->getElementModifierNames(className, name);
}

/*!
 * \brief OMCProxy::getElementModifierValue
 * Gets the element modifier value excluding the submodifiers. Only returns the binding.
 * \param className - is the name of the class whose modifier value is retrieved.
 * \param name - is the name of the element.
 * \return the value of modifier.
 */
QString OMCProxy::getElementModifierValue(QString className, QString name)
{
  return mpOMCInterface->getElementModifierValue(className, name);
}

/*!
 * \brief OMCProxy::setElementModifierValueOld
 * Sets the element modifier value.
 * \param className - is the name of the class whose modifier value is set.
 * \param modifierName - is the name of the modifier whose value is set.
 * \param modifierValue - is the value to set.
 * \return true on success.
 * \deprecated
 * \see OMCProxy::setElementModifierValue(QString className, QString modifierName, QString modifierValue)
 */
bool OMCProxy::setElementModifierValueOld(QString className, QString modifierName, QString modifierValue)
{
  const QString sapi = QString("setElementModifierValue");
  QString expression;
  if (modifierValue.isEmpty()) {
    expression = QString("%1(%2, %3, $Code(()))").arg(sapi).arg(className).arg(modifierName);
  } else if (modifierValue.startsWith(QStringLiteral("redeclare")) || modifierValue.startsWith(StringHandler::getLastWordAfterDot(modifierName))) {
    // Do not give name of the element being redeclared, only the name of the element the redeclare modifier is applied to
    modifierName = StringHandler::removeLastWordAfterDot(modifierName);
    expression = QString("%1(%2, %3, $Code((%4)))").arg(sapi).arg(className).arg(modifierName).arg(modifierValue);
  } else {
    expression = QString("%1(%2, %3, $Code(=%4))").arg(sapi).arg(className).arg(modifierName).arg(modifierValue);
  }
  sendCommand(expression);
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    QString msg = tr("Unable to set the element modifier value using command <b>%1</b>").arg(expression);
    MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::errorLevel);
    MessagesWidget::instance()->addGUIMessage(messageItem);
    return false;
  }
}

/*!
 * \brief OMCProxy::setElementModifierValue
 * Sets the element modifier value.
 * \param className - is the name of the class whose modifier value is set.
 * \param modifierName - is the name of the modifier whose value is set.
 * \param modifierValue - is the value to set.
 * \return true on success.
 */
bool OMCProxy::setElementModifierValue(QString className, QString modifierName, QString modifierValue)
{
  /* Issue #11790 and #11891.
   * Remove extra parentheses if there are any.
   */
  modifierValue = StringHandler::removeFirstLastParentheses(modifierValue.trimmed());
  QString expression;
  if (modifierValue.startsWith("=") || modifierValue.startsWith("(")) {
    expression = "setElementModifierValue(" % className % ", " % modifierName % ", $Code(" % modifierValue % "))";
  } else {
    expression = "setElementModifierValue(" % className % ", " % modifierName % ", $Code((" % modifierValue % ")))";
  }
  sendCommand(expression);
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    QString msg = tr("Unable to set the element modifier value using command <b>%1</b>").arg(expression);
    MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::errorLevel);
    MessagesWidget::instance()->addGUIMessage(messageItem);
    return false;
  }
}

/*!
 * \brief OMCProxy::removeElementModifiers
 * Removes all the modifiers of a component.
 * \param className
 * \param name
 * \return
 */
bool OMCProxy::removeElementModifiers(QString className, QString name)
{
  return mpOMCInterface->removeElementModifiers(className, name, false /* do not keep redeclares */);
}

/*!
 * \brief OMCProxy::getElementModifierValues
 * Gets the element modifier value including the submodifiers. Used to get the modifier values of record.
 * \param className - is the name of the class whose modifier value is retrieved.
 * \param name - is the name of the component.
 * \return the value of modifier.
 */
QString OMCProxy::getElementModifierValues(QString className, QString name)
{
  QString values = mpOMCInterface->getElementModifierValues(className, name);
  if (values.startsWith(" = ")) {
    return values.mid(3);
  } else {
    return values;
  }
}

QStringList OMCProxy::getExtendsModifierNames(QString className, QString extendsClassName)
{
  sendCommand("getExtendsModifierNames(" + className + "," + extendsClassName + ", useQuotes = true)");
  return StringHandler::unparseStrings(getResult());
}

/*!
  Gets the extends class modifier value.
  \param className - is the name of the class.
  \param extendsClassName - is the name of the extends class whose modifier value is retrieved.
  \param modifierName - is the name of the modifier.
  \return the value of modifier.
  */
QString OMCProxy::getExtendsModifierValue(QString className, QString extendsClassName, QString modifierName)
{
  sendCommand("getExtendsModifierValue(" + className + "," + extendsClassName + "," + modifierName + ")");
  return getResult().trimmed();
}

/*!
 * \brief OMCProxy::setExtendsModifierValueOld
 * Sets the extends modifier value.
 * \param className - is the name of the class whose modifier value is set.
 * \param extendsClassName - is the name of the extends class.
 * \param modifierName - is the name of the modifier whose value is set.
 * \param modifierValue - is the value to set.
 * \return true on success.
 * \deprecated
 * \see OMCProxy::setExtendsModifierValue(QString className, QString extendsClassName, QString modifierName, QString modifierValue)
 */
bool OMCProxy::setExtendsModifierValueOld(QString className, QString extendsClassName, QString modifierName, QString modifierValue)
{
  const QString sapi = QString("setExtendsModifierValue");
  QString expression;
  if (modifierValue.isEmpty()) {
    expression = QString("%1(%2, %3, %4, $Code(()))").arg(sapi, className, extendsClassName, modifierName);
  } else if (modifierValue.startsWith(QStringLiteral("redeclare")) || modifierValue.startsWith(StringHandler::getLastWordAfterDot(modifierName))) {
    // Do not give name of the element being redeclared, only the name of the element the redeclare modifier is applied to
    modifierName = StringHandler::removeLastWordAfterDot(modifierName);
    expression = QString("%1(%2, %3, %4, $Code((%5)))").arg(sapi, className, extendsClassName, modifierName, modifierValue);
  } else {
    expression = QString("%1(%2, %3, %4, $Code(=%5))").arg(sapi, className, extendsClassName, modifierName, modifierValue);
  }
  sendCommand(expression);
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    QString msg = tr("Unable to set the extends modifier value using command <b>%1</b>").arg(expression);
    MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::errorLevel);
    MessagesWidget::instance()->addGUIMessage(messageItem);
    return false;
  }
}

/*!
 * \brief OMCProxy::setExtendsModifierValue
 * Sets the extends modifier value.
 * \param className - is the name of the class whose modifier value is set.
 * \param extendsClassName - is the name of the extends class.
 * \param modifierName - is the name of the modifier whose value is set.
 * \param modifierValue - is the value to set.
 * \return true on success.
 */
bool OMCProxy::setExtendsModifierValue(QString className, QString extendsClassName, QString modifierName, QString modifierValue)
{
  /* Issue #11790 and #11891.
   * Remove extra parentheses if there are any.
   */
  modifierValue = StringHandler::removeFirstLastParentheses(modifierValue.trimmed());
  QString expression;
  if (modifierValue.startsWith("=") || modifierValue.startsWith("(")) {
    expression = "setExtendsModifierValue(" % className % ", " % extendsClassName % ", " % modifierName % ", $Code(" % modifierValue % "))";
  } else {
    expression = "setExtendsModifierValue(" % className % ", " % extendsClassName % ", " % modifierName % ", $Code((" % modifierValue % ")))";
  }
  sendCommand(expression);
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    QString msg = tr("Unable to set the extends modifier value using command <b>%1</b>").arg(expression);
    MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::errorLevel);
    MessagesWidget::instance()->addGUIMessage(messageItem);
    return false;
  }
}

/*!
  Gets the extends class modifier final prefix.
  \param className - is the name of the class.
  \param extendsClassName - is the name of the extends class whose modifier value is retrieved.
  \param modifierName - is the name of the modifier.
  \return the final prefix.
  */
bool OMCProxy::isExtendsModifierFinal(QString className, QString extendsClassName, QString modifierName)
{
  sendCommand("isExtendsModifierFinal(" + className + "," + extendsClassName + "," + modifierName + ")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::removeExtendsModifiers
 * Removes the extends modifier of a class.
 * \param className
 * \param extendsClassName
 * \return
 */
bool OMCProxy::removeExtendsModifiers(QString className, QString extendsClassName)
{
  return mpOMCInterface->removeExtendsModifiers(className, extendsClassName, true);
}

/*!
 * \brief OMCProxy::qualifyPath
 * \param classPath
 * \param path
 * \return
 */
QString OMCProxy::qualifyPath(const QString &classPath, const QString &path)
{
  QString result = mpOMCInterface->qualifyPath(classPath, path);
  printMessagesStringInternal();
  return result;
}

/*!
  Gets the Icon Annotation of a specified class from OMC.
  \param className - is the name of the class.
  \return the icon annotation.
  */
QString OMCProxy::getIconAnnotation(QString className)
{
  QString expression = "getIconAnnotation(" + className + ")";
  sendCommand(expression);
  QString result = getResult();
  printMessagesStringInternal();
  return result;
}

/*!
  Gets the Diagram Annotation of a specified class from OMC.
  \param className - is the name of the class.
  \return the diagram annotation.
  */
QString OMCProxy::getDiagramAnnotation(QString className)
{
  QString expression = "getDiagramAnnotation(" + className + ")";
  sendCommand(expression);
  QString result = getResult();
  printMessagesStringInternal();
  return result;
}

/*!
  Gets the number of connection from a model.
  \param className - is the name of the model.
  \return the number of connections.
  */
int OMCProxy::getConnectionCount(QString className)
{
  int result = mpOMCInterface->getConnectionCount(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getNthConnection
 * Returns the connection at a specific index from a model.
 * \param className - is the name of the model.
 * \param index - is the index of connection.
 * \return the connection list i.e, {from, to, comment}
 */
QList<QString> OMCProxy::getNthConnection(QString className, int index)
{
  return mpOMCInterface->getNthConnection(className, index);
}

/*!
  Returns the connection annotation at a specific index from a model.
  \param className - is the name of the model.
  \param num - is the index of connection annotation.
  \return the connection annotation
  */
QString OMCProxy::getNthConnectionAnnotation(QString className, int num)
{
  QString expression = "getNthConnectionAnnotation(" + className + ", " + QString::number(num) + ")";
  sendCommand(expression);
  return getResult();
}

/*!
 * \brief OMCProxy::getTransitions
 * Returns the list of transitions in a class.
 * \param className
 * \return
 */
QList<QList<QString> > OMCProxy::getTransitions(QString className)
{
  QList<QList<QString> > transitions = mpOMCInterface->getTransitions(className);
  printMessagesStringInternal();
  return transitions;
}

/*!
 * \brief OMCProxy::getInitialStates
 * Returns the list of initial states in a class.
 * \param className
 * \return
 */
QList<QList<QString> > OMCProxy::getInitialStates(QString className)
{
  QList<QList<QString> > initialStates = mpOMCInterface->getInitialStates(className);
  printMessagesStringInternal();
  return initialStates;
}

/*!
 * \brief OMCProxy::getInheritedClasses
 * Returns the list of Inherited Classes.
 * \param className
 * \return
 */
QList<QString> OMCProxy::getInheritedClasses(QString className)
{
  QList<QString> result = mpOMCInterface->getInheritedClasses(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getComponents
 * Returns the components of a model with their attributes.\n
 * Creates an object of ElementInfo for each component.
 * \param className - is the name of the model.
 * \return the list of components
 */
QList<ElementInfo> OMCProxy::getElements(QString className)
{
  QString expression = "getElements(" + className + ", useQuotes = true)";
  sendCommand(expression);
  QString result = getResult();
  QList<ElementInfo> elementInfoList;
  QStringList list = StringHandler::unparseArrays(result);

  for (int i = 0 ; i < list.size() ; i++) {
    if (list.at(i) == "Error") {
      continue;
    }
    ElementInfo elementInfo;
    elementInfo.parseElementInfoString(list.at(i));
    elementInfoList.append(elementInfo);
  }

  return elementInfoList;
}

/*!
  Returns the element annotations of a model.
  \param className - is the name of the model.
  \return the list of element annotations.
  */
QStringList OMCProxy::getElementAnnotations(QString className)
{
  QString expression = "getElementAnnotations(" + className + ")";
  sendCommand(expression);
  return StringHandler::getStrings(StringHandler::removeFirstLastCurlBrackets(getResult()));
}


QString OMCProxy::getDocumentationAnnotationInfoHeader(LibraryTreeItem *pLibraryTreeItem, QString infoHeader)
{
  if (pLibraryTreeItem && !pLibraryTreeItem->isRootItem()) {
    QList<QString> docsList = mpOMCInterface->getDocumentationAnnotation(pLibraryTreeItem->getNameStructure());
    infoHeader.prepend(docsList.at(2)); // __OpenModelica_infoHeader section is the 3rd item in the list
    return getDocumentationAnnotationInfoHeader(pLibraryTreeItem->parent(), infoHeader);
  } else {
    return infoHeader;
  }
}

/*!
 * \brief OMCProxy::getDocumentationAnnotation
 * Returns the documentation annotation of a model. Recursively looks into the parent classes for __OpenModelica_infoHeader sections.\n
 * The documenation is not standardized, so for any non-standard html documentation add <pre></pre> tags.
 * \param pLibraryTreeItem
 * \return the documentation
 */
QString OMCProxy::getDocumentationAnnotation(LibraryTreeItem *pLibraryTreeItem)
{
  QList<QString> docsList = mpOMCInterface->getDocumentationAnnotation(pLibraryTreeItem->getNameStructure());
  QString infoHeader = "";
  infoHeader = getDocumentationAnnotationInfoHeader(pLibraryTreeItem->parent(), infoHeader);
  QString doc = "<h2>" % pLibraryTreeItem->getNameStructure() % "</h2>";
  // get the class comment if available e.g., model a "test sample" end a;
  QString comment = getClassComment(pLibraryTreeItem->getNameStructure());
  if (!comment.isEmpty()) {
    doc = doc % "<h4>" % comment % "</h4>";
  }

  for (int ele = 0 ; ele < docsList.size() ; ele++) {
    QString docElement = docsList[ele];
    if (docElement.isEmpty()) {
      continue;
    }
    if (ele == 0) {         // info section
      doc = doc % "<p style=\"font-size:12px;\"><strong><u>Information</u></strong></p>";
    } else if (ele == 1) {    // revisions section
      doc = doc % "<p style=\"font-size:12px;\"><strong><u>Revisions</u></strong></p>";
    } else if (ele == 2) {    // __OpenModelica_infoHeader section
      infoHeader = infoHeader % docElement;
      continue;
    }
    /* Anything within the HTML tags should be shown with standard font. So we put html tag inside a div with special style.
     * Otherwise we use monospaced font and put the text inside a div with special style.
     */
    int startPos = docElement.indexOf("<html>", 0, Qt::CaseInsensitive);
    int endPos = -1;
    if (startPos > -1) {
      endPos = docElement.indexOf("</html>", startPos + 6, Qt::CaseInsensitive);
    }
    if (startPos > -1 && endPos > -1) {
      QString startNonHtml = "", endNonHtml = "";
      if (startPos < docElement.length()) {
        startNonHtml = Qt::convertFromPlainText(docElement.left(startPos)); // First startPos number of characters
      }
      if (endPos < docElement.length()) {
        endNonHtml = Qt::convertFromPlainText(docElement.mid(endPos+7)); // All characters after the position of </html>
      }
      docElement = QString("<div class=\"textDoc\">" % startNonHtml % "</div>"
                           "<div class=\"htmlDoc\">" % docElement.mid(startPos, endPos - startPos + strlen("</html>")) % "</div>"
                           "<div class=\"textDoc\">" % endNonHtml % "</div>");
    } else {  // if we have just plain text
      docElement = QString("<div class=\"textDoc\">" % Qt::convertFromPlainText(docElement) % "</div>");
    }
    docElement = docElement.trimmed();
    docElement.remove(QRegularExpression("<html>|</html>|<HTML>|</HTML>|<head>|</head>|<HEAD>|</HEAD>|<body>|</body>|<BODY>|</BODY>"));
    doc = doc % docElement;
  }

  QString version = pLibraryTreeItem->getVersion();
  if (!version.isEmpty()) {
    version = "Version: " % version % "<br />";
  }

  QString versionDate = pLibraryTreeItem->getVersionDate();
  if (!versionDate.isEmpty()) {
    versionDate = "Version Date: " % versionDate % "<br />";
  }

  QString versionBuild = pLibraryTreeItem->getVersionBuild();
  if (!versionBuild.isEmpty()) {
    versionBuild = "Version Build: " % versionBuild % "<br />";
  }

  QString dateModified = pLibraryTreeItem->getDateModified();
  if (!dateModified.isEmpty()) {
    dateModified = "Date Modified: " % dateModified % "<br />";
  }

  QString revisionId = pLibraryTreeItem->getRevisionId();
  if (!revisionId.isEmpty()) {
    revisionId = "RevisionId: " % revisionId % "<br />";
  }
  QString documentation = QString("<html>\n"
                                  "  <head>\n"
                                  "    <style>\n"
                                  "      div.htmlDoc {font-family:\"" % Helper::systemFontInfo.family() % "\";}\n"
                                  "      pre div.textDoc, div.textDoc p {font-family:\"" % Helper::monospacedFontInfo.family() % "\";}\n"
                                  "    </style>\n"
                                  "    " % infoHeader % "\n"
                                  "  </head>\n"
                                  "  <body>\n"
                                  "    " % doc % "\n"
                                  "    <hr />"
                                  "    Filename: " % pLibraryTreeItem->getFileName() % "<br />"
                                  "   " % version %
                                  "   " % versionDate %
                                  "   " % versionBuild %
                                  "   " % dateModified %
                                  "   " % revisionId %
                                  "  </body>\n"
                                  "</html>");
  documentation = makeDocumentationUriToFileName(documentation);
  /*! @note We convert modelica:// to modelica:///.
    * This tells QWebview that these links doesn't have any host.
    * Why we are doing this. Because,
    * QUrl converts the url host to lowercase. So if we use modelica:// then links like modelica://Modelica.Icons will be converted to
    * modelica://modelica.Icons. We use the LibraryTreeModel->findLibraryTreeItem() method to find the classname
    * by doing the search using the Qt::CaseInsensitive. This will be wrong if we have Modelica classes like Modelica.Icons and modelica.Icons
    * \see DocumentationViewer::processLinkClick
    */
  return documentation.replace("modelica://", "modelica:///");
}

/*!
 * \brief OMCProxy::getDocumentationAnnotationInClass
 * Returns the documentation annotation of a model.
 * \param pLibraryTreeItem
 * \return
 */
QList<QString> OMCProxy::getDocumentationAnnotationInClass(LibraryTreeItem *pLibraryTreeItem)
{
  return mpOMCInterface->getDocumentationAnnotation(pLibraryTreeItem->getNameStructure());
}

/*!
 * \brief OMCProxy::getClassComment
 * Gets the class comment.
 * \param className - is the name of the class.
 * \return class comment.
 * \param className
 * \return
 */
QString OMCProxy::getClassComment(QString className)
{
  return mpOMCInterface->getClassComment(className);
}

/*!
  Change the current working directory of OMC. Also retunrs the current working directory.
  \param directory - the new working directory location.
  \return the current working directory
  */
QString OMCProxy::changeDirectory(QString directory)
{
  QString result = mpOMCInterface->cd(directory);
  if (result.isEmpty()) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
  Loads the library.
  \param library - the library name.
  \param version -  the version of the library.
  \return true on success
  */
bool OMCProxy::loadModel(QString className, QString priorityVersion, bool notify, QString languageStandard, bool requireExactVersion)
{
  mLoadModelError = false;
  bool result = false;
  QList<QString> priorityVersionList;
  priorityVersionList << priorityVersion;
  // Skip calling loadModel for OpenModelica.
  if (className.compare(QStringLiteral("OpenModelica")) == 0) {
    result = true;
  } else {
    result = mpOMCInterface->loadModel(className, priorityVersionList, notify, languageStandard, requireExactVersion);
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::loadFile
 * Loads a file in OMC.
 * \param fileName
 * \param encoding
 * \param uses
 * \param notify
 * \param requireExactVersion
 * \param allowWithin
 * \param printErrors
 * \return
 */
bool OMCProxy::loadFile(QString fileName, QString encoding, bool uses, bool notify, bool requireExactVersion, bool allowWithin, bool printErrors)
{
  mLoadModelError = false;
  bool result = false;
  fileName = fileName.replace('\\', '/');
  result = mpOMCInterface->loadFile(fileName, encoding, uses, notify, requireExactVersion, allowWithin);
  /* If result is true then print messages anyway, because there might be warnings/notifications
   * If result is false then print messages only if printErrors is true.
   */
  if (result || (!result && printErrors)) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::loadString
 * Loads a string in OMC
 * \param value - the string to load.
 * \param fileName
 * \param encoding
 * \param merge
 * \param checkError
 * \return true on success
 */
bool OMCProxy::loadString(QString value, QString fileName, QString encoding, bool merge, bool checkError)
{
  bool result = mpOMCInterface->loadString(value, fileName, encoding, merge, true, true, false);
  if (checkError) {
    printMessagesStringInternal();
  } else {
    getErrorString();
  }
  return result;
}

/*!
 * \brief OMCProxy::loadClassContentString
 * Loads class elements from a string data and inserts them into the given loaded class.
 * \param data
 * \param className
 * \return
 */
bool OMCProxy::loadClassContentString(const QString &data, const QString &className, int offsetX, int offsetY)
{
  bool result = mpOMCInterface->loadClassContentString(data, className, offsetX, offsetY);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::parseFile
 * Parse the file. Doesn't load it into OMC.
 * \param fileName
 * \param encoding
 * \param printErrors
 * \return
 */
QList<QString> OMCProxy::parseFile(QString fileName, QString encoding, bool printErrors)
{
  QList<QString> result;
  fileName = fileName.replace('\\', '/');
  result = mpOMCInterface->parseFile(fileName, encoding);
  if (result.isEmpty() && printErrors) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
  Parse the string. Doesn't load it into OMC.
  \param value - the string to parse.
  \return the list of models inside the string.
  */
QList<QString> OMCProxy::parseString(QString value, QString fileName, bool printErrors)
{
  QList<QString> result;
  result = mpOMCInterface->parseString(value, fileName);
  if (printErrors) {
    printMessagesStringInternal();
  } else {
    getErrorString();
  }
  return result;
}

/*!
 * \brief OMCProxy::createClass
 * Creates a new class in OMC.
 * \param type - the class type.
 * \param className - the class name.
 * \param pExtendsLibraryTreeItem - the extends class.
 * \return
 */
bool OMCProxy::createClass(QString type, QString className, LibraryTreeItem *pExtendsLibraryTreeItem)
{
  QString expression, equationOrAlgorithm;
  if (type.compare("model") == 0) {
    equationOrAlgorithm = "equation";
  } else if (type.compare("function") == 0) {
    equationOrAlgorithm = "algorithm";
  } else {
    equationOrAlgorithm = "";
  }
  if (!pExtendsLibraryTreeItem) {
    expression = QString("%1 %2 %3 end %4;").arg(type).arg(className).arg(equationOrAlgorithm).arg(className);
  } else {
    expression = QString("%1 %2 extends %3; %4 end %5;").arg(type).arg(className).arg(pExtendsLibraryTreeItem->getNameStructure())
                 .arg(equationOrAlgorithm).arg(className);
  }
  return loadString(expression, className, Helper::utf8, false, false);
}

/*!
 * \brief OMCProxy::createSubClass
 * Creates a new sub class in OMC.
 * \param type - the class type.
 * \param className - the class name.
 * \param pParentLibraryTreeItem - the parent class.
 * \param pExtendsLibraryTreeItem - the extends class.
 * \return
 */
bool OMCProxy::createSubClass(QString type, QString className, LibraryTreeItem *pParentLibraryTreeItem,
                              LibraryTreeItem *pExtendsLibraryTreeItem)
{
  QString expression, equationOrAlgorithm;
  if (type.compare("model") == 0) {
    equationOrAlgorithm = "equation";
  } else if (type.compare("function") == 0) {
    equationOrAlgorithm = "algorithm";
  } else {
    equationOrAlgorithm = "";
  }
  if (!pExtendsLibraryTreeItem) {
    expression = QString("within %1; %2 %3 %4 end %5;").arg(pParentLibraryTreeItem->getNameStructure()).arg(type).arg(className)
                 .arg(equationOrAlgorithm).arg(className);
  } else {
    expression = QString("within %1; %2 %3 extends %4; %5 end %6;").arg(pParentLibraryTreeItem->getNameStructure()).arg(type).arg(className)
                 .arg(pExtendsLibraryTreeItem->getNameStructure()).arg(equationOrAlgorithm).arg(className);
  }
  QString fileName;
  if (pParentLibraryTreeItem->isSaveInOneFile()) {
    fileName = pParentLibraryTreeItem->mClassInformation.fileName;
  } else {
    fileName = pParentLibraryTreeItem->getNameStructure() + "." + className;
  }
  return loadString(expression, fileName, Helper::utf8, false, false);
}

/*!
  Checks whether the class already exists in OMC or not.
  \param className - the name for the class to check.
  \return true on success.
  */
bool OMCProxy::existClass(QString className)
{
  sendCommand("existClass(" + className + ")");
  bool result = StringHandler::unparseBool(getResult());
  getErrorString();
  return result;
}

/*!
 * \brief OMCProxy::renameClass
 * Renames a class and updates references to it.
 * \param oldName - The path of the class to rename.
 * \param newName - The new non-qualified name of the class.
 * \return Returns a list of classes that were changed.
 */
QList<QString> OMCProxy::renameClass(QString oldName, QString newName)
{
  QList<QString> result = mpOMCInterface->renameClass(oldName, newName);
  printMessagesStringInternal();
  return result;
}

/*!
  Deletes a class.
  \param className - the name of the class.
  \return true on success.
  */
bool OMCProxy::deleteClass(QString className)
{
  sendCommand("deleteClass(" + className + ")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::getSourceFile
 * Returns the file name of a model.
 * \param className - the name of the class.
 * \return the file name.
 */
QString OMCProxy::getSourceFile(QString className)
{
  QString file = mpOMCInterface->getSourceFile(className);
  if (file.compare("<interactive>") == 0) {
    return "";
  } else {
    return file;
  }
}

/*!
 * \brief OMCProxy::setSourceFile
 * Sets a file name of a model.
 * \param className - the name of the class.
 * \param path - the full location
 * \return true on success.
 */
bool OMCProxy::setSourceFile(QString className, QString path)
{
  return mpOMCInterface->setSourceFile(className, path);
}

/*!
 * \brief OMCProxy::saveTotalModel
 * Save class with all used classes to a file.
 * \param fileName - the file to save in.
 * \param className - the name of the class.
 * \param stripAnnotations
 * \param stripComments
 * \param obfuscate
 * \param simplified
 * \return true on success.
 */
bool OMCProxy::saveTotalModel(QString fileName, QString className, bool stripAnnotations, bool stripComments, bool obfuscate, bool simplified)
{
  bool result;

  if (simplified) {
    result = mpOMCInterface->saveTotalModelDebug(fileName, className, stripAnnotations, stripComments, obfuscate);
  } else {
    result = mpOMCInterface->saveTotalModel(fileName, className, stripAnnotations, stripComments, obfuscate);
  }

  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::list
 * Retruns the text of the class.
 * \param className - the name of the class.
 * \return the class text.
 * \deprecated
 * \sa OMCProxy::listFile()
 * \sa OMCProxy::diffModelicaFileListings()
 */
QString OMCProxy::list(QString className)
{
  sendCommand("list(" + className + ")");
  return StringHandler::unparse(getResult());
}

/*!
 * \brief OMCProxy::listFile
 * Lists the contents of the file given by the class.
 * \param className
 * \param nestedClasses
 * \return
 */
QString OMCProxy::listFile(QString className, bool nestedClasses)
{
  QString result = mpOMCInterface->listFile(className, nestedClasses);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getTotalModel
 * Returns the class and all its dependencies as a single string.
 * \param className
 * \param stripAnnotations
 * \param stripComments
 * \param obfuscate
 * \return
 */
QString OMCProxy::getTotalModel(QString className, bool stripAnnotations, bool stripComments, bool obfuscate)
{
  QString result = mpOMCInterface->getTotalModel(className, stripAnnotations, stripComments, obfuscate);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::diffModelicaFileListings
 * Creates diffs of two strings corresponding to Modelica files.
 * \param before
 * \param after
 * \return
 */
QString OMCProxy::diffModelicaFileListings(const QString &before, const QString &after)
{
  QString result = "";
  // check if both strings are same
  // only use the diffModelicaFileListings when preserve text indentation settings is true
  if (before.compare(after) != 0 && OptionsDialog::instance()->getModelicaEditorPage()->getPreserveTextIndentationCheckBox()->isChecked()) {
    QString escapedBefore = StringHandler::escapeString(before);
    QString escapedAfter = StringHandler::escapeString(after);
    sendCommand(QString("diffModelicaFileListings(\"%1\", \"%2\", OpenModelica.Scripting.DiffFormat.plain)").arg(escapedBefore, escapedAfter));
    result = StringHandler::unparse(getResult());
    /* ticket:5413 Don't show the error of diffModelicaFileListings
     * Instead show the following warning. The developers can read the actual error message from the log file.
     */
    if ((getMessagesStringInternal() > 0) || (result.isEmpty())) {
      QString msg = tr("Could not preserve the formatting of the model instead internal pretty-printing algorithm is used.");
      MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::warningLevel);
      MessagesWidget::instance()->addGUIMessage(messageItem);
    }
    if (MainWindow::instance()->isDebug()) {
      mpOMCDiffBeforeTextBox->setPlainText(before);
      mpOMCDiffAfterTextBox->setPlainText(after);
      mpOMCDiffMergedTextBox->setPlainText(result);
    }
  }
  if (result.isEmpty()) {
    result = after; // use omc pretty-printing since diffModelicaFileListings() failed OR Preserve Text Indentation is not enabled.
  }
  return result;
}

/*!
 * \brief OMCProxy::addClassAnnotation
 * Adds annotation to the class.
 * \param className - the name of the class.
 * \param annotation - the annotaiton to set for the class.
 * \return true on success.
 */
bool OMCProxy::addClassAnnotation(QString className, QString annotation)
{
  sendCommand("addClassAnnotation(" + className + ", " + annotation + ")");
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, getResult(), Helper::scriptingKind, Helper::errorLevel));
    return false;
  }
}

/*!
  Retunrs the default componet name of a class.
  \param className - the name of the class.
  \return the default component name.
  */
QString OMCProxy::getDefaultComponentName(QString className)
{
  sendCommand("getDefaultComponentName(" + className + ")");
  return StringHandler::unparse(getResult());
}

/*!
  Retunrs the default component prefixes of a class.
  \param className - the name of the class.
  \return the default component prefixes.
  */
QString OMCProxy::getDefaultComponentPrefixes(QString className)
{
  sendCommand("getDefaultComponentPrefixes(" + className + ")");
  return StringHandler::unparse(getResult());
}

/*!
  Adds a component to the model.
  \param name - the component name
  \param componentName - the component fully qualified name.
  \param className - the name of the class where to add component.
  \return true on success.
  */
bool OMCProxy::addComponent(QString name, QString componentName, QString className, QString placementAnnotation)
{
  sendCommand("addComponent(" + name + "," + componentName + "," + className + "," + placementAnnotation + ")");
  return StringHandler::unparseBool(getResult());
}

/*!
  Deletes a component from the model.
  \param name - the component name
  \param componentName - the name of the component to delete.
  \return true on success.
  */
bool OMCProxy::deleteComponent(QString name, QString componentName)
{
  sendCommand("deleteComponent(" + name + "," + componentName + ")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::setElementAnnotation
 * Sets the element annotation.
 * \param elementName
 * \param annotation
 * \return true on success.
 */
bool OMCProxy::setElementAnnotation(const QString &elementName, QString annotation)
{
  sendCommand("setElementAnnotation(" % elementName % "," + annotation + ")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::renameComponentInClass
 * Renames a component only in the given class.
 * \param className - the name of the class.
 * \param oldName - the old name of the component.
 * \param newName - the new name of the component.
 * \return the name of the class if successful.
 */
bool OMCProxy::renameComponentInClass(QString className, QString oldName, QString newName)
{
  sendCommand("renameComponentInClass(" + className + "," + oldName + "," + newName + ")");
  return !getResult().isEmpty();
}

/*!
 * \brief OMCProxy::updateConnection
 * Updates the connection annotation.
 * \param className - the name of the class.
 * \param from - the connection start component name
 * \param to - the connection end component name
 * \param annotation - the updated connection annotation.
 * \return true on success.
 */
bool OMCProxy::updateConnection(QString className, QString from, QString to, QString annotation)
{
  bool result = mpOMCInterface->updateConnectionAnnotation(className, from, to, annotation);
  if (!result) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::updateConnectionNames
 * Updates the connection names.
 * \param className - the name of the class.
 * \param from - the connection start component name
 * \param to - the connection end component name
 * \param fromNew - the connection new start component name
 * \param toNew - the connection new end component name
 * \return true on success.
 */
bool OMCProxy::updateConnectionNames(QString className, QString from, QString to, QString fromNew, QString toNew)
{
  bool result = mpOMCInterface->updateConnectionNames(className, from, to, fromNew, toNew);
  if (!result) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
  Sets the component properties
  \param className - the name of the class.
  \param componentName - the name of the component.
  \param isFinal - the final property.
  \param isFlow - the flow property.
  \param isProtected - the protected property.
  \param isReplaceAble - the replaceable property.
  \param variability - the variability property.
  \param isInner - the inner property.
  \param isOuter - the outer property.
  \param causality - the causality property.
  \return true on success.
  */
bool OMCProxy::setComponentProperties(QString className, QString componentName, QString isFinal, QString isFlow, QString isProtected,
                                      QString isReplaceAble, QString variability, QString isInner, QString isOuter, QString causality)
{
  sendCommand("setComponentProperties(" + className + "," + componentName + ",{" + isFinal + "," + isFlow + "," + isProtected +
              "," + isReplaceAble + "}, {\"" + variability + "\"}, {" + isInner + "," + isOuter + "}, {\"" + causality + "\"})");

  return StringHandler::unparseBool(getResult());
}

/*!
  Sets the component comment
  \param className - the name of the class.
  \param componentName - the name of the component.
  \param comment - the component comment.
  \return true on success.
  */
bool OMCProxy::setComponentComment(QString className, QString componentName, QString comment)
{
  sendCommand("setComponentComment(" + className + "," + componentName + ",\"" + comment + "\")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::setComponentDimensions
 * Sets the component dimensions
 * \param className - the name of the class.
 * \param componentName - the name of the component.
 * \param dimensions - the component dimensions.
 * \return true on success
 */
bool OMCProxy::setComponentDimensions(QString className, QString componentName, QString dimensions)
{
  sendCommand("setComponentDimensions(" + className + "," + componentName + "," + dimensions + ")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::getComponentCondition
 * Gets the condition of a component in a class.
 * \param className - the name of the class.
 * \param componentName - the name of the component.
 * \return the condition of the component as a string or the string "false" on failure.
 */
QString OMCProxy::getComponentCondition(QString className, QString componentName)
{
  return mpOMCInterface->getComponentCondition(className, componentName);
  // sendCommand("getComponentCondition(" + className + "," + componentName + ")");
  // return StringHandler::unparse(getResult());
}

/*!
 * \brief OMCProxy::setComponentCondition
 * Sets the condition of a component in a class. An empty string removes the condition.
 * \param className - the name of the class.
 * \param componentName - the name of the component.
 * \param condition - the condition of the component.
 * \return true on success.
 */
bool OMCProxy::setComponentCondition(QString className, QString componentName, QString condition)
{
  return mpOMCInterface->setComponentCondition(className, componentName, condition);
  // QString expression;
  // if (condition.isEmpty()) {
  //   expression = "setComponentCondition(" + className + "," + componentName + ",\"\")";
  // } else {
  //   expression = "setComponentCondition(" + className + "," + componentName + ",\"" + condition + "\")";
  // }
  // sendCommand(expression);
  // return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::addConnection
 * Adds a connection
 * \param from - the connection start component name.
 * \param to - the connection end component name.
 * \param className - the name of the class.
 * \param annotation - the connection annotation.
 * \return
 */
bool OMCProxy::addConnection(QString from, QString to, QString className, QString annotation)
{
  if (annotation.compare("annotate=Line()") == 0) {
    sendCommand("addConnection(" + from + "," + to + "," + className + ")");
  } else {
    sendCommand("addConnection(" + from + "," + to + "," + className + "," + annotation + ")");
  }

  bool result = StringHandler::unparseBool(getResult());
  if (!result) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
  Deletes a connection
  \param from - the connection start component name.
  \param to - the connection end component name.
  \param className - the name od the class.
  \return true on success.
  */
bool OMCProxy::deleteConnection(QString from, QString to, QString className)
{
  sendCommand("deleteConnection(" + from + "," + to + "," + className + ")");
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::addTransition
 * Adds a transition
 * \param className - the name of the class.
 * \param from - the connection start component name.
 * \param to - the connection end component name.
 * \param condition
 * \param immediate
 * \param reset
 * \param synchronize
 * \param priority
 * \param annotation
 * \return true on success.
 */
bool OMCProxy::addTransition(QString className, QString from, QString to, QString condition, bool immediate, bool reset, bool synchronize,
                             int priority, QString annotation)
{
  sendCommand(QString("addTransition(%1, \"%2\", \"%3\", \"%4\", %5, %6, %7, %8, %9)").arg(className).arg(from).arg(to)
              .arg(StringHandler::escapeString(condition)).arg(immediate ? "true" : "false").arg(reset ? "true" : "false")
              .arg(synchronize ? "true" : "false").arg(priority).arg(annotation));
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::deleteTransition
 * Deletes a transition
 * \param className - the name of the class.
 * \param from - the connection start component name.
 * \param to - the connection end component name.
 * \param immediate
 * \param reset
 * \param synchronize
 * \param priority
 * \return true on success.
 */
bool OMCProxy::deleteTransition(QString className, QString from, QString to, QString condition, bool immediate, bool reset, bool synchronize,
                                int priority)
{
  bool result = mpOMCInterface->deleteTransition(className, from, to, condition, immediate, reset, synchronize, priority);
  if (!result) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::updateTransition
 * Updates a transition
 * \param className - the name of the class.
 * \param from - the connection start component name.
 * \param to - the connection end component name.
 * \param oldCondition
 * \param oldImmediate
 * \param oldReset
 * \param oldSynchronize
 * \param oldPriority
 * \param condition
 * \param immediate
 * \param reset
 * \param synchronize
 * \param priority
 * \param annotation
 * \return true on success.
 */
bool OMCProxy::updateTransition(QString className, QString from, QString to, QString oldCondition, bool oldImmediate, bool oldReset,
                                bool oldSynchronize, int oldPriority, QString condition, bool immediate, bool reset, bool synchronize,
                                int priority, QString annotation)
{
  sendCommand(QString("updateTransition(%1, \"%2\", \"%3\", \"%4\", %5, %6, %7, %8, \"%9\", %10, %11, %12, %13, %14)").arg(className).arg(from)
              .arg(to).arg(StringHandler::escapeString(oldCondition)).arg(oldImmediate ? "true" : "false").arg(oldReset ? "true" : "false")
              .arg(oldSynchronize ? "true" : "false").arg(oldPriority).arg(StringHandler::escapeString(condition))
              .arg(immediate ? "true" : "false").arg(reset ? "true" : "false").arg(synchronize ? "true" : "false")
              .arg(priority).arg(annotation));
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::addInitialState
 * Adds an initial state to the class.
 * \param className
 * \param state
 * \param annotation
 * \return true on success.
 */
bool OMCProxy::addInitialState(QString className, QString state, QString annotation)
{
  sendCommand(QString("addInitialState(%1, \"%2\", %3)").arg(className).arg(state).arg(annotation));
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::deleteInitialState
 * Deletes an initial state from the class.
 * \param className
 * \param state
 * \return true on success.
 */
bool OMCProxy::deleteInitialState(QString className, QString state)
{
  bool result = mpOMCInterface->deleteInitialState(className, state);
  if (!result) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::updateInitialState
 * Updates an initial state.
 * \param className
 * \param state
 * \param annotation
 * \return true on success.
 */
bool OMCProxy::updateInitialState(QString className, QString state, QString annotation)
{
  sendCommand(QString("updateInitialState(%1, \"%2\", %9)").arg(className).arg(state).arg(annotation));
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::translateModel
 * Builds the model. Only creates the simulation files.
 * \param className - the name of the class.
 * \param simualtionParameters - the simulation parameters.
 * \return true on success.
 */
bool OMCProxy::translateModel(QString className, QString simualtionParameters)
{
  sendCommand("translateModel(" + className + "," + simualtionParameters + ")");
  bool res = StringHandler::unparseBool(getResult());
  printMessagesStringInternal();
  return res;
}

/*!
 * \brief OMCProxy::readSimulationResultSize
 * Reads the simulation result size.
 * \param fileName
 * \return
 */
int OMCProxy::readSimulationResultSize(QString fileName)
{
  int size = mpOMCInterface->readSimulationResultSize(fileName);
  getErrorString();
  // close the simulation result file.
  closeSimulationResultFile();
  return size;
}

/*!
 * \brief OMCProxy::readSimulationResultVars
 * Reads the simulation result variables from the result file.
 * \param fileName - the result file name
 * \return the list of variables.
 */
QStringList OMCProxy::readSimulationResultVars(QString fileName)
{
  QStringList variablesList = mpOMCInterface->readSimulationResultVars(fileName, true, false, true);
  printMessagesStringInternal();
  // close the simulation result file.
  closeSimulationResultFile();
  return variablesList;
}

/*!
 * \brief OMCProxy::closeSimulationResultFile
 * Closes the current simulation result file.\n
 * Only valid for Windows.\n
 * On Linux it simply returns true without doing anything.
 * \return true on success.
 */
bool OMCProxy::closeSimulationResultFile()
{
#ifdef Q_OS_WIN
  return mpOMCInterface->closeSimulationResultFile();
#else
  return true;
#endif
}

/*!
 * \brief OMCProxy::checkModel
 * Checks the model. Checks model balance in terms of number of variables and equations.
 * \param className - the name of the class.
 * \return the model check result
 */
QString OMCProxy::checkModel(QString className)
{
  QString result = mpOMCInterface->checkModel(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getClassDiagram
 * Returns the UML class diagram of a class as a draw.io file, see getClassDiagram.
 * \param className
 * \param depth - how many levels of used classes to include.
 * \param showModifiers
 * \return the diagram, or an empty string if there is none.
 */
QString OMCProxy::getClassDiagram(QString className, int depth, bool showModifiers)
{
  QString result = mpOMCInterface->getClassDiagram(className, "", "drawio", depth, QList<QString>() << "Modelica.Icons", showModifiers);
  printMessagesStringInternal();
  return result;
}

/*!
  Converts a given ngspice netlist to equivalent Modelica code.
  Filename is the name of the ngspice netlist. Subcircuit and device model (.lib) files
  are to be present in the same directory. The Modelica model is created in the same directory
  as that of netlist file. - added by Rakhi
  */
bool OMCProxy::ngspicetoModelica(QString fileName)
{
  fileName = fileName.replace('\\', '/');
  sendCommand("ngspicetoModelica(\"" + fileName + "\")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::checkAllModelsRecursive
 * Checks all nested modelica classes. Checks model balance in terms of number of variables and equations.
 * \param className - the name of the class.
 * \return the model check result
 */
QString OMCProxy::checkAllModelsRecursive(QString className)
{
  QString result = mpOMCInterface->checkAllModelsRecursive(className, false, true);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::instantiateModel
 * Instantiates the model.
 * \param className - the name of the class.
 * \return the instantiated model
 */
QString OMCProxy::instantiateModel(QString className)
{
  QString result = mpOMCInterface->instantiateModel(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::runScript
 * runs the scirpt.
 * \param fileName - the name of the file.
 * \return the result of running the script
 */
QString OMCProxy::runScript(QString fileName)
{
  QString result = mpOMCInterface->runScript(fileName);
  printMessagesStringInternal();
  return result;
}


/*!
 * \brief OMCProxy::isExperiment
 * Returns the simulation options stored in the model.
 * \param className - the name of the class.
 * \return the simulation options
 */
bool OMCProxy::isExperiment(QString className)
{
  return mpOMCInterface->isExperiment(className);
}

/*!
 * \brief OMCProxy::getSimulationOptions
 * Returns the simulation options stored in the model.
 * \param className - the name of the class.
 * \param defaultTolerance
 * \return the simulation options
 */
OMCInterface::getSimulationOptions_res OMCProxy::getSimulationOptions(QString className, double defaultTolerance)
{
  return mpOMCInterface->getSimulationOptions(className, 0.0, 1.0, defaultTolerance, 500, 0.0);
}

/*!
 * \brief OMCProxy::buildModelFMU
 * Creates the FMU of the model.
 * \param className - the name of the class.
 * \param version - the fmu version
 * \param type - the fmu type
 * \param fileNamePrefix
 * \param platforms
 * \param includeResources
 * \param method
 * \param experiment
 * \return
 */
QString OMCProxy::buildModelFMU(QString className, QString version, QString type, QString fileNamePrefix, QList<QString> platforms, bool includeResources,
                                QString method, const FMUDefaultExperiment &experiment)
{
  fileNamePrefix = fileNamePrefix.isEmpty() ? "<default>" : fileNamePrefix;
  QString fmuFileName = mpOMCInterface->buildModelFMU(className, version, type, fileNamePrefix, platforms, includeResources, method, experiment.startTime,
                                                      experiment.stopTime, experiment.numberOfIntervals, experiment.stepSize, experiment.tolerance);
  printMessagesStringInternal();
  return fmuFileName;
}

/*!
 * \brief OMCProxy::translateModelFMU
 * Creates the FMU of the model.
 * \param className - the name of the class.
 * \param version - the fmu version
 * \param type - the fmu type
 * \param fileNamePrefix
 * \param platforms
 * \param includeResources
 * \param method
 * \param experiment
 * \return
 */
bool OMCProxy::translateModelFMU(QString className, QString version, QString type, QString fileNamePrefix, QList<QString> platforms, bool includeResources,
                                 QString method, const FMUDefaultExperiment &experiment)
{
  fileNamePrefix = fileNamePrefix.isEmpty() ? "<default>" : fileNamePrefix;
  bool result = mpOMCInterface->translateModelFMU(className, version, type, fileNamePrefix, platforms, includeResources, method, experiment.startTime,
                                                  experiment.stopTime, experiment.numberOfIntervals, experiment.stepSize, experiment.tolerance);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::translateModelXML
 * Creates the XML of the model.
 * \param className - the name of the class.
 * \return the created XML location
 */
QString OMCProxy::translateModelXML(QString className)
{
  sendCommand("translateModelXML(" + className + ")");
  QString xmlFileName = StringHandler::unparse(getResult());
  printMessagesStringInternal();
  return xmlFileName;
}

/*!
 * \brief OMCProxy::importFMU
 * Imports the FMU
 * \param fmuName - the FMU location
 * \param outputDirectory - the output location
 * \param logLevel - the logging level
 * \param debugLogging - enables the debug logging for the imported FMU.
 * \param generateInputConnectors - generates the input variables as connectors
 * \param generateOutputConnectors - generates the output variables as connectors.
 * \param modelName - Name of the generated model. If empty then the name is auto generated using FMU information.
 * \return generated Modelica Code file path
 */
QString OMCProxy::importFMU(QString fmuName, QString outputDirectory, int logLevel, bool debugLogging, bool generateInputConnectors,
                            bool generateOutputConnectors, QString modelName)
{
  outputDirectory = outputDirectory.isEmpty() ? "<default>" : outputDirectory;
  modelName = modelName.isEmpty() ? "default" : modelName;
  QString fmuFileName = mpOMCInterface->importFMU(fmuName, outputDirectory, logLevel, true, debugLogging, generateInputConnectors, generateOutputConnectors, modelName);
  printMessagesStringInternal();
  return fmuFileName;
}

/*!
 * \brief OMCProxy::importFMUModelDescription
 * Imports the FMU model description xml
 * \param fmuModelDescriptionName - the modelDescription xml location
 * \param outputDirectory - the output location
 * \param logLevel - the logging level
 * \param debugLogging - enables the debug logging for the imported FMU.
 * \param generateInputConnectors - generates the input variables as connectors
 * \param generateOutputConnectors - generates the output variables as connectors.
 * \return generated Modelica Code file path
 */
QString OMCProxy::importFMUModelDescription(QString fmuModelDescriptionName, QString outputDirectory, int logLevel, bool debugLogging, bool generateInputConnectors,
                            bool generateOutputConnectors)
{
  outputDirectory = outputDirectory.isEmpty() ? "<default>" : outputDirectory;
  QString fmuFileName = mpOMCInterface->importFMUModelDescription(fmuModelDescriptionName, outputDirectory, logLevel, true, debugLogging, generateInputConnectors,
                                                  generateOutputConnectors);
  printMessagesStringInternal();
  return fmuFileName;
}

/*!
  Reads the matching algorithm used during the simulation.
  \return the name of the matching algorithm
  */
QString OMCProxy::getMatchingAlgorithm()
{
  return mpOMCInterface->getMatchingAlgorithm();
}

/*!
 * \brief OMCProxy::getAvailableMatchingAlgorithms
 * Reads the list of available matching algorithms.
 * \return
 */
OMCInterface::getAvailableMatchingAlgorithms_res OMCProxy::getAvailableMatchingAlgorithms()
{
  return mpOMCInterface->getAvailableMatchingAlgorithms();
}

/*!
 * \brief OMCProxy::getIndexReductionMethod
 * Reads the index reduction method used during the simulation.
 * \return the name of the index reduction method.
 */
QString OMCProxy::getIndexReductionMethod()
{
  return mpOMCInterface->getIndexReductionMethod();
}

/*!
  Sets the matching algorithm.
  \param matchingAlgorithm - the macthing algorithm to set
  \return true on success
  */
bool OMCProxy::setMatchingAlgorithm(QString matchingAlgorithm)
{
  sendCommand("setMatchingAlgorithm(\"" + matchingAlgorithm + "\")");
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::getAvailableIndexReductionMethods
 * Reads the list of available index reduction methods.
 * \return
 */
OMCInterface::getAvailableIndexReductionMethods_res OMCProxy::getAvailableIndexReductionMethods()
{
  return mpOMCInterface->getAvailableIndexReductionMethods();
}

/*!
  Sets the index reduction method.
  \param method the index reduction method to set
  \return true on success
  */
bool OMCProxy::setIndexReductionMethod(QString method)
{
  sendCommand("setIndexReductionMethod(\"" + method + "\")");
  if (StringHandler::unparseBool(getResult())) {
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::getCommandLineOptions
 * Returns the enabled command line options.
 * \return
 */
QList<QString> OMCProxy::getCommandLineOptions()
{
  return mpOMCInterface->getCommandLineOptions();
}

/*!
 * \brief OMCProxy::setCommandLineOptions
 * Sets the OMC CommandLineOptions.
 * \param options - a space separated list fo OMC command line options e.g. -d=initialization --cheapmatchingAlgorithm=3
 * \return true on success
 */
bool OMCProxy::setCommandLineOptions(QString options)
{
  bool result = mpOMCInterface->setCommandLineOptions(options);
  if (!result) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::clearCommandLineOptions
 * Clears the OMC CommandLineOptions.
 * \return true on success
 */
bool OMCProxy::clearCommandLineOptions()
{
  bool result = mpOMCInterface->clearCommandLineOptions();
  if (result) {
    setOMEditDebugFlag();
    return true;
  } else {
    printMessagesStringInternal();
    return false;
  }
}

/*!
 * \brief OMCProxy::setOMEditDebugFlag
 * Tells omc that OMEdit is its host, so it emits the output only a GUI reads.
 * A property of the session, hence re-applied whenever the options are cleared.
 */
void OMCProxy::setOMEditDebugFlag()
{
  setCommandLineOptions("-d=omedit");
  setCommandLineOptions(QString("--instanceAPIDepth=%1").arg(MainWindow::instance()->getNewApiDepth()));
}

bool OMCProxy::enableNewInstantiation()
{
  return mpOMCInterface->enableNewInstantiation();
}

bool OMCProxy::disableNewInstantiation()
{
  return mpOMCInterface->disableNewInstantiation();
}

/*!
 * \brief OMCProxy::makeDocumentationUriToFileName
 * Helper function for getDocumentationAnnotation. Takes the documentation html and replaces the modelica links with absolute pahts.\n
 * \param documentation - in html form.
 * \return New documentation in html form.
 */
QString OMCProxy::makeDocumentationUriToFileName(QString documentation)
{
  // get img src tags
  static const QRegularExpression imgRegExp("\\<img[^\\>]*src\\s*=\\s*\"([^\"]*)\"[^\\>]*\\>", QRegularExpression::CaseInsensitiveOption);
  QRegularExpressionMatchIterator imgIterator = imgRegExp.globalMatch(documentation);
  QStringList attributeMatches;
  QStringList tagMatches;
  while (imgIterator.hasNext()) {
    QRegularExpressionMatch match = imgIterator.next();
    tagMatches.append(match.captured(0)); // complete tag
    attributeMatches.append(match.captured(1)); // attribute
  }
  // get script src tags
  static const QRegularExpression scriptRegExp("\\<script[^\\>]*src\\s*=\\s*\"([^\"]*)\"[^\\>]*\\>", QRegularExpression::CaseInsensitiveOption);
  QRegularExpressionMatchIterator scriptIterator = scriptRegExp.globalMatch(documentation);
  while (scriptIterator.hasNext()) {
    QRegularExpressionMatch match = scriptIterator.next();
    tagMatches.append(match.captured(0)); // complete tag
    attributeMatches.append(match.captured(1));
  }
  // get link href tags
  static const QRegularExpression linkRegExp("\\<link[^\\>]*href\\s*=\\s*\"([^\"]*)\"[^\\>]*\\>", QRegularExpression::CaseInsensitiveOption);
  QRegularExpressionMatchIterator linkIterator = linkRegExp.globalMatch(documentation);
  while (linkIterator.hasNext()) {
    QRegularExpressionMatch match = linkIterator.next();
    tagMatches.append(match.captured(0)); // complete tag
    attributeMatches.append(match.captured(1));
  }
  // go through the list of links and convert them if needed.
  foreach (QString attribute, attributeMatches) {
    // ticket:4923 Modelica specification allows both modelica:// and Modelica://
    if (attribute.startsWith("modelica://") || attribute.startsWith("Modelica://")) {
      QString fileName = uriToFilename(attribute);
#if defined(_WIN32)
      documentation = documentation.replace(attribute, "file:///" + fileName);
#else
      documentation = documentation.replace(attribute, "file://" + fileName);
#endif
    } else {
      //! @todo The img src value starts with modelica:// for MSL 3.2.1. Handle the other cases in this else block.
    }
  }
  return documentation;
}

/*!
  Takes the Modelica file link as modelica://Modelica/Resources/Images/ABC.png and returns the absolute path for it.
  \param uri - the modelica link of the file
  \return absolute path
  */
QString OMCProxy::uriToFilename(QString uri)
{
  sendCommand("uriToFilename(\"" + uri + "\")");
  QString result = StringHandler::removeFirstLastParentheses(getResult());
  result = result.prepend("{").append("}");
  QStringList results = StringHandler::unparseStrings(result);
  /* the second argument of uriToFilename result is error string. */
  if (results.size() > 1 && !results.at(1).isEmpty()) {
    QString errorString = results.at(1);
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, errorString, Helper::scriptingKind, Helper::errorLevel));
  }
  if (results.size() > 0) {
    return results.first();
  } else {
    return "";
  }
}

/*!
 * \brief OMCProxy::setModelicaPath
 * Sets the Modelica library path.
 * \param path
 */
bool OMCProxy::setModelicaPath(const QString &path)
{
  bool result = mpOMCInterface->setModelicaPath(path);
  printMessagesStringInternal();
  MainWindow::instance()->addSystemLibraries();
  return result;
}

/*!
 * \brief OMCProxy::getModelicaPath
 * Gets the modelica library path
 * \return the library path
 */
QString OMCProxy::getModelicaPath()
{
  QString result = mpOMCInterface->getModelicaPath();
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getHomeDirectoryPath
 * Returns the user HOME directory path.
 * \return
 */
QString OMCProxy::getHomeDirectoryPath()
{
  QString result = mpOMCInterface->getHomeDirectoryPath();
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getAvailableLibraries
 * Gets the available libraries.
 * \return the list of libaries.
 */
QStringList OMCProxy::getAvailableLibraries()
{
  QStringList libraries = mpOMCInterface->getAvailableLibraries();
  // Add OpenModelica to the list.
  libraries.append("OpenModelica");
  libraries.sort();
  return libraries;
}

/*!
 * \brief OMCProxy::getAvailableLibraryVersions
 * Gets the library versions.
 * \return
 */
QStringList OMCProxy::getAvailableLibraryVersions(QString libraryName)
{
  return mpOMCInterface->getAvailableLibraryVersions(libraryName);
}

/*!
 * \brief OMCProxy::convertUnits
 * Returns the scale factor and offset used when converting two units.\n
 * Returns false if the types are not compatible and should not be converted.
 * \param from
 * \param to
 * \return
 */
OMCInterface::convertUnits_res OMCProxy::convertUnits(QString from, QString to)
{
  foreach (UnitConverion unitConversion, mUnitConversionList) {
    if ((unitConversion.mFromUnit.compare(from) == 0) && (unitConversion.mToUnit.compare(to) == 0)) {
      return unitConversion.mConvertUnits;
    }
  }
  OMCInterface::convertUnits_res convertUnits_res = mpOMCInterface->convertUnits(from, to);
  UnitConverion unitConverion;
  unitConverion.mFromUnit = from;
  unitConverion.mToUnit = to;
  unitConverion.mConvertUnits = convertUnits_res;
  mUnitConversionList.append(unitConverion);
  // show error if units are not compatible
  if (!convertUnits_res.unitsCompatible) {
    printMessagesStringInternal();
  }
  return convertUnits_res;
}

/*!
 * \brief OMCProxy::getDerivedUnits
 * Returns the list of derived units for the specified base unit.
 * \param baseUnit
 * \return
 */
QList<QString> OMCProxy::getDerivedUnits(QString baseUnit)
{
  QMap<QString, QList<QString> >::iterator derivedUnitsIterator;
  for (derivedUnitsIterator = mDerivedUnitsMap.begin(); derivedUnitsIterator != mDerivedUnitsMap.end(); ++derivedUnitsIterator) {
    if (derivedUnitsIterator.key().compare(baseUnit) == 0) {
      return derivedUnitsIterator.value();
    }
  }
  QList<QString> result = mpOMCInterface->getDerivedUnits(baseUnit);
  getErrorString();
  mDerivedUnitsMap.insert(baseUnit, result);
  return result;
}

/*!
 * \brief OMCProxy::getNamedAnnotation
 * Returns the named annotation from the class.
 * \param className
 * \param annotation
 * \param type
 * \return
 */
QString OMCProxy::getNamedAnnotation(const QString &className, const QString &annotation, StringHandler::ResultType type)
{
  sendCommand(QString("getNamedAnnotation(%1, %2)").arg(className, annotation));
  QString result = StringHandler::removeFirstLastCurlBrackets(getResult());
  switch (type) {
    case StringHandler::Integer:
      return result;
    case StringHandler::String:
    default:
      return StringHandler::unparse(result);
  }
}

/*!
 * \brief OMCProxy::getAnnotationNamedModifiers
 * Returns the list of modifiers of the named annotation.
 * \param className
 * \param annotation
 * \return
 */
QList<QString> OMCProxy::getAnnotationNamedModifiers(QString className, QString annotation)
{
  QList<QString> result = mpOMCInterface->getAnnotationNamedModifiers(className, annotation);
  getErrorString();
  return result;
}

/*!
 * \brief OMCProxy::getAnnotationModifierValue
 * Returns the value of the named annotation modifier.
 * \param className
 * \param annotation
 * \param modifier
 * \return
 */
QString OMCProxy::getAnnotationModifierValue(QString className, QString annotation, QString modifier)
{
  return mpOMCInterface->getAnnotationModifierValue(className, annotation, modifier);
}

/*!
 * \brief OMCProxy::getSimulationFlagsAnnotation
 * Returns the __OpenModelica_simulationFlags annotation as string.
 * \param className
 * \return
 */
QString OMCProxy::getSimulationFlagsAnnotation(QString className)
{
  QStringList modifiers;
  QList<QString> simulationFlags = getAnnotationNamedModifiers(className, "__OpenModelica_simulationFlags");
  foreach (QString simulationFlag, simulationFlags) {
    modifiers.append(QString("%1=\"%2\"").arg(simulationFlag)
                     .arg(getAnnotationModifierValue(className, "__OpenModelica_simulationFlags", simulationFlag)));
  }
  return QString("__OpenModelica_simulationFlags(%1)").arg(modifiers.join(","));
}

/*!
 * \brief OMCProxy::numProcessors
 * Gets the number of processors.
 * \return the number of processors.
 */
int OMCProxy::numProcessors()
{
  return mpOMCInterface->numProcessors();
}


/*!
 * \brief OMCProxy::getAllSubtypeOf
 * Returns the list of all classes that extend from baseClass given a parentClass that the subtypes should be reachable from.
 * \param baseClass - the name of the base class to look for subtypes of
 * \param parentClass - the class that the subtypes should be reachable from
 * \param includePartial = false
 * \param sort = false
 * \return
 */
QStringList OMCProxy::getAllSubtypeOf(QString baseClass, QString parentClass, bool includePartial, bool sort)
{
  return mpOMCInterface->getAllSubtypeOf(baseClass, parentClass, false /*deprecated*/, includePartial, sort);
}


/*!
 * \brief OMCProxy::getReplaceableChoices
 * Returns class names and comments for choicesAllMatching candidates
 * \param baseClass - the name of the base class to look for subtypes of
 * \param parentClass - the class that the subtypes should be reachable from
 * \param includePartial = false
 * \param sort = false
 * \return
 */
QList<QList<QString>> OMCProxy::getReplaceableChoices(QString baseClass, QString parentClass, bool includePartial, bool sort)
{
  return mpOMCInterface->getReplaceableChoices(baseClass, parentClass, includePartial, sort);
}

/*!
 * \brief OMCProxy::help
 * \param topic
 * \return
 */
QString OMCProxy::help(QString topic)
{
  return mpOMCInterface->help(topic);
}

/*!
 * \brief OMCProxy::getConfigFlagValidOptions
 * \param topic
 * \return
 */
OMCInterface::getConfigFlagValidOptions_res OMCProxy::getConfigFlagValidOptions(QString topic)
{
  return mpOMCInterface->getConfigFlagValidOptions(topic);
}

/*!
 * \brief OMCProxy::getCCompiler
 * Gets the default C compiler.
 * \return
 */
QString OMCProxy::getCompiler()
{
  return mpOMCInterface->getCompiler();
}

/*!
 * \brief OMCProxy::setCompiler
 * Sets the C compiler.
 * \param compiler
 * \return
 */
bool OMCProxy::setCompiler(QString compiler)
{
  return mpOMCInterface->setCompiler(compiler);
}

/*!
 * \brief OMCProxy::getCXXCompiler
 * Gets the default CXX compiler.
 * \return
 */
QString OMCProxy::getCXXCompiler()
{
  return mpOMCInterface->getCXXCompiler();
}

/*!
 * \brief OMCProxy::setCXXCompiler
 * Sets the CXX compiler.
 * \param compiler
 * \return
 */
bool OMCProxy::setCXXCompiler(QString compiler)
{
  return mpOMCInterface->setCXXCompiler(compiler);
}

/*!
 * \brief OMCProxy::setDebugFlags
 * \param debugFlags
 * \return
 */
bool OMCProxy::setDebugFlags(QString debugFlags)
{
  sendCommand("setDebugFlags(\"" + debugFlags + "\")");
  return StringHandler::unparseBool(getResult());
}

/*!
 * \brief OMCProxy::exportToFigaro
 * Exports the model to figaro
 * \param className
 * \param directory
 * \param database
 * \param mode
 * \param options
 * \param processor
 * \return
 */
bool OMCProxy::exportToFigaro(QString className, QString directory, QString database, QString mode, QString options, QString processor)
{
  bool result = false;
  result = mpOMCInterface->exportToFigaro(className, directory, database, mode, options, processor);
  if (!result) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::copyClass
 * Copies the class with new name to within path.
 * \param className - the class that should be copied
 * \param newClassName - the name for new class
 * \param withIn - the with in path for new class
 * \return
 */
bool OMCProxy::copyClass(QString className, QString newClassName, QString withIn)
{
  bool result = mpOMCInterface->copyClass(className, newClassName, withIn.isEmpty() ? "__OpenModelica_TopLevel" : withIn);
  if (!result) printMessagesStringInternal();
  return result;
}

/*!
  Gets the list of enumeration literals of the class.
  \param className - the enumeration class
  \return the list of enumeration literals
  */
QStringList OMCProxy::getEnumerationLiterals(QString className)
{
  sendCommand("getEnumerationLiterals(" + className + ")");
  QStringList enumerationLiterals = StringHandler::unparseStrings(getResult());
  printMessagesStringInternal();
  return enumerationLiterals;
}

/*!
 * \brief OMCProxy::getSolverMethods
 * Returns the list of solvers name and their description.
 * \param methods
 * \param descriptions
 */
void OMCProxy::getSolverMethods(QStringList *methods, QStringList *descriptions)
{
  for (int i = S_UNKNOWN + 1 ; i < S_MAX ; i++) {
    if (SOLVER_METHOD_NAME[i] != NULL) {
      *methods << SOLVER_METHOD_NAME[i];
      *descriptions << (SOLVER_METHOD_DESC[i] != NULL ? SOLVER_METHOD_DESC[i] : "");
    }
  }
}

/*!
 * \brief OMCProxy::getJacobianMethods
 * Returns the list of jacobian methods and their description.
 * \param methods
 * \param descriptions
 */
void OMCProxy::getJacobianMethods(QStringList *methods, QStringList *descriptions)
{
  for (int i = JAC_UNKNOWN + 1 ; i < JAC_MAX ; i++) {
    if (JACOBIAN_METHOD_NAME[i] != NULL) {
      *methods << JACOBIAN_METHOD_NAME[i];
      *descriptions << (JACOBIAN_METHOD_DESC[i] != NULL ? JACOBIAN_METHOD_DESC[i] : "");
    }
  }
}

/*!
 * \brief OMCProxy::getJacobianFlagDetailedDescription
 * Returns the Jacobian flag detailed description
 * \return
 */
QString OMCProxy::getJacobianFlagDetailedDescription()
{
  return FLAG_DETAILED_DESC[FLAG_JACOBIAN];
}

/*!
 * \brief OMCProxy::getInitializationMethods
 * Returns the list of initialization methods name and their description.
 * \param methods
 * \param descriptions
 */
void OMCProxy::getInitializationMethods(QStringList *methods, QStringList *descriptions)
{
  for (int i = IIM_UNKNOWN + 1 ; i < IIM_MAX ; i++) {
    if (INIT_METHOD_NAME[i] != NULL) {
      *methods << INIT_METHOD_NAME[i];
      *descriptions << (INIT_METHOD_DESC[i] != NULL ? INIT_METHOD_DESC[i] : "");
    }
  }
}

/*!
 * \brief OMCProxy::getLinearSolvers
 * Returns the list of linear solvers name and their description.
 * \param methods
 * \param descriptions
 */
void OMCProxy::getLinearSolvers(QStringList *methods, QStringList *descriptions)
{
  for (int i = LS_NONE + 1 ; i < LS_MAX ; i++) {
    if (LS_NAME[i] != NULL) {
      *methods << LS_NAME[i];
      *descriptions << (LS_DESC[i] != NULL ? LS_DESC[i] : "");
    }
  }
}

/*!
 * \brief OMCProxy::getNonLinearSolvers
 * Returns the list of non-linear solvers name and their description.
 * \param methods
 * \param descriptions
 */
void OMCProxy::getNonLinearSolvers(QStringList *methods, QStringList *descriptions)
{
  for (int i = NLS_NONE + 1 ; i < NLS_MAX ; i++) {
    if (NLS_NAME[i] != NULL) {
      *methods << NLS_NAME[i];
      *descriptions << (NLS_DESC[i] != NULL ? NLS_DESC[i] : "");
    }
  }
}

/*!
 * \brief OMCProxy::getLogStreams
 * Returns the list of simulation logging flags name and their description.
 * \param names
 * \param descriptions
 */
void OMCProxy::getLogStreams(QStringList *names, QStringList *descriptions)
{
  for (int i = firstOMCErrorStream ; i < OMC_SIM_LOG_MAX ; i++) {
    if (OMC_LOG_STREAM_NAME[i] != NULL) {
      *names << OMC_LOG_STREAM_NAME[i];
      *descriptions << (OMC_LOG_STREAM_DESC[i] != NULL ? OMC_LOG_STREAM_DESC[i] : "");
    }
  }
}

/*!
 * \brief OMCProxy::moveClass
 * Moves the class by offset in its enclosing class.
 * \param className
 * \param offset
 * \return
 */
bool OMCProxy::moveClass(QString className, int offset)
{
  return mpOMCInterface->moveClass(className, offset);
}

/*!
 * \brief OMCProxy::moveClassToTop
 * Moves the class to top of its enclosing class.
 * \param className
 * \return
 */
bool OMCProxy::moveClassToTop(QString className)
{
  return mpOMCInterface->moveClassToTop(className);
}

/*!
 * \brief OMCProxy::moveClassToBottom
 * Moves the class to bottom of its enclosing class.
 * \param className
 * \return
 */
bool OMCProxy::moveClassToBottom(QString className)
{
  return mpOMCInterface->moveClassToBottom(className);
}

/*!
 * \brief OMCProxy::inferBindings
 * Updates the bindings.
 * \param className
 * \return
 */
bool OMCProxy::inferBindings(QString className)
{
  bool result = mpOMCInterface->inferBindings(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::generateVerificationScenarios
 * Generates the verification scenarios.
 * \param className
 * \return
 */
bool OMCProxy::generateVerificationScenarios(QString className)
{
  bool result = mpOMCInterface->generateVerificationScenarios(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getUses
 * Returns the uses annotation.
 * \param className
 * \return
 */
QList<QList<QString > > OMCProxy::getUses(QString className)
{
  QList<QList<QString > > result = mpOMCInterface->getUses(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getUsedClassNames
 * Returns the classes used by the total program of the class.
 * \param className
 * \return
 */
QList<QString> OMCProxy::getUsedClassNames(QString className)
{
  QList<QString> result = mpOMCInterface->getUsedClassNames(className);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::buildEncryptedPackage
 * Builds the encrypted package.
 * \param className
 * \param encrypt
 * \return
 */
bool OMCProxy::buildEncryptedPackage(QString className, bool encrypt)
{
  bool result = mpOMCInterface->buildEncryptedPackage(className, encrypt);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::parseEncryptedPackage
 * Parse the file. Doesn't load it into OMC.
 * \param fileName - the file to parse.
 * \param workingDirectory
 * \return
 */
QList<QString> OMCProxy::parseEncryptedPackage(QString fileName, QString workingDirectory)
{
  QList<QString> result;
  fileName = fileName.replace('\\', '/');
  result = mpOMCInterface->parseEncryptedPackage(fileName, workingDirectory);
  if (result.isEmpty()) {
    printMessagesStringInternal();
  }
  return result;
}

/*!
 * \brief OMCProxy::loadEncryptedPackage
 * Loads the encrypted package.
 * \param fileName
 * \param workingDirectory
 * \return
 */
bool OMCProxy::loadEncryptedPackage(QString fileName, QString workingDirectory, bool skipUnzip, bool uses, bool notify, bool requireExactVersion)
{
  bool result = mpOMCInterface->loadEncryptedPackage(fileName, workingDirectory, skipUnzip, uses, notify, requireExactVersion);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::installPackage
 * Installs the package.
 * \param library
 * \param version
 * \param exactMatch
 * \return
 */
bool OMCProxy::installPackage(const QString &library, const QString &version, bool exactMatch)
{
  bool result = mpOMCInterface->installPackage(library, version, exactMatch);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::updatePackageIndex
 * Updates the package index.
 * \return
 */
bool OMCProxy::updatePackageIndex()
{
  bool result = mpOMCInterface->updatePackageIndex();
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::upgradeInstalledPackages
 * Upgrades installed packages that have been registered by the package manager.
 * \param installNewestVersions
 * \return
 */
bool OMCProxy::upgradeInstalledPackages(bool installNewestVersions)
{
  bool result = mpOMCInterface->upgradeInstalledPackages(installNewestVersions);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getAvailablePackageVersions
 * Returns the available package versions in preference order.
 * \param pkg
 * \param version
 * \return
 */
QStringList OMCProxy::getAvailablePackageVersions(QString pkg, QString version)
{
  QStringList result = mpOMCInterface->getAvailablePackageVersions(pkg, version);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::convertPackageToLibrary
 * Runs the conversion script for a library on a selected package.
 * \param packageToConvert
 * \param library
 * \param libraryVersion
 * \return
 */
bool OMCProxy::convertPackageToLibrary(const QString &packageToConvert, const QString &library, const QString &libraryVersion)
{
  bool result = mpOMCInterface->convertPackageToLibrary(packageToConvert, library, libraryVersion);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::getAvailablePackageConversionsFrom
 * Returns the versions that provide conversion from the requested version of the library.
 * \param pkg
 * \param version
 * \return
 */
QList<QString> OMCProxy::getAvailablePackageConversionsFrom(const QString &pkg, const QString &version)
{
  QList<QString> result = mpOMCInterface->getAvailablePackageConversionsFrom(pkg, version);
  printMessagesStringInternal();
  return result;
}

/*
 * Accessors exported by the compiler runtime (Compiler/runtime/ModelInstanceReference_omc.c)
 * for the getModelInstanceReference (issue #15219) handle registry. They are linked in via
 * OpenModelicaCompiler. _get returns the boxed (list-form) JSON value for a handle and
 * _release frees the registry slot.
 */
#if !defined(__EMSCRIPTEN__)
extern "C" void* ModelInstanceReference_get(int handle);
extern "C" int ModelInstanceReference_release(int handle);
#endif

/*!
 * \brief OMCProxy::jsonValueFromMM
 * Recursively converts a boxed MetaModelica JSON value (as produced by
 * getModelInstanceReference and normalised by NFApi to list form) into a QJsonValue,
 * bypassing string serialization and QJsonDocument::fromJson (issue #15219).
 * Only the list-form node kinds appear (LIST_OBJECT/LIST), never OBJECT/ARRAY.
 * \param value boxed JSON uniontype value
 * \return
 */
/* Converts a boxed MetaModelica string to a QString.
 * MMC_STRINGDATA expands to a struct member declared as `char data[1]` (a flexible array
 * member with a bogus size of 1), so its type is char[1], not char*. Passed directly to
 * QString::fromUtf8 that array binds Qt's QByteArrayView overload using the *declared* size
 * (1 byte), truncating every string to its first character. The explicit (const char*) cast
 * forces array-to-pointer decay so the strlen-based fromUtf8(const char*) overload is used. */
#ifndef OMC_RUST_ABI
static QString stringFromMM(void *mmString)
{
  return QString::fromUtf8((const char*) MMC_STRINGDATA(mmString));
}
#endif

// Not on wasm: the boxed value lives in the worker, so getModelInstance() uses
// the JSON-string path instead and this walker is never referenced.
#if defined(OMC_RUST_ABI) && !defined(__EMSCRIPTEN__)
// Rust omc port: the boxed value is the port's own JSON tree, walked through the
// typed omc_json_* C ABI (openmodelica_backend_main::ModelInstanceReference)
// rather than MMC record/cons-cell macros. Node kinds match the MMC version's
// JSON.* constructors; the value reaches here normalised to list form
// (LIST_OBJECT/LIST), so only those aggregates appear.
QJsonValue OMCProxy::jsonValueFromMM(void *value)
{
  switch (omc_json_kind(value)) {
    case OMC_JSON_LIST_OBJECT: {
      QJsonObject object;
      OmcJsonIter *it = omc_json_iter_new(value);
      for (; !omc_json_iter_at_end(it); omc_json_iter_advance(it)) {
        size_t keyLen = 0;
        const char *key = omc_json_iter_key(it, &keyLen);
        object.insert(QString::fromUtf8(key, (int) keyLen),
                      jsonValueFromMM(const_cast<void*>(omc_json_iter_value(it))));
      }
      omc_json_iter_free(it);
      return object;
    }
    case OMC_JSON_LIST: {
      QJsonArray array;
      OmcJsonIter *it = omc_json_iter_new(value);
      for (; !omc_json_iter_at_end(it); omc_json_iter_advance(it)) {
        array.append(jsonValueFromMM(const_cast<void*>(omc_json_iter_value(it))));
      }
      omc_json_iter_free(it);
      return array;
    }
    case OMC_JSON_STRING: {
      size_t len = 0;
      const char *s = omc_json_string(value, &len);
      return QJsonValue(QString::fromUtf8(s, (int) len));
    }
    case OMC_JSON_INTEGER:
      // qint64 (not double) so the value is integer-typed, matching QJsonDocument::fromJson.
      return QJsonValue((qint64) omc_json_integer(value));
    case OMC_JSON_NUMBER:
      return QJsonValue(omc_json_number(value));
    case OMC_JSON_TRUE:
      return QJsonValue(true);
    case OMC_JSON_FALSE:
      return QJsonValue(false);
    default:
      // OMC_JSON_NULL, and defensively OBJECT/ARRAY which should never reach here after normalisation.
      return QJsonValue(QJsonValue::Null);
  }
}
#elif !defined(OMC_RUST_ABI)
QJsonValue OMCProxy::jsonValueFromMM(void *value)
{
  // A boxed uniontype record stores its record_description in slot 0 and its fields in slots 1..n.
  struct record_description *desc = (struct record_description*) MMC_STRUCTDATA(value)[0];
  const char *name = desc->name;
  if (strcmp(name, "JSON.LIST_OBJECT") == 0) {
    QJsonObject object;
    void *lst = MMC_STRUCTDATA(value)[1];
    while (!MMC_NILTEST(lst)) {
      // each element is a tuple<String, JSON>: slot 0 is the key, slot 1 is the value (tuples carry no descriptor).
      void *pair = MMC_CAR(lst);
      object.insert(stringFromMM(MMC_STRUCTDATA(pair)[0]), jsonValueFromMM(MMC_STRUCTDATA(pair)[1]));
      lst = MMC_CDR(lst);
    }
    return object;
  } else if (strcmp(name, "JSON.LIST") == 0) {
    QJsonArray array;
    void *lst = MMC_STRUCTDATA(value)[1];
    while (!MMC_NILTEST(lst)) {
      array.append(jsonValueFromMM(MMC_CAR(lst)));
      lst = MMC_CDR(lst);
    }
    return array;
  } else if (strcmp(name, "JSON.STRING") == 0) {
    return QJsonValue(stringFromMM(MMC_STRUCTDATA(value)[1]));
  } else if (strcmp(name, "JSON.INTEGER") == 0) {
    // qint64 (not double) so the value is integer-typed, matching QJsonDocument::fromJson
    // which parses whole numbers as integers (Qt distinguishes integer vs double QJsonValues).
    return QJsonValue((qint64) MMC_UNTAGFIXNUM(MMC_STRUCTDATA(value)[1]));
  } else if (strcmp(name, "JSON.NUMBER") == 0) {
    return QJsonValue(mmc_prim_get_real(MMC_STRUCTDATA(value)[1]));
  } else if (strcmp(name, "JSON.TRUE") == 0) {
    return QJsonValue(true);
  } else if (strcmp(name, "JSON.FALSE") == 0) {
    return QJsonValue(false);
  }
  // JSON.NULL, and defensively JSON.OBJECT/JSON.ARRAY which should never reach here after normalisation.
  return QJsonValue(QJsonValue::Null);
}
#endif // jsonValueFromMM (not on wasm)

/*!
 * \brief OMCProxy::getModelInstance
 * \param className
 * \param prettyPrint
 * \param icon
 * \return
 */
QJsonObject OMCProxy::getModelInstance(const QString &className, const QString &context, const QString &modifier, bool prettyPrint, bool icon)
{
  // Reference path (issue #15219): fetch an in-memory handle and walk the boxed JSON tree directly,
  // skipping JSON.toString (omc) and QJsonDocument::fromJson (OMEdit). Gated behind --NAPINoJson=true.
  // mpOMCInterface is the in-process linked compiler library, so the boxed value's address is valid here.
  // Falls back to the JSON-string path on failure (handle <= 0).
  // Not on wasm: omc runs in a Web Worker, so the boxed value's address is not
  // valid on the main thread — always use the JSON-string path below (the string
  // crosses the bridge fine and QJsonDocument parses it here).
#if !defined(__EMSCRIPTEN__)
  if (MainWindow::instance()->isNewApiNoJson()) {
    QElapsedTimer refTimer;
    if (MainWindow::instance()->isNewApiProfiling()) {
      refTimer.start();
    }
    QString cnt = context.isEmpty() ? QString("__NoContext") : context;
    int handle = 0;
    if (icon) {
      QList<QString> filter;
      filter << "Icon" << "IconMap" << "Diagram" << "DiagramMap" << "experiment" << "Documentation";
      handle = mpOMCInterface->getModelInstanceAnnotationReference(className, filter);
    } else {
      handle = mpOMCInterface->getModelInstanceReference(className, cnt, modifier);
    }
    printMessagesStringInternal();
    if (handle > 0) {
      void *value = ModelInstanceReference_get(handle);
      QJsonObject object;
      if (value) {
        object = jsonValueFromMM(value).toObject();
      }
      ModelInstanceReference_release(handle);
      if (MainWindow::instance()->isNewApiProfiling()) {
        const QString api = icon ? "getModelInstanceAnnotationReference" : "getModelInstanceReference";
        double elapsed = (double)refTimer.elapsed() / 1000.0;
        MainWindow::instance()->writeNewApiProfiling(QString("Time for %1(%2) + direct walk %3 secs").arg(api, className, QString::number(elapsed, 'f', 6)));
      }
      return object;
    }
    // handle <= 0: fall through to the JSON-string path below.
  }
#endif // reference-walker path (not on wasm)

  QElapsedTimer timer;
  if (MainWindow::instance()->isNewApiProfiling()) {
    timer.start();
  }

  QString modelInstanceJson = "";
  QString cnt = context.isEmpty() ? QString("__NoContext") : context;

  if (icon) {
    QList<QString> filter;
    filter << "Icon" << "IconMap" << "Diagram" << "DiagramMap" << "experiment" << "Documentation";
    modelInstanceJson = mpOMCInterface->getModelInstanceAnnotation(className, filter, prettyPrint);
    if (modelInstanceJson.isEmpty()) {
      if (MainWindow::instance()->isDebug()) {
        QString msg = QString("<b>getModelInstanceAnnotation(%1, {%3}, %2)</b> failed. Using <b>getModelInstance(%1, %2)</b>.")
                      .arg(className).arg(prettyPrint ? "true" : "false").arg(filter.join(", "));
        MessageItem messageItem(MessageItem::Modelica, msg, Helper::scriptingKind, Helper::errorLevel);
        MessagesWidget::instance()->addGUIMessage(messageItem);
        printMessagesStringInternal();
      } else {
        getErrorString();
      }
      modelInstanceJson = mpOMCInterface->getModelInstance(className, cnt, modifier, prettyPrint);
    }
  } else {
    modelInstanceJson = mpOMCInterface->getModelInstance(className, cnt, modifier, prettyPrint);
  }

  if (MainWindow::instance()->isNewApiProfiling()) {
    const QString api = icon ? "getModelInstanceAnnotation" : "getModelInstance";
    double elapsed = (double)timer.elapsed() / 1000.0;
    MainWindow::instance()->writeNewApiProfiling(QString("Time for %1(%2) %3 secs").arg(api, className, QString::number(elapsed, 'f', 6)));
  }

  printMessagesStringInternal();
  if (!modelInstanceJson.isEmpty()) {
    if (MainWindow::instance()->isNewApiProfiling()) {
      timer.restart();
    }
    QJsonParseError jsonParserError;
    QJsonDocument doc = QJsonDocument::fromJson(modelInstanceJson.toUtf8(), &jsonParserError);
    if (doc.isNull()) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                            QString("Failed to parse model instance json for class %1 with error %2.")
                                                            .arg(className, jsonParserError.errorString()),
                                                            Helper::scriptingKind, Helper::errorLevel));
    }
    if (MainWindow::instance()->isNewApiProfiling()) {
      double elapsed = (double)timer.elapsed() / 1000.0;
      MainWindow::instance()->writeNewApiProfiling(QString("Time for converting string JSON to QJsonDocument %1 secs").arg(QString::number(elapsed, 'f', 6)));
    }
    return doc.object();
  }
  return QJsonObject();
}

/*!
 * \brief OMCProxy::getModelInstanceComponent
 * Returns the JSON of one component of a model instance, e.g. a.b.
 * \param className
 * \param component
 * \return
 */
QJsonObject OMCProxy::getModelInstanceComponent(const QString &className, const QString &component)
{
  QElapsedTimer timer;
  timer.start();
#if !defined(__EMSCRIPTEN__)
  // read the structure from memory, see getModelInstance.
  if (MainWindow::instance()->isNewApiNoJson()) {
    const int handle = mpOMCInterface->getModelInstanceComponentReference(className, component);
    printMessagesStringInternal();
    if (handle > 0) {
      void *value = ModelInstanceReference_get(handle);
      QJsonObject object;
      if (value) {
        object = jsonValueFromMM(value).toObject();
      }
      ModelInstanceReference_release(handle);
      if (MainWindow::instance()->isNewApiProfiling()) {
        double elapsed = (double)timer.elapsed() / 1000.0;
        MainWindow::instance()->writeNewApiProfiling(QString("Time for getModelInstanceComponentReference(%1, %2) + direct walk %3 secs").arg(className, component, QString::number(elapsed, 'f', 6)));
      }
      return object;
    }
    timer.restart();
  }
#endif
  const QString componentJson = mpOMCInterface->getModelInstanceComponent(className, component, false);
  if (MainWindow::instance()->isNewApiProfiling()) {
    double elapsed = (double)timer.elapsed() / 1000.0;
    MainWindow::instance()->writeNewApiProfiling(QString("Time for getModelInstanceComponent(%1, %2) %3 secs").arg(className, component, QString::number(elapsed, 'f', 6)));
  }
  printMessagesStringInternal();
  return QJsonDocument::fromJson(componentJson.toUtf8()).object();
}

/*!
 * \brief OMCProxy::modifierToJSON
 * Converts the modifier to JSON format.
 * \param modifier
 * \param prettyPrint
 * \return
 */
QJsonObject OMCProxy::modifierToJSON(const QString &modifier, bool prettyPrint)
{
  QString modifierJson = mpOMCInterface->modifierToJSON(modifier, prettyPrint);
  printMessagesStringInternal();
  if (!modifierJson.isEmpty() && modifierJson.compare(QStringLiteral("null")) != 0) {
    QJsonParseError jsonParserError;
    QJsonDocument doc = QJsonDocument::fromJson(modifierJson.toUtf8(), &jsonParserError);
    if (doc.isNull()) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                            QString("Failed to parse modifier to json with error %1.").arg(jsonParserError.errorString()),
                                                            Helper::scriptingKind, Helper::errorLevel));
    }
    return doc.object();
  }
  return QJsonObject();
}

/*!
 * \brief OMCProxy::storeAST
 * Stores the AST and return an id handle.
 * \return
 */
int OMCProxy::storeAST()
{
  int id = mpOMCInterface->storeAST();
  printMessagesStringInternal();
  return id;
}

/*!
 * \brief OMCProxy::restoreAST
 * Restores the AST to a specific id handle.
 * \param id
 * \return
 */
bool OMCProxy::restoreAST(int id)
{
  bool result = mpOMCInterface->restoreAST(id);
  printMessagesStringInternal();
  return result;
}

/*!
 * \brief OMCProxy::reverseLookup
 * Searches for uses of the given name in either all loaded classes or a given class.
 * \param className
 * \param scope
 * \param exactMatch
 * \param prettyPrint
 * \return
 */
QJsonArray OMCProxy::reverseLookup(const QString &className, const QString &scope, bool exactMatch, bool prettyPrint)
{
  QString resultJson = mpOMCInterface->reverseLookup(className, scope, exactMatch, prettyPrint);
  printMessagesStringInternal();
  if (!resultJson.isEmpty()) {
    QJsonParseError jsonParserError;
    QJsonDocument doc = QJsonDocument::fromJson(resultJson.toUtf8(), &jsonParserError);
    // Check for parse errors
    if (jsonParserError.error != QJsonParseError::NoError) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                            QString("Failed to parse reverse lookup json for class %1 with error %2.")
                                                            .arg(className, jsonParserError.errorString()),
                                                            Helper::scriptingKind, Helper::errorLevel));
      return QJsonArray();
    }
    // Ensure root is an array
    if (!doc.isArray()) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                            QString("Expected JSON array for class %1 but got different type.")
                                                            .arg(className), Helper::scriptingKind, Helper::errorLevel));
      return QJsonArray();
    }
    return doc.array();
  }
  return QJsonArray();
}

/*!
 * \brief OMCProxy::clear
 * Clears all loaded classes.
 */
bool OMCProxy::clear()
{
  bool result = mpOMCInterface->clear();
  printMessagesStringInternal();
  return result;
}

/*!
  \class CustomExpressionBox
  \brief A text box for executing OMC commands.
  */
/*!
  \param pOMCProxy - pointer to OMCProxy
  */
CustomExpressionBox::CustomExpressionBox(OMCProxy *pOMCProxy)
{
  mpOMCProxy = pOMCProxy;
}

/*!
  Reimplementation of keyPressEvent.
  */
void CustomExpressionBox::keyPressEvent(QKeyEvent *event)
{
  switch (event->key())
  {
    case Qt::Key_Up:
      mpOMCProxy->getPreviousCommand();
      break;
    case Qt::Key_Down:
      mpOMCProxy->getNextCommand();
      break;
    default:
      QLineEdit::keyPressEvent(event);
  }
}
