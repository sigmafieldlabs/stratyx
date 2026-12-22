//! Zero-heap stack-packed identifiers for symbols, venues, strategies, accounts, and orders.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Stack-packed 8-byte ASCII symbol identifier (`"AAPL"`, `"BTCUSDT"`, `"ESZ6"`).
///
/// Packing up to 8 printable ASCII bytes into a big-endian `u64` preserves lexicographic ordering
/// while allowing single-register equality, hashing, and `Copy` semantics in hot loops.
/// Serializes to human-readable ASCII strings in JSON while accepting either ASCII strings or
/// raw packed `u64` integers during deserialization.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(with = "String"))]
pub struct SymbolId(u64);

impl Serialize for SymbolId {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> core::result::Result<S::Ok, S::Error> {
        let (buf, len) = self.decode_ascii();
        let s = core::str::from_utf8(&buf[..len]).unwrap_or("");
        serializer.serialize_str(s)
    }
}

impl<'de> Deserialize<'de> for SymbolId {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> core::result::Result<Self, D::Error> {
        struct SymbolIdVisitor;

        impl serde::de::Visitor<'_> for SymbolIdVisitor {
            type Value = SymbolId;

            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str("a 1..=8 byte printable ASCII symbol string or packed u64")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> core::result::Result<SymbolId, E> {
                SymbolId::new(v).map_err(E::custom)
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> core::result::Result<SymbolId, E> {
                Ok(SymbolId(v))
            }
        }

        deserializer.deserialize_any(SymbolIdVisitor)
    }
}

impl SymbolId {
    /// Packs up to 8 printable non-space ASCII bytes into a [`SymbolId`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `raw` is empty, exceeds 8 bytes, or contains non-printable
    /// ASCII characters.
    pub fn new(raw: &str) -> Result<Self> {
        let bytes = raw.as_bytes();
        if bytes.is_empty() || bytes.len() > 8 {
            return Err(Error::invalid(
                "symbol_id",
                "symbol must be between 1 and 8 ASCII bytes",
            ));
        }
        let mut packed = 0_u64;
        for (idx, &b) in bytes.iter().enumerate() {
            if !(0x21..=0x7E).contains(&b) {
                return Err(Error::invalid(
                    "symbol_id",
                    "symbol bytes must be printable non-whitespace ASCII",
                ));
            }
            let shift = (7 - idx) * 8;
            packed |= u64::from(b) << shift;
        }
        Ok(Self(packed))
    }

    /// Returns the raw big-endian packed `u64`.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Decodes the packed bytes into a stack buffer and returns the valid UTF-8 slice length.
    #[must_use]
    pub fn decode_ascii(self) -> ([u8; 8], usize) {
        let raw = self.0.to_be_bytes();
        let mut len = 0;
        while len < 8 && raw[len] != 0 {
            len += 1;
        }
        (raw, len)
    }
}

impl core::fmt::Debug for SymbolId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "SymbolId({self})")
    }
}

impl core::fmt::Display for SymbolId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (buf, len) = self.decode_ascii();
        for &b in &buf[..len] {
            write!(f, "{}", char::from(b))?;
        }
        Ok(())
    }
}

/// Compact numeric execution or market-data venue identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueId(pub u32);

/// Compact numeric strategy instance identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StrategyId(pub u32);

/// Compact numeric trading account or sub-account identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AccountId(pub u32);

/// Monotonic client-assigned order identifier (`ClOrdID`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ClientOrderId(pub u64);

/// Venue-assigned matching-engine order identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueOrderId(pub u64);
