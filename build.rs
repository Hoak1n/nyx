// Значки, версия и манифест внутри nyxd.exe.
fn main() {
    unlock();
    // библиотеки Windows — только из System32: подложенная в «Загрузки» рядом с Nyx-Setup.exe не загрузится
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // в Windows N (без медиа) этой библиотеки нет: грузим её, только когда нужно видео, иначе Nyx там не запустится
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:mfplat.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("res/nyx.ico", "1").set_icon_with_id("res/tray.ico", "2");
    r.set("ProductName", "Nyx").set("FileDescription", "Nyx");
    r.compile().expect("ресурсы exe");
}

/// Модуль экрана входа (unlock/) собираем вместе с Nyx и кладём внутрь exe: он всегда от той же версии.
fn unlock() {
    for f in ["Cargo.toml", "Cargo.lock", "src"] {
        println!("cargo:rerun-if-changed=unlock/{f}");
    }
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("unlock");
    let ok = std::process::Command::new(std::env::var("CARGO").unwrap()).args(["build", "--release", "--locked", "--target-dir", "target"])
        .current_dir(&dir).env_remove("CARGO_ENCODED_RUSTFLAGS").env_remove("CARGO_TARGET_DIR").env_remove("CARGO_BUILD_TARGET").status();
    assert!(ok.is_ok_and(|s| s.success()), "не собрался модуль экрана входа");
    println!("cargo:rustc-env=NYX_UNLOCK_DLL={}", dir.join(r"target\release\nyx_unlock.dll").display());
}
