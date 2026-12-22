//! Zero-copy CME MDP 3.0 / iLink 3 Simple Binary Encoding (`SBE`, little-endian) codecs (`WR01`).

use stratyx_book::BookEvent;
use stratyx_core::{Error, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId};

/// CME SBE `PRICENULL9` null mantissa sentinel (`i64::MAX`).
pub const SBE_PRICE_NULL_9: i64 = i64::MAX;

/// CME fixed-exponent $10^{-9}$ decimal price (`PRICENULL9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbePriceNull9(pub i64);

impl SbePriceNull9 {
    /// Returns `true` when the wire value equals CME's `NULL` sentinel (`i64::MAX`).
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.0 == SBE_PRICE_NULL_9
    }

    /// Converts non-null `PRICENULL9` mantissa to [`PriceTicks`] given `tick_mantissa_1e9`
    /// (for example `250_000_000` for E-mini S&P `0.25` index points).
    #[must_use]
    pub fn to_price_ticks(self, tick_mantissa_1e9: i64) -> Option<PriceTicks> {
        if self.is_null() || tick_mantissa_1e9 <= 0 {
            None
        } else {
            Some(PriceTicks(self.0 / tick_mantissa_1e9))
        }
    }
}

/// Standard 8-byte little-endian SBE message header (`blockLength + templateId + schemaId + version`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbeMessageHeader {
    /// Root fixed-field block byte length preceding repeating groups.
    pub block_length: u16,
    /// Message template identifier (for example `46` for CME `MDIncrementalRefreshBook46`).
    pub template_id: u16,
    /// Exchange SBE schema identifier.
    pub schema_id: u16,
    /// Exchange SBE schema version.
    pub version: u16,
}

impl SbeMessageHeader {
    /// Fixed wire length (`8` bytes).
    pub const ENCODED_LEN: usize = 8;

    /// Encodes this SBE header into an 8-byte little-endian stack array.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::ENCODED_LEN] {
        let mut out = [0_u8; Self::ENCODED_LEN];
        out[0..2].copy_from_slice(&self.block_length.to_le_bytes());
        out[2..4].copy_from_slice(&self.template_id.to_le_bytes());
        out[4..6].copy_from_slice(&self.schema_id.to_le_bytes());
        out[6..8].copy_from_slice(&self.version.to_le_bytes());
        out
    }

    /// Decodes an 8-byte little-endian SBE header from `buf`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 8`.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < Self::ENCODED_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "CME_SBE",
                reason: String::from("SBE message header requires 8 bytes"),
            });
        }
        Ok(Self {
            block_length: u16::from_le_bytes([buf[0], buf[1]]),
            template_id: u16::from_le_bytes([buf[2], buf[3]]),
            schema_id: u16::from_le_bytes([buf[4], buf[5]]),
            version: u16::from_le_bytes([buf[6], buf[7]]),
        })
    }
}

/// CME SBE repeating-group dimension header (`blockLength[u16] + numInGroup[u8]` + 5-byte padding, or compact 3-byte).
///
/// Here we support the compact standard SBE `groupSizeEncoding` (`blockLength: u16`, `numInGroup: u16`, 4 bytes LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbeGroupHeader {
    /// Fixed byte stride of each repeating group element.
    pub block_length: u16,
    /// Number of elements in the repeating group.
    pub num_in_group: u16,
}

impl SbeGroupHeader {
    /// Fixed wire length (`4` bytes).
    pub const ENCODED_LEN: usize = 4;

    /// Encodes the group header to 4 little-endian bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::ENCODED_LEN] {
        let mut out = [0_u8; Self::ENCODED_LEN];
        out[0..2].copy_from_slice(&self.block_length.to_le_bytes());
        out[2..4].copy_from_slice(&self.num_in_group.to_le_bytes());
        out
    }

    /// Decodes a 4-byte little-endian repeating-group header.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 4`.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < Self::ENCODED_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "CME_SBE",
                reason: String::from("SBE group header requires 4 bytes"),
            });
        }
        Ok(Self {
            block_length: u16::from_le_bytes([buf[0], buf[1]]),
            num_in_group: u16::from_le_bytes([buf[2], buf[3]]),
        })
    }
}

/// Zero-allocation forward cursor over fixed-stride SBE repeating-group entries.
#[derive(Debug, Clone, Copy)]
pub struct SbeGroupCursor<'a> {
    stride: usize,
    remaining_items: u16,
    bytes: &'a [u8],
}

impl<'a> SbeGroupCursor<'a> {
    /// Reads the 4-byte [`SbeGroupHeader`] at `buf` and validates total group byte length.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf` cannot hold `num_in_group * block_length` bytes.
    pub fn new(buf: &'a [u8]) -> Result<Self> {
        let hdr = SbeGroupHeader::decode(buf)?;
        let stride = hdr.block_length as usize;
        let total = stride.saturating_mul(hdr.num_in_group as usize);
        if buf.len() < SbeGroupHeader::ENCODED_LEN + total {
            return Err(Error::ProtocolDecode {
                protocol: "CME_SBE",
                reason: String::from("SBE repeating group exceeds remaining packet buffer"),
            });
        }
        Ok(Self {
            stride,
            remaining_items: hdr.num_in_group,
            bytes: &buf[SbeGroupHeader::ENCODED_LEN..],
        })
    }

