// Simulator omc Web Worker.
//
// Hosts the omc wasm module off the UI thread so compile/simulate never freezes
// the page. Talks an id-correlated RPC:
//   page → { id, cmd, ... }         worker → { type:'reply', id, ok, result|error }
// plus unsolicited { type:'status', id, text } for download progress.
import init, {
  omc_set_env, omc_init, omc_eval, omc_simulate,
  omc_enable_cancel_poll, omc_enable_progress_sink, omc_enable_fmu_aot, omc_enable_fmu_lld, omc_fmu_platforms, omc_fmu_lld_platforms,
  omc_sim_start, omc_sim_advance, omc_sim_free, omc_sim_solver_options, omc_sim_log,
  omc_fmu_cs_solvers, omc_fmi_guide,
  omc_enable_wasm_blobs,
  omc_take_pending_downloads, wasi_write_file,
  wasi_path_open, wasi_fd_read, wasi_fd_close,
  omc_sim_info, omc_sim_series, omc_sim_time, omc_sim_column, omc_sim_parameters, omc_sim_units,
  omc_sim_result_as,
} from '../omc/OpenModelicaCompiler.js';
import * as OmcModule from '../omc/OpenModelicaCompiler.js';
import { openStore } from '../omc-store.js';
// Shared MultiBody animation core (standalone wasm), the same module the FMI
// simulator uses; fed here from the omc result store rather than an FMU.
import { buildAnimData, attachCadMeshes } from '../anim/anim-core.js';
// Compiles an exported FMU's component for a native platform, in its own worker.
import { installFmuAot } from '../fmu-aot.js';
// Links the FMUs of --simCodeTarget=cranelift, in its own worker.
import { installFmuLld } from '../fmu-lld.js';
import { installWasmBlobs } from '../wasm-blobs.js';
import { describeError } from '../wasm-stack.js';

// Set by a {cmd:'cancelSim'} message; honored by `runResumable` between chunks, so a
// long sim is cancelled without killing the worker (which would drop the MSL + JIT).
let simCancel = false;

// Cross-thread cancel bit (SharedArrayBuffer index 0) the omc polls via
// globalThis.__omcPollCancel. Unlike simCancel it works while the worker is parked
// in a single synchronous omc call, since the page writes shared memory directly.
let cancelFlag = null;
function clearCancel() { if (cancelFlag) Atomics.store(cancelFlag, 0, 0); }

// Installed libraries and the parse cache, kept between sessions (omc-store.js),
// saved at the end of each command.
let store = null;

// One omc command at a time. A command waiting for a download gives up its turn
// meanwhile, so the library download does not hold up the page.
let tail = Promise.resolve();
function turn() {
  let release;
  const done = new Promise((r) => { release = r; });
  const ready = tail.then(() => release);
  tail = tail.then(() => done);
  return ready;
}
let lease = null;   // { release } of the command that has the turn

let inited = false;
// Whether an FMU can be exported for a native platform here (see fmu-aot.js).
let fmuAot = false;
let fmuLld = false;

const esc = (s) => s.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\n').replace(/\t/g, '\\t');
// omc prints a String result as a Modelica literal, so undo that: an empty result
// is `""`, and a multi-line one (`getErrorString`) carries `\n` as two characters.
const unquote = (s) => {
  s = (s || '').trim();
  return (s.startsWith('"') && s.endsWith('"'))
    ? s.slice(1, -1).replace(/\\(.)/g, (_, c) => (c === 'n' ? '\n' : c === 't' ? '\t' : c)) : s;
};

// --- profiling -------------------------------------------------------------
// Per-op/per-stage timings for diagnosing where the wall time goes. Off by
// default; the per-command total is logged regardless.
const PROF = false;
let _plog = () => {};
function prof(label, fn) {
  if (!PROF) return fn();
  const t = performance.now();
  try { return fn(); } finally { _plog('⏱ ' + label + ' ' + (performance.now() - t).toFixed(1) + 'ms'); }
}
// omc_eval, timed and labelled by the head of the command string.
function oeval(src) {
  return prof('eval ' + src.slice(0, 48).replace(/\n/g, ' '), () => omc_eval(src));
}

