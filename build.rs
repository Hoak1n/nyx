// Значки, версия и манифест внутри nyxd.exe.
fn main() {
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
