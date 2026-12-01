use std::process::Child;

/// Manages a Windows Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
/// so spawned `robocopy.exe` child processes terminate automatically when cancelled
/// or if CopyForge exits unexpectedly.
#[cfg(target_os = "windows")]
pub struct WinJobObject {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(target_os = "windows")]
// SAFETY: Windows kernel job handles are thread-safe OS handles; access is serialized
// by the owning Mutex in TaskHandle.
unsafe impl Send for WinJobObject {}

#[cfg(target_os = "windows")]
// SAFETY: Windows kernel job handles are thread-safe OS handles; access is serialized
// by the owning Mutex in TaskHandle.
unsafe impl Sync for WinJobObject {}

#[cfg(target_os = "windows")]
impl WinJobObject {
    /// Creates an anonymous Windows Job Object configured to kill all assigned processes
    /// when the job handle is closed.
    pub fn new_kill_on_close() -> Option<Self> {
        use std::mem::size_of;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        // SAFETY: Null security attributes and null name create a private anonymous job object.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return None;
        }

        // SAFETY: Zeroed POD struct initialized with the single kill-on-close flag.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        // SAFETY: `info` is valid for `size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()` bytes.
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            // SAFETY: Close the newly created handle before returning failure.
            unsafe {
                CloseHandle(handle);
            }
            return None;
        }

        Some(Self { handle })
    }

    /// Assigns a spawned child process to this Job Object.
    pub fn assign_child(&self, child: &Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;

        let proc_handle = child.as_raw_handle() as HANDLE;
        // SAFETY: Both `self.handle` and `child`'s process handle are valid OS handles.
        unsafe { AssignProcessToJobObject(self.handle, proc_handle) != 0 }
    }

    /// Forcefully terminates every process assigned to this Job Object.
    pub fn terminate(&self, exit_code: u32) -> bool {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;

        // SAFETY: `self.handle` remains valid until `Drop` closes it.
        unsafe { TerminateJobObject(self.handle, exit_code) != 0 }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WinJobObject {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;

        if !self.handle.is_null() {
            // SAFETY: `self.handle` is owned exclusively by this struct and closed once on drop.
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

/// Fallback no-op Job Object implementation for non-Windows targets.
#[cfg(not(target_os = "windows"))]
pub struct WinJobObject;

#[cfg(not(target_os = "windows"))]
impl WinJobObject {
    pub fn new_kill_on_close() -> Option<Self> {
        Some(Self)
    }

    pub fn assign_child(&self, _child: &Child) -> bool {
        false
    }

    pub fn terminate(&self, _exit_code: u32) -> bool {
        false
    }
}

/// Decodes raw bytes emitted by `robocopy.exe` stdout or stderr into UTF-8 `String`.
///
/// Handles UTF-8 BOM, UTF-16LE BOM, true UTF-16LE payloads, Windows `/UNICODE` piped
/// hybrid (`FF FE` prefix followed by UTF-8 bytes), valid UTF-8, and Windows OEM codepage fallback.
pub fn decode_robocopy_bytes(raw: &[u8]) -> String {
    if raw.is_empty() {
        return String::new();
    }

    let payload = if let Some(rest) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        rest
    } else if let Some(rest) = raw.strip_prefix(&[0xFF, 0xFE]) {
        rest
    } else {
        raw
    };

    if payload.is_empty() {
        return String::new();
    }

    // Detect true UTF-16LE (common when NUL bytes sit at odd indices for ASCII/BMP text).
    if payload.len() >= 2
        && payload.len().is_multiple_of(2)
        && payload.iter().skip(1).step_by(2).any(|&b| b == 0)
    {
        let units: Vec<u16> = payload
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        return String::from_utf16_lossy(&units);
    }

    if let Ok(utf8) = std::str::from_utf8(payload) {
        return utf8.to_string();
    }

    decode_oem_fallback(payload)
}

#[cfg(target_os = "windows")]
fn decode_oem_fallback(payload: &[u8]) -> String {
    use windows_sys::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar};

    let Ok(len) = i32::try_from(payload.len()) else {
        return String::from_utf8_lossy(payload).into_owned();
    };
    if len == 0 {
        return String::new();
    }

    // SAFETY: Query required UTF-16 buffer length with `cchWideChar = 0`.
    let needed =
        unsafe { MultiByteToWideChar(CP_OEMCP, 0, payload.as_ptr(), len, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return String::from_utf8_lossy(payload).into_owned();
    }

    let mut wide = vec![0u16; needed as usize];
    // SAFETY: `wide` has capacity `needed`, matching the count passed to `MultiByteToWideChar`.
    let written = unsafe {
        MultiByteToWideChar(
            CP_OEMCP,
            0,
            payload.as_ptr(),
            len,
            wide.as_mut_ptr(),
            needed,
        )
    };
    if written <= 0 {
        return String::from_utf8_lossy(payload).into_owned();
    }
    String::from_utf16_lossy(&wide[..written as usize])
}

#[cfg(not(target_os = "windows"))]
fn decode_oem_fallback(payload: &[u8]) -> String {
    String::from_utf8_lossy(payload).into_owned()
}
