//! The app supervises one Ubuntu TUI process. The package manager installs
//! all native executables into the read-only APK library directory.
mod lifecycle;
mod supervisor;
#[path = "ubuntu.rs"]
mod ubuntu;
pub(crate) mod updates;
use android_activity::AndroidApp;
use exoflow_link::{Channel, Secret};
use jni::{
    JValue, JavaVM,
    errors::Result as JniResult,
    jni_sig, jni_str,
    objects::{Global, JObject, JString},
};
use sha2::{Digest, Sha256};
use std::{
    ffi::CString,
    io::{self, Read, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Platform {
    java: Arc<Global<JObject<'static>>>,
    runtime: ubuntu::Runtime,
}
static ACTIVITY: Mutex<Option<Platform>> = Mutex::new(None);
static VIEWPORT: Mutex<([f32; 4], f32)> = Mutex::new(([0.; 4], 1.));
static PHASE: Mutex<lifecycle::Phase> = Mutex::new(lifecycle::Phase::Idle);
static CANCEL: AtomicBool = AtomicBool::new(false);
static SERVICE: AtomicI32 = AtomicI32::new(0);

pub fn private_home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("Android private files directory"))
}
fn platform() -> Option<Platform> {
    ACTIVITY.lock().ok()?.clone()
}

fn initialize(app: &AndroidApp) -> Result<(), String> {
    let vm = JavaVM::singleton().map_err(|e| e.to_string())?;
    let (java, libs) = vm
        .attach_current_thread(|env| -> JniResult<_> {
            let raw = app.activity_as_ptr() as jni::sys::jobject;
            // SAFETY: AndroidApp owns this global reference throughout the frame.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
            let value = env
                .call_method(
                    &activity,
                    jni_str!("nativeDirectory"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            let path = env.cast_local::<JString>(value)?.try_to_string(env)?;
            Ok((env.new_global_ref(&activity)?, PathBuf::from(path)))
        })
        .map_err(|e| e.to_string())?;
    let mut manifest = Vec::new();
    app.asset_manager()
        .open(c"ubuntu/manifest.json")
        .ok_or("Missing Ubuntu manifest")?
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut manifest)
        .map_err(|e| e.to_string())?;
    if manifest.len() > 16 * 1024 * 1024 || !libs.is_absolute() || !private_home().is_absolute() {
        return Err("Invalid Android installation".into());
    }
    let runtime = ubuntu::Runtime {
        base: private_home().join("runtime"),
        libs,
        id: hex::encode(Sha256::digest(&manifest)),
    };
    *ACTIVITY.lock().map_err(|_| "Activity unavailable")? = Some(Platform {
        java: Arc::new(java),
        runtime,
    });
    Ok(())
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    if initialize(&app)
        .and_then(|_| crate::run_android(app))
        .is_err()
        && let Some(platform) = platform()
        && let Ok(vm) = JavaVM::singleton()
    {
        let _ = vm.attach_current_thread(|env| -> JniResult<()> {
            env.call_method(
                &*platform.java,
                jni_str!("startupError"),
                jni_sig!("()V"),
                &[],
            )?;
            Ok(())
        });
    }
    if let Ok(mut slot) = ACTIVITY.lock() {
        slot.take();
    }
}

pub fn installed() -> bool {
    platform().is_some_and(|p| p.runtime.ready())
}
pub fn status() -> String {
    match SERVICE.load(Ordering::Acquire) {
        2 => return "Enable notifications in Android settings to run the local engine.".into(),
        3 => return "Android could not start the foreground service.".into(),
        _ => {}
    }
    let root = private_home().join("runtime");
    let message = lifecycle::status(&root);
    if let Some(reason) = message.strip_prefix('!') {
        reason.to_owned()
    } else if lifecycle::active(&root) {
        message
    } else if !stopped() {
        "Waiting for Android to start the local engine…".into()
    } else if installed() {
        "Ubuntu and exoflow-tui installed.".into()
    } else {
        "Ubuntu setup required.".into()
    }
}

pub fn stopped() -> bool {
    let root = private_home().join("runtime");
    if SERVICE.load(Ordering::Acquire) >= 2 {
        return !lifecycle::active(&root);
    }
    !PHASE
        .lock()
        .is_ok_and(|mut phase| phase.waiting(&root, Instant::now()))
}

pub fn open_app_settings() -> bool {
    let Some(p) = platform() else { return false };
    JavaVM::singleton()
        .ok()
        .and_then(|vm| {
            vm.attach_current_thread(|env| -> JniResult<bool> {
                env.call_method(&*p.java, jni_str!("openAppSettings"), jni_sig!("()Z"), &[])?
                    .z()
            })
            .ok()
        })
        .unwrap_or(false)
}

fn set_service(p: &Platform, active: bool, install: bool) -> Result<(), String> {
    JavaVM::singleton()
        .map_err(|e| e.to_string())?
        .attach_current_thread(|env| -> JniResult<()> {
            env.call_method(
                &*p.java,
                jni_str!("taskActive"),
                jni_sig!("(ZZ)V"),
                &[JValue::Bool(active), JValue::Bool(install)],
            )?;
            Ok(())
        })
        .map_err(|e| e.to_string())
}

pub fn start(install: bool, _secret_hex: &str) -> Result<(), String> {
    let p = platform().ok_or("No active Android window.")?;
    if !install && !p.runtime.ready() {
        return Err("Set up Ubuntu first.".into());
    }
    if !stopped() {
        return Ok(());
    }
    let _ = std::fs::remove_file(p.runtime.base.join("engine.status"));
    SERVICE.store(0, Ordering::Release);
    *PHASE.lock().map_err(|_| "Engine unavailable")? = lifecycle::Phase::Starting(Instant::now());
    set_service(&p, true, install)
}

pub fn stop() {
    if let Some(p) = platform() {
        let _ = set_service(&p, false, false);
    }
    if let Ok(mut phase) = PHASE.lock() {
        *phase = lifecycle::Phase::Idle;
    }
}

pub(crate) fn copy_text(text: &str) -> bool {
    let Some(p) = platform() else {
        return false;
    };
    let Ok(vm) = JavaVM::singleton() else {
        return false;
    };
    vm.attach_current_thread(|env| -> JniResult<bool> {
        let arg = env.new_string(text)?;
        env.call_method(
            &*p.java,
            jni_str!("copyChatText"),
            jni_sig!("(Ljava/lang/String;)Z"),
            &[JValue::Object(&arg)],
        )?
        .z()
    })
    .unwrap_or(false)
}

pub(crate) fn pairing_clipboard() -> Option<String> {
    let p = platform()?;
    JavaVM::singleton()
        .ok()?
        .attach_current_thread(|env| -> JniResult<_> {
            let value = env
                .call_method(
                    &*p.java,
                    jni_str!("pairingClipboardText"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            env.cast_local::<JString>(value)?.try_to_string(env)
        })
        .ok()
}

#[unsafe(no_mangle)]
extern "system" fn Java_org_exocore_exoflow_MainActivity_serviceStatus(
    _: *mut jni::sys::JNIEnv,
    _: jni::sys::jclass,
    value: i32,
) {
    SERVICE.store(value, Ordering::Release);
}
#[unsafe(no_mangle)]
extern "system" fn Java_org_exocore_exoflow_MainActivity_viewport(
    _: *mut jni::sys::JNIEnv,
    _: jni::sys::jclass,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    density: f32,
    font_scale: f32,
) {
    let edges = [left, top, right, bottom].map(|px| px as f32 / density.max(0.1));
    if let Ok(mut slot) = VIEWPORT.lock() {
        *slot = (edges, font_scale);
    }
}
pub fn insets() -> [f32; 4] {
    VIEWPORT.lock().map_or([0.; 4], |v| v.0)
}
pub fn font_scale() -> f32 {
    VIEWPORT.lock().map_or(1., |v| v.1)
}

pub(crate) fn pet_image(launch: bool) -> Option<String> {
    let p = platform()?;
    JavaVM::singleton()
        .ok()?
        .attach_current_thread(|env| -> JniResult<_> {
            let value = env
                .call_method(
                    &*p.java,
                    jni_str!("petImage"),
                    jni_sig!("(Z)Ljava/lang/String;"),
                    &[JValue::Bool(launch)],
                )?
                .l()?;
            env.cast_local::<JString>(value)?.try_to_string(env)
        })
        .ok()
}

// Resume callbacks run on Android's main thread. Only signal the renderer
// here, never wait for a socket response or start another foreground service.
pub static RENDERER: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();
pub static RESUMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[unsafe(no_mangle)]
extern "system" fn Java_org_exocore_exoflow_MainActivity_refreshRenderer(
    _: *mut jni::sys::JNIEnv,
    _: jni::sys::jclass,
) {
    if let Some(ctx) = RENDERER.get() {
        RESUMED.store(true, Ordering::Release);
        thread::spawn(move || ctx.request_repaint());
    }
}
