//! Is an editor server running on this port?
//!
//! Windows takes about two seconds to refuse a connection to a closed loopback
//! port, so asking on every tool call made each edit wait out a connect
//! timeout. One background thread asks instead, about once a second, and the
//! call path only reads the latest answer.

use crate::http::local_request;
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// How often the answer is refreshed.
const EVERY: Duration = Duration::from_secs(1);
/// A listening port accepts within a millisecond or so; a closed one is given up on here.
const CONNECT: Duration = Duration::from_millis(400);
/// The most the first call waits for the probe's thread to get the processor:
/// normally microseconds, longer on a machine that is busy rendering.
const START_WAIT: Duration = Duration::from_millis(500);
/// The most the first call waits, once the probe is connecting, for something to accept.
const FIRST_WAIT: Duration = Duration::from_millis(40);
/// How long the first call waits for a server that accepted but has not answered.
const HEALTH_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Seen {
    /// The probe's thread has not run yet.
    Starting,
    /// The first probe has not finished connecting.
    Unknown,
    /// Something accepted the connection; its health answer is on the way.
    Listening,
    Up,
    Down,
}

struct Shared {
    seen: Mutex<(Seen, bool)>, // (state, stop)
    cv: Condvar,
}

impl Shared {
    fn step(&self, from: Seen, to: Seen) {
        let mut g = self.seen.lock().unwrap();
        if g.0 == from {
            g.0 = to;
            self.cv.notify_all();
        }
    }
}

/// The latest known state of the editor server.
pub struct Discovery {
    shared: Arc<Shared>,
}

impl Discovery {
    /// Start probing `port` in the background.
    pub fn start(port: u16) -> Self {
        let shared = Arc::new(Shared {
            seen: Mutex::new((Seen::Starting, false)),
            cv: Condvar::new(),
        });
        let s = shared.clone();
        std::thread::spawn(move || loop {
            s.step(Seen::Starting, Seen::Unknown);
            let up = probe(port, &s);
            let mut g = s.seen.lock().unwrap();
            g.0 = if up { Seen::Up } else { Seen::Down };
            s.cv.notify_all();
            let (g, _) = s.cv.wait_timeout_while(g, EVERY, |g| !g.1).unwrap();
            if g.1 {
                return;
            }
        });
        Discovery { shared }
    }

    /// Whether calls should go to the editor server. Only the first call can
    /// wait: briefly when nothing is listening, a little longer once something
    /// has accepted the connection, so a server that was already running is
    /// never missed.
    pub fn is_up(&self) -> bool {
        let mut g = self.shared.seen.lock().unwrap();
        for (state, limit) in [
            (Seen::Starting, START_WAIT),
            (Seen::Unknown, FIRST_WAIT),
            (Seen::Listening, HEALTH_WAIT),
        ] {
            g = self
                .shared
                .cv
                .wait_timeout_while(g, limit, |g| g.0 == state)
                .unwrap()
                .0;
        }
        g.0 == Seen::Up
    }

    /// A call found nobody listening: stop sending there until a probe succeeds.
    pub fn mark_down(&self) {
        let mut g = self.shared.seen.lock().unwrap();
        if g.0 == Seen::Up {
            g.0 = Seen::Down;
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        if let Ok(mut g) = self.shared.seen.lock() {
            g.1 = true;
        }
        self.shared.cv.notify_all();
    }
}

fn probe(port: u16, s: &Shared) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    if TcpStream::connect_timeout(&addr, CONNECT).is_err() {
        return false;
    }
    s.step(Seen::Unknown, Seen::Listening);
    matches!(
        local_request(port, "GET", "/api/health", None, HEALTH_WAIT),
        Ok((200, _))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn closed_port() -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    }

    #[test]
    fn a_closed_port_costs_the_first_call_little_and_later_calls_nothing() {
        let d = Discovery::start(closed_port());
        let t = Instant::now();
        assert!(!d.is_up());
        // 40 ms budget plus scheduling slack on a busy machine.
        assert!(
            t.elapsed() < Duration::from_millis(250),
            "{:?}",
            t.elapsed()
        );
        while d.shared.seen.lock().unwrap().0 != Seen::Down {
            std::thread::sleep(Duration::from_millis(20));
        }
        let t = Instant::now();
        for _ in 0..100 {
            assert!(!d.is_up());
        }
        assert!(
            t.elapsed() < Duration::from_millis(100),
            "{:?}",
            t.elapsed()
        );
    }
}
