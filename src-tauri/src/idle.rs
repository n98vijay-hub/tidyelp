// How long since the user last touched the keyboard or mouse. Read-only,
// used so Pip does heavy work (scans) only while the user is away.
// Windows: GetLastInputInfo. Mac: CoreGraphics' seconds since the last input
// event. Linux: unknown (None), which doesn't block anything.

#[cfg(windows)]
pub fn idle_secs() -> Option<u64> {
    #[repr(C)]
    struct LastInputInfo {
        cb_size: u32,
        dw_time: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetLastInputInfo(plii: *mut LastInputInfo) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount() -> u32;
    }
    let mut info = LastInputInfo { cb_size: std::mem::size_of::<LastInputInfo>() as u32, dw_time: 0 };
    // SAFETY: the function fills one LASTINPUTINFO whose size field is set, through a valid pointer.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // SAFETY: no arguments; returns milliseconds since start-up (wraps every 49 days, hence wrapping_sub).
    let now = unsafe { GetTickCount() };
    Some(u64::from(now.wrapping_sub(info.dw_time)) / 1000)
}

#[cfg(target_os = "macos")]
pub fn idle_secs() -> Option<u64> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    // kCGEventSourceStateCombinedSessionState = 0, kCGAnyInputEventType = !0.
    // SAFETY: plain values in, a number of seconds out; no pointers.
    let secs = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
    (secs.is_finite() && secs >= 0.0).then_some(secs as u64)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn idle_secs() -> Option<u64> {
    None
}
