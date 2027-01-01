//! Windows 原生短剧播放器（IMFMediaEngine）。
//!
//! 直接把 CENC 解密后的 MP4 流交给系统媒体引擎，画面渲染到 egui 窗口内的子 HWND，
//! 音频由系统输出。无 WebView2、无浏览器、硬件加速解码，资源占用远低于浏览器方案。

#[cfg(windows)]
mod win {
    use windows::core::{w, BSTR};
    use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, RECT};
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineNotify,
        IMFMediaEngineNotify_Impl, MFCreateAttributes, MFStartup,
        CLSID_MFMediaEngineClassFactory, MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_PLAYBACK_HWND,
        MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, EnumWindows, GetClientRect, GetWindowThreadProcessId,
        SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WS_CHILD,
        WS_VISIBLE,
    };

    use super::NativePlayer;

    #[windows::core::implement(IMFMediaEngineNotify)]
    struct EngineNotify;

    impl IMFMediaEngineNotify_Impl for EngineNotify_Impl {
        fn EventNotify(&self, _event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
            Ok(())
        }
    }

    struct FindParent {
        pid: u32,
        found: Option<HWND>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let state = &mut *(lparam.0 as *mut FindParent);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == state.pid {
            let mut r = RECT::default();
            if GetClientRect(hwnd, &mut r).is_ok()
                && (r.right - r.left) > 400
                && (r.bottom - r.top) > 300
            {
                state.found = Some(hwnd);
                return windows::core::BOOL(0);
            }
        }
        windows::core::BOOL(1)
    }

    fn parent_hwnd() -> Option<HWND> {
        let mut state = FindParent {
            pid: unsafe { GetCurrentProcessId() },
            found: None,
        };
        let _ = unsafe { EnumWindows(Some(enum_cb), LPARAM(&mut state as *mut _ as isize)) };
        state.found
    }

    impl NativePlayer {
        pub fn new() -> Self {
            let mut out = Self {
                hwnd: None,
                engine: None,
                source: String::new(),
                last_error: String::new(),
                com_ready: false,
            };
            let parent = match parent_hwnd() {
                Some(p) => p,
                None => {
                    out.last_error = "未找到主窗口句柄".into();
                    return out;
                }
            };
            unsafe {
                let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                // RPC_E_CHANGED_MODE 也视为已初始化
                out.com_ready = hr.is_ok() || hr.0 == -2147417850;
                if let Err(e) = MFStartup(MF_VERSION, 0) {
                    out.last_error = format!("Media Foundation 启动失败：{e}");
                    return out;
                }
                let child = match CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    w!(""),
                    // 默认隐藏，只有进入短剧播放视图时才显示，避免遮挡侧边栏
                    WS_CHILD,
                    0,
                    0,
                    320,
                    180,
                    Some(parent),
                    None,
                    None,
                    None,
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        out.last_error = format!("创建视频子窗口失败：{e} {:?}", GetLastError());
                        return out;
                    }
                };
                let factory: IMFMediaEngineClassFactory =
                    match CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER) {
                        Ok(f) => f,
                        Err(e) => {
                            out.last_error = format!("创建媒体引擎工厂失败：{e}");
                            return out;
                        }
                    };
                let mut attrs: Option<IMFAttributes> = None;
                if let Err(e) = MFCreateAttributes(&mut attrs, 2) {
                    out.last_error = format!("创建媒体属性失败：{e}");
                    return out;
                }
                if let Some(a) = &attrs {
                    if let Err(e) = a.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, child.0 as u64) {
                        out.last_error = format!("设置播放窗口属性失败：{e}");
                        return out;
                    }
                    let notify: IMFMediaEngineNotify = EngineNotify.into();
                    if let Err(e) = a.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify) {
                        out.last_error = format!("设置媒体引擎回调失败：{e}");
                        return out;
                    }
                }
                let engine = match factory.CreateInstance(0, attrs.as_ref()) {
                    Ok(e) => e,
                    Err(e) => {
                        out.last_error = format!("创建媒体引擎失败：{e}");
                        return out;
                    }
                };
                out.hwnd = Some(child);
                out.engine = Some(engine);
            }
            out
        }

        pub fn set_rect(&self, x: i32, y: i32, w: i32, h: i32, visible: bool) {
            if let Some(hwnd) = self.hwnd {
                unsafe {
                    let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
                    if visible && w > 0 && h > 0 {
                        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
            }
        }

        pub fn load(&mut self, source: &str) {
            self.source = source.to_string();
            self.last_error.clear();
            crate::applog!("短剧播放加载：{source}");
            let Some(engine) = &self.engine else {
                self.last_error = "媒体引擎未初始化".into();
                return;
            };
            unsafe {
                if let Err(e) = engine.SetSource(&BSTR::from(source)) {
                    self.last_error = format!("设置播放地址失败：{e}");
                    crate::applog!("{}", self.last_error);
                    return;
                }
                if let Err(e) = engine.Load() {
                    self.last_error = format!("加载短剧失败：{e}");
                    crate::applog!("{}", self.last_error);
                    return;
                }
                if let Err(e) = engine.Play() {
                    self.last_error = format!("播放失败：{e}");
                    crate::applog!("{}", self.last_error);
                }
            }
        }

        pub fn play(&self) {
            if let Some(e) = &self.engine {
                let _ = unsafe { e.Play() };
            }
        }

        pub fn pause(&self) {
            if let Some(e) = &self.engine {
                let _ = unsafe { e.Pause() };
            }
        }

        pub fn set_paused(&self, paused: bool) {
            if paused { self.pause() } else { self.play() }
        }

        pub fn paused(&self) -> bool {
            self.engine
                .as_ref()
                .map(|e| unsafe { e.IsPaused() }.as_bool())
                .unwrap_or(true)
        }

        pub fn ended(&self) -> bool {
            self.engine
                .as_ref()
                .map(|e| unsafe { e.IsEnded() }.as_bool())
                .unwrap_or(false)
        }

        pub fn current_time(&self) -> f64 {
            self.engine
                .as_ref()
                .map(|e| unsafe { e.GetCurrentTime() })
                .unwrap_or(0.0)
        }

        pub fn duration(&self) -> f64 {
            self.engine
                .as_ref()
                .map(|e| unsafe { e.GetDuration() })
                .unwrap_or(0.0)
        }

        pub fn seek(&self, sec: f64) {
            if let Some(e) = &self.engine {
                let _ = unsafe { e.SetCurrentTime(sec) };
            }
        }

        pub fn set_rate(&self, rate: f64) {
            if let Some(e) = &self.engine {
                let _ = unsafe { e.SetPlaybackRate(rate) };
            }
        }

        pub fn set_volume(&self, v: f64) {
            if let Some(e) = &self.engine {
                let _ = unsafe { e.SetVolume(v.clamp(0.0, 1.0)) };
                let _ = unsafe { e.SetMuted(v <= 0.001) };
            }
        }

        pub fn has_video(&self) -> bool {
            self.engine
                .as_ref()
                .map(|e| unsafe { e.HasVideo() }.as_bool())
                .unwrap_or(false)
        }
    }

    impl Drop for NativePlayer {
        fn drop(&mut self) {
            if let Some(e) = &self.engine {
                let _ = unsafe { e.Shutdown() };
            }
            if let Some(h) = self.hwnd {
                let _ = unsafe { DestroyWindow(h) };
            }
            if self.com_ready {
                unsafe { CoUninitialize() };
            }
        }
    }
}

