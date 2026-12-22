//! Deterministic binary event-journal framing and checksummed multi-frame stream reader (`WR03`).

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, UnixNanos};

/// 4-byte ASCII magic header (`b"STRX"`) prefixing every Stratyx binary event-journal frame.
pub const JOURNAL_MAGIC: [u8; 4] = *b"STRX";

/// Computes deterministic 32-bit FNV-1a payload integrity digest over `bytes` (`0` allocations).
#[must_use]
pub const fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash = 0x811C_9DC5_u32;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u32;
        hash = hash.wrapping_mul(0x0100_0193);
        i += 1;
    }
    hash
}

/// Fixed 32-byte big-endian binary journal frame header with payload digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JournalFrameHeader {
    /// Binary journal schema version (`1`).
    pub version: u16,
    /// Record kind tag (`1 = MarketEvent`, `2 = OrderCommand`, `3 = RiskDecision`, `4 = ExecutionReport`).
    pub record_kind: u16,
    /// Strictly monotonic 64-bit frame sequence number.
    pub sequence: u64,
    /// Deterministic event timestamp in nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Byte length of the payload immediately following this 32-byte header.
    pub payload_len: u32,
    /// 32-bit FNV-1a integrity digest of the payload bytes.
    pub payload_checksum: u32,
}

impl JournalFrameHeader {
    /// Encoded header byte width (`32` bytes = half a CPU cache line).
    pub const ENCODED_LEN: usize = 32;

    /// Serializes the frame header into a 32-byte stack array with zero heap allocations.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::ENCODED_LEN] {
        let mut out = [0_u8; Self::ENCODED_LEN];
        out[0..4].copy_from_slice(&JOURNAL_MAGIC);
        out[4..6].copy_from_slice(&self.version.to_be_bytes());
        out[6..8].copy_from_slice(&self.record_kind.to_be_bytes());
        out[8..16].copy_from_slice(&self.sequence.to_be_bytes());
        out[16..24].copy_from_slice(&self.timestamp_ns.0.to_be_bytes());
        out[24..28].copy_from_slice(&self.payload_len.to_be_bytes());
        out[28..32].copy_from_slice(&self.payload_checksum.to_be_bytes());
        out
    }

    /// Decodes a 32-byte [`JournalFrameHeader`] and validates the `STRX` magic signature.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 32` or magic bytes mismatch.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < Self::ENCODED_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "STRX_JOURNAL",
                reason: String::from("journal frame header requires 32 bytes"),
            });
        }
        if buf[0..4] != JOURNAL_MAGIC {
            return Err(Error::ProtocolDecode {
                protocol: "STRX_JOURNAL",
                reason: String::from("invalid STRX journal magic header"),
            });
        }
        Ok(Self {
            version: u16::from_be_bytes([buf[4], buf[5]]),
            record_kind: u16::from_be_bytes([buf[6], buf[7]]),
            sequence: u64::from_be_bytes([
                buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
            ]),
            timestamp_ns: UnixNanos(u64::from_be_bytes([
                buf[16], buf[17], buf[18], buf[19], buf[20], buf[21], buf[22], buf[23],
            ])),
            payload_len: u32::from_be_bytes([buf[24], buf[25], buf[26], buf[27]]),
            payload_checksum: u32::from_be_bytes([buf[28], buf[29], buf[30], buf[31]]),
        })
    }
}

/// Appends a checksummed journal frame (`header + payload`) into pre-allocated slice `dst`,
/// returning total bytes written (`32 + payload.len()`, `0` heap allocations).
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if `dst` has insufficient capacity or `payload.len() > u32::MAX`.
pub fn append_journal_frame(
    dst: &mut [u8],
    record_kind: u16,
    sequence: u64,
    timestamp_ns: UnixNanos,
    payload: &[u8],
) -> Result<usize> {
    let payload_len = u32::try_from(payload.len()).map_err(|_| Error::ProtocolDecode {
        protocol: "STRX_JOURNAL",
        reason: String::from("journal payload exceeds u32::MAX bytes"),
    })?;
    let total = JournalFrameHeader::ENCODED_LEN + payload.len();
    if dst.len() < total {
        return Err(Error::ProtocolDecode {
            protocol: "STRX_JOURNAL",
            reason: String::from("destination buffer too small for journal frame"),
        });
    }
    let header = JournalFrameHeader {
        version: 1,
        record_kind,
        sequence,
        timestamp_ns,
        payload_len,
        payload_checksum: fnv1a_32(payload),
    };
    dst[..JournalFrameHeader::ENCODED_LEN].copy_from_slice(&header.encode());
    dst[JournalFrameHeader::ENCODED_LEN..total].copy_from_slice(payload);
    Ok(total)
}

/// Borrowed validated frame yielded by [`JournalReader`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalFrameView<'a> {
    /// Decoded 32-byte frame header.
    pub header: JournalFrameHeader,
    /// Checksum-verified borrowed payload bytes.
    pub payload: &'a [u8],
}

/// Zero-copy sequential reader validating magic headers, sequence monotonicity, and FNV-1a digests.
#[derive(Debug, Clone, Copy)]
pub struct JournalReader<'a> {
    remaining: &'a [u8],
    last_seq: Option<u64>,
}

impl<'a> JournalReader<'a> {
    /// Wraps a contiguous binary event-journal byte stream.
    #[must_use]
    pub const fn new(stream: &'a [u8]) -> Self {
        Self {
            remaining: stream,
            last_seq: None,
        }
    }

    /// Reads, checksum-verifies, and returns the next [`JournalFrameView`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] on truncated payload, corrupted checksum, or non-monotonic
    /// sequence numbers.
    pub fn next_frame(&mut self) -> Result<Option<JournalFrameView<'a>>> {
        if self.remaining.is_empty() {
            return Ok(None);
        }
        let header = JournalFrameHeader::decode(self.remaining)?;
        let plen = header.payload_len as usize;
        let frame_len = JournalFrameHeader::ENCODED_LEN + plen;
        if self.remaining.len() < frame_len {
            return Err(Error::ProtocolDecode {
                protocol: "STRX_JOURNAL",
                reason: String::from("truncated journal frame payload"),
            });
        }
        if let Some(prev) = self.last_seq
            && header.sequence <= prev
        {
            return Err(Error::ProtocolDecode {
                protocol: "STRX_JOURNAL",
                reason: String::from("non-monotonic journal frame sequence detected"),
            });
        }
        let payload = &self.remaining[JournalFrameHeader::ENCODED_LEN..frame_len];
        if fnv1a_32(payload) != header.payload_checksum {
            return Err(Error::ProtocolDecode {
                protocol: "STRX_JOURNAL",
                reason: String::from("journal payload checksum mismatch (corrupted frame)"),
            });
        }
        self.remaining = &self.remaining[frame_len..];
        self.last_seq = Some(header.sequence);
        Ok(Some(JournalFrameView { header, payload }))
    }
}
