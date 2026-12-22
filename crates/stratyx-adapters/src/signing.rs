//! Pure-Rust Bring-Your-Own-Key (`BYOK`) cryptographic signing primitives (`U6`):
//! - **HMAC-SHA256 & SHA-256 (`hmac` + `sha2`):** `Binance` signed REST/WS query strings,
//!   `Deribit` `public/auth` client-signature JSON-RPC grants, `Databento` LSG `CRAM-SHA256`
//!   challenge-response authentication, and `Alpaca` WS/REST credential headers;
//! - **Secp256k1, Keccak-256, EIP-712 & EIP-1559 (`k256` + `sha3`):** `Hyperliquid` L1
//!   phantom-agent EIP-712 action envelope signing and `Alloy EVM / Uniswap v3` raw EIP-1559
//!   (`0x02`) RLP transaction signing.
//!
//! Zero secrets are stored globally or read from undocumented host files; callers pass explicit
//! ephemeral signer instances from memory.

use hmac::{Hmac, Mac};
use k256::ecdsa::SigningKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sha3::Keccak256;
use stratyx_core::{Error, Result};

type HmacSha256 = Hmac<Sha256>;

/// Ephemeral caller-supplied HMAC-SHA256 signer for CEX REST & WebSocket authentication (`U6`).
#[derive(Clone)]
pub struct HmacSha256Signer {
    secret: Vec<u8>,
}

impl core::fmt::Debug for HmacSha256Signer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("HmacSha256Signer([REDACTED])")
    }
}

impl HmacSha256Signer {
    /// Wraps a non-empty caller-provided API secret byte slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `secret` is empty.
    pub fn new(secret: impl AsRef<[u8]>) -> Result<Self> {
        let bytes = secret.as_ref();
        if bytes.is_empty() {
            return Err(Error::invalid(
                "hmac_signer.secret",
                "API secret cannot be empty",
            ));
        }
        Ok(Self {
            secret: bytes.to_vec(),
        })
    }

    /// Computes lowercase hex-encoded `HMAC-SHA256(secret, payload)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if MAC initialization fails.
    pub fn sign_hex(&self, payload: &[u8]) -> Result<String> {
        let mut mac = HmacSha256::new_from_slice(&self.secret)
            .map_err(|e| Error::invalid("hmac_signer.key", e.to_string()))?;
        mac.update(payload);
        Ok(hex::encode(mac.finalize().into_bytes()))
    }

    /// Appends `recvWindow`, `timestamp`, and `&signature=<hmac_sha256_hex>` to a Binance REST
    /// query string (`e.g. "symbol=BTCUSDT&side=BUY&type=LIMIT&quantity=1"`).
    ///
    /// # Errors
    ///
    /// Propagates [`Self::sign_hex`] errors.
    pub fn sign_binance_query(
        &self,
        base_query: &str,
        timestamp_ms: u64,
        recv_window_ms: u64,
    ) -> Result<String> {
        let body = if base_query.is_empty() {
            format!("recvWindow={recv_window_ms}&timestamp={timestamp_ms}")
        } else {
            format!("{base_query}&recvWindow={recv_window_ms}&timestamp={timestamp_ms}")
        };
        let sig = self.sign_hex(body.as_bytes())?;
        Ok(format!("{body}&signature={sig}"))
    }

    /// Constructs a signed Deribit JSON-RPC 2.0 `public/auth` (`grant_type = "client_signature"`)
    /// frame signing `"{timestamp_ms}\n{nonce}\n{data}"`.
    ///
    /// # Errors
    ///
    /// Propagates [`Self::sign_hex`] errors.
    pub fn sign_deribit_auth_rpc(
        &self,
        client_id: &str,
        timestamp_ms: u64,
        nonce: &str,
        rpc_id: u64,
    ) -> Result<String> {
        let to_sign = format!("{timestamp_ms}\n{nonce}\n");
        let sig = self.sign_hex(to_sign.as_bytes())?;
        Ok(format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{rpc_id},\"method\":\"public/auth\",\"params\":{{\"grant_type\":\"client_signature\",\"client_id\":\"{client_id}\",\"timestamp\":{timestamp_ms},\"nonce\":\"{nonce}\",\"signature\":\"{sig}\"}}}}"
        ))
    }
}

