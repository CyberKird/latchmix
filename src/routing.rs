//! Per-app output device ("Sound settings > App volume and device preferences").
//! Uses the same undocumented WinRT factory EarTrumpet uses. Only the layout that ships
//! with Windows 10 21H2 and later is supported; on anything else `available()` is false
//! and the UI hides the device button instead of guessing at a vtable.
#![allow(non_snake_case)] // COM method names mirror the Windows headers
use std::{ffi::c_void, ptr::null_mut};
use windows::{
    core::*,
    Win32::{Media::Audio::*, System::WinRT::RoGetActivationFactory},
};

const MMDEVAPI: &str = "\\\\?\\SWD#MMDEVAPI#";
const RENDER: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

// IInspectable's three methods and 19 more (volume groups, chat apps) precede the endpoint
// calls. None of them is ever called, they only keep the vtable slots in place.
#[interface("ab3d4648-e242-459f-b02f-541c70306324")]
unsafe trait IAudioPolicyConfigFactory: IUnknown {
    unsafe fn i1(&self) -> HRESULT;
    unsafe fn i2(&self) -> HRESULT;
    unsafe fn i3(&self) -> HRESULT;
    unsafe fn p1(&self) -> HRESULT;
    unsafe fn p2(&self) -> HRESULT;
    unsafe fn p3(&self) -> HRESULT;
    unsafe fn p4(&self) -> HRESULT;
    unsafe fn p5(&self) -> HRESULT;
    unsafe fn p6(&self) -> HRESULT;
    unsafe fn p7(&self) -> HRESULT;
    unsafe fn p8(&self) -> HRESULT;
    unsafe fn p9(&self) -> HRESULT;
    unsafe fn p10(&self) -> HRESULT;
    unsafe fn p11(&self) -> HRESULT;
    unsafe fn p12(&self) -> HRESULT;
    unsafe fn p13(&self) -> HRESULT;
    unsafe fn p14(&self) -> HRESULT;
    unsafe fn p15(&self) -> HRESULT;
    unsafe fn p16(&self) -> HRESULT;
    unsafe fn p17(&self) -> HRESULT;
    unsafe fn p18(&self) -> HRESULT;
    unsafe fn p19(&self) -> HRESULT;
    unsafe fn SetPersistedDefaultAudioEndpoint(&self, pid: u32, flow: EDataFlow, role: ERole, device: *mut c_void) -> HRESULT;
    unsafe fn GetPersistedDefaultAudioEndpoint(&self, pid: u32, flow: EDataFlow, role: ERole, device: *mut *mut c_void) -> HRESULT;
}

thread_local!(static FACTORY: std::cell::OnceCell<Option<IAudioPolicyConfigFactory>> = const { std::cell::OnceCell::new() });

/// Looked up once: the flyout asks for every app row on every repaint.
fn factory() -> Option<IAudioPolicyConfigFactory> {
    FACTORY.with(|c| c.get_or_init(|| unsafe { RoGetActivationFactory(&HSTRING::from("Windows.Media.Internal.AudioPolicyConfig")).ok() }).clone())
}

pub fn available() -> bool {
    factory().is_some()
}

/// Send the given processes to a device, or back to the system default with `None`.
pub fn set(pids: &[u32], device_id: Option<&str>) {
    let Some(f) = factory() else { return };
    let h = device_id.map(|id| HSTRING::from(format!("{MMDEVAPI}{id}{RENDER}")));
    let raw = h.as_ref().map_or(null_mut(), |h| unsafe { std::mem::transmute_copy::<HSTRING, *mut c_void>(h) });
    for &pid in pids {
        unsafe {
            let _ = f.SetPersistedDefaultAudioEndpoint(pid, eRender, eMultimedia, raw);
            let _ = f.SetPersistedDefaultAudioEndpoint(pid, eRender, eConsole, raw);
        }
    }
}

/// The device a process is pinned to, or None when it follows the system default.
pub fn get(pid: u32) -> Option<String> {
    let f = factory()?;
    let mut raw: *mut c_void = null_mut();
    unsafe {
        f.GetPersistedDefaultAudioEndpoint(pid, eRender, eMultimedia, &mut raw).ok().ok()?;
        // Ownership of the returned HSTRING passes to us; dropping it frees it.
        let h: HSTRING = std::mem::transmute::<*mut c_void, HSTRING>(raw);
        let s = h.to_string();
        let id = s.strip_prefix(MMDEVAPI)?.strip_suffix(RENDER)?;
        Some(id.to_string())
    }
}

#[cfg(test)]
mod probe {
    use super::*;
    use windows::Win32::System::Com::*;

    unsafe fn sessions(en: &IMMDeviceEnumerator) -> Vec<(String, u32, i32)> {
        let mut out = vec![];
        let list = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).unwrap();
        for i in 0..list.GetCount().unwrap() {
            let d = list.Item(i).unwrap();
            let id = d.GetId().unwrap().to_string().unwrap();
            let mgr: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None).unwrap();
            let e = mgr.GetSessionEnumerator().unwrap();
            for j in 0..e.GetCount().unwrap() {
                let c: IAudioSessionControl2 = e.GetSession(j).unwrap().cast().unwrap();
                out.push((id[id.len() - 8..].to_string(), c.GetProcessId().unwrap_or(0), c.GetState().map(|s| s.0).unwrap_or(-1)));
            }
        }
        out
    }

    #[test]
    #[ignore]
    fn probe_set_get() {
        let pid: u32 = std::env::var("LM_PID").unwrap().parse().unwrap();
        let target: usize = std::env::var("LM_DEV").unwrap().parse().unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let list = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).unwrap();
            let f = factory().expect("no factory");
            println!("all sessions: {:?}", sessions(&en));
            let id = list.Item(target as u32).unwrap().GetId().unwrap().to_string().unwrap();
            let h = HSTRING::from(format!("{MMDEVAPI}{id}{RENDER}"));
            let raw = std::mem::transmute_copy::<HSTRING, *mut c_void>(&h);
            f.SetPersistedDefaultAudioEndpoint(pid, eRender, eMultimedia, raw).ok().unwrap();
            f.SetPersistedDefaultAudioEndpoint(pid, eRender, eConsole, raw).ok().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1500));
            println!("target ...{} after set: {:?}", &id[id.len() - 8..], sessions(&en).into_iter().filter(|s| s.1 == pid).collect::<Vec<_>>());
            f.SetPersistedDefaultAudioEndpoint(pid, eRender, eMultimedia, null_mut()).ok().unwrap();
            f.SetPersistedDefaultAudioEndpoint(pid, eRender, eConsole, null_mut()).ok().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1500));
            println!("after reset: {:?}", sessions(&en).into_iter().filter(|s| s.1 == pid).collect::<Vec<_>>());
        }
    }
}
