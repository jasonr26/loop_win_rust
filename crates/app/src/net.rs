//! Downloads, with the network functions and settings of Windows.

use std::ffi::c_void;
use std::io;
use std::ptr::null;

use windows_sys::Win32::Networking::WinHttp::*;

use crate::win::wide;

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> io::Result<Self> {
        if handle.is_null() { Err(io::Error::last_os_error()) } else { Ok(Self(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open, and closed only here
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Splits an address into whether it is encrypted, the server, the port, and the rest.
fn split(url: &str) -> Option<(bool, &str, u16, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let secure = match scheme {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let (server, path) = rest.split_at(rest.find('/')?);
    let (server, port) = match server.split_once(':') {
        Some((server, port)) => (server, port.parse().ok()?),
        None => (server, if secure { 443 } else { 80 }),
    };
    Some((secure, server, port, path))
}

/// Gets a file of at most `most` bytes. `progress` hears how many have arrived.
pub fn get(url: &str, most: u64, mut progress: impl FnMut(u64)) -> io::Result<Vec<u8>> {
    const SECONDS: i32 = 1000;
    let (secure, server, port, path) = split(url).ok_or(io::ErrorKind::InvalidInput)?;
    let (server, path, verb) = (wide(server), wide(path), wide("GET"));
    // GitHub wants a name. It says nothing about the PC or the person.
    let agent = wide("LoopWin");
    // SAFETY: the strings and out pointers outlive the calls, and each handle outlives those made from it
    unsafe {
        let session = Handle::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        check(WinHttpSetTimeouts(session.0, 15 * SECONDS, 15 * SECONDS, 30 * SECONDS, 30 * SECONDS))?;
        let connection = Handle::new(WinHttpConnect(session.0, server.as_ptr(), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let request = WinHttpOpenRequest(connection.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), flags);
        let request = Handle::new(request)?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, std::ptr::null_mut()))?;

        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let first = std::ptr::null_mut();
        check(WinHttpQueryHeaders(request.0, what, null(), (&raw mut status).cast(), &mut size, first))?;
        if status != 200 {
            return Err(match status {
                404 => io::Error::new(io::ErrorKind::NotFound, "the file isn't there"),
                // GitHub answers a limited number of questions an hour from one network
                403 | 429 => io::Error::other("too many questions came from your network, so try again in an hour"),
                _ => io::Error::other(format!("the server answered with number {status}")),
            });
        }

        let mut bytes = Vec::new();
        let mut piece = vec![0u8; 64 << 10];
        loop {
            let mut count = 0;
            check(WinHttpReadData(request.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut count))?;
            if count == 0 {
                return Ok(bytes);
            }
            bytes.extend_from_slice(&piece[..count as usize]);
            if bytes.len() as u64 > most {
                return Err(io::Error::other("the file is larger than expected"));
            }
            progress(bytes.len() as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn splits_addresses() {
        assert_eq!(split("https://github.com/a/b?c=1"), Some((true, "github.com", 443, "/a/b?c=1")));
        assert_eq!(split("http://127.0.0.1:8000/x"), Some((false, "127.0.0.1", 8000, "/x")));
        assert_eq!(split("ftp://example.com/x"), None);
        assert_eq!(split("https://example.com"), None);
    }
}