// Read a whole VFS file (WASI path_open → fd_read → fd_close). undefined if absent.
function wasiReadFile(path) {
  const fd = wasi_path_open(path);
  if (fd < 0) return undefined;
  try { return wasi_fd_read(fd) || undefined; } finally { wasi_fd_close(fd); }
}
function base64(bytes) {
  let s = ''; const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) s += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
  return btoa(s);
}

async function fetchBytes(urls) {
  for (const url of urls) {
    try { const r = await fetch(url); if (r.ok) return new Uint8Array(await r.arrayBuffer()); } catch (_) {}
  }
  return null;
}

// Run `src`, satisfy any files it wanted, re-run until nothing new is needed.
async function evalWithDownloads(src, onStatus) {
  const mine = lease;
  const attempted = new Set();
  for (;;) {
    const result = oeval(src);
    const pending = (omc_take_pending_downloads() || []).filter((p) => !attempted.has(p.filename));
    if (pending.length === 0) return result;
    omc_eval('getErrorString()');
    const fetched = [];
    mine?.release();
    try {
      for (const item of pending) {
        attempted.add(item.filename);
        onStatus && onStatus('Downloading ' + (item.filename.split('/').pop() || item.filename) + '…');
        fetched.push([item.filename, await fetchBytes(item.urls)]);
      }
    } finally {
      if (mine) { mine.release = await turn(); lease = mine; }
    }
    for (const [filename, bytes] of fetched) if (bytes) wasi_write_file(filename, bytes);
  }
}

function lastClassName() {
  const inner = omc_eval('getClassNames()').trim().replace(/^\{|\}$/g, '').trim();
  if (!inner) return null;
  const names = inner.split(',').map((s) => s.trim()).filter(Boolean);
  return names[names.length - 1] || null;
}

// The settings simulate() actually used (from its returned SimulationResult),
// so the dialog reflects the run — no separate getSimulationOptions call.
function parseSimOptions(result) {
  const m = /simulationOptions = "([^"]*)"/.exec(result || '');
  if (!m) return null;
  const s = m[1], num = (k) => { const r = new RegExp(k + '\\s*=\\s*([0-9.eE+-]+)').exec(s); return r ? +r[1] : null; };
  return { stopTime: num('stopTime'), tolerance: num('tolerance'), intervals: num('numberOfIntervals') };
}
// simulate()'s internal stage timers (seconds) → log as ms so we can see which
// build stage dominates: front/back/simcode/templates/compile(JIT)/sim.
function logSimTimers(result) {
  if (!PROF) return;
  const g = (k) => { const r = new RegExp('time' + k + '\\s*=\\s*([0-9.eE+-]+)').exec(result || ''); return r ? (+r[1] * 1000).toFixed(1) : '?'; };
  _plog('⏱ sim internal: front=' + g('Frontend') + ' back=' + g('Backend') + ' simcode=' + g('SimCode')
    + ' tpl=' + g('Templates') + ' compile=' + g('Compile') + ' sim=' + g('Simulation') + ' total=' + g('Total') + ' (ms)');
}

