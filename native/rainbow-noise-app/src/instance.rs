//! One running copy per Windows sign-in. A second launch asks the first to
//! show its window, then exits.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

/// Held by the first copy for as long as it runs.
pub struct Instance {
    _mutex: OwnedHandle,
    show: OwnedHandle,
}

/// Claims `name`. Returns `None` if another copy holds it, after signalling
/// that copy to show itself.
pub fn claim(name: &str) -> io::Result<Option<Instance>> {
    let wide = |suffix: &str| -> Vec<u16> {
        format!("Local\\{name}.{suffix}")
            .encode_utf16()
            .chain([0])
            .collect()
    };
    // The event comes first, so that it exists for whoever finds the mutex.
    // SAFETY: the name is null-terminated and outlives the call.
    let show = owned(unsafe { CreateEventW(null(), 0, 0, wide("show").as_ptr()) })?;
    // Named here, so that nothing is freed between the call and reading its
    // error, which freeing could overwrite.
    let mutex_name = wide("mutex");
    // SAFETY: as above.
    let mutex = unsafe { CreateMutexW(null(), 0, mutex_name.as_ptr()) };
    // SAFETY: reads this thread's last error, set by the call just made.
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let mutex = owned(mutex)?;

    if taken {
        // SAFETY: both calls only take valid values. The first lets the other
        // copy bring its window to the front.
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(show.as_raw_handle());
        }
        return Ok(None);
    }
    Ok(Some(Instance {
        _mutex: mutex,
        show,
    }))
}

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle that nothing else will close.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

impl Instance {
    /// Blocks until a second launch asks for the window, or the time runs out.
    pub fn wait_for_show(&self, timeout: Option<Duration>) -> bool {
        let millis = timeout.map_or(INFINITE, |t| t.as_millis() as u32);
        // SAFETY: the handle lives as long as `self`.
        unsafe { WaitForSingleObject(self.show.as_raw_handle(), millis) == WAIT_OBJECT_0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_claim_is_refused_and_wakes_the_first() {
        let name = format!("rainbow-noise-test-{}", std::process::id());
        let brief = Some(Duration::from_millis(50));

        let first = claim(&name).unwrap().expect("the name is free");
        assert!(!first.wait_for_show(brief));
        assert!(claim(&name).unwrap().is_none());
        assert!(first.wait_for_show(brief));
        assert!(!first.wait_for_show(brief), "one launch, one signal");

        drop(first);
        assert!(claim(&name).unwrap().is_some());
    }
}
