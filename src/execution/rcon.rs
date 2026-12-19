//! Source RCON: the remote console protocol Valve documented for Source dedicated servers, also
//! spoken by Minecraft Java servers and Factorio. A packet is a little-endian length, a request
//! id, a type, the text and two zero bytes.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

const AUTH: i32 = 3;
const AUTH_RESPONSE: i32 = 2;
const EXEC: i32 = 2;
const RESPONSE: i32 = 0;
/// The largest body a client may send.
pub const MAX_COMMAND: usize = 4000;

pub struct Rcon {
    stream: TcpStream,
    next: i32,
}

fn io(what: &str, e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => format!("{what}: the server did not answer in time"),
        std::io::ErrorKind::ConnectionRefused => format!("{what}: nothing is listening there (is the server running with RCON switched on?)"),
        _ => format!("{what}: {e}"),
    }
}

impl Rcon {
    /// Connects and signs in. The error says which of the two failed.
    pub fn connect(host: &str, port: u16, password: &str, timeout: Duration) -> Result<Self, String> {
        let addr = (host, port).to_socket_addrs().map_err(|e| format!("Could not look up {host}: {e}"))?.next().ok_or_else(|| format!("Could not look up {host}"))?;
        let stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| io(&format!("Could not connect to {host}:{port}"), e))?;
        stream.set_read_timeout(Some(timeout)).ok();
        stream.set_write_timeout(Some(timeout)).ok();
        stream.set_nodelay(true).ok();
        let mut rcon = Self { stream, next: 1 };
        let id = rcon.send(AUTH, password)?;
        // Source servers send an empty response before the sign-in result.
        loop {
            let (got, kind, _) = rcon.read()?;
            if kind == AUTH_RESPONSE {
                return if got == id { Ok(rcon) } else { Err("The server refused the RCON password".into()) };
            }
        }
    }

    fn send(&mut self, kind: i32, body: &str) -> Result<i32, String> {
        if body.len() > MAX_COMMAND {
            return Err(format!("The command is {} bytes; RCON carries at most {MAX_COMMAND}", body.len()));
        }
        let id = self.next;
        self.next = if self.next >= i32::MAX - 1 { 1 } else { self.next + 1 };
        let mut packet = Vec::with_capacity(body.len() + 14);
        packet.extend_from_slice(&(body.len() as i32 + 10).to_le_bytes());
        packet.extend_from_slice(&id.to_le_bytes());
        packet.extend_from_slice(&kind.to_le_bytes());
        packet.extend_from_slice(body.as_bytes());
        packet.extend_from_slice(&[0, 0]);
        self.stream.write_all(&packet).map_err(|e| io("Could not send to the server", e))?;
        Ok(id)
    }

    fn read(&mut self) -> Result<(i32, i32, String), String> {
        let mut head = [0u8; 4];
        self.stream.read_exact(&mut head).map_err(|e| io("No reply from the server", e))?;
        let size = i32::from_le_bytes(head);
        if !(10..=1 << 20).contains(&size) {
            return Err(format!("The server sent a malformed RCON packet (length {size})"));
        }
        let mut rest = vec![0u8; size as usize];
        self.stream.read_exact(&mut rest).map_err(|e| io("The server's reply was cut short", e))?;
        let id = i32::from_le_bytes(rest[0..4].try_into().unwrap());
        let kind = i32::from_le_bytes(rest[4..8].try_into().unwrap());
        let body = String::from_utf8_lossy(&rest[8..rest.len() - 2]).into_owned();
        Ok((id, kind, body))
    }

    /// Runs one console command and returns what the server printed for it.
    ///
    /// A long answer arrives in several packets with no end marker. With `marker`, an empty
    /// follow-up packet is sent as well, and every packet before its echo belongs to the command;
    /// that is for servers known to answer it (Minecraft, Source). Without it, one packet is read.
    pub fn command(&mut self, text: &str, marker: bool) -> Result<String, String> {
        let id = self.send(EXEC, text)?;
        if !marker {
            loop {
                let (got, _, body) = self.read()?;
                if got == id {
                    return Ok(body);
                }
            }
        }
        let end = self.send(RESPONSE, "")?;
        let mut out = String::new();
        let mut answered = false;
        loop {
            let (got, _, body) = match self.read() {
                Ok(p) => p,
                // A server that ignores the marker has still answered the command itself.
                Err(_) if answered => return Ok(out),
                Err(e) => return Err(e),
            };
            if got == end {
                return Ok(out);
            }
            if got == id {
                answered = true;
                out.push_str(&body);
            }
        }
    }
}
