use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

#[cfg(target_os = "macos")]
use core_foundation::{
    base::TCFType,
    mach_port::{CFMachPort, CFMachPortRef},
    runloop::{kCFRunLoopCommonModes, CFRunLoop},
};
#[cfg(target_os = "macos")]
use core_graphics::event::{CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, EventField};

#[cfg(target_os = "macos")]
use core_graphics::sys::CGEventRef;

#[cfg(target_os = "macos")]
type CGEventTapProxy = *const std::ffi::c_void;

#[cfg(target_os = "macos")]
type CGEventTypeRaw = u32;

#[cfg(target_os = "macos")]
type CGEventMask = u64;

#[cfg(target_os = "macos")]
const EVENT_KEY_DOWN: CGEventTypeRaw = 10;
#[cfg(target_os = "macos")]
const EVENT_KEY_UP: CGEventTypeRaw = 11;
#[cfg(target_os = "macos")]
const EVENT_FLAGS_CHANGED: CGEventTypeRaw = 12;
#[cfg(target_os = "macos")]
const EVENT_SYSTEM_DEFINED: CGEventTypeRaw = 14;
#[cfg(target_os = "macos")]
const EVENT_MOUSE_MOVED: CGEventTypeRaw = 5;
#[cfg(target_os = "macos")]
const EVENT_LEFT_MOUSE_DOWN: CGEventTypeRaw = 1;
#[cfg(target_os = "macos")]
const EVENT_LEFT_MOUSE_UP: CGEventTypeRaw = 2;
#[cfg(target_os = "macos")]
const EVENT_LEFT_MOUSE_DRAGGED: CGEventTypeRaw = 6;
#[cfg(target_os = "macos")]
const EVENT_RIGHT_MOUSE_DOWN: CGEventTypeRaw = 3;
#[cfg(target_os = "macos")]
const EVENT_RIGHT_MOUSE_UP: CGEventTypeRaw = 4;
#[cfg(target_os = "macos")]
const EVENT_RIGHT_MOUSE_DRAGGED: CGEventTypeRaw = 7;
#[cfg(target_os = "macos")]
const EVENT_OTHER_MOUSE_DOWN: CGEventTypeRaw = 25;
#[cfg(target_os = "macos")]
const EVENT_OTHER_MOUSE_UP: CGEventTypeRaw = 26;
#[cfg(target_os = "macos")]
const EVENT_OTHER_MOUSE_DRAGGED: CGEventTypeRaw = 27;
#[cfg(target_os = "macos")]
const EVENT_SCROLL_WHEEL: CGEventTypeRaw = 22;

#[cfg(target_os = "macos")]
const KEYCODE_COMMAND: i64 = 0x37;
#[cfg(target_os = "macos")]
const KEYCODE_RIGHT_COMMAND: i64 = 0x36;

