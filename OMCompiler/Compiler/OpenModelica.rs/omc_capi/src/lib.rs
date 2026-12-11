//! libOMCDLL: the C API declared in `OMCompiler/Compiler/omcCAPI/include/OMC.h`,
//! over the command interface of libOpenModelicaCompiler. Each instance runs
//! omc on a thread of its own, which holds that instance's compiler state.

#![allow(non_snake_case)]

use std::ffi::{CStr, CString, c_char, c_int};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;

unsafe extern "C" {
    fn omc_compiler_init_args(argv: *const *const c_char, argc: c_int) -> c_int;
    fn omc_compiler_eval_keep(command: *const c_char, keep_running: *mut c_int) -> *mut c_char;
    fn omc_compiler_free_string(s: *mut c_char);
}

const OK: c_int = 1;
const ERROR: c_int = -1;

type Job = Box<dyn FnOnce() + Send>;

pub struct OMCData(Mutex<Instance>);

struct Instance {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
    result: CString,
}

impl Instance {
    fn start() -> Option<Instance> {
        let (jobs, rx) = channel::<Job>();
        let thread = std::thread::Builder::new()
            .name("omc".into())
            .stack_size(openmodelica::stack_size())
            .spawn(move || {
                for job in rx {
                    job();
                }
            })
            .ok()?;
        let instance = Instance {
            jobs: Some(jobs),
            thread: Some(thread),
            result: CString::default(),
        };
        let started = instance.run(|| unsafe { omc_compiler_init_args(std::ptr::null(), 0) == 0 });
        started.unwrap_or(false).then_some(instance)
    }

    fn run<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = channel();
        let job: Job = Box::new(move || {
            let _ = tx.send(f());
        });
        self.jobs.as_ref()?.send(job).ok()?;
        rx.recv().ok()
    }

    /// The reply to `command` and whether omc keeps running (false after `quit()`).
    fn eval(&self, command: &str) -> Option<(String, bool)> {
        let command = CString::new(command).ok()?;
        self.run(move || {
            let mut keep: c_int = 1;
            // SAFETY: `command` is NUL-terminated; the reply is freed once below.
            unsafe {
                let reply = omc_compiler_eval_keep(command.as_ptr(), &mut keep);
                if reply.is_null() {
                    return None;
                }
                let text = CStr::from_ptr(reply).to_string_lossy().into_owned();
                omc_compiler_free_string(reply);
                Some((text, keep != 0))
            }
        })
        .flatten()
    }

    fn eval_bool(&self, command: &str) -> c_int {
        match self.eval(command) {
            Some((reply, _)) if reply.trim() == "true" => OK,
            _ => ERROR,
        }
    }

    fn eval_string(&mut self, command: &str, result: *mut *mut c_char) -> c_int {
        match self.eval(command).and_then(|(reply, _)| unquote(&reply)) {
            Some(text) => self.set_result(text, result),
            None => ERROR,
        }
    }

    /// Valid until the next call on this instance.
    fn set_result(&mut self, text: String, result: *mut *mut c_char) -> c_int {
        self.result = CString::new(text.replace('\0', "")).unwrap_or_default();
        if !result.is_null() {
            // SAFETY: the caller passes writable memory.
            unsafe { *result = self.result.as_ptr() as *mut c_char };
        }
        OK
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn instance<'a>(omc: *mut OMCData) -> Option<MutexGuard<'a, Instance>> {
    // SAFETY: `omc` is null or an instance from InitOMC that FreeOMC has not freed.
    let omc = unsafe { omc.as_ref() }?;
    Some(omc.0.lock().unwrap_or_else(|e| e.into_inner()))
}

fn arg(s: *const c_char) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: the caller passes a NUL-terminated string.
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}

/// `s` as a Modelica string literal.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The value of a reply that is a string literal.
fn unquote(reply: &str) -> Option<String> {
    let s = reply.trim_end().strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next()? {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'a' => '\x07',
            'b' => '\x08',
            'f' => '\x0c',
            'v' => '\x0b',
            c => c,
        });
    }
    Some(out)
}

#[unsafe(no_mangle)]
pub extern "C" fn InitMetaOMC() {}