    /// Advances and returns the next element's fixed-width byte slice (`0` allocations).
    pub fn next_entry_bytes(&mut self) -> Option<&'a [u8]> {
        if self.remaining_items == 0 {
            return None;
        }
        let slice = &self.bytes[..self.stride];
        self.bytes = &self.bytes[self.stride..];
        self.remaining_items -= 1;
        Some(slice)
    }

    /// Unconsumed trailing bytes after this repeating group finishes.
    #[must_use]
    pub const fn trailing_bytes(&self) -> &'a [u8] {
        self.bytes
    }
}

/// CME MDP 3.0 `MDUpdateAction` code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SbeMdUpdateAction {
    /// `0` = New price level.
    New,
    /// `1` = Change existing price level.
    Change,
    /// `2` = Delete price level (`total_qty -> 0`).
    Delete,
    /// `5` = Overlay level update.
    Overlay,
}

impl SbeMdUpdateAction {
    fn from_u8(v: u8) -> Result<Self> {
        match v {
            0 => Ok(Self::New),
            1 => Ok(Self::Change),
            2 => Ok(Self::Delete),
            5 => Ok(Self::Overlay),
            _ => Err(Error::ProtocolDecode {
                protocol: "CME_SBE",
                reason: String::from("unknown SBE MDUpdateAction byte"),
            }),
        }
    }

    const fn as_u8(self) -> u8 {
        match self {
            Self::New => 0,
            Self::Change => 1,
            Self::Delete => 2,
            Self::Overlay => 5,
        }
    }
}

/// Compact 20-byte SBE incremental L2 book level entry (`price9[8] + size[4] + orders[4] + level[1] + action[1] + side[1] + pad[1]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbeBookLevelEntry {
    /// Fixed $10^{-9}$ mantissa price.
    pub price: SbePriceNull9,
    /// Aggregate resting contract quantity.
    pub entry_size: i32,
    /// Resting distinct order count at this price level.
    pub number_of_orders: u32,
    /// 1-indexed depth level (`1 = BBO`).
    pub price_level: u8,
    /// Level mutation action.
    pub update_action: SbeMdUpdateAction,
    /// Book side (`'0'` = Bid, `'1'` = Offer).
    pub side: Side,
}

impl SbeBookLevelEntry {
    /// Fixed entry stride (`20` bytes).
    pub const ENCODED_LEN: usize = 20;

    /// Encodes the entry into 20 little-endian bytes on the stack (`0` allocations).
    #[must_use]
    pub fn encode(&self) -> [u8; Self::ENCODED_LEN] {
        let mut out = [0_u8; Self::ENCODED_LEN];
        out[0..8].copy_from_slice(&self.price.0.to_le_bytes());
        out[8..12].copy_from_slice(&self.entry_size.to_le_bytes());
        out[12..16].copy_from_slice(&self.number_of_orders.to_le_bytes());
        out[16] = self.price_level;
        out[17] = self.update_action.as_u8();
        out[18] = match self.side {
            Side::Buy => b'0',
            Side::Sell => b'1',
        };
        out[19] = 0;
        out
    }

    /// Decodes a 20-byte SBE book level entry slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 20` or action/side tags are invalid.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < Self::ENCODED_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "CME_SBE",
                reason: String::from("SBE book level entry requires 20 bytes"),
            });
        }
        let price = SbePriceNull9(i64::from_le_bytes([
            buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
        ]));
        let entry_size = i32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
        let number_of_orders = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);
        let price_level = buf[16];
        let update_action = SbeMdUpdateAction::from_u8(buf[17])?;
        let side = match buf[18] {
            b'0' => Side::Buy,
            b'1' => Side::Sell,
            _ => {
                return Err(Error::ProtocolDecode {
                    protocol: "CME_SBE",
                    reason: String::from("invalid SBE MDEntryType side byte"),
                });
            }
        };
        Ok(Self {
            price,
            entry_size,
            number_of_orders,
            price_level,
            update_action,
            side,
        })
    }

    /// Converts this entry into a normalized [`BookEvent::UpdateLevel`] given `tick_mantissa_1e9`.
    #[must_use]
    pub fn to_book_event(
        &self,
        symbol: SymbolId,
        tick_mantissa_1e9: i64,
        timestamps: EventTimestamps,
    ) -> Option<BookEvent> {
        let px = self.price.to_price_ticks(tick_mantissa_1e9)?;
        let total_qty = if self.update_action == SbeMdUpdateAction::Delete {
            LotQty::ZERO
        } else {
            LotQty(i64::from(self.entry_size.max(0)))
        };
        Some(BookEvent::UpdateLevel {
            symbol,
            side: self.side,
            price: px,
            total_qty,
            order_count: if total_qty.0 == 0 {
                0
            } else {
                self.number_of_orders
            },
            timestamps,
        })
    }
}
