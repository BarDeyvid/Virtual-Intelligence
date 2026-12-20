use std::{mem::MaybeUninit, ptr};

pub(crate) fn local_time() -> Option<libc::tm> {
    let mut result = MaybeUninit::<libc::tm>::uninit();
    // The platform's reentrant localtime functions initialize the caller's buffer.
    unsafe {
        let timestamp = libc::time(ptr::null_mut());
        if timestamp == -1 {
            return None;
        }
        #[cfg(windows)]
        let success = libc::localtime_s(result.as_mut_ptr(), &timestamp) == 0;
        #[cfg(unix)]
        let success = !libc::localtime_r(&timestamp, result.as_mut_ptr()).is_null();
        success.then(|| result.assume_init())
    }
}
