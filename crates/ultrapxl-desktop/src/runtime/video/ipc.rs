//! Wait for mpv during startup without delaying each reply by a timer tick.
//! Only one operation is outstanding, so the pipe itself is the wait handle.
use crate::runtime::media::{available, connected_pipe};
use std::{
    fs::File,
    io::{self, Write},
    os::windows::io::AsRawHandle,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GetLastError, WAIT_TIMEOUT},
    Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile},
    System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
};

pub(super) struct Connection(File);

impl Connection {
    pub fn open() -> io::Result<(Self, File)> {
        let (server, client) = connected_pipe(FILE_FLAG_OVERLAPPED)?;
        Ok((Self(server), client))
    }

    pub fn receive(&mut self, buf: &mut [u8], wait: bool) -> io::Result<Option<usize>> {
        if !wait && available(&self.0)? == 0 {
            return Ok(None);
        }
        let handle = self.0.as_raw_handle();
        let mut op = OVERLAPPED::default();
        let mut n = 0;
        // SAFETY: the worker exclusively owns the pipe. Keep both op and
        // buf alive through completion, including a race with cancellation.
        unsafe {
            if ReadFile(
                handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                ptr::null_mut(),
                &raw mut op,
            ) == 0
                && GetLastError() != ERROR_IO_PENDING
            {
                return Err(io::Error::last_os_error());
            }
            // Bound command latency and recheck the overall open deadline.
            if GetOverlappedResultEx(handle, &raw const op, &mut n, 12, 0) == 0 {
                if GetLastError() != WAIT_TIMEOUT {
                    return Err(io::Error::last_os_error());
                }
                CancelIoEx(handle, &raw const op);
                if GetOverlappedResult(handle, &raw const op, &mut n, 1) == 0 {
                    if GetLastError() == ERROR_OPERATION_ABORTED {
                        return Ok(None);
                    }
                    return Err(io::Error::last_os_error());
                }
            }
        }
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(Some(n as usize))
    }
}

impl Write for Connection {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let handle = self.0.as_raw_handle();
        let mut op = OVERLAPPED::default();
        let mut n = 0;
        // SAFETY: all commands finish in order before reusing the pipe.
        unsafe {
            if WriteFile(
                handle,
                buf.as_ptr(),
                buf.len() as u32,
                ptr::null_mut(),
                &raw mut op,
            ) == 0
                && GetLastError() != ERROR_IO_PENDING
            {
                return Err(io::Error::last_os_error());
            }
            if GetOverlappedResult(handle, &raw const op, &mut n, 1) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(n as usize)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn timed_out_read_releases_the_pipe_for_commands_and_late_replies() {
    let (mut worker, client) = Connection::open().unwrap();
    let mut player = Connection(client);
    let mut buf = [0; 8];
    assert_eq!(worker.receive(&mut buf, true).unwrap(), None);
    worker.write_all(b"load").unwrap();
    assert_eq!(player.receive(&mut buf, false).unwrap(), Some(4));
    assert_eq!(&buf[..4], b"load");
    player.write_all(b"firstsecond").unwrap();
    assert_eq!(worker.receive(&mut buf[..5], true).unwrap(), Some(5));
    assert_eq!(&buf[..5], b"first");
    assert_eq!(worker.receive(&mut buf, false).unwrap(), Some(6));
    assert_eq!(&buf[..6], b"second");
    assert_eq!(worker.receive(&mut buf, false).unwrap(), None);
    drop(player);
    assert!(worker.receive(&mut buf, true).is_err());
}
