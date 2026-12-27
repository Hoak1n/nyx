//! Вход из Kotlin (RemoteModule.kt).
use std::ffi::c_void;
use std::sync::Once;

use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::sys::{jint, jstring};

fn text(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn key(env: &mut JNIEnv, k: &JByteArray) -> Option<[u8; 32]> {
    env.convert_byte_array(k).ok()?.try_into().ok()
}

/// Без этого iroh не узнает у Android, какие DNS-серверы у телефона.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_nyx_road_RemoteNative_init(env: JNIEnv, _: JClass, context: JObject) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let (Ok(vm), Ok(ctx)) = (env.get_java_vm(), env.new_global_ref(context)) else { return };
        // ссылка нужна до конца работы приложения — намеренно не отпускаем
        unsafe { iroh::dns::install_android_jni_context(vm.get_java_vm_pointer() as *mut c_void, ctx.as_obj().as_raw() as *mut c_void) };
        std::mem::forget(ctx);
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_nyx_road_RemoteNative_publicId(mut env: JNIEnv, _: JClass, k: JByteArray) -> jstring {
    let id = key(&mut env, &k).map(|k| crate::public_id(&k)).unwrap_or_default();
    text(&mut env, &id)
}

/// Порт или 0, если не вышло.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_nyx_road_RemoteNative_start(mut env: JNIEnv, _: JClass, k: JByteArray, pc: JString) -> jint {
    let (Some(k), Ok(pc)) = (key(&mut env, &k), env.get_string(&pc).map(String::from)) else { return 0 };
    std::panic::catch_unwind(|| crate::start(&k, &pc)).ok().and_then(Result::ok).unwrap_or(0) as jint
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_nyx_road_RemoteNative_stop(_: JNIEnv, _: JClass) {
    let _ = std::panic::catch_unwind(crate::stop);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_nyx_road_RemoteNative_networkChanged(_: JNIEnv, _: JClass) {
    let _ = std::panic::catch_unwind(crate::network_changed);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_nyx_road_RemoteNative_path(mut env: JNIEnv, _: JClass) -> jstring {
    text(&mut env, std::panic::catch_unwind(crate::path).unwrap_or(""))
}
