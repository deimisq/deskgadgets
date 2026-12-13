fn main() {
    // app icon (Explorer, taskbar, tray)
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional().unwrap();
}