// Run `fn` with API results dumped as JSON (so JSON.parse works), then restore.
function withJsonDump(fn) {
  oeval('setCommandLineOptions("--interactiveDumpFormat=json")');
  try { return fn(); } finally { oeval('setCommandLineOptions("--interactiveDumpFormat=default")'); }
}
function figuresFor(model) {
  try {
    const figs = JSON.parse(withJsonDump(() => oeval(`getModelFigures(${model})`)));
    return Array.isArray(figs) && figs.length ? figs : null;
  } catch (_) { return null; }
}
// getDocumentationAnnotation → {info, revision, infoHeader}; return the info HTML
// with any modelica:// image resolved through the VFS and inlined as a data URI.
function documentationFor(model) {
  try {
    const arr = JSON.parse(withJsonDump(() => oeval(`getDocumentationAnnotation(${model})`)));
    return inlineDocImages(Array.isArray(arr) ? (arr[0] || '') : '');
  } catch (_) { return ''; }
}
const MIME = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', svg: 'image/svg+xml', bmp: 'image/bmp' };
function modelicaUriToDataUri(uri) {
  try {
    const path = unquote(omc_eval(`uriToFilename("${esc(uri)}")`));
    if (!path) return null;
    const bytes = wasiReadFile(path);
    if (!bytes) return null;
    return 'data:' + (MIME[(path.split('.').pop() || '').toLowerCase()] || 'application/octet-stream') + ';base64,' + base64(bytes);
  } catch (_) { return null; }
}
function inlineDocImages(html) {
  return html.replace(/(<img\b[^>]*\bsrc\s*=\s*")(modelica:\/\/[^"]+)(")/gi,
    (m, pre, uri, post) => { const d = modelicaUriToDataUri(uri); return d ? pre + d + post : m; });
}

// One transferable snapshot of the finished run: everything the charts need, so
// the page pulls the whole result across in a single message instead of many.
function snapshot() {
  const info = prof('sim_info', () => omc_sim_info());
  if (!info || !info.rows) return null;
  const parameters = prof('sim_parameters', () => omc_sim_parameters()) || [];
  const series = prof('sim_series', () => omc_sim_series()) || [];
  const cols = {};                       // name -> Float64Array
  const transfer = [];
  prof('sim_columns x' + series.length, () => {
    series.forEach((m, i) => { const c = omc_sim_column(i); if (c) { cols[m.name] = c; transfer.push(c.buffer); } });
  });
  const time = prof('sim_time', () => omc_sim_time()) || null;
  if (time) transfer.push(time.buffer);
  const units = prof('sim_units', () => omc_sim_units()) || {};
  return { snap: { ok: true, info, parameters, series, cols, time, units }, transfer };
}

// Why the last installPackage failed, for the loadLibrary that follows it.
let installError = '';

function simError(fallback) {
  return { ok: false, error: unquote(omc_eval('getErrorString()')) || fallback };
}

// What omc had to say about a step that nonetheless succeeded. Only a failure
// reports the buffer to the page, so otherwise these are dropped by the next
// `getErrorString` — or shown as part of an unrelated later error.
function logCompilerMessages(what) {
  const msg = unquote(omc_eval('getErrorString()'));
  if (msg) console.warn('[omc ' + what + ']\n' + msg);
}

// The page's result format.
const RESULT_FORMAT = 'arrow';
const RESULT_SUFFIX = `_res.${RESULT_FORMAT}`;

// Chunked, cancellable integration of a prepared model. Each `omc_sim_advance`
// runs ~BUDGET_MS of wall-clock (it times itself), then we yield to the message
// loop so a queued {cmd:'cancelSim'} can set `simCancel`. A run that finishes in
// one chunk never yields. Returns the status: 1 done, 2 terminated, 3 cancelled, <0 error.
async function runResumable(prefix, simflags, onStatus) {
  simCancel = false;   // discard a cancel that raced in after the previous run
  const _t0 = performance.now();
  const flags = `${simflags} -outputFormat=${RESULT_FORMAT}`;
  if (!omc_sim_start(prefix, prefix + RESULT_SUFFIX, flags)) { logModelOutput(prefix); return -1; }
  // Split off `omc_sim_start` (compile lookup, instantiate, init, row 0) and count
  // the chunks: a run that suddenly costs more is either paying instantiation again
  // or being yielded far more often than its budget should need.
  lastPhases = { startMs: performance.now() - _t0, advanceMs: 0, chunks: 0 };
  onStatus && onStatus('Simulating…');
  const BUDGET_MS = 150;
  const _t1 = performance.now();
  try {
    for (;;) {
      if (simCancel) { simCancel = false; omc_sim_free(); return 3; }
      lastPhases.chunks++;
      const st = omc_sim_advance(BUDGET_MS);
      if (st !== 0) return st;
      await new Promise((r) => setTimeout(r, 0));   // let cancelSim land
    }
  } finally {
    lastPhases.advanceMs = performance.now() - _t1;
    logModelOutput(prefix);
  }
}

