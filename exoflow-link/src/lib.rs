//! Authenticated loopback transport. Both binaries share only wire framing.
//! No cleartext fallback, remote host selection, or persisted application data.
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};

pub const ADDR: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 3210);
pub const MAX_STATE: usize = 2 * 1024 * 1024;
pub const MAX_REQUEST: usize = 128 * 1024;
const PART: usize = 48 * 1024;

#[derive(Clone)]
pub struct Secret([u8; 32]);
impl Secret {
    pub fn generate() -> io::Result<Self> {
        let mut key = [0; 32];
        getrandom::fill(&mut key)
            .map_err(|_| io::Error::other("Could not initialize the local runtime key"))?;
        Ok(Self(key))
    }
    pub fn hex(&self) -> String {
        hex::encode(self.0)
    }
    pub fn parse(line: &str) -> io::Result<Self> {
        let mut bytes = [0; 32];
        hex::decode_to_slice(line.trim(), &mut bytes)
            .map_err(|_| io::Error::other("Invalid runtime key"))?;
        Ok(Self(bytes))
    }
    // Stored outside the workspace, never under shared Android storage.
    pub fn local(dir: &Path) -> io::Result<Self> {
        if !dir.is_absolute() {
            return Err(io::Error::other("Use a private absolute profile path"));
        }
        let mut opts = fs::DirBuilder::new();
        opts.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            opts.mode(0o700);
        }
        opts.create(dir)?;
        if !dir.symlink_metadata()?.is_dir() {
            return Err(io::Error::other("Invalid runtime directory"));
        }
        let path = dir.join("runtime.key");
        if !path.try_exists()? {
            let key = Self::generate()?;
            let mut options = File::options();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(mut file) => {
                    file.write_all(&key.0)?;
                    file.sync_all()?;
                    return Ok(key);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() != 32 {
            return Err(io::Error::other("Invalid local key file"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.mode() & 0o077 != 0 {
                return Err(io::Error::other("Protect runtime.key with mode 0600"));
            }
        }
        let mut key = [0; 32];
        File::open(path)?.read_exact(&mut key)?;
        Ok(Self(key))
    }
}
pub struct Channel {
    stream: TcpStream,
    noise: snow::TransportState,
    packet: Vec<u8>,
    plain: Vec<u8>,
}
fn invalid(_: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Runtime authentication or protocol failed",
    )
}
fn read_frame<'a>(s: &mut TcpStream, buf: &'a mut [u8]) -> io::Result<&'a [u8]> {
    let mut size = [0; 2];
    s.read_exact(&mut size)?;
    let dest = buf
        .get_mut(..u16::from_be_bytes(size) as usize)
        .ok_or_else(|| invalid("length"))?;
    s.read_exact(dest)?;
    Ok(dest)
}
fn write_frame(s: &mut TcpStream, buf: &[u8]) -> io::Result<()> {
    s.write_all(&u16::try_from(buf.len()).map_err(invalid)?.to_be_bytes())?;
    s.write_all(buf)
}
impl Channel {
    pub fn connect(secret: &Secret) -> io::Result<Self> {
        let socket = TcpStream::connect_timeout(&ADDR, Duration::from_millis(750))?;
        Self::open(socket, secret, true)
    }
    pub fn accept(socket: TcpStream, secret: &Secret) -> io::Result<Self> {
        Self::open(socket, secret, false)
    }
    fn open(mut stream: TcpStream, secret: &Secret, initiator: bool) -> io::Result<Self> {
        if !stream.peer_addr()?.ip().is_loopback() || !stream.local_addr()?.ip().is_loopback() {
            return Err(invalid("loopback"));
        }
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(Duration::from_secs(4)))?;
        stream.set_read_timeout(Some(Duration::from_secs(4)))?;
        let builder = snow::Builder::new(
            "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s"
                .parse()
                .map_err(invalid)?,
        )
        .psk(0, &secret.0)
        .map_err(invalid)?
        .prologue(b"ExoFlow runtime v1")
        .map_err(invalid)?;
        let mut handshake = if initiator {
            builder.build_initiator()
        } else {
            builder.build_responder()
        }
        .map_err(invalid)?;
        let mut frame = [0; 256];
        for sending in [initiator, !initiator] {
            if sending {
                let n = handshake.write_message(&[], &mut frame).map_err(invalid)?;
                write_frame(&mut stream, &frame[..n])?;
            } else {
                handshake
                    .read_message(read_frame(&mut stream, &mut frame)?, &mut [])
                    .map_err(invalid)?;
            }
        }
        stream.set_read_timeout(Some(Duration::from_secs(12)))?;
        Ok(Self {
            stream,
            noise: handshake.into_transport_mode().map_err(invalid)?,
            packet: vec![0; PART + 17],
            plain: vec![0; PART + 1],
        })
    }
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() || bytes.len() > MAX_STATE {
            return Err(invalid("length"));
        }
        let chunks = bytes.chunks(PART);
        let count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            self.plain[0] = u8::from(index + 1 == count);
            self.plain[1..=chunk.len()].copy_from_slice(chunk);
            let n = self
                .noise
                .write_message(&self.plain[..=chunk.len()], &mut self.packet)
                .map_err(invalid)?;
            write_frame(&mut self.stream, &self.packet[..n])?;
        }
        Ok(())
    }
    pub fn receive(&mut self, limit: usize) -> io::Result<Value> {
        let mut bytes = Vec::new();
        loop {
            let frame = read_frame(&mut self.stream, &mut self.packet)?;
            let n = self
                .noise
                .read_message(frame, &mut self.plain)
                .map_err(invalid)?;
            if n <= 1
                || bytes.len() + n - 1 > limit
                || (self.plain[0] == 0 && n != PART + 1)
                || self.plain[0] > 1
            {
                return Err(invalid("length"));
            }
            bytes.extend_from_slice(&self.plain[1..n]);
            if self.plain[0] == 1 {
                return serde_json::from_slice(&bytes).map_err(invalid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};
    #[test]
    fn local_only_authenticated_and_bounded() {
        for (match_key, limit) in [(true, MAX_STATE), (false, MAX_STATE), (true, 3)] {
            let addr = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = addr.local_addr().unwrap();
            let a = Secret::generate().unwrap();
            let b = if match_key {
                a.clone()
            } else {
                Secret::generate().unwrap()
            };
            let peer = thread::spawn(move || {
                let (sock, _) = addr.accept().unwrap();
                Channel::accept(sock, &a)?.receive(limit)
            });
            let data = serde_json::json!({"file":"🦊".repeat(27000)});
            let mut client = Channel::open(TcpStream::connect(port).unwrap(), &b, true);
            if let Ok(c) = &mut client {
                let _ = c.send(&serde_json::to_vec(&data).unwrap());
            }
            let got = peer.join().unwrap();
            if match_key && limit == MAX_STATE {
                assert_eq!(got.unwrap(), data)
            } else {
                assert!(got.is_err())
            }
        }
    }
}
