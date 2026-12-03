// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A stream in memory: two connected ends, for the channel's tests and
//! for hosts without Unix sockets. Dropping an end is the peer's end of
//! stream.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};

use super::Duplex;

#[derive(Default)]
struct Buf {
    data: VecDeque<u8>,
    closed: bool,
}

#[derive(Default)]
struct Chan {
    buf: Mutex<Buf>,
    ready: Condvar,
}

impl Chan {
    fn close(&self) {
        if let Ok(mut b) = self.buf.lock() {
            b.closed = true;
        }
        self.ready.notify_all();
    }

    fn read(&self, out: &mut [u8]) -> io::Result<usize> {
        let mut b = self
            .buf
            .lock()
            .map_err(|_| io::Error::other("pipe poisoned"))?;
        while b.data.is_empty() && !b.closed {
            b = self
                .ready
                .wait(b)
                .map_err(|_| io::Error::other("pipe poisoned"))?;
        }
        let n = out.len().min(b.data.len());
        for (o, v) in out.iter_mut().zip(b.data.drain(..n)) {
            *o = v;
        }
        Ok(n)
    }
}

/// One end of a [`pipe`].
pub struct End {
    rx: Arc<Chan>,
    tx: Arc<Chan>,
}

/// A reading handle on an [`End`].
pub struct EndReader {
    rx: Arc<Chan>,
}

/// Two connected ends.
#[must_use]
pub fn pipe() -> (End, End) {
    let a = Arc::new(Chan::default());
    let b = Arc::new(Chan::default());
    (
        End {
            rx: Arc::clone(&a),
            tx: Arc::clone(&b),
        },
        End { rx: b, tx: a },
    )
}

impl Read for End {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.rx.read(out)
    }
}

impl Read for EndReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.rx.read(out)
    }
}

impl Write for End {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut b = self
            .tx
            .buf
            .lock()
            .map_err(|_| io::Error::other("pipe poisoned"))?;
        if b.closed {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        b.data.extend(data);
        drop(b);
        self.tx.ready.notify_all();
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for End {
    fn drop(&mut self) {
        self.tx.close();
        self.rx.close();
    }
}

impl Duplex for End {
    fn reader(&self) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(EndReader {
            rx: Arc::clone(&self.rx),
        }))
    }

    fn shutdown(&self) -> io::Result<()> {
        self.tx.close();
        self.rx.close();
        Ok(())
    }
}