// The model's own output, which the run captures instead of the console.
// Runtime log lines are `<stream><pad>| <level><pad>| text`, continued on lines
// whose two columns are `|`; split on that so each record logs as one entry.
const LOG_HEAD = /^(\S[^|\n]*?)\s*\|\s*(\S+)\s*\| ?/;
const LOG_CONT = /^\|\s*\|\s*\| ?/;
function logModelOutput(prefix) {
  const out = omc_sim_log();
  if (!out.trim()) return;
  const records = [];
  for (const line of out.replace(/\n$/, '').split('\n')) {
    const head = LOG_HEAD.exec(line);
    if (head && !LOG_CONT.test(line)) records.push({ stream: head[1], level: head[2], lines: [line] });
    else if (records.length && (LOG_CONT.test(line) || head)) records[records.length - 1].lines.push(line);
    else records.push({ stream: '', level: 'info', lines: [line] });
  }
  for (const r of records) {
    // A violated assertion belongs in the console's warning list whatever the
    // runtime's own severity — C prints one as `info` under `noThrowAsserts`.
    const warn = r.level === 'warning' || r.level === 'error' || r.stream === 'LOG_ASSERT';
    (warn ? console.warn : console.log)('[model ' + prefix + ']\n' + r.lines.join('\n'));
  }
}

// Phase breakdown of the last `runResumable`, reported back with the snapshot.
let lastPhases = null;

// The run's simflags: the experiment, `-override=` and the solver selectors the
// page picked. They are read at `omc_sim_start`, not baked into the build, so a
// re-simulate honours a change without recompiling; an empty selection is left
// out. `-stepSize` travels with `-stopTime` because C's `read_experiment` reads
// start/stop without it as "recompute for 500 intervals", and warns.
function simflagsFor(a) {
  const sel = a.solvers || {};
  const flags = Object.keys(sel).filter((k) => sel[k]).map((k) => `-${k}=${sel[k]}`);
  if (a.method) flags.push(`-s=${a.method}`);
  if (a.stopTime) {
    const intervals = Math.max(1, Math.round(a.intervals || 500));
    flags.push(`-stopTime=${a.stopTime}`, `-stepSize=${(a.stopTime - startTimeOf(a.name)) / intervals}`);
  }
  if (a.tolerance) flags.push(`-tolerance=${a.tolerance}`);
  if (a.override) flags.push(a.override);
  return flags.join(' ');
}

// `--daeMode` decides what the backend emits, so it has to be set before a
// translation rather than passed as a simflag. The worker outlives many runs and
// the flag is global compiler state, so every translation states it either way.
function setDaeMode(on) {
  oeval(`setCommandLineOptions("--daeMode=${on ? 'true' : 'false'}")`);
}

// The model's own startTime, which the page never edits.
function startTimeOf(name) {
  const n = (omc_eval(`getSimulationOptions(${name})`).match(/-?[0-9][0-9.eE+-]*/g) || []).map(Number);
  return Number.isFinite(n[0]) ? n[0] : 0;
}

// The settings a run used, to seed the dialog: the explicit ones the page sent, or
// getSimulationOptions → (startTime, stopTime, tolerance, numberOfIntervals) for a
// fresh model driven by its `experiment` annotation.
function simOptions(name, a) {
  if (a.stopTime) return { stopTime: a.stopTime, tolerance: a.tolerance || null, intervals: a.intervals || null };
  const n = (omc_eval(`getSimulationOptions(${name})`).match(/-?[0-9][0-9.eE+-]*/g) || []).map(Number);
  return { stopTime: n[1] ?? null, tolerance: n[2] ?? null, intervals: n[3] ?? null };
}

