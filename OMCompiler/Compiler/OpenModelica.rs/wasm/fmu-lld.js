// Client side of the FMU linker (see fmu-lld-worker.js), as fmu-aot.js is of the
// compiler: a sibling worker of the omc worker, answering through shared memory.

import { readSync, take } from './fmu-aot.js';

// ── page side ────────────────────────────────────────────────────────────────

let lld = null;

// Give `omcWorker` a port to the one shared linker worker, right after creating
// the omc worker. False when the page is not cross-origin isolated.
export function attachFmuLld(omcWorker) {
  if (typeof SharedArrayBuffer === 'undefined') return false;
  lld ||= new Worker(new URL('./fmu-lld-worker.js', import.meta.url), { type: 'module' });
  const channel = new MessageChannel();
  lld.postMessage({ port: channel.port1 }, [channel.port1]);
  omcWorker.postMessage({ cmd: 'fmuLldPort', port: channel.port2 }, [channel.port2]);
  return true;
}

// ── omc-worker side ──────────────────────────────────────────────────────────

const LIBS = new URL('./fmu-libs/', import.meta.url).href;

let index = null;

// The files of `fmu-libs/`, by path relative to the installation directory.
function homeIndex() {
  if (!index) {
    let files = [];
    try {
      files = JSON.parse(readSync(LIBS + 'index.json') || '[]');
    } catch {}
    index = new Set(files);
  }
  return index;
}

// Define the globals `omc_enable_fmu_lld()` binds.
export function installFmuLld(port) {
  globalThis.__omcHomeHas = (rel) => homeIndex().has(rel);
  globalThis.__omcHomeFile = (rel) => {
    if (!homeIndex().has(rel)) return null;
    const buf = readSync(LIBS + rel, 'arraybuffer');
    return buf ? new Uint8Array(buf) : null;
  };
  globalThis.__omcLldPreload = () => port.postMessage({ type: 'load' });
  globalThis.__omcLld = (args, home, files) => {
    port.postMessage({ type: 'load' });
    // A view into omc's linear memory: copy it, not the whole memory.
    const bytes = files.slice();
    const ctl = new Int32Array(new SharedArrayBuffer(8)); // [0] state, [1] length
    port.postMessage({ type: 'link', args: args.split('\0'), home, files: bytes, ctl }, [bytes.buffer]);
    return take(port, ctl);
  };
}