/// `compiler` and `openModelicaHome` are not used: omc finds its installation
/// from the location of libOpenModelicaCompiler.
#[unsafe(no_mangle)]
pub extern "C" fn InitOMC(
    omcDataPtr: *mut *mut OMCData,
    _compiler: *const c_char,
    _openModelicaHome: *const c_char,
) -> c_int {
    if omcDataPtr.is_null() {
        return ERROR;
    }
    let instance = Instance::start();
    let status = if instance.is_some() { OK } else { ERROR };
    let omc = instance.map_or(std::ptr::null_mut(), |i| {
        Box::into_raw(Box::new(OMCData(Mutex::new(i))))
    });
    // SAFETY: checked for null above.
    unsafe { *omcDataPtr = omc };
    status
}

#[unsafe(no_mangle)]
pub extern "C" fn InitOMCWithZeroMQ(
    omcDataPtr: *mut *mut OMCData,
    compiler: *const c_char,
    codetarget: *const c_char,
    openModelicaHome: *const c_char,
    zeromqOptions: *const c_char,
    debug: c_int,
) -> c_int {
    if InitOMC(omcDataPtr, compiler, openModelicaHome) != OK {
        return ERROR;
    }
    let options = format!(
        "--simCodeTarget={} --target={} {}",
        arg(codetarget),
        arg(compiler),
        arg(zeromqOptions)
    );
    if debug != 0 {
        println!("omcCAPI: OpenModelica home '{}'", arg(openModelicaHome));
        println!("omcCAPI: options           '{options}'");
    }
    let omc = unsafe { *omcDataPtr };
    let o = CString::new(options.clone()).unwrap_or_default();
    if SetCommandLineOptions(omc, o.as_ptr()) != OK {
        let mut error: *mut c_char = std::ptr::null_mut();
        GetError(omc, &mut error);
        eprintln!("omcCAPI: could not set options '{options}': {}", arg(error));
        return ERROR;
    }
    OK
}

#[unsafe(no_mangle)]
pub extern "C" fn FreeOMC(omcData: *mut OMCData) {
    if !omcData.is_null() {
        // SAFETY: an instance from InitOMC, freed once.
        drop(unsafe { Box::from_raw(omcData) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn GetOMCVersion(omcData: *mut OMCData, result: *mut *mut c_char) -> c_int {
    instance(omcData).map_or(ERROR, |mut i| i.eval_string("getVersion()", result))
}

#[unsafe(no_mangle)]
pub extern "C" fn GetError(omcData: *mut OMCData, result: *mut *mut c_char) -> c_int {
    instance(omcData).map_or(ERROR, |mut i| i.eval_string("getErrorString(true)", result))
}

#[unsafe(no_mangle)]
pub extern "C" fn LoadModel(omcData: *mut OMCData, className: *const c_char) -> c_int {
    let command = format!("loadModel({}, {{\"default\"}}, false, \"\", false)", arg(className));
    instance(omcData).map_or(ERROR, |i| i.eval_bool(&command))
}

#[unsafe(no_mangle)]
pub extern "C" fn LoadFile(omcData: *mut OMCData, fileName: *const c_char) -> c_int {
    let command = format!(
        "loadFile({}, \"UTF-8\", true, false, false, false)",
        quote(&arg(fileName))
    );
    instance(omcData).map_or(ERROR, |i| i.eval_bool(&command))
}

#[unsafe(no_mangle)]
pub extern "C" fn SendCommand(omcData: *mut OMCData, expression: *const c_char, result: *mut *mut c_char) -> c_int {
    let Some(mut i) = instance(omcData) else {
        return ERROR;
    };
    match i.eval(&arg(expression)) {
        Some((reply, true)) => i.set_result(reply, result),
        _ => ERROR,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn SetCommandLineOptions(omcData: *mut OMCData, expression: *const c_char) -> c_int {
    let command = format!("setCommandLineOptions({})", quote(&arg(expression)));
    instance(omcData).map_or(ERROR, |i| i.eval_bool(&command))
}

#[unsafe(no_mangle)]
pub extern "C" fn SetWorkingDirectory(
    omcData: *mut OMCData,
    directory: *const c_char,
    result: *mut *mut c_char,
) -> c_int {
    let command = format!("cd({})", quote(&arg(directory)));
    instance(omcData).map_or(ERROR, |mut i| i.eval_string(&command, result))
}
