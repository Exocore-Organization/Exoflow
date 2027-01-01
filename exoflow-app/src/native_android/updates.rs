use super::*;
use std::path::Path;

pub(crate) fn build_number() -> Option<i64> {
    let p = platform()?;
    JavaVM::singleton()
        .ok()?
        .attach_current_thread(|env| -> JniResult<i64> {
            env.call_method(&*p.java, jni_str!("installedBuild"), jni_sig!("()J"), &[])?
                .j()
        })
        .ok()
}

pub(crate) fn installed_apk() -> Option<PathBuf> {
    let p = platform()?;
    JavaVM::singleton()
        .ok()?
        .attach_current_thread(|env| -> JniResult<String> {
            let value = env
                .call_method(
                    &*p.java,
                    jni_str!("installedPackage"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            env.cast_local::<JString>(value)?.try_to_string(env)
        })
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
}

pub(crate) fn install_apk(path: &Path) -> Result<(), String> {
    let p = platform().ok_or("Reopen the app to install the update.")?;
    let file = path.to_str().ok_or("Invalid APK path")?;
    let message = JavaVM::singleton()
        .map_err(|_| "Android unavailable")?
        .attach_current_thread(|env| -> JniResult<String> {
            let path = env.new_string(file)?;
            let value = env
                .call_method(
                    &*p.java,
                    jni_str!("requestInstall"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                    &[JValue::Object(&path)],
                )?
                .l()?;
            env.cast_local::<JString>(value)?.try_to_string(env)
        })
        .map_err(|_| "Android installer unavailable")?;
    if message.is_empty() {
        Ok(())
    } else {
        Err(message)
    }
}
