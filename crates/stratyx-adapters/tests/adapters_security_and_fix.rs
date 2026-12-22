//! Focused cryptographic signing (`HMAC-SHA256`, `secp256k1` `EIP-712` & `EIP-1559`),
//! FIX 4.4 session recovery, and BYOK venue adapter error-boundary tests for
//! `stratyx-adapters` (`U8`).

use stratyx_adapters::{
    AdapterEndpointConfig, Eip1559TxRequest, HmacSha256Signer, LoopbackWireTransport,
    Secp256k1Eip712Signer, WireTransport, build_alpaca_auth, eip712_signing_hash,
    fix_gateway::{FixExecutionAdapter, FixSessionState},
    keccak256, sign_databento_cram_response,
};
use stratyx_core::{Result, TickScale};
use stratyx_live::ExecutionGateway;

#[test]
fn hmac_sha256_rejects_empty_secret_and_matches_deterministic_hex_digest() -> Result<()> {
    assert!(HmacSha256Signer::new(b"").is_err());
    let signer = HmacSha256Signer::new(b"key")?;
    // Known HMAC-SHA256("key", "The quick brown fox jumps over the lazy dog"):
    // f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8
    let hex = signer.sign_hex(b"The quick brown fox jumps over the lazy dog")?;
    assert_eq!(
        hex,
        "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
    );
    Ok(())
}

#[test]
fn keccak256_matches_canonical_empty_byte_digest() {
    // Keccak-256("") == c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470
    assert_eq!(
        hex::encode(keccak256(b"")),
        "c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470"
    );
}

#[test]
fn secp256k1_eip712_and_eip1559_reject_invalid_keys_and_sign_canonical_payloads() -> Result<()> {
    assert!(Secp256k1Eip712Signer::from_hex("0x1234").is_err());
    assert!(
        Secp256k1Eip712Signer::from_hex(
            "0x0000000000000000000000000000000000000000000000000000000000000000"
        )
        .is_err()
    );

    let signer = Secp256k1Eip712Signer::from_hex(
        "ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80",
    )?;
    let digest = eip712_signing_hash(&keccak256(b"domain"), &keccak256(b"struct"));
    let sig = signer.sign_digest_recoverable(&digest)?;
    assert!(sig.v == 27 || sig.v == 28);

    // Invalid EIP-1559 fee ordering (`max_priority_fee_per_gas > max_fee_per_gas`) rejected!
    assert!(
        signer
            .encode_and_sign_eip1559_tx(&Eip1559TxRequest {
                chain_id: 1,
                nonce: 0,
                max_priority_fee_per_gas: 500,
                max_fee_per_gas: 100,
                gas_limit: 21_000,
                to: [0x11; 20],
                value_wei: 1_000,
                calldata: vec![],
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn databento_cram_and_alpaca_auth_validate_inputs() {
    assert!(sign_databento_cram_response("shrt", "cram=abc", "XNAS.ITCH").is_err());
    assert!(sign_databento_cram_response("db-validsecretkey123", "cram=", "XNAS.ITCH").is_err());
    let (hdrs, ws) = build_alpaca_auth("KEY1", "SEC1");
    assert_eq!(hdrs.len(), 2);
    assert!(ws.contains("KEY1"));
}

#[test]
fn loopback_wire_transport_rejects_outbound_io_when_disconnected() {
    let mut tx = LoopbackWireTransport::default();
    assert!(!tx.is_connected());
    assert!(tx.send_text("hello").is_err());
    assert!(tx.send_bytes(b"hello").is_err());
}

#[test]
fn fix_session_logout_transitions_cleanly_to_disconnected() -> Result<()> {
    let scale = TickScale::standard_decimals(2)?;
    let mut fix = FixExecutionAdapter::new(
        AdapterEndpointConfig::paper("fix-gateway", "tcp://127.0.0.1:9878"),
        LoopbackWireTransport::connected(),
        "FIX.4.4",
        "STRATYX",
        "BROKER",
        scale,
    );
    fix.send_logon(30, false)?;
    fix.transport_mut()
        .push_inbound_bytes(b"8=FIX.4.4\x0135=A\x0134=1\x0110=000\x01".to_vec());
    let _ = fix.poll_execution_report()?;
    assert_eq!(fix.session_state(), FixSessionState::Active);

    fix.send_logout(Some("EOD"))?;
    fix.transport_mut()
        .push_inbound_bytes(b"8=FIX.4.4\x0135=5\x0134=2\x0110=000\x01".to_vec());
    let _ = fix.poll_execution_report()?;
    assert_eq!(fix.session_state(), FixSessionState::LoggedOut);
    Ok(())
}
