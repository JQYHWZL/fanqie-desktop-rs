#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    unsafe {
        // 统一进程 DPI 感知，避免 Win32 窗口坐标与 egui 逻辑坐标混用导致偏移
        let _ = windows::Win32::UI::WindowsAndMessaging::SetProcessDPIAware();
    }
    if std::env::args().any(|a| a == "--mcp") {
        fanqie_desktop_lib::mcp::run_stdio();
        return;
    }
    fanqie_desktop_lib::run()
}
