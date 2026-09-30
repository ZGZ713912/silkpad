//! JSON Lines recording format.
//!
//! Line 1 is a [`Header`]; every following line is one [`Frame`].
//! The format is intentionally plain so recordings can be inspected,
//! diffed and trimmed with ordinary text tools.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};

use crate::{Frame, Geometry};

pub const FORMAT: &str = "silkpad-recording";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    /// Human-readable model name from the device profile, if known.
    #[serde(default)]
    pub model: Option<String>,
    pub max_slots: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub format: String,
    pub version: u32,
    pub device: DeviceInfo,
    pub geometry: Geometry,
    /// Free-form note supplied by whoever recorded it ("slow 2fg scroll").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Header {
    pub fn new(device: DeviceInfo, geometry: Geometry, note: Option<String>) -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            device,
            geometry,
            note,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Json {
        line: usize,
        source: serde_json::Error,
    },
    Empty,
    BadHeader(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "io error: {e}"),
            Error::Json { line, source } => write!(f, "line {line}: {source}"),
            Error::Empty => write!(f, "recording is empty"),
            Error::BadHeader(m) => write!(f, "bad header: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub struct Writer<W: Write> {
    out: W,
}

impl<W: Write> Writer<W> {
    pub fn new(mut out: W, header: &Header) -> Result<Self, Error> {
        write_line(&mut out, header)?;
        Ok(Self { out })
    }

    pub fn frame(&mut self, frame: &Frame) -> Result<(), Error> {
        write_line(&mut self.out, frame)
    }

    pub fn flush(&mut self) -> Result<(), Error> {
        Ok(self.out.flush()?)
    }
}

fn write_line<W: Write, T: Serialize>(out: &mut W, v: &T) -> Result<(), Error> {
    serde_json::to_writer(&mut *out, v).map_err(|e| Error::Json { line: 0, source: e })?;
    out.write_all(b"\n")?;
    Ok(())
}

/// Streaming reader. Blank lines are skipped.
pub struct Reader<R: BufRead> {
    lines: std::io::Lines<R>,
    line_no: usize,
    pub header: Header,
}

impl<R: BufRead> Reader<R> {
    pub fn new(input: R) -> Result<Self, Error> {
        let mut lines = input.lines();
        let mut line_no = 0;
        let first = loop {
            line_no += 1;
            match lines.next() {
                None => return Err(Error::Empty),
                Some(l) => {
                    let l = l?;
                    if !l.trim().is_empty() {
                        break l;
                    }
                }
            }
        };
        let header: Header = serde_json::from_str(&first).map_err(|e| Error::Json {
            line: line_no,
            source: e,
        })?;
        if header.format != FORMAT {
            return Err(Error::BadHeader(format!("format is {:?}", header.format)));
        }
        if header.version > VERSION {
            return Err(Error::BadHeader(format!(
                "version {} is newer than supported {VERSION}",
                header.version
            )));
        }
        Ok(Self {
            lines,
            line_no,
            header,
        })
    }
}

impl<R: BufRead> Iterator for Reader<R> {
    type Item = Result<Frame, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.line_no += 1;
            let line = match self.lines.next()? {
                Ok(l) => l,
                Err(e) => return Some(Err(e.into())),
            };
            if line.trim().is_empty() {
                continue;
            }
            return Some(serde_json::from_str(&line).map_err(|e| Error::Json {
                line: self.line_no,
                source: e,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AxisRange, Contact};

    fn header() -> Header {
        Header::new(
            DeviceInfo {
                name: "Magic Trackpad".into(),
                bus: 5,
                vendor: 0x05ac,
                product: 0x030e,
                model: Some("Magic Trackpad 1".into()),
                max_slots: 16,
            },
            Geometry {
                x: AxisRange {
                    min: -2909,
                    max: 3167,
                    resolution: 46,
                },
                y: AxisRange {
                    min: -2456,
                    max: 2565,
                    resolution: 45,
                },
                flip_y: false,
                size_hint_mm: (130.0, 110.0),
            },
            Some("unit test".into()),
        )
    }

    #[test]
    fn roundtrip() {
        let frames = vec![
            Frame::default(),
            Frame {
                t_us: 11_000,
                contacts: vec![Contact {
                    id: 7,
                    slot: 0,
                    x: 12.5,
                    y: 40.25,
                    major: 300,
                    minor: 250,
                    orientation: -3,
                }],
                button: true,
                resync: false,
            },
        ];
        let mut buf = Vec::new();
        {
            let mut w = Writer::new(&mut buf, &header()).unwrap();
            for f in &frames {
                w.frame(f).unwrap();
            }
        }
        // blank lines must be tolerated
        buf.extend_from_slice(b"\n\n");
        let r = Reader::new(buf.as_slice()).unwrap();
        assert_eq!(r.header, header());
        let back: Vec<Frame> = r.map(Result::unwrap).collect();
        assert_eq!(back, frames);
    }

    #[test]
    fn rejects_foreign_files() {
        let err = Reader::new(br#"{"format":"x","version":1}"#.as_slice())
            .err()
            .unwrap();
        assert!(matches!(err, Error::Json { .. } | Error::BadHeader(_)));
        assert!(matches!(
            Reader::new(b"".as_slice()).err().unwrap(),
            Error::Empty
        ));
    }
}