#[cfg(target_os = "macos")]
fn event_mask(types: &[CGEventTypeRaw]) -> CGEventMask {
    types.iter().fold(0, |mask, &t| mask | (1u64 << t))
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct CallbackContext {
    running: Arc<AtomicBool>,
    cmd_state: Arc<Mutex<CmdState>>,
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn event_tap_callback(
    _proxy: CGEventTapProxy,
    event_type: CGEventTypeRaw,
    event: CGEventRef,
    user_info: *mut std::ffi::c_void,
) -> CGEventRef {
    if user_info.is_null() {
        return event;
    }
    let ctx = &*(user_info as *mut CallbackContext);
    if !ctx.running.load(Ordering::SeqCst) {
        return event;
    }
    if event_type == EVENT_FLAGS_CHANGED {
        let keycode = CGEventGetIntegerValueField(event, EventField::KEYBOARD_EVENT_KEYCODE);
        let mut state = match ctx.cmd_state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if keycode == KEYCODE_COMMAND {
            state.left_down = !state.left_down;
        } else if keycode == KEYCODE_RIGHT_COMMAND {
            state.right_down = !state.right_down;
        }
        if state.left_down && state.right_down {
            if state.both_since.is_none() {
                state.both_since = Some(Instant::now());
            }
        } else {
            state.both_since = None;
        }
    }
    std::ptr::null_mut()
}

#[cfg(target_os = "macos")]
extern "C" {
    fn CGEventTapCreate(
        tap: CGEventTapLocation,
        place: CGEventTapPlacement,
        options: CGEventTapOptions,
        events_of_interest: CGEventMask,
        callback: unsafe extern "C" fn(
            CGEventTapProxy,
            CGEventTypeRaw,
            CGEventRef,
            *mut std::ffi::c_void,
        ) -> CGEventRef,
        user_info: *mut std::ffi::c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct LockState(Mutex<Option<LockRuntime>>);

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
struct LockState;

#[cfg(target_os = "macos")]
struct LockRuntime {
    running: Arc<AtomicBool>,
    runloop: Arc<Mutex<Option<CFRunLoop>>>,
    tap_thread: Option<JoinHandle<()>>,
    progress_thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct CmdState {
    left_down: bool,
    right_down: bool,
    both_since: Option<Instant>,
    last_progress: f64,
}

#[cfg(target_os = "macos")]
impl LockRuntime {
    fn emit_state(app: &AppHandle, locked: bool) {
        let _ = app.emit("lock-state", locked);
    }

    fn emit_progress(app: &AppHandle, progress: f64) {
        let _ = app.emit("lock-progress", progress);
    }

    fn stop(mut self, app: &AppHandle) {
        let current_id = thread::current().id();
        self.running.store(false, Ordering::SeqCst);
        if let Some(runloop) = self.runloop.lock().ok().and_then(|mut r| r.take()) {
            runloop.stop();
        }
        if let Some(handle) = self.tap_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.progress_thread.take() {
            if handle.thread().id() != current_id {
                let _ = handle.join();
            }
        }
        Self::emit_progress(app, 0.0);
        Self::emit_state(app, false);
    }
}

#[cfg(target_os = "macos")]
fn stop_lock_internal(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<LockState>();
    let runtime = {
        let mut guard = state.0.lock().map_err(|_| "锁定状态不可用".to_string())?;
        guard.take()
    };
    if let Some(runtime) = runtime {
        runtime.stop(app);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn stop_lock_internal(_app: &AppHandle) -> Result<(), String> {
    Err("当前平台不支持键盘/触控板锁定".to_string())
}

#[tauri::command]
fn start_lock(app: AppHandle, state: tauri::State<LockState>) -> Result<(), String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = state;
        return Err("当前平台不支持键盘/触控板锁定".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        {
            let guard = state.0.lock().map_err(|_| "锁定状态不可用".to_string())?;
            if guard.is_some() {
                LockRuntime::emit_state(&app, true);
                return Ok(());
            }
        }

        let running = Arc::new(AtomicBool::new(true));
        let runloop = Arc::new(Mutex::new(None));
        let cmd_state = Arc::new(Mutex::new(CmdState::default()));

        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let tap_running = running.clone();
        let tap_runloop = runloop.clone();
        let tap_cmd_state = cmd_state.clone();
        let tap_handle = thread::spawn(move || {
            let ctx = Box::new(CallbackContext {
                running: tap_running.clone(),
                cmd_state: tap_cmd_state.clone(),
            });
            let ctx_ptr = Box::into_raw(ctx) as *mut std::ffi::c_void;
            let event_mask = event_mask(&[
                EVENT_KEY_DOWN,
                EVENT_KEY_UP,
                EVENT_FLAGS_CHANGED,
                EVENT_SYSTEM_DEFINED,
                EVENT_MOUSE_MOVED,
                EVENT_LEFT_MOUSE_DOWN,
                EVENT_LEFT_MOUSE_UP,
                EVENT_LEFT_MOUSE_DRAGGED,
                EVENT_RIGHT_MOUSE_DOWN,
                EVENT_RIGHT_MOUSE_UP,
                EVENT_RIGHT_MOUSE_DRAGGED,
                EVENT_OTHER_MOUSE_DOWN,
                EVENT_OTHER_MOUSE_UP,
                EVENT_OTHER_MOUSE_DRAGGED,
                EVENT_SCROLL_WHEEL,
            ]);
            let event_tap_ref = unsafe {
                CGEventTapCreate(
                    CGEventTapLocation::HID,
                    CGEventTapPlacement::HeadInsertEventTap,
                    CGEventTapOptions::Default,
                    event_mask,
                    event_tap_callback,
                    ctx_ptr,
                )
            };

            if event_tap_ref.is_null() {
                unsafe {
                    let _ = Box::from_raw(ctx_ptr as *mut CallbackContext);
                }
                let _ = tx.send(Err("无法创建系统事件监听，请在“系统设置 → 隐私与安全性 → 输入监控”中授权 Clean Lock。".to_string()));
                return;
            }

            let tap = unsafe { CFMachPort::wrap_under_create_rule(event_tap_ref) };

            let current = CFRunLoop::get_current();
            let loop_source = match tap.create_runloop_source(0) {
                Ok(source) => source,
                Err(_) => {
                    unsafe {
                        let _ = Box::from_raw(ctx_ptr as *mut CallbackContext);
                    }
                    let _ = tx.send(Err("无法启动运行循环源。".to_string()));
                    return;
                }
            };
            unsafe {
                current.add_source(&loop_source, kCFRunLoopCommonModes);
            }
            unsafe {
                CGEventTapEnable(tap.as_concrete_TypeRef(), true);
            }
            if let Ok(mut guard) = tap_runloop.lock() {
                *guard = Some(current.clone());
            }
            let _ = tx.send(Ok(()));
            CFRunLoop::run_current();
            unsafe {
                let _ = Box::from_raw(ctx_ptr as *mut CallbackContext);
            }
        });

        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                running.store(false, Ordering::SeqCst);
                let _ = tap_handle.join();
                return Err(err);
            }
            Err(_) => {
                running.store(false, Ordering::SeqCst);
                let _ = tap_handle.join();
                return Err("启动锁定超时，请重试。".to_string());
            }
        }

        let progress_running = running.clone();
        let progress_cmd_state = cmd_state.clone();
        let progress_app = app.clone();
        let progress_handle = thread::spawn(move || {
            while progress_running.load(Ordering::SeqCst) {
                let mut unlock_now = false;
                let mut progress = 0.0;
                {
                    let mut state = match progress_cmd_state.lock() {
                        Ok(guard) => guard,
                        Err(_) => break,
                    };
                    if let Some(since) = state.both_since {
                        let elapsed = since.elapsed().as_secs_f64();
                        progress = (elapsed / 3.0).min(1.0);
                        if progress >= 1.0 {
                            unlock_now = true;
                        }
                    }
                    if (progress - state.last_progress).abs() >= 0.01
                        || (progress == 0.0 && state.last_progress != 0.0)
                    {
                        state.last_progress = progress;
                        LockRuntime::emit_progress(&progress_app, progress);
                    }
                }
                if unlock_now {
                    let _ = stop_lock_internal(&progress_app);
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });

        let mut guard = state.0.lock().map_err(|_| "锁定状态不可用".to_string())?;
        *guard = Some(LockRuntime {
            running,
            runloop,
            tap_thread: Some(tap_handle),
            progress_thread: Some(progress_handle),
        });
        LockRuntime::emit_state(&app, true);
        Ok(())
    }
}

#[tauri::command]
fn stop_lock(app: AppHandle) -> Result<(), String> {
    stop_lock_internal(&app)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(LockState::default())
        .invoke_handler(tauri::generate_handler![start_lock, stop_lock])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
