// Windows: the app icon inside commander.exe (taskbar, Start menu, Explorer; gpui loads resource 1).
fn main() {
    println!("cargo:rerun-if-changed=packaging/icons/commander.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon("packaging/icons/commander.ico").compile().expect("embed the Windows icon");
    }
}