#[cfg(not(windows))]
mod other {
    use super::NativePlayer;

    impl NativePlayer {
        pub fn new() -> Self {
            Self {
                hwnd: None,
                engine: None,
                source: String::new(),
                last_error: "当前系统暂不支持原生内嵌播放；可在浏览器打开本地代理地址".into(),
                com_ready: false,
            }
        }
        pub fn set_rect(&self, _x: i32, _y: i32, _w: i32, _h: i32, _visible: bool) {}
        pub fn load(&mut self, source: &str) { self.source = source.to_string(); }
        pub fn play(&self) {}
        pub fn pause(&self) {}
        pub fn set_paused(&self, _paused: bool) {}
        pub fn paused(&self) -> bool { true }
        pub fn ended(&self) -> bool { false }
        pub fn current_time(&self) -> f64 { 0.0 }
        pub fn duration(&self) -> f64 { 0.0 }
        pub fn seek(&self, _sec: f64) {}
        pub fn set_rate(&self, _rate: f64) {}
        pub fn set_volume(&self, _v: f64) {}
        pub fn has_video(&self) -> bool { false }
    }
}

#[cfg(windows)]
pub struct NativePlayer {
    hwnd: Option<windows::Win32::Foundation::HWND>,
    engine: Option<windows::Win32::Media::MediaFoundation::IMFMediaEngine>,
    pub source: String,
    pub last_error: String,
    com_ready: bool,
}

#[cfg(not(windows))]
pub struct NativePlayer {
    hwnd: Option<()>,
    engine: Option<()>,
    pub source: String,
    pub last_error: String,
    com_ready: bool,
}
