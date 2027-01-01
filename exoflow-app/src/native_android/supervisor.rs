//! Runs in the Android service process on its own Java worker thread.
//! A sticky restart can recover only the local listener. No prompts or tools
//! are passed to this service or replayed through it.
use super::*;
use android_activity::{ndk::asset::AssetManager, ndk_sys};
use jni::{Env, EnvUnowned};

struct Engine<'a, 'local> {
    env: &'a Env<'local>,
    java: &'a JObject<'local>,
    runtime: ubuntu::Runtime,
}

impl Engine<'_, '_> {
    fn report(&self, msg: &str) {
        lifecycle::publish(&self.runtime.base, msg);
        let _ = self.env.with_local_frame(8, |env| -> JniResult<()> {
            let arg = env.new_string(msg)?;
            env.call_method(
                self.java,
                jni_str!("showStatus"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&arg)],
            )?;
            Ok(())
        });
    }

    fn dns(&self) -> String {
        self.env
            .with_local_frame(8, |env| -> JniResult<String> {
                let value = env
                    .call_method(
                        self.java,
                        jni_str!("networkDns"),
                        jni_sig!("()Ljava/lang/String;"),
                        &[],
                    )?
                    .l()?;
                env.cast_local::<JString>(value)?.try_to_string(env)
            })
            .unwrap_or_default()
    }

    fn supervise(
        &self,
        assets: &AssetManager,
        manifest: &[u8],
        install: bool,
        free: u64,
    ) -> io::Result<()> {
        check_cancel()?;
        let secret = Secret::local(&self.runtime.base)?;
        // A previous supervisor may have been killed without its child.
        // Reattach only after the existing listener authenticates.
        let attached = match Channel::connect(&secret) {
            Ok(_) => true,
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => false,
            Err(_) => {
                return Err(io::Error::other(
                    "Local port is busy or authorization failed.",
                ));
            }
        };
        if install && !attached {
            self.report("Verifying Ubuntu…");
            let last = std::cell::Cell::new(Instant::now());
            self.runtime.prepare(
                manifest,
                |name| {
                    let name = CString::new(name)?;
                    assets
                        .open(&name)
                        .ok_or_else(|| io::Error::other("Missing Ubuntu data asset"))
                },
                |done, total| {
                    check_cancel()?;
                    if last.get().elapsed() >= Duration::from_millis(300) || done == total {
                        self.report(&format!(
                            "Verifying Ubuntu · {}% · {} / {} KiB",
                            done.saturating_mul(100) / total.max(1),
                            done / 1024,
                            total / 1024
                        ));
                        last.set(Instant::now());
                    }
                    Ok(())
                },
                free,
            )?;
        }
        check_cancel()?;
        if !self.runtime.ready() && !attached {
            return Err(io::Error::other(
                "Run Ubuntu setup to repair the installation.",
            ));
        }
        let mut retries = lifecycle::Retries::default();
        loop {
            check_cancel()?;
            let mut connected = None;
            let result = self.run_guest(&secret, &mut connected);
            if result.is_ok() || CANCEL.load(Ordering::Acquire) {
                return Ok(());
            }
            let uptime = connected.map_or(Duration::ZERO, |t| t.elapsed());
            let Some(delay) = retries.delay(uptime) else {
                return result;
            };
            self.report(&format!(
                "Local engine interrupted · retry in {}s",
                delay.as_secs()
            ));
            for _ in 0..delay.as_millis() / 100 {
                check_cancel()?;
                thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn run_guest(&self, secret: &Secret, connected: &mut Option<Instant>) -> io::Result<()> {
        let mut addresses = self.dns();
        self.runtime.dns(&addresses)?;
        let mut refresh = Instant::now();
        let mut child = match Channel::connect(secret) {
            Ok(_) => None,
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                self.report("Starting local engine in Ubuntu…");
                let mut child = self.runtime.command()?.spawn()?;
                if let Err(err) = writeln!(child.stdin.take().unwrap(), "{}", secret.hex()) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(err);
                }
                Some(child)
            }
            Err(_) => return Err(io::Error::other("Cannot authenticate local engine.")),
        };
        let boot = Instant::now();
        let mut health = Instant::now();
        let mut refused = 0;
        loop {
            if let Some(c) = &mut child
                && let Some(code) = c.try_wait()?
            {
                if code.success() || CANCEL.load(Ordering::Acquire) {
                    return Ok(());
                }
                return Err(io::Error::other(format!(
                    "PRoot or TUI exited ({code}). Check device support."
                )));
            }
            if refresh.elapsed() >= Duration::from_secs(30) {
                refresh = Instant::now();
                let changed = self.dns();
                if changed != addresses && self.runtime.dns(&changed).is_ok() {
                    addresses = changed;
                }
            }
            if connected.is_none() || health.elapsed() >= Duration::from_secs(15) {
                health = Instant::now();
                match Channel::connect(secret) {
                    Ok(_) => {
                        if connected.is_none() || refused > 0 {
                            self.report("Local engine is running · Ubuntu");
                        }
                        connected.get_or_insert(Instant::now());
                        refused = 0;
                    }
                    // Never kill a busy server or misidentify an untrusted service
                    // as ours. Only repeated hard refusals count as an outage.
                    Err(e)
                        if connected.is_some() && e.kind() == io::ErrorKind::ConnectionRefused =>
                    {
                        refused += 1;
                        if refused == 1 {
                            self.report("Checking local engine…");
                        }
                    }
                    Err(_) => refused = 0,
                }
            }
            let timed_out = connected.is_none() && boot.elapsed() > Duration::from_secs(45);
            if timed_out || refused >= 3 || CANCEL.load(Ordering::Acquire) {
                if let Ok(mut channel) = Channel::connect(secret) {
                    let _ = channel.send(br#"{"op":"stop"}"#);
                }
                if let Some(c) = &mut child {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_secs(4) && c.try_wait()?.is_none() {
                        thread::sleep(Duration::from_millis(100));
                    }
                    if c.try_wait()?.is_none() {
                        let _ = c.kill();
                        c.wait()?;
                    }
                }
                return if timed_out || refused >= 3 {
                    Err(io::Error::other("Ubuntu TUI did not answer on localhost."))
                } else {
                    Ok(())
                };
            }
            thread::sleep(Duration::from_millis(if connected.is_some() {
                1000
            } else {
                200
            }));
        }
    }
}

fn check_cancel() -> io::Result<()> {
    if CANCEL.load(Ordering::Acquire) {
        Err(io::Error::other("Local engine stopped."))
    } else {
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_exocode_exocode_1mobile_AgentService_runEngine<'local>(
    mut input: EnvUnowned<'local>,
    java: JObject<'local>,
    assets: JObject<'local>,
    libs: JString<'local>,
    install: bool,
    free: i64,
) {
    input
        .with_env(|env| -> JniResult<()> {
            let libs = PathBuf::from(libs.try_to_string(env)?);
            let root = private_home().join("runtime");
            let Ok(_lease) = lifecycle::acquire(&root) else {
                return Ok(());
            };
            lifecycle::publish(&root, "Starting local engine…");
            let result = (|| -> io::Result<()> {
                // SAFETY: runEngine receives a live AssetManager. The Java argument
                // remains rooted until this native method returns. No assets escape.
                let ptr = unsafe {
                    ndk_sys::AAssetManager_fromJava(env.get_raw().cast(), assets.as_raw().cast())
                };
                let ptr = std::ptr::NonNull::new(ptr).ok_or(io::Error::other("Missing assets"))?;
                // SAFETY: the pointer comes from AAssetManager_fromJava above.
                let manager = unsafe { AssetManager::from_ptr(ptr) };
                let mut manifest = Vec::new();
                manager
                    .open(c"ubuntu/manifest.json")
                    .ok_or(io::Error::other("Missing Ubuntu manifest"))?
                    .take(16 * 1024 * 1024 + 1)
                    .read_to_end(&mut manifest)?;
                if manifest.len() > 16 * 1024 * 1024 || !libs.is_absolute() || !root.is_absolute() {
                    return Err(io::Error::other("Invalid Ubuntu package."));
                }
                let runtime = ubuntu::Runtime {
                    base: root.clone(),
                    libs,
                    id: hex::encode(Sha256::digest(&manifest)),
                };
                let engine = Engine {
                    env,
                    java: &java,
                    runtime,
                };
                engine.supervise(&manager, &manifest, install, free.max(0) as u64)
            })();
            match result {
                Err(e) if !CANCEL.load(Ordering::Acquire) => {
                    lifecycle::publish(&root, &format!("!Ubuntu · {e}"))
                }
                _ => lifecycle::publish(&root, "!Local engine stopped."),
            }
            Ok(())
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_exocode_exocode_1mobile_AgentService_resetCancellation(
    _: *mut jni::sys::JNIEnv,
    _: jni::sys::jclass,
) {
    CANCEL.store(false, Ordering::Release);
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_exocode_exocode_1mobile_AgentService_cancelWork(
    _: *mut jni::sys::JNIEnv,
    _: jni::sys::jclass,
) {
    CANCEL.store(true, Ordering::Release);
    if let Some(home) = std::env::var_os("HOME") {
        let _ = std::fs::write(PathBuf::from(home).join("runtime/autostart"), b"0");
    }
}
