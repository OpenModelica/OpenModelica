// The linker of the FMUs of --simCodeTarget=cranelift: `fmu-lld/lld.wasm`, a
// wasm32-wasip1 build of lld, run here as fmu-aot-worker.js runs the compiler.
//
// omc sends the arguments and the files of its store that they name. The runtime
// libraries of the FMU platforms are bundle files (`fmu-libs/`, the installation
// directory of a native omc), fetched when lld opens them and kept for the next
// link. One instance per link.

import { Wasi } from './fmi-simulator/wasi.js';

const STATE = { pending: 0, ok: 1, error: 2 };
const ERRNO = { success: 0, exist: 20, isdir: 31, noent: 44 };
const FILETYPE = { directory: 3, regular: 4 };
const OFLAGS = { creat: 1, directory: 2, excl: 4, trunc: 8 };
const LLD = new URL('./fmu-lld/lld.wasm', import.meta.url).href;
const LIBS = new URL('./fmu-libs/', import.meta.url).href;

let modulePromise = null;

function load() {
  modulePromise ||= fetch(LLD)
    .then((r) => {
      if (!r.ok) throw new Error(`${LLD}: HTTP ${r.status}`);
      return r.arrayBuffer();
    })
    .then((b) => WebAssembly.compile(b));
  return modulePromise;
}

// Installation files by path relative to the installation directory.
const fetched = new Map();

function homeFile(rel) {
  if (!fetched.has(rel)) {
    const xhr = new XMLHttpRequest();
    xhr.open('GET', LIBS + rel, false);
    xhr.responseType = 'arraybuffer';
    try {
      xhr.send();
    } catch {
      return null;
    }
    fetched.set(rel, xhr.status === 200 ? new Uint8Array(xhr.response) : null);
  }
  return fetched.get(rel);
}

// Distinct per path, never 0: lld tells files apart by device and inode.
function inode(path) {
  let h = 0xcbf29ce484222325n;
  for (let i = 0; i < path.length; i++) h = BigInt.asUintN(64, (h ^ BigInt(path.charCodeAt(i))) * 0x100000001b3n);
  return h | 1n;
}

class Exit extends Error {
  constructor(code) {
    super(`lld exited with status ${code}`);
    this.code = code;
  }
}

class LldWasi extends Wasi {
  constructor(args, home, onOutput) {
    super({ onOutput });
    this.args = args.map((a) => this.encoder.encode(a + '\0'));
    this.home = home.replace(/^\/+|\/+$/g, '');
  }

  // A file of the store, or of the installation the first time lld asks for it.
  has(path) {
    if (this.files.has(path)) return true;
    if (!this.home || !path.startsWith(this.home + '/')) return false;
    const bytes = homeFile(path.slice(this.home.length + 1));
    if (bytes) this.files.set(path, bytes);
    return !!bytes;
  }

  isDir(path) {
    if (path === '') return true;
    const prefix = path + '/';
    for (const p of this.files.keys()) if (p.startsWith(prefix)) return true;
    return this.home === path || this.home.startsWith(prefix);
  }