self.onmessage = async (ev) => {
  const { id, cmd } = ev.data, a = ev.data;
  // Out-of-band: arrives while a simulate handler is parked at its inter-chunk
  // `await`, so it just raises the flag (no reply; the sim replies {cancelled:true}).
  if (cmd === 'cancelSim') { simCancel = true; return; }
  // Shares the page's cancel control block (a SharedArrayBuffer). May arrive before
  // `init`; the poll is wired once the module is up.
  if (cmd === 'setCancelBuffer') { cancelFlag = new Int32Array(a.buf); return; }
  // The page's port to the shared FMU compiler, posted before `init`.
  if (cmd === 'fmuAotPort') { installFmuAot(a.port); fmuAot = true; return; }
  if (cmd === 'fmuLldPort') { installFmuLld(a.port); fmuLld = true; return; }
  const status = (text) => self.postMessage({ type: 'status', id, text });
  const wlog = (text) => self.postMessage({ type: 'log', id, text });
  _plog = wlog;
  const _t0 = performance.now();
  const reply = (result, transfer) => {
    wlog('⏱ ' + cmd + (a.name ? ' ' + a.name : '') + ' ' + (performance.now() - _t0).toFixed(1) + 'ms');
    self.postMessage({ type: 'reply', id, ok: true, result }, transfer || []);
  };
  if (PROF) wlog('cmd ' + cmd + (a.name ? ' ' + a.name : ''));
  const mine = { release: await turn() };
  lease = mine;
  try {
    switch (cmd) {
      case 'init': {
        await init();
        omc_set_env('OPENMODELICAHOME', '/usr');
        store = await openStore(OmcModule);
        if (!omc_init()) throw new Error('omc_init() failed');
        inited = true;
        // 0 (no cancel) until the page shares a control block, so it is a no-op then.
        globalThis.__omcPollCancel = () => (cancelFlag ? Atomics.load(cancelFlag, 0) : 0);
        omc_enable_cancel_poll();
        globalThis.__omcReportProgress = () => {};
        globalThis.__omcReportProgressMessage = (text) => { if (text) self.postMessage({ type: 'status', text: text + '…' }); };
        omc_enable_progress_sink();
        installWasmBlobs();
        omc_enable_wasm_blobs();
        if (fmuAot) omc_enable_fmu_aot();
        if (fmuLld) omc_enable_fmu_lld();
        // Emit the MultiBody visualization scene (<model>_visual.xml) for every
        // simulation, so any model with animatable shapes shows a 3D view by
        // default. copyClass'd library examples carry no annotation of their own,
        // so this API call is how the option gets set (models may still opt in via
        // annotation(__OpenModelica_commandLineOptions="-d=visxml")).
        omc_eval('setCommandLineOptions("-d=visxml")');
        for (const flag of a.flags || []) omc_eval(`setCommandLineOptions("${esc(flag)}")`);
        reply({ ok: true, version: omc_eval('getVersion()'), solverOptions: omc_sim_solver_options(),
                fmuCsSolvers: omc_fmu_cs_solvers(), fmuPlatforms: fmuAot ? omc_fmu_platforms() : [],
                fmuLldPlatforms: fmuLld ? omc_fmu_lld_platforms() : [] });
        break;
      }
      case 'warmup': {
        // Tier up the engine's backend/codegen paths and compile the wasm-jit
        // runtime module once, off the critical path, by simulating a trivial
        // throwaway model. Makes this worker's first real simulate warm.
        oeval('loadString("model __Warmup Real x(start=0); equation der(x)=1; end __Warmup;")');
        oeval('simulate(__Warmup, stopTime=1.0)');
        oeval('deleteClass(__Warmup)');
        reply({ ok: true });
        break;
      }
      // A version pins both calls: installPackage puts that release in the VFS,
      // loadModel makes it resolvable by name, and without the priority it would
      // take whichever release is already there.
      case 'installPackage': {
        const exact = a.version ? `, "${esc(a.version)}", exactMatch=true` : '';
        const install = async () => (await evalWithDownloads(`installPackage(${a.name}${exact})`, status)).trim() === 'true';
        let ok = await install();
        let message = unquote(omc_eval('getErrorString()'));
        // The stored package index may be from before the library was added.
        // A download finds the file in place, so the old index goes first.
        if (!ok) {
          status('Updating the package index…');
          omc_eval('deleteFile(getHomeDirectoryPath() + "/.openmodelica/libraries/index.json")');
          await evalWithDownloads('updatePackageIndex()', status);
          omc_eval('getErrorString()');
          ok = await install();
          message = unquote(omc_eval('getErrorString()'));
        }
        installError = ok ? '' : message;
        reply({ ok, message });
        break;
      }
      case 'loadLibrary': {
        const priority = a.version ? `, {"${esc(a.version)}"}` : '';
        status('Loading ' + a.name + '…');
        if ((await evalWithDownloads(`loadModel(${a.name}${priority})`, status)).trim() !== 'true') {
          const failed = simError('Could not load ' + a.name + '.');
          if (installError) failed.error = installError + '\n' + failed.error;
          return reply(failed);
        }
        reply({ ok: true, message: omc_eval('getErrorString()').trim() });
        break;
      }
      case 'checkModel': {
        const report = unquote(await evalWithDownloads(`checkModel(${a.name})`, status));
        const errors = unquote(omc_eval('getErrorString()'));
        reply({ ok: true, report, errors });
        break;
      }
      case 'loadSource': {
        // Load model *text* via loadString (NOT the omc loadModel builtin, which
        // loads a library from disk). Never clear(): the MSL worker must keep its
        // library; loadString redefines a same-named class so edits don't accumulate.
        const loaded = (await evalWithDownloads(`loadString("${esc(a.text)}")`, status)).trim();
        if (PROF) wlog('loadString -> ' + loaded);
        if (loaded !== 'true') return reply(simError('Could not parse the model.'));
        logCompilerMessages('loadString');
        const name = a.name || lastClassName();
        if (!name) return reply({ ok: false, error: 'No class found in the model text.' });
        if (PROF) wlog('model name = ' + name);
        // figures/doc are annotations — return them here so the page can show docs
        // before the (slower) simulation runs. Settings come from simulate itself.
        reply({ ok: true, name, figures: figuresFor(name), doc: documentationFor(name) });
        break;
      }
      case 'copyClass': {
        // A true, self-contained top-level copy of a library class (fully-qualified
        // refs) — editable without touching the library. It owns the copied
        // figures/doc annotations, so those come from the copy itself.
        if ((await evalWithDownloads(`copyClass(${a.from}, "${a.name}")`, status)).trim() !== 'true')
          return reply(simError('copyClass failed for ' + a.from));
        // Optionally curate the plots via a figures annotation the library class
        // lacks. addClassAnnotation replaces the whole Documentation annotation,
        // so re-inject the class's existing info alongside the figures to keep the
        // model's own documentation intact.
        if (a.figures) {
          let infoAttr = '';
          try {
            const arr = JSON.parse(withJsonDump(() => oeval(`getDocumentationAnnotation(${a.name})`)));
            const info = Array.isArray(arr) ? (arr[0] || '') : '';
            if (info) infoAttr = `info="${esc(info)}", `;
          } catch (_) {}
          const annotate = `Documentation(${infoAttr}figures={${a.figures}})`;
          if (omc_eval(`addClassAnnotation(${a.name}, annotate=${annotate})`).trim() !== 'true')
            wlog('addClassAnnotation failed: ' + omc_eval('getErrorString()').trim());
        }
        reply({ ok: true, name: a.name, source: omc_eval(`list(${a.name})`),
                figures: figuresFor(a.name), doc: documentationFor(a.name) });
        break;
      }
      case 'simulate': {
        // translateModelFMU (translate + JIT) then runResumable (a cancellable
        // chunked run + result file). The kernel it lowers is the very module an Export
        // FMU links its adapter onto, so pressing Export costs a link and an XML
        // render rather than a second translation. The experiment travels in the
        // simflags rather than being baked in, so changing it needs no rebuild.
        const _tb = performance.now();
        setDaeMode(a.daeMode);
        const built = (await evalWithDownloads(
          `translateModelFMU(${a.name}, version="3.0", fmuType="me_cs", platforms={"wasm"})`, status)).trim();
        const buildMs = performance.now() - _tb;
        if (built !== 'true') return reply(simError('Build failed.'));
        logCompilerMessages('translateModelFMU ' + a.name);
        const _ts = performance.now();
        const st = await runResumable(a.name, simflagsFor(a), status);
        const simMs = performance.now() - _ts;
        if (st === 3) return reply({ ok: false, cancelled: true });
        if (st < 0) return reply(simError('Simulation failed.'));
        const s = snapshot();
        if (!s) return reply(simError('Simulation produced no result.'));
        s.snap.options = simOptions(a.name, a);  // settings actually used → seed the dialog
        s.snap.timing = { buildMs, simMs, ...lastPhases };
        reply(s.snap, s.transfer);               // figures/doc come from loadSource/copyClass
        break;
      }
      case 'resimulate': {
        // Re-run the already-built model (no rebuild) — same cancellable chunked path.
        const _ts = performance.now();
        const st = await runResumable(a.name, simflagsFor(a), status);
        const simMs = performance.now() - _ts;
        if (st === 3) return reply({ ok: false, cancelled: true });
        if (st < 0) return reply(simError('Re-simulation failed.'));
        const s = snapshot();
        if (!s) return reply(simError('Re-simulation produced no result.'));
        s.snap.timing = { buildMs: 0, simMs, ...lastPhases };
        reply(s.snap, s.transfer);
        break;
      }
      case 'anim': {
        // Build the last run's scene from the VFS visxml + omc result columns.
        const info = omc_sim_info();
        const model = info && info.model;
        const xmlBytes = model && wasiReadFile(model + '_visual.xml');
        const times = omc_sim_time();
        if (!xmlBytes || !times) { reply({ available: false }); break; }
        const series = omc_sim_series() || [];
        const idxByName = new Map(series.map((m, i) => [m.name, i]));
        const colCache = new Map();
        const lookup = (name) => {
          if (colCache.has(name)) return colCache.get(name);
          const i = idxByName.get(name);
          const c = (i != null) ? omc_sim_column(i) : undefined;
          colCache.set(name, c);
          return c;
        };
        const built = await buildAnimData(new TextDecoder().decode(xmlBytes), times, lookup);
        if (!built) { reply({ available: false }); break; }
        const transfer = [built.times.buffer, built.data.buffer];
        // CAD shapes: resolve the modelica:// URI to a VFS file for the shared core.
        attachCadMeshes(built.shapes, (type) => {
          const path = unquote(omc_eval(`uriToFilename("${esc(type)}")`));
          const bytes = path && wasiReadFile(path);
          return bytes ? new TextDecoder().decode(bytes) : null;
        });
        for (const s of built.shapes) if (s.mesh) transfer.push(s.mesh.positions.buffer, s.mesh.normals.buffer, s.mesh.colors.buffer);
        reply({ available: true, shapes: built.shapes, times: built.times, data: built.data, stride: built.stride }, transfer);
        break;
      }
      case 'exportFmu': {
        // FMI 3.0 wasm FMU of the active model. buildModelFMU with platforms={"wasm"}
        // routes to the host-free component export (emitMeFmu/emitCsFmu/emitMeCsFmu),
        // writing <name>.fmu into the VFS; read it back and hand the bytes to the
        // page to download. No server, no external toolchain. fmuType is me / cs /
        // me_cs; method is the embedded Co-Simulation solver.
        // The compile step's translation is still in memory, so this renders the
        // metadata and links an adapter onto that kernel — except for a pure
        // Co-Simulation export, whose preOptModules differ (see the dialog's hint).
        status('Exporting FMU…');
        clearCancel();   // discard a cancel that raced in before this export
        setDaeMode(a.daeMode);
        const fmuType = a.fmuType || 'me';
        const method = a.method ? `, method="${a.method}"` : '';
        // Each extra platform adds a machine-code build of the same component
        // plus the loader that serves the FMI 3.0 C API from it. Start fetching
        // the compiler now: 13 MB, and the model takes seconds to emit.
        // A Cranelift FMU has no component: the model is translated again for
        // the C runtime, and lld links it for each platform.
        const cranelift = a.codegen === 'cranelift';
        if ((a.platforms || []).length) (cranelift ? globalThis.__omcLldPreload : globalThis.__omcAotPreload)?.();
        const platforms = [...(cranelift ? [] : ['wasm']), ...(a.platforms || [])].map((p) => `"${p}"`).join(', ');
        const target = (omc_eval('getCommandLineOptions()').match(/"--simCodeTarget=([^"]*)"/) || [])[1] || 'wasm-jit';
        if (cranelift) oeval('setCommandLineOptions("--simCodeTarget=cranelift")');
        let res;
        try {
          res = (await evalWithDownloads(
            `buildModelFMU(${a.name}, version="3.0", fmuType="${fmuType}", platforms={${platforms}}${method})`, status)).trim();
        } finally {
          if (cranelift) oeval(`setCommandLineOptions("--simCodeTarget=${target}")`);
        }
        const path = unquote(res);
        if (!path || !path.endsWith('.fmu')) {
          const err = unquote(omc_eval('getErrorString()'));
          if (cancelFlag && Atomics.load(cancelFlag, 0)) { clearCancel(); return reply({ ok: false, cancelled: true }); }
          return reply({ ok: false, error: err.trim() || 'FMU export failed.' });
        }
        logCompilerMessages('buildModelFMU ' + a.name);
        const bytes = wasiReadFile(path);
        if (!bytes || !bytes.length) return reply({ ok: false, error: 'FMU export produced no file at ' + path });
        // Copy out of wasm memory before transferring (wasiReadFile may view it).
        const buf = bytes.slice();
        reply({ ok: true, filename: (a.name || 'model') + '.fmu', bytes: buf }, [buf.buffer]);
        break;
      }
      case 'resultFile': {
        // runResumable already wrote it, so this is a read, not a re-simulation.
        // The file's own format is handed back unconverted.
        const info = omc_sim_info();
        const model = (info && info.model) || a.name;
        if (!model) return reply({ ok: false, error: 'no simulation has been run' });
        const file = (info && info.file) || model + RESULT_SUFFIX;
        const format = a.format || (file.split('.').pop() || 'arrow');
        const bytes = omc_sim_result_as(format);
        if (!bytes || !bytes.length) {
          return reply({ ok: false, error: unquote(omc_eval('getErrorString()')).trim() || 'no result file at ' + file });
        }
        const name = file.replace(/\.[^.]*$/, '') + '.' + format;
        reply({ ok: true, filename: name, bytes }, [bytes.buffer]);
        break;
      }
      case 'eval':
        reply(await evalWithDownloads(a.src, status));
        break;
      case 'fmiGuide':
        reply({ ok: true, reply: omc_fmi_guide(a.request) });
        break;
      default:
        throw new Error('unknown command: ' + cmd);
    }
  } catch (e) {
    wlog('EXCEPTION in ' + cmd + ': ' + (e && e.message || e));
    self.postMessage({ type: 'reply', id, ok: false, error: describeError(e, '' + (e && e.message || e)) });
  } finally {
    // Also after a `return reply(...)`.
    try {
      if (store) await store.flush();
    } finally {
      mine.release();
    }
  }
};