/// Computes a Databento Live Subscription Gateway (`LSG`) `CRAM-SHA256` challenge-response line
/// (`auth=<sha256_hex(challenge|api_key)>-<bucket_id_5chars>\n`).
///
/// # Errors
///
/// Returns [`Error::Validation`] if `api_key.len() < 5` or `cram_challenge` is empty.
pub fn sign_databento_cram_response(
    api_key: &str,
    cram_challenge: &str,
    dataset: &str,
) -> Result<String> {
    let trimmed_cram = cram_challenge
        .trim()
        .strip_prefix("cram=")
        .unwrap_or_else(|| cram_challenge.trim());
    if api_key.len() < 5 || trimmed_cram.is_empty() || dataset.trim().is_empty() {
        return Err(Error::invalid(
            "databento.cram",
            "requires api_key (>= 5 chars), non-empty cram_challenge, and dataset",
        ));
    }
    let bucket_id = &api_key[api_key.len() - 5..];
    let mut hasher = Sha256::new();
    hasher.update(format!("{trimmed_cram}|{api_key}").as_bytes());
    let digest_hex = hex::encode(hasher.finalize());
    Ok(format!(
        "auth={digest_hex}-{bucket_id}|dataset={dataset}|encoding=dbn|ts_out=1\n"
    ))
}

/// Builds Alpaca Markets authenticated REST HTTP header pairs and WebSocket auth JSON frame.
#[must_use]
pub fn build_alpaca_auth(
    api_key_id: &str,
    api_secret_key: &str,
) -> ([(&'static str, String); 2], String) {
    let headers = [
        ("APCA-API-KEY-ID", api_key_id.to_owned()),
        ("APCA-API-SECRET-KEY", api_secret_key.to_owned()),
    ];
    let ws_frame =
        format!("{{\"action\":\"auth\",\"key\":\"{api_key_id}\",\"secret\":\"{api_secret_key}\"}}");
    (headers, ws_frame)
}

/// Recoverable 65-byte ECDSA `secp256k1` signature `(r, s, v)` for EIP-712 and EIP-1559 envelopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct EcdsaRecoverableSig {
    /// 32-byte big-endian `r` scalar.
    pub r: [u8; 32],
    /// 32-byte low-S normalized big-endian `s` scalar.
    pub s: [u8; 32],
    /// Recovery parity `v` (`27` or `28` for EIP-712; `0` or `1` `y_parity` via `v - 27` for EIP-1559).
    pub v: u8,
}

impl EcdsaRecoverableSig {
    /// Formats `(r, s, v)` as Hyperliquid's `{"r":"0x...","s":"0x...","v":27}` JSON object.
    #[must_use]
    pub fn to_hyperliquid_json(&self) -> String {
        format!(
            "{{\"r\":\"0x{}\",\"s\":\"0x{}\",\"v\":{}}}",
            hex::encode(self.r),
            hex::encode(self.s),
            self.v
        )
    }
}

/// Computes `Keccak-256(data)` (`32` bytes).
#[must_use]
pub fn keccak256(data: &[u8]) -> [u8; 32] {
    let mut h = Keccak256::new();
    h.update(data);
    let digest = h.finalize();
    let mut out = [0_u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Computes the canonical EIP-712 digest `Keccak256("\x19\x01" || domain_separator || struct_hash)`.
#[must_use]
pub fn eip712_signing_hash(domain_separator: &[u8; 32], struct_hash: &[u8; 32]) -> [u8; 32] {
    let mut buf = [0_u8; 66];
    buf[0] = 0x19;
    buf[1] = 0x01;
    buf[2..34].copy_from_slice(domain_separator);
    buf[34..66].copy_from_slice(struct_hash);
    keccak256(&buf)
}

/// Unsigned EVM Type-2 (`0x02`, EIP-1559) transaction parameters (`U6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eip1559TxRequest {
    /// Target EVM chain ID (`1` Ethereum mainnet, `42161` Arbitrum, `8453` Base).
    pub chain_id: u64,
    /// Sender account nonce.
    pub nonce: u64,
    /// Max priority miner tip in wei.
    pub max_priority_fee_per_gas: u128,
    /// Max total fee per gas in wei.
    pub max_fee_per_gas: u128,
    /// Execution gas limit.
    pub gas_limit: u64,
    /// 20-byte target contract address (`e.g. Uniswap v3 SwapRouter`).
    pub to: [u8; 20],
    /// Native ETH value transferred in wei.
    pub value_wei: u128,
    /// ABI-encoded contract calldata (`e.g. encode_exact_input_single_calldata(...)`).
    pub calldata: Vec<u8>,
}

/// Ephemeral caller-supplied `secp256k1` ECDSA signer for `Hyperliquid` EIP-712 L1 actions and
/// `Alloy EVM / Uniswap` EIP-1559 transactions (`U6`).
#[derive(Clone)]
pub struct Secp256k1Eip712Signer {
    key: SigningKey,
}

impl core::fmt::Debug for Secp256k1Eip712Signer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "Secp256k1Eip712Signer(address=0x{})",
            hex::encode(self.evm_address())
        )
    }
}