  imports() {
    const base = super.imports();
    const view = () => this.view();
    const name = (ptr, len) => this.string(ptr, len).replace(/^\.?\//, '').replace(/\/+$/, '');
    const stat = (statPtr, path, type, size) => {
      const v = view();
      for (let i = 0; i < 64; i += 8) v.setBigUint64(statPtr + i, 0n, true);
      v.setBigUint64(statPtr, 1n, true);
      v.setBigUint64(statPtr + 8, inode(path), true);
      v.setUint8(statPtr + 16, type);
      v.setBigUint64(statPtr + 32, BigInt(size), true);
    };
    return {
      ...base,
      args_sizes_get: (countPtr, sizePtr) => {
        view().setUint32(countPtr, this.args.length, true);
        view().setUint32(sizePtr, this.args.reduce((n, a) => n + a.length, 0), true);
        return ERRNO.success;
      },
      args_get: (argvPtr, bufPtr) => {
        let at = bufPtr;
        this.args.forEach((a, i) => {
          view().setUint32(argvPtr + i * 4, at, true);
          this.bytes().set(a, at);
          at += a.length;
        });
        return ERRNO.success;
      },
      proc_exit: (code) => {
        throw new Exit(code);
      },
      path_open: (dirFd, dirFlags, pathPtr, pathLen, oflags, rights, rightsInheriting, fdFlags, fdPtr) => {
        const path = name(pathPtr, pathLen);
        if ((oflags & OFLAGS.directory) !== 0 || (this.isDir(path) && !this.has(path))) {
          if (!this.isDir(path)) return ERRNO.noent;
          const fd = this.nextFd++;
          this.fds.set(fd, { path, offset: 0, dir: true });
          view().setUint32(fdPtr, fd, true);
          return ERRNO.success;
        }
        const exists = this.has(path);
        if (!exists && (oflags & OFLAGS.creat) === 0) return ERRNO.noent;
        if (exists && (oflags & OFLAGS.excl) !== 0) return ERRNO.exist;
        if (!exists || (oflags & OFLAGS.trunc) !== 0) this.files.set(path, new Uint8Array(0));
        const fd = this.nextFd++;
        this.fds.set(fd, { path, offset: (fdFlags & 1) !== 0 ? this.files.get(path).length : 0 });
        view().setUint32(fdPtr, fd, true);
        return ERRNO.success;
      },
      path_filestat_get: (dirFd, flags, pathPtr, pathLen, statPtr) => {
        const path = name(pathPtr, pathLen);
        if (this.has(path)) stat(statPtr, path, FILETYPE.regular, this.files.get(path).length);
        else if (this.isDir(path)) stat(statPtr, path, FILETYPE.directory, 0);
        else return ERRNO.noent;
        return ERRNO.success;
      },
      fd_filestat_get: (fd, statPtr) => {
        const open = this.fds.get(fd);
        if (!open || open.dir) return base.fd_filestat_get(fd, statPtr);
        stat(statPtr, open.path, FILETYPE.regular, (this.files.get(open.path) ?? []).length);
        return ERRNO.success;
      },
      fd_filestat_set_size: (fd, size) => {
        const open = this.fds.get(fd);
        if (!open || open.dir) return ERRNO.isdir;
        const before = this.files.get(open.path) ?? new Uint8Array(0);
        const after = new Uint8Array(Number(size));
        after.set(before.subarray(0, after.length));
        this.files.set(open.path, after);
        return ERRNO.success;
      },
    };
  }
}

// `u32` count, then each file as `u32` length + path, `u32` length + bytes.
function unpack(buf) {
  const v = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const files = [];
  let at = 4;
  for (let n = v.getUint32(0, true); n > 0; n--) {
    const pathLen = v.getUint32(at, true);
    const path = new TextDecoder().decode(buf.subarray(at + 4, at + 4 + pathLen));
    at += 4 + pathLen;
    const len = v.getUint32(at, true);
    files.push([path, buf.subarray(at + 4, at + 4 + len)]);
    at += 4 + len;
  }
  return files;
}

function pack(ok, files) {
  const enc = new TextEncoder();
  const parts = files.map(([p, b]) => [enc.encode(p), b]);
  const size = 5 + parts.reduce((n, [p, b]) => n + 8 + p.length + b.length, 0);
  const out = new Uint8Array(size);
  const v = new DataView(out.buffer);
  out[0] = ok ? 1 : 0;
  v.setUint32(1, parts.length, true);
  let at = 5;
  for (const [p, b] of parts) {
    v.setUint32(at, p.length, true);
    out.set(p, at + 4);
    at += 4 + p.length;
    v.setUint32(at, b.length, true);
    out.set(b, at + 4);
    at += 4 + b.length;
  }
  return out;
}

// [ok] + the output of lld and the files it wrote, as omc's run_lld reads them.
export function link(module, args, home, inputs) {
  const output = [];
  const wasi = new LldWasi(['lld', ...args], home, (_stream, text) => output.push(text));
  for (const [path, bytes] of unpack(inputs)) wasi.write(path, bytes.slice());
  const before = new Map(wasi.files);
  const instance = new WebAssembly.Instance(module, { wasi_snapshot_preview1: wasi.imports() });
  wasi.bind(instance.exports.memory);
  let code = 0;
  try {
    instance.exports._start();
  } catch (err) {
    code = err instanceof Exit ? err.code : 1;
    if (!(err instanceof Exit)) output.push(String(err && err.message || err));
  }
  const homeFiles = new Set([...fetched.values()]);
  const files = [['', new TextEncoder().encode(output.join('\n'))]];
  for (const [path, bytes] of wasi.files) {
    if (before.get(path) !== bytes && !homeFiles.has(bytes)) files.push(['/' + path, bytes]);
  }
  return pack(code === 0, files);
}

function answer(ctl, state, len) {
  Atomics.store(ctl, 1, len);
  Atomics.store(ctl, 0, state);
  Atomics.notify(ctl, 0);
}

// As in fmu-aot-worker.js: the parked omc worker takes the result in a second
// round trip, through a shared buffer of the size it learns from the first.
const pending = new Map();

async function job(caller, m) {
  if (m.type === 'load') {
    load().catch((err) => console.error('fmu-lld: ' + (err && err.message || err)));
    return;
  }
  if (m.type === 'take') {
    new Uint8Array(m.buf).set(pending.get(caller).subarray(0, m.buf.byteLength));
    pending.delete(caller);
    answer(m.ctl, STATE.ok, m.buf.byteLength);
    return;
  }
  if (m.type !== 'link') return;
  let state = STATE.ok;
  let result;
  try {
    result = link(await load(), m.args, m.home, m.files);
  } catch (err) {
    state = STATE.error;
    result = new TextEncoder().encode('' + (err && err.message || err));
  }
  pending.set(caller, result);
  answer(m.ctl, state, result.length);
}

globalThis.onmessage = (e) => {
  if (e.data.port) {
    const port = e.data.port;
    port.onmessage = (m) => job(port, m.data);
  }
};
