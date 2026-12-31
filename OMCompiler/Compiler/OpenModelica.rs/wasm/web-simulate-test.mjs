#!/usr/bin/env node
//
// Simulates a small model with the browser omc bundle (RUST_OMC_WASM_MODE=web-*)
// and checks the result. Exit status 0 when it passes.
//
//   node web-simulate-test.mjs build_cmake/OMCompiler/Compiler/web
//
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const dir = resolve(process.argv[2] ?? '.');
const omc = await import(pathToFileURL(join(dir, 'omc', 'OpenModelicaCompiler.js')).href);

function fail(message) {
  console.error(`FAILED: ${message}`);
  console.error(omc.omc_eval('getErrorString()'));
  process.exit(1);
}

omc.initSync({ module: readFileSync(join(dir, 'omc', 'OpenModelicaCompiler_bg.wasm')) });
omc.omc_set_env('OPENMODELICAHOME', '/usr');
if (!omc.omc_init()) fail('omc_init() returned false');
globalThis.__omcWasmBlob = (file) => {
  try {
    return new Uint8Array(readFileSync(join(dir, 'wasm-blobs', file)));
  } catch {
    return null;
  }
};
omc.omc_enable_wasm_blobs();

const regex = omc.omc_eval('regex("ab12", "([a-z]+)([0-9]+)", 3)').trim();
if (regex !== '(3, {"ab12", "ab", "12"})') fail(`regex returned ${regex}`);

const model = `model WebSimulateTest
  Real x(start = 1, fixed = true);
  Real y, z, w;
  Integer n(start = 0, fixed = true);
equation
  der(x) = -x;
  y + 2*z = x;
  z - y = sin(time);
  w^3 + w = x;
  when x < 0.5 then
    n = pre(n) + 1;
  end when;
end WebSimulateTest;`;

if (omc.omc_eval(`loadString("${model}")`).trim() !== 'true') fail('loadString');
const sim = omc.omc_eval('simulate(WebSimulateTest, stopTime = 1)');
console.log(sim);
if (/resultFile = ""/.test(sim)) fail('simulate');

const val = (v) => Number(omc.omc_eval(`val(${v}, 1.0)`));
const [x, z, w, n] = ['x', 'z', 'w', 'n'].map(val);
const checks = [
  ['x', Math.abs(x - Math.exp(-1)) < 1e-4],
  ['z (linear system)', Math.abs(z - (x + Math.sin(1)) / 3) < 1e-6],
  ['w (nonlinear system)', Math.abs(w ** 3 + w - x) < 1e-6],
  ['n (event)', n === 1],
];
console.log(`x = ${x}, z = ${z}, w = ${w}, n = ${n}`);
for (const [what, ok] of checks) {
  if (!ok) fail(`wrong value of ${what} at time 1`);
}

const lin = omc.omc_eval('linearize(WebSimulateTest, stopTime = 0.1)');
const linear = omc.omc_eval('readFile("linearized_model.mo")');
const a = Number(/A\[n, n\] =\n\t\[([^\]]*)\];/.exec(linear)?.[1]);
if (!(Math.abs(a + 1) < 1e-6)) {
  console.log(lin, linear);
  fail('linearize');
}

// In slices, as the simulator page runs it.
if (!omc.omc_sim_start('WebSimulateTest', 'WebSimulateTest_res.arrow', '-outputFormat=arrow')) fail('omc_sim_start');
let status;
do {
  status = omc.omc_sim_advance(150);
} while (status === 0);
if (status !== 1) fail(`omc_sim_advance returned ${status}`);
if (!omc.omc_sim_info()) fail('omc_sim_info has no result');
omc.omc_sim_free();

// The alarm stops the command in which it runs out, and omc continues.
omc.omc_eval('alarm(100)');
const left = Number(omc.omc_eval('alarm(1)'));
if (!(left > 90 && left <= 100)) fail(`alarm returned ${left}`);
const long = omc.omc_eval('simulate(WebSimulateTest, stopTime = 1e8, numberOfIntervals = 100000000, outputFormat = "empty")');
if (!long.includes('the simulation was cancelled')) fail(`alarm: ${long}`);
if (omc.omc_eval('1 + 1').trim() !== '2') fail('after the alarm');
console.log('PASSED');
