//! Just enough of the OSC protocol to talk to VRChat on the same PC.

use std::io::ErrorKind;
use std::net::UdpSocket;

/// Where VRChat listens unless it was started with other ports.
pub const VRCHAT: &str = "127.0.0.1:9000";

pub enum Arg<'a> {
    Text(&'a str),
    Flag(bool),
}

pub fn encode(address: &str, args: &[Arg]) -> Vec<u8> {
    // Strings end in at least one zero and fill up to a multiple of four.
    fn put(out: &mut Vec<u8>, s: &str) {
        out.extend(s.bytes().filter(|b| *b != 0));
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let mut out = Vec::new();
    put(&mut out, address);
    let tags: String = args.iter().map(|a| match a {
        Arg::Text(_) => 's',
        Arg::Flag(true) => 'T',
        Arg::Flag(false) => 'F',
    }).collect();
    put(&mut out, &format!(",{tags}"));
    for a in args {
        if let Arg::Text(s) = a {
            put(&mut out, s);
        }
    }
    out
}

/// A one-way line to VRChat that notices when nobody is listening.
pub struct Link {
    socket: Option<UdpSocket>,
    /// Seconds since the last message whose fate is not known yet.
    waiting: Option<f32>,
    heard: Option<bool>,
}

impl Link {
    pub fn new(to: &str) -> Link {
        let open = || -> std::io::Result<UdpSocket> {
            let s = UdpSocket::bind("127.0.0.1:0")?;
            // Being connected is what makes "nobody there" come back as an error.
            s.connect(to)?;
            s.set_nonblocking(true)?;
            Ok(s)
        };
        Link { socket: open().ok(), waiting: None, heard: None }
    }

    pub fn send(&mut self, address: &str, args: &[Arg]) {
        let message = encode(address, args);
        let Some(s) = &self.socket else { return };
        if s.send(&message).is_err() {
            // The error is about the message before; this one was not sent.
            let _ = s.send(&message);
        }
        self.waiting = Some(0.0);
    }

    fn note(&mut self, e: ErrorKind) {
        if matches!(e, ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused) {
            self.heard = Some(false);
            self.waiting = None;
        }
    }

    /// Call once a frame.
    pub fn tick(&mut self, dt: f32) {
        let mut buffer = [0; 16];
        while let Some(s) = &self.socket {
            match s.recv(&mut buffer) {
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    self.note(e.kind());
                    break;
                }
            }
        }
        if let Some(t) = &mut self.waiting {
            *t += dt;
            if *t > 0.3 {
                self.waiting = None;
                self.heard = Some(true);
            }
        }
    }

    /// Whether something is listening. None until it is known.
    pub fn heard(&self) -> Option<bool> {
        if self.socket.is_none() { Some(false) } else { self.heard }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_as_the_osc_standard_says() {
        let m = encode("/chatbox/input", &[Arg::Text("héy"), Arg::Flag(true), Arg::Flag(false)]);
        assert_eq!(m, b"/chatbox/input\0\0,sTF\0\0\0\0h\xc3\xa9y\0\0\0\0");
        assert_eq!(encode("/abc", &[]), b"/abc\0\0\0\0,\0\0\0");
    }

    #[test]
    fn notices_whether_anyone_listens() {
        let listener = UdpSocket::bind("127.0.0.1:0").unwrap();
        let to = listener.local_addr().unwrap().to_string();
        let wait = |l: &mut Link| {
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                l.tick(0.01);
            }
        };
        let mut l = Link::new(&to);
        assert_eq!(l.heard(), None);
        l.send("/x", &[]);
        wait(&mut l);
        assert_eq!(l.heard(), Some(true));
        let mut b = [0; 64];
        assert_eq!(listener.recv(&mut b).unwrap(), 8);
        drop(listener);
        l.send("/x", &[]);
        wait(&mut l);
        assert_eq!(l.heard(), Some(false));
        assert_eq!(Link::new("nonsense").heard(), Some(false));
    }
}
