//! Bounded newline-delimited JSON for an authenticated IPv4 loopback worker.

use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use core_domain::{LaunchId, SessionId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

const MAX_LINE: usize = 64 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerCommand {
    Ping { nonce: String },
    Status { nonce: String },
    Stop { nonce: String, grace_ms: u32 },
}

impl std::fmt::Debug for WorkerCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Ping { .. } => "WorkerCommand::Ping",
            Self::Status { .. } => "WorkerCommand::Status",
            Self::Stop { .. } => "WorkerCommand::Stop",
        })
    }
}

impl WorkerCommand {
    pub fn nonce(&self) -> &str {
        match self {
            Self::Ping { nonce } | Self::Status { nonce } | Self::Stop { nonce, .. } => nonce,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerReply {
    Ok {
        pid: u32,
        session_id: SessionId,
        launch_id: LaunchId,
        nonce: String,
        child_alive: bool,
    },
    Error {
        message: String,
    },
}

impl std::fmt::Debug for WorkerReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Ok { .. } => "WorkerReply::Ok",
            Self::Error { .. } => "WorkerReply::Error",
        })
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerReady {
    pub pid: u32,
    pub endpoint: String,
    pub nonce: String,
    pub session_id: SessionId,
    pub launch_id: LaunchId,
}

impl std::fmt::Debug for WorkerReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerReady")
            .field("pid", &self.pid)
            .field("endpoint", &self.endpoint)
            .field("session_id", &self.session_id)
            .field("launch_id", &self.launch_id)
            .finish_non_exhaustive()
    }
}

pub fn valid_nonce(nonce: &str) -> bool {
    nonce.len() == 64
        && nonce
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Compare every byte of a canonical-length nonce without stopping at the first mismatch.
pub fn nonce_matches(expected: &str, actual: &str) -> bool {
    if expected.len() != 64 || actual.len() != 64 {
        return false;
    }
    let mut difference = 0;
    for (expected, actual) in expected.bytes().zip(actual.bytes()) {
        difference |= std::hint::black_box(expected ^ actual);
    }
    difference == 0
}

fn worker_address(endpoint: &str) -> Result<SocketAddr, String> {
    match endpoint.parse::<SocketAddr>() {
        Ok(SocketAddr::V4(address))
            if *address.ip() == Ipv4Addr::LOCALHOST && address.port() != 0 =>
        {
            Ok(SocketAddr::V4(address))
        }
        _ => Err("Worker endpoint must be 127.0.0.1 with a nonzero port.".into()),
    }
}

pub fn send_worker_command(
    endpoint: &str,
    cmd: &WorkerCommand,
    timeout: Duration,
) -> Result<WorkerReply, String> {
    if !valid_nonce(cmd.nonce()) {
        return Err("Invalid worker nonce.".into());
    }
    let address = worker_address(endpoint)?;
    let deadline = deadline(timeout)?;
    let mut stream = TcpStream::connect_timeout(&address, remaining(deadline)?)
        .map_err(|error| format!("Could not connect to worker: {error}"))?;
    write_frame(&mut stream, cmd, deadline)?;
    let reply = read_frame(&mut stream, deadline)?;
    if let WorkerReply::Ok { nonce, .. } = &reply
        && !nonce_matches(cmd.nonce(), nonce)
    {
        return Err("Worker reply did not authenticate.".into());
    }
    Ok(reply)
}

pub fn read_command(stream: &mut TcpStream, timeout: Duration) -> Result<WorkerCommand, String> {
    read_frame(stream, deadline(timeout)?)
}

pub fn write_reply(
    stream: &mut TcpStream,
    reply: &WorkerReply,
    timeout: Duration,
) -> Result<(), String> {
    write_line(stream, reply, timeout)
}

fn write_line(
    stream: &mut TcpStream,
    value: &impl Serialize,
    timeout: Duration,
) -> Result<(), String> {
    write_frame(stream, value, deadline(timeout)?)
}

fn deadline(timeout: Duration) -> Result<Instant, String> {
    Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| "Worker timeout exceeds supported range.".into())
}

fn remaining(deadline: Instant) -> Result<Duration, String> {
    let duration = deadline.saturating_duration_since(Instant::now());
    if duration.is_zero() {
        Err("Worker command timed out.".into())
    } else {
        Ok(duration)
    }
}

fn read_frame<T: DeserializeOwned>(stream: &mut TcpStream, deadline: Instant) -> Result<T, String> {
    let mut frame = Vec::new();
    let mut buffer = [0; 4096];
    while frame.len() < MAX_LINE {
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(io_error)?;
        let limit = buffer.len().min(MAX_LINE - frame.len());
        let read = match stream.read(&mut buffer[..limit]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result.map_err(io_error)?,
        };
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
        if let Some(end) = chunk.iter().position(|&byte| byte == b'\n') {
            if end + 1 != chunk.len() {
                return Err("Expected a single worker message per connection.".into());
            }
            frame.extend_from_slice(&chunk[..end]);
            return serde_json::from_slice(&frame)
                .map_err(|_| "Invalid worker JSON message.".into());
        }
        frame.extend_from_slice(chunk);
    }
    Err("Worker message is incomplete or exceeds 64 KiB.".into())
}

fn write_frame(
    stream: &mut TcpStream,
    value: &impl Serialize,
    deadline: Instant,
) -> Result<(), String> {
    let mut frame =
        serde_json::to_vec(value).map_err(|_| "Could not encode worker JSON message.")?;
    if frame.len() >= MAX_LINE {
        return Err("Worker message exceeds 64 KiB.".into());
    }
    frame.push(b'\n');
    let mut pending = frame.as_slice();
    while !pending.is_empty() {
        stream
            .set_write_timeout(Some(remaining(deadline)?))
            .map_err(io_error)?;
        match stream.write(pending) {
            Ok(0) => return Err("Worker connection closed while writing.".into()),
            Ok(written) => pending = &pending[written..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(io_error(error)),
        }
    }
    Ok(())
}

fn io_error(error: io::Error) -> String {
    format!("Worker socket error: {error}")
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn requires_ipv4_loopback_with_a_port() {
        assert!(worker_address("127.0.0.1:1234").is_ok());
        for wrong in [
            "127.0.0.1:0",
            "127.0.0.2:1234",
            "0.0.0.0:1234",
            "localhost:1234",
            "[::1]:1234",
        ] {
            assert!(worker_address(wrong).is_err());
        }
    }

    #[test]
    fn authenticates_exact_canonical_nonce() {
        let expected = "a".repeat(64);
        assert!(nonce_matches(&expected, &expected));
        for wrong in [
            "a".repeat(63),
            "a".repeat(65),
            format!("{}b", "a".repeat(63)),
            "A".repeat(64),
        ] {
            assert!(!nonce_matches(&expected, &wrong));
        }
    }

    #[test]
    fn command_requires_one_bounded_complete_json_line() -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let mut client = TcpStream::connect(listener.local_addr()?)?;
        let (mut server, _) = listener.accept()?;
        write_line(
            &mut client,
            &WorkerCommand::Ping {
                nonce: "a".repeat(64),
            },
            Duration::from_secs(1),
        )?;
        assert!(matches!(
            read_command(&mut server, Duration::from_secs(1))?,
            WorkerCommand::Ping { .. }
        ));
        client.write_all(&vec![b' '; MAX_LINE])?;
        assert!(read_command(&mut server, Duration::from_secs(1)).is_err());
        Ok(())
    }
}
