// Значки, версия и манифест внутри nyxd.exe.
fn main() {
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("res/nyx.ico", "1").set_icon_with_id("res/tray.ico", "2");
    r.set("ProductName", "Nyx").set("FileDescription", "Nyx");
    r.compile().expect("ресурсы exe");
}
