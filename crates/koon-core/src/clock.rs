//! The wall clock as events: [`stream`] yields the time when the minute (or
//! second) shown changes and at no other moment, so a clock costs one redraw
//! a minute.
//!
//! A `timerfd` on the real-time clock does the waiting. Unlike a sleep it
//! also wakes when the clock is set or the computer resumes from suspend.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use futures::{SinkExt, Stream};
use tokio::io::unix::AsyncFd;

/// How often a clock changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Precision {
    Second,
    Minute,
}

impl Precision {
    /// What a `strftime` format needs: seconds only if it shows them.
    pub fn of(format: &str) -> Self {
        let mut rest = format;
        while let Some(at) = rest.find('%') {
            let spec = rest[at + 1..].trim_start_matches(['-', '_', '0', '.', ':', '#']);
            let spec = spec.trim_start_matches(|c: char| c.is_ascii_digit());
            let mut chars = spec.chars();
            if matches!(
                chars.next(),
                Some('S' | 'T' | 'X' | 'c' | 's' | 'r' | 'f' | '+')
            ) {
                return Precision::Second;
            }
            rest = chars.as_str();
        }
        Precision::Minute
    }

    /// The first change after `now` (both in Unix seconds).
    fn next(self, now: i64) -> i64 {
        match self {
            Precision::Second => now + 1,
            Precision::Minute => (now.div_euclid(60) + 1) * 60,
        }
    }
}

struct Timer {
    fd: AsyncFd<OwnedFd>,
}

impl Timer {
    fn new() -> io::Result<Self> {
        // SAFETY: plain flags; the result is checked before use.
        let raw = unsafe {
            libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_NONBLOCK | libc::TFD_CLOEXEC)
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a valid descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: `fd` owns an open descriptor and keeps it, unchanged, for
        // as long as the `AsyncFd` that takes it.
        let fd = unsafe { AsyncFd::register(fd) }.map_err(io::Error::from)?;
        Ok(Self { fd })
    }

    /// Wait until `at` (Unix seconds) or until the clock jumps.
    async fn wait(&self, at: i64) -> io::Result<()> {
        let spec = libc::itimerspec {
            it_interval: libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: libc::timespec {
                tv_sec: at as libc::time_t,
                tv_nsec: 0,
            },
        };
        // SAFETY: the descriptor is a timerfd and `spec` outlives the call.
        let armed = unsafe {
            libc::timerfd_settime(
                self.fd.get_ref().as_raw_fd(),
                libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET,
                &spec,
                std::ptr::null_mut(),
            )
        };
        // ECANCELED: the clock jumped before this call; the timer is armed.
        if armed < 0 && io::Error::last_os_error().raw_os_error() != Some(libc::ECANCELED) {
            return Err(io::Error::last_os_error());
        }
        loop {
            let mut guard = self.fd.readable().await?;
            let read = guard.try_io(|fd| {
                let mut expirations = [0u8; 8];
                // SAFETY: the buffer outlives the call and its length is
                // passed along.
                let n = unsafe {
                    libc::read(
                        fd.get_ref().as_raw_fd(),
                        expirations.as_mut_ptr().cast(),
                        expirations.len(),
                    )
                };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
            match read {
                Ok(Err(err)) if err.raw_os_error() != Some(libc::ECANCELED) => return Err(err),
                Ok(_) => return Ok(()),
                // Not readable after all.
                Err(_) => {}
            }
        }
    }
}

/// The time now and whenever it changes at `precision`.
pub fn stream(precision: Precision) -> impl Stream<Item = DateTime<Local>> {
    iced::stream::channel(1, async move |mut output| {
        let timer = Timer::new()
            .inspect_err(|err| log::warn!("clock: no timerfd ({err}); sleeping instead"))
            .ok();
        loop {
            if output.send(Local::now()).await.is_err() {
                return;
            }
            let now = Utc::now();
            let next = precision.next(now.timestamp());
            let waited = match &timer {
                Some(timer) => timer.wait(next).await,
                None => Err(io::ErrorKind::Unsupported.into()),
            };
            if waited.is_err() {
                let ms = next * 1000 - now.timestamp_millis();
                tokio::time::sleep(Duration::from_millis(ms.max(1) as u64)).await;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[test]
    fn only_formats_with_seconds_tick_every_second() {
        for format in ["%H:%M", "%I:%M %p", "%a %e %b", "100%% %H", "%R", ""] {
            assert_eq!(Precision::of(format), Precision::Minute, "{format}");
        }
        for format in ["%H:%M:%S", "%T", "%-S", "%X", "%I:%M:%S %p", "%c", "%.3f"] {
            assert_eq!(Precision::of(format), Precision::Second, "{format}");
        }
    }

    #[test]
    fn next_change_is_the_next_boundary() {
        assert_eq!(Precision::Second.next(59), 60);
        assert_eq!(Precision::Minute.next(59), 60);
        assert_eq!(Precision::Minute.next(60), 120);
    }

    #[tokio::test]
    async fn seconds_arrive_on_the_second() {
        let mut ticks = Box::pin(stream(Precision::Second));
        ticks.next().await.unwrap();
        let first = ticks.next().await.unwrap();
        let second = ticks.next().await.unwrap();
        assert_eq!(second.timestamp() - first.timestamp(), 1);
        assert!(second.timestamp_subsec_millis() < 500);
    }
}
