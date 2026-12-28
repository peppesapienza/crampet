//! What a command and the service say to each other: JSON, one message a line, on one loopback
//! connection. A command says `Hello`, then asks and waits for the answer, one request at a time.

use std::io::{self, ErrorKind};
use std::net::Ipv4Addr;
use std::path::PathBuf;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_primitives::{CrampetError, Platform};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

use super::BackgroundStatus;

#[derive(Serialize, Deserialize)]
pub(super) struct Hello {
    pub(super) token: String,
    pub(super) wants: Wants,
}

/// What a connection is for.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Wants {
    Status,
    Stop,
    /// The device, until the connection closes.
    Lease {
        identity: String,
        platform: Platform,
        device: DeviceId,
        locale: DeviceLocale,
    },
}

/// The answers to `Hello`: `Welcome` at once, then the one to what it wants.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Greeting {
    Welcome {
        /// `Address::proof`.
        proof: String,
    },
    Status(BackgroundStatus),
    Leased,
    /// It couldn't claim the device.
    Refused,
    /// It's ending, or is now, as another `crampet` started it: at once, unless commands use it.
    Leaving {
        is_in_use: bool,
    },
}

/// What a lease can ask. No `Debug`: it holds secrets.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Request {
    /// A driver of `products`: the kept one if it fits, else a new one.
    Start {
        products: PathBuf,
        log: PathBuf,
        /// `SecretRedaction::exposed`'s.
        secrets: Vec<(String, String)>,
    },
    HasExited,
    Answers,
    Stop,
    /// The command is done with the device. The driver is kept if it `served` a session to its
    /// end, or no session at all.
    Release {
        served: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reply {
    Started { port: u16, token: String },
    Exited(bool),
    Answers(bool),
    Done,
    Failed(CrampetError),
}

/// One end of a connection.
pub(super) struct Channel {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
    line: Vec<u8>,
}

impl Channel {
    /// Far more than an environment's secrets: what's longer isn't a command's.
    const LONGEST_LINE: usize = 1 << 20;

    pub(super) fn new(stream: TcpStream) -> Self {
        let _ = stream.set_nodelay(true);
        let (reader, writer) = stream.into_split();
        Self {
            reader: BufReader::new(reader),
            writer,
            line: Vec::new(),
        }
    }

    pub(super) async fn connect(port: u16) -> io::Result<Self> {
        Ok(Self::new(
            TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?,
        ))
    }

    pub(super) async fn send(&mut self, message: &impl Serialize) -> io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        self.writer.write_all(&line).await
    }

    /// The next message; `None` once the other end has closed. Dropped before it returns, it loses
    /// nothing.
    pub(super) async fn receive<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        let left = Self::LONGEST_LINE.saturating_sub(self.line.len());
        (&mut self.reader)
            .take(left as u64)
            .read_until(b'\n', &mut self.line)
            .await?;
        if self.line.last() != Some(&b'\n') {
            return if self.line.len() < Self::LONGEST_LINE {
                Ok(None)
            } else {
                Err(ErrorKind::InvalidData.into())
            };
        }
        let message = serde_json::from_slice(&self.line);
        self.line.clear();
        // Without serde's message, which can quote what it read.
        message.map(Some).map_err(|_| ErrorKind::InvalidData.into())
    }
}
