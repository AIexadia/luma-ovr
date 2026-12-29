//! Downloads, with the settings Windows has for the internet.

use std::io;
use windows::core::{w, HSTRING};
use windows::Win32::Networking::WinInet::*;

/// A file on the web.
pub struct Download {
    session: *mut core::ffi::c_void,
    file: *mut core::ffi::c_void,
}

impl Download {
    pub fn open(url: &str) -> io::Result<Download> {
        unsafe {
            let session = InternetOpenW(w!("Luma-OVR"), INTERNET_OPEN_TYPE_PRECONFIG.0, None, None, 0);
            if session.is_null() {
                return Err(io::Error::last_os_error());
            }
            let flags = INTERNET_FLAG_SECURE | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_UI | INTERNET_FLAG_NO_COOKIES;
            let file = InternetOpenUrlW(session, &HSTRING::from(url), None, flags, None);
            let d = Download { session, file };
            if d.file.is_null() {
                return Err(io::Error::last_os_error());
            }
            let (mut status, mut size) = (0u32, 4u32);
            HttpQueryInfoW(d.file, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut _ as *mut _), &mut size, None)?;
            if status != 200 {
                return Err(io::Error::other(format!("the server answered {status}")));
            }
            Ok(d)
        }
    }
}

impl io::Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        unsafe { InternetReadFile(self.file, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n) }?;
        Ok(n as usize)
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        unsafe {
            for h in [self.file, self.session] {
                if !h.is_null() {
                    let _ = InternetCloseHandle(h);
                }
            }
        }
    }
}
