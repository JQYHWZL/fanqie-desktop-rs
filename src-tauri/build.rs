fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("icons/icon.ico");
        res.set("ProductName", "番茄小说");
        res.set("FileDescription", "番茄小说桌面客户端（Rust 原生版）");
        res.set("ProductVersion", "2.1.0.0");
        res.set("FileVersion", "2.1.0.0");
        res.set("OriginalFilename", "fanqie-desktop.exe");
        if let Err(e) = res.compile() {
            eprintln!("警告：图标资源编译失败，不影响运行：{e}");
        }
    }
}
