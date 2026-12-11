//! A loopback port that refuses connections and that no other socket in this
//! process can be given while the guard lives.
//!
//! Why: the old `closed_port()` helpers bound `127.0.0.1:0`, read the port
//! and dropped the listener, so the port was free again before yoyo
//! connected. Sibling tests in the same binary run in parallel and each
//! stub binds `127.0.0.1:0`, so the kernel could hand the freed port to a
//! live SSE stub, which answered `end_turn`, and the "failed" run
//! succeeded. That is how `output_failed_run`'s
//! `a_failed_run_leaves_an_existing_output_file_untouched` got exit 0 and
//! `replaced out.txt` in CI run 48650943239 (2026-12-10).
//!
//! How: bind a listener, connect a client to it, and hand out the
//! **client's** local port. While the connected client socket lives, the
//! kernel will not give that port to another `bind(0)`, and nothing listens
//! on it, so a connect to it is refused at once. Not bind-without-listen:
//! a bound socket that never listens makes a connect time out on macOS
//! instead of being refused. Same fix as DataDog/saluki PR #3011.
//!
//! Included with `#[path = "support/held_port.rs"] mod held_port;`, not via
//! `tests/common/mod.rs`, which other binaries include (an item they don't
//! use would fail clippy's dead-code lint there).

use std::net::{TcpListener, TcpStream};

/// Keep this bound to a named variable (not `_`) until the child that
/// connects to `port` has exited; dropping it frees the port.
pub struct HeldPort {
    pub port: u16,
    _listener: TcpListener,
    _client: TcpStream,
}

/// A port where a connect is refused, held for as long as the guard lives.
pub fn held_refused_port() -> HeldPort {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind held-port listener");
    let client =
        TcpStream::connect(listener.local_addr().expect("listener addr")).expect("connect");
    let port = client.local_addr().expect("client addr").port();
    HeldPort {
        port,
        _listener: listener,
        _client: client,
    }
}