impl Secp256k1Eip712Signer {
    /// Constructs a signer from a 32-byte big-endian `secp256k1` private key scalar.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `secret_key_32` is zero or $\ge n$ (curve order).
    pub fn from_bytes(secret_key_32: &[u8; 32]) -> Result<Self> {
        let key = SigningKey::from_bytes(secret_key_32.into())
            .map_err(|e| Error::invalid("secp256k1.private_key", e.to_string()))?;
        Ok(Self { key })
    }

    /// Parses a hex-encoded (`"0x..."` or bare 64-hex-char) `secp256k1` private key.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if hex length or curve scalar is invalid.
    pub fn from_hex(hex_key: &str) -> Result<Self> {
        let clean = hex_key.trim().strip_prefix("0x").unwrap_or(hex_key.trim());
        let decoded =
            hex::decode(clean).map_err(|e| Error::invalid("secp256k1.hex", e.to_string()))?;
        let arr: [u8; 32] = decoded.try_into().map_err(|_| {
            Error::invalid(
                "secp256k1.hex_len",
                "private key must be 32 bytes (64 hex chars)",
            )
        })?;
        Self::from_bytes(&arr)
    }

    /// Derives the 20-byte Ethereum / Hyperliquid address (`Keccak256(uncompressed_pubkey[1..65])[12..32]`).
    #[must_use]
    pub fn evm_address(&self) -> [u8; 20] {
        let verify_key = self.key.verifying_key();
        let uncompressed = verify_key.to_encoded_point(false);
        let pub_bytes = uncompressed.as_bytes();
        let hash = keccak256(&pub_bytes[1..]);
        let mut addr = [0_u8; 20];
        addr.copy_from_slice(&hash[12..32]);
        addr
    }

    /// Signs a 32-byte Keccak-256 prehash digest, returning low-S normalized `(r, s, v)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if prehash signing fails.
    pub fn sign_digest_recoverable(&self, digest32: &[u8; 32]) -> Result<EcdsaRecoverableSig> {
        let (sig, recid) = self
            .key
            .sign_prehash_recoverable(digest32)
            .map_err(|e| Error::invalid("secp256k1.sign", e.to_string()))?;
        let bytes = sig.to_bytes();
        let mut r = [0_u8; 32];
        let mut s = [0_u8; 32];
        r.copy_from_slice(&bytes[0..32]);
        s.copy_from_slice(&bytes[32..64]);
        Ok(EcdsaRecoverableSig {
            r,
            s,
            v: 27 + recid.to_byte(),
        })
    }

    /// Signs a Hyperliquid L1 action payload via EIP-712 `Exchange` phantom-agent (`Agent { source, connectionId }`).
    ///
    /// # Errors
    ///
    /// Propagates [`Self::sign_digest_recoverable`] errors.
    pub fn sign_hyperliquid_l1_action(
        &self,
        is_mainnet: bool,
        action_json: &str,
        nonce_ms: u64,
    ) -> Result<EcdsaRecoverableSig> {
        // 1. connectionId = keccak256(action_json || be_u64(nonce_ms) || 0x00_no_vault)
        let mut action_buf = Vec::with_capacity(action_json.len() + 9);
        action_buf.extend_from_slice(action_json.as_bytes());
        action_buf.extend_from_slice(&nonce_ms.to_be_bytes());
        action_buf.push(0);
        let connection_id = keccak256(&action_buf);

        // 2. EIP-712 Exchange domain separator (chainId = 1337, verifyingContract = 0x00..00)
        let domain_typehash = keccak256(
            b"EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)",
        );
        let name_hash = keccak256(b"Exchange");
        let ver_hash = keccak256(b"1");
        let mut dom_enc = [0_u8; 160];
        dom_enc[0..32].copy_from_slice(&domain_typehash);
        dom_enc[32..64].copy_from_slice(&name_hash);
        dom_enc[64..96].copy_from_slice(&ver_hash);
        dom_enc[96 + 24..128].copy_from_slice(&1337_u64.to_be_bytes());
        let domain_sep = keccak256(&dom_enc);

        // 3. Agent struct hash: Agent(string source,bytes32 connectionId) where source = "a" (mainnet) or "b" (testnet)
        let agent_typehash = keccak256(b"Agent(string source,bytes32 connectionId)");
        let source_hash = keccak256(if is_mainnet { b"a" } else { b"b" });
        let mut struct_enc = [0_u8; 96];
        struct_enc[0..32].copy_from_slice(&agent_typehash);
        struct_enc[32..64].copy_from_slice(&source_hash);
        struct_enc[64..96].copy_from_slice(&connection_id);
        let struct_hash = keccak256(&struct_enc);

        let digest = eip712_signing_hash(&domain_sep, &struct_hash);
        self.sign_digest_recoverable(&digest)
    }

