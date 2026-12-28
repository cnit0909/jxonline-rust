//! Small networking hardening helpers shared by all JX services.

use std::io::{self, BufRead, Read, Write};
use std::sync::mpsc::{channel, Receiver, Sender};

/// Read one line (including trailing `\n`) without ever buffering more than
/// `max` bytes. Returns `Err(InvalidData)` if the line is too long.
pub fn read_line_capped<R: BufRead>(reader: &mut R, max: usize) -> io::Result<Option<String>> {
    let mut out: Vec<u8> = Vec::new();
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            if out.is_empty() {
                return Ok(None);
            }
            return Ok(Some(String::from_utf8_lossy(&out).into_owned()));
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            if out.len() + pos + 1 > max {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
            }
            out.extend_from_slice(&buf[..=pos]);
            reader.consume(pos + 1);
            return Ok(Some(String::from_utf8_lossy(&out).into_owned()));
        }
        let len = buf.len();
        if out.len() + len > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
        }
        out.extend_from_slice(buf);
        reader.consume(len);
    }
}

/// Constant-time byte comparison for shared secrets/tokens.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// One end of a connection inside the program. It carries the same lines as a TCP connection.
pub struct Wire {
    pub reader: WireReader,
    pub writer: WireWriter,
}

/// Reads what the other end wrote. When that writer is gone, the connection has ended.
pub struct WireReader {
    chunks: Receiver<Vec<u8>>,
    chunk: io::Cursor<Vec<u8>>,
}

pub struct WireWriter(Sender<Vec<u8>>);

/// The two ends of a new connection.
pub fn wire() -> (Wire, Wire) {
    let (to_right, from_left) = channel();
    let (to_left, from_right) = channel();
    let end = |tx, chunks| Wire { reader: WireReader { chunks, chunk: Default::default() }, writer: WireWriter(tx) };
    (end(to_right, from_right), end(to_left, from_left))
}

impl Read for WireReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.chunk.position() as usize >= self.chunk.get_ref().len() {
            match self.chunks.recv() {
                Ok(chunk) => self.chunk = io::Cursor::new(chunk),
                Err(_) => return Ok(0),
            }
        }
        self.chunk.read(buf)
    }
}

impl Write for WireWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.send(buf.to_vec()).map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn a_wire_carries_lines_both_ways_and_ends_with_its_writer() {
        let (mut left, right) = wire();
        let mut reader = BufReader::new(right.reader);
        write!(left.writer, "move 1 2\nst").unwrap();
        writeln!(left.writer, "op").unwrap();
        assert_eq!(read_line_capped(&mut reader, 100).unwrap().as_deref(), Some("move 1 2\n"));
        assert_eq!(read_line_capped(&mut reader, 100).unwrap().as_deref(), Some("stop\n"));

        let mut writer = right.writer;
        writeln!(writer, "ok").unwrap();
        drop(writer);
        let mut answers = BufReader::new(left.reader);
        assert_eq!(read_line_capped(&mut answers, 100).unwrap().as_deref(), Some("ok\n"));
        assert_eq!(read_line_capped(&mut answers, 100).unwrap(), None);

        drop(reader);
        assert!(writeln!(left.writer, "late").is_err());
    }
}
