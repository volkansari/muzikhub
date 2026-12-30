//! Aynı oturumda tek kopya (Windows): program açılışta simge durumunda başladığı için
//! kısayola tıklayan kullanıcı ikinci bir kopya değil, çalışan pencereyi görmelidir.

use std::ptr::null;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// İlk kopya buysa `true`. Mutex, süreç bitene dek bilerek açık bırakılır.
pub fn acquire() -> bool {
    let name = wide("Local\\MuzikHub-Sunucu");
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        let error = GetLastError();
        if handle.is_null() {
            // Yönetici olarak çalışan kopyanın mutex'ine erişilemez.
            return error != ERROR_ACCESS_DENIED;
        }
        if error == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return false;
        }
    }
    true
}

/// Çalışan kopyanın penceresini öne getirir; henüz açılmadıysa kısa süre bekler.
pub fn show_existing(title: &str) {
    // winit'in pencere sınıfı; aynı başlıklı klasör pencereleriyle karışmasın diye.
    let (class, title) = (wide("Window Class"), wide(title));
    for _ in 0..25 {
        unsafe {
            let window = FindWindowW(class.as_ptr(), title.as_ptr());
            if !window.is_null() {
                if IsIconic(window) != 0 {
                    ShowWindow(window, SW_RESTORE);
                }
                SetForegroundWindow(window);
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