    /// RLP-encodes and signs a raw Type-2 (`0x02`, EIP-1559) EVM transaction ready for
    /// `eth_sendRawTransaction`.
    ///
    /// # Errors
    ///
    /// Propagates [`Self::sign_digest_recoverable`] errors.
    pub fn encode_and_sign_eip1559_tx(&self, tx: &Eip1559TxRequest) -> Result<Vec<u8>> {
        if tx.chain_id == 0 || tx.max_priority_fee_per_gas > tx.max_fee_per_gas {
            return Err(Error::invalid(
                "eip1559.fees",
                "requires chain_id >= 1 and max_priority_fee_per_gas <= max_fee_per_gas",
            ));
        }
        let mut unsigned_items = Vec::with_capacity(256 + tx.calldata.len());
        rlp_append_u128(&mut unsigned_items, u128::from(tx.chain_id));
        rlp_append_u128(&mut unsigned_items, u128::from(tx.nonce));
        rlp_append_u128(&mut unsigned_items, tx.max_priority_fee_per_gas);
        rlp_append_u128(&mut unsigned_items, tx.max_fee_per_gas);
        rlp_append_u128(&mut unsigned_items, u128::from(tx.gas_limit));
        rlp_append_bytes(&mut unsigned_items, &tx.to);
        rlp_append_u128(&mut unsigned_items, tx.value_wei);
        rlp_append_bytes(&mut unsigned_items, &tx.calldata);
        unsigned_items.push(0xC0); // empty EIP-2930 accessList `[]`

        let unsigned_rlp = rlp_wrap_list(&unsigned_items);
        let mut signing_payload = Vec::with_capacity(1 + unsigned_rlp.len());
        signing_payload.push(0x02);
        signing_payload.extend_from_slice(&unsigned_rlp);

        let sig_hash = keccak256(&signing_payload);
        let sig = self.sign_digest_recoverable(&sig_hash)?;
        let y_parity = sig.v.saturating_sub(27);

        let mut signed_items = unsigned_items;
        rlp_append_u128(&mut signed_items, u128::from(y_parity));
        rlp_append_trimmed_be(&mut signed_items, &sig.r);
        rlp_append_trimmed_be(&mut signed_items, &sig.s);

        let signed_list = rlp_wrap_list(&signed_items);
        let mut raw_tx = Vec::with_capacity(1 + signed_list.len());
        raw_tx.push(0x02);
        raw_tx.extend_from_slice(&signed_list);
        Ok(raw_tx)
    }
}

fn rlp_append_u128(out: &mut Vec<u8>, val: u128) {
    if val == 0 {
        out.push(0x80);
        return;
    }
    let be = val.to_be_bytes();
    rlp_append_trimmed_be(out, &be);
}

fn rlp_append_trimmed_be(out: &mut Vec<u8>, be: &[u8]) {
    let first_nz = be.iter().position(|&b| b != 0).unwrap_or(be.len());
    if first_nz == be.len() {
        out.push(0x80);
    } else {
        rlp_append_bytes(out, &be[first_nz..]);
    }
}

fn rlp_append_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    if bytes.len() == 1 && bytes[0] < 0x80 {
        out.push(bytes[0]);
    } else if bytes.len() <= 55 {
        out.push(0x80 + (bytes.len() as u8));
        out.extend_from_slice(bytes);
    } else {
        let len_be = (bytes.len() as u64).to_be_bytes();
        let nz = len_be.iter().position(|&b| b != 0).unwrap_or(7);
        let len_slice = &len_be[nz..];
        out.push(0xB7 + (len_slice.len() as u8));
        out.extend_from_slice(len_slice);
        out.extend_from_slice(bytes);
    }
}

fn rlp_wrap_list(items: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(items.len() + 9);
    if items.len() <= 55 {
        out.push(0xC0 + (items.len() as u8));
    } else {
        let len_be = (items.len() as u64).to_be_bytes();
        let nz = len_be.iter().position(|&b| b != 0).unwrap_or(7);
        let len_slice = &len_be[nz..];
        out.push(0xF7 + (len_slice.len() as u8));
        out.extend_from_slice(len_slice);
    }
    out.extend_from_slice(items);
    out
}
