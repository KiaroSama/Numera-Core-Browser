use std::io;

use core_contracts::MAX_FRAME_BYTES;
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

trait LocalStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> LocalStream for T {}

pub(crate) struct Transport(BufReader<Box<dyn LocalStream>>);

pub(crate) fn encode<T: Serialize>(message: &T) -> io::Result<Vec<u8>> {
    let mut data = serde_json::to_vec(message).map_err(io::Error::other)?;
    if data.len() >= MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Frame exceeds IPC limit.",
        ));
    }
    data.push(b'\n');
    Ok(data)
}

impl Transport {
    pub(crate) async fn open(endpoint: &str) -> io::Result<Self> {
        #[cfg(windows)]
        let stream = {
            use tokio::net::windows::named_pipe::ClientOptions;
            let name = endpoint
                .strip_prefix(r"\\.\pipe\")
                .filter(|name| !name.is_empty() && !name.contains(['\\', '/']));
            if name.is_none() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Expected a local named pipe.",
                ));
            }
            ClientOptions::new().open(endpoint)?
        };
        #[cfg(target_os = "linux")]
        let stream = {
            if !std::path::Path::new(endpoint).is_absolute() || endpoint.starts_with("//") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Expected an absolute Unix socket path.",
                ));
            }
            tokio::net::UnixStream::connect(endpoint).await?
        };
        #[cfg(any(windows, target_os = "linux"))]
        {
            Ok(Self(BufReader::new(Box::new(stream))))
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Local IPC is unavailable on this platform.",
        ))
    }

    pub(crate) async fn exchange(&mut self, data: &[u8]) -> io::Result<Vec<u8>> {
        self.0.get_mut().write_all(data).await?;
        self.0.get_mut().flush().await?;
        let mut frame = Vec::new();
        loop {
            let available = self.0.fill_buf().await?;
            if available.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Peer closed the IPC stream.",
                ));
            }
            let newline = available.iter().position(|byte| *byte == b'\n');
            let count = newline.map_or(available.len(), |index| index + 1);
            if frame.len() + count > MAX_FRAME_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Frame exceeds IPC limit.",
                ));
            }
            frame.extend_from_slice(&available[..count]);
            self.0.consume(count);
            if newline.is_some() {
                return Ok(frame);
            }
        }
    }
}
