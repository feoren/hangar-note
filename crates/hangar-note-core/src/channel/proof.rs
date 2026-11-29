//! The server's proof that it knows the token (ADR 0002, "Local channel"; security review of
//! phase 1, finding M1). An `endpoint.json` left behind by a crash names a port that another
//! local program may bind; a client must not hand its content to that program.
//!
//! - The client sends a fresh nonce (32 random bytes, 64 lowercase hex digits) in
//!   [`NONCE_HEADER`], first on `POST /v1/hello` without its token or any content, then on the
//!   real request.
//! - The server answers every request that carries a nonce with [`PROOF_HEADER`]:
//!   `hex(HMAC-SHA256(key, nonce || path || status || body))`, where `key` is
//!   `SHA-256("hangar-channel-server" || token)`, `nonce` the 64 ASCII hex digits as sent,
//!   `path` the request's path exactly as sent and routed on (ASCII, without a query, for
//!   example `/v1/hello` or `/capture`), `status` the HTTP status as 3 ASCII digits and `body`
//!   the exact bytes of the answer's body. `token` is the token as written in `endpoint.json`:
//!   its 64 ASCII hex digits.
//! - The path is bound so that an answer proven for one route never passes as the answer of
//!   another (security review L1b). Nonce and status have fixed lengths, and the client checks
//!   the proof against the path it sent itself.
//! - The client compares in constant time. Only after a valid proof on the hello does it send its
//!   token and content; a real answer without a valid proof counts as not delivered.
//!
//! HMAC (RFC 2104) is written out here on `sha2` instead of adding RustCrypto's `hmac` crate:
//! `hmac` would bring `hmac` and `subtle` into the tree for about fifteen lines, the RFC 4231 test
//! vectors below pin the construction, and Hangar can take this file unchanged for its side.

use std::io;

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::token_eq;

pub const NONCE_HEADER: &str = "X-Channel-Nonce";
pub const PROOF_HEADER: &str = "X-Channel-Proof";
pub const NONCE_BYTES: usize = 32;
/// Hex digits of a nonce and of a proof.
pub const HEX_LEN: usize = 64;
/// Separates this key from any other use of the token, and this contract's proofs from those of
/// any other contract built on the same construction (Hangar Drive's "drive-local 1" uses its own
/// label, `drive::client::DRIVE_KEY_LABEL`).
pub const KEY_LABEL: &[u8] = b"hangar-channel-server";
/// The label of Hangar's own server in contract 1 (phase 2), where Hangar Note is the client: an
/// answer of one app's server never passes as the other's, even with equal tokens.
pub const APP_KEY_LABEL: &[u8] = b"hangar-app-channel-server";
const BLOCK: usize = 64;
const OUTPUT: usize = 32;

/// The proof key of a token for this channel ([`KEY_LABEL`]).
pub fn key(token: &str) -> Zeroizing<[u8; OUTPUT]> {
    key_with_label(KEY_LABEL, token)
}

/// The proof key of a token under another contract's label: `SHA-256(label || token)`.
pub fn key_with_label(label: &[u8], token: &str) -> Zeroizing<[u8; OUTPUT]> {
    let mut hasher = Sha256::new();
    hasher.update(label);
    hasher.update(token.as_bytes());
    let mut key = Zeroizing::new([0u8; OUTPUT]);
    key.copy_from_slice(&hasher.finalize());
    key
}

/// HMAC-SHA256 over the concatenation of `parts`.
pub fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; OUTPUT] {
    let mut block = Zeroizing::new([0u8; BLOCK]);
    if key.len() > BLOCK {
        block[..OUTPUT].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = Zeroizing::new([0x36u8; BLOCK]);
    let mut outer_pad = Zeroizing::new([0x5cu8; BLOCK]);
    for ((inner, outer), byte) in inner_pad
        .iter_mut()
        .zip(outer_pad.iter_mut())
        .zip(block.iter())
    {
        *inner ^= byte;
        *outer ^= byte;
    }
    let mut inner = Sha256::new();
    inner.update(&inner_pad[..]);
    for part in parts {
        inner.update(part);
    }
    let mut outer = Sha256::new();
    outer.update(&outer_pad[..]);
    outer.update(inner.finalize());
    let mut out = [0u8; OUTPUT];
    out.copy_from_slice(&outer.finalize());
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 64 lowercase hex digits: the only form a nonce or a proof takes, so every byte of it is fixed
/// and two spellings of the same value never exist.
pub fn is_hex64(text: &str) -> bool {
    text.len() == HEX_LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A fresh nonce from the operating system's random source.
pub fn new_nonce() -> io::Result<String> {
    let mut bytes = [0u8; NONCE_BYTES];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(hex(&bytes))
}

/// The proof of an answer to the request on `path` that carried `nonce`.
pub fn proof(key: &[u8; OUTPUT], nonce: &str, path: &str, status: u16, body: &[u8]) -> String {
    let status = format!("{status:03}");
    hex(&hmac_sha256(
        key,
        &[nonce.as_bytes(), path.as_bytes(), status.as_bytes(), body],
    ))
}

/// Whether `claimed` proves this answer, compared in constant time.
pub fn verify(
    key: &[u8; OUTPUT],
    nonce: &str,
    path: &str,
    status: u16,
    body: &[u8],
    claimed: &str,
) -> bool {
    is_hex64(claimed)
        && token_eq(
            proof(key, nonce, path, status, body).as_bytes(),
            claimed.as_bytes(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 4231, test cases 1, 2 and 6 (a key longer than the block is hashed first).
    #[test]
    fn hmac_matches_rfc_4231() {
        assert_eq!(
            hex(&hmac_sha256(&[0x0b; 20], &[b"Hi There"])),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex(&hmac_sha256(
                b"Jefe",
                &[b"what do ya ", b"want for nothing?"]
            )),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(&hmac_sha256(
                &[0xaa; 131],
                &[b"Test Using Larger Than Block-Size Key - Hash Key First"]
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    /// Known answers for Hangar's side of the contract, computed independently (Python's
    /// `hashlib` and `hmac`).
    #[test]
    fn the_proof_has_the_documented_shape() {
        let token = "0123456789abcdef".repeat(4);
        let nonce = "fedcba9876543210".repeat(4);
        let key = key(&token);
        assert_eq!(
            hex(&key[..]),
            "501e571ea9dc36ebcfd9e45779491798112bd6db3baa78483afd8961c4eabe0c"
        );
        let ok = "7c4469d30cb086970cbf2786c2d5f0803277d036a002776156c76cb97d3a3b8e";
        let hello = "/v1/hello";
        assert_eq!(proof(&key, &nonce, hello, 200, br#"{"version":1}"#), ok);
        assert!(verify(&key, &nonce, hello, 200, br#"{"version":1}"#, ok));
        assert_eq!(
            proof(
                &key,
                &nonce,
                "/capture",
                409,
                br#"{"version":1,"error":"read-only"}"#
            ),
            "5d5c0f2ff0c3182cb072618dcc7be561d44b0c6cccf116cb84771dfd2d773f19"
        );
        // Any other status, body, nonce or spelling fails.
        assert!(!verify(&key, &nonce, hello, 201, br#"{"version":1}"#, ok));
        assert!(!verify(&key, &nonce, hello, 200, br#"{"version":2}"#, ok));
        assert!(!verify(
            &key,
            &"0".repeat(64),
            hello,
            200,
            br#"{"version":1}"#,
            ok
        ));
        assert!(!verify(
            &key,
            &nonce,
            hello,
            200,
            br#"{"version":1}"#,
            &ok.to_uppercase()
        ));
        assert!(!verify(
            &key,
            &nonce,
            hello,
            200,
            br#"{"version":1}"#,
            &ok[1..]
        ));
    }

    /// The hello's body since `notesRoot` was added to contract 1 (after 0.2.0), exactly as the
    /// server writes it ([`super::super::hello_body`]); known answers from Python's `hmac`.
    #[test]
    fn the_hello_with_notes_root_has_known_proofs() {
        let key = key(&"0123456789abcdef".repeat(4));
        let nonce = "fedcba9876543210".repeat(4);
        for (kind, body, expected) in [
            (
                crate::access::RootKind::Hangar,
                r#"{"version":1,"notesRoot":"hangar"}"#,
                "46a47ec175ed074a6101a1ab53ea63532ea03fee018f4cf9b35a15a0b1777212",
            ),
            (
                crate::access::RootKind::Development,
                r#"{"version":1,"notesRoot":"development"}"#,
                "662b0b3161b3aa2d8f13b6c82009f5cb09b5ff091d5ed39fb44e519bd698dc6a",
            ),
        ] {
            assert_eq!(super::super::hello_body(kind), body);
            assert_eq!(
                proof(&key, &nonce, "/v1/hello", 200, body.as_bytes()),
                expected
            );
        }
    }

    /// Known answers for Hangar's own server (phase 2), sent by Hangar and computed again
    /// independently with Python's `hashlib` and `hmac` before either side ships. Hangar Note's own
    /// key never proves them, nor Hangar's key Hangar Note's answers.
    #[test]
    fn hangars_server_has_its_own_known_proofs() {
        let token = "0123456789abcdef".repeat(4);
        let nonce = "fedcba9876543210".repeat(4);
        let app = key_with_label(APP_KEY_LABEL, &token);
        assert_eq!(
            hex(&app[..]),
            "e799e91182a183d8c1542de9dc05244a596fb002ba6b11d7c83cba31a2a78cae"
        );
        let hello = br#"{"version":1}"#;
        let on_hello = "9ded56bfba2eda171cd71bc8e8c7fedb2f2bb40ab0431bed85a194352f5aa8b7";
        assert!(verify(&app, &nonce, "/v1/hello", 200, hello, on_hello));
        let unknown = br#"{"version":1,"error":"unknown-session"}"#;
        assert_eq!(
            proof(&app, &nonce, "/send", 404, unknown),
            "1d72b98f7276083622c2f17febba0774536987b84ce24969a3d026a64016b53a"
        );
        let own = key(&token);
        assert!(!verify(&own, &nonce, "/v1/hello", 200, hello, on_hello));
        let own_hello = proof(&own, &nonce, "/v1/hello", 200, hello);
        assert!(!verify(&app, &nonce, "/v1/hello", 200, hello, &own_hello));
    }

    /// The route is bound (security review L1b): an answer proven for one path never counts as
    /// the answer of another, even with the same nonce, status and body.
    #[test]
    fn a_proof_for_one_path_fails_on_another() {
        let key = key(&"0123456789abcdef".repeat(4));
        let nonce = "fedcba9876543210".repeat(4);
        let body = br#"{"version":1}"#;
        let on_hello = proof(&key, &nonce, "/v1/hello", 200, body);
        assert!(verify(&key, &nonce, "/v1/hello", 200, body, &on_hello));
        for other in ["/capture", "/v1/hello/", "/V1/hello", "", "/flush"] {
            assert!(
                !verify(&key, &nonce, other, 200, body, &on_hello),
                "{other}"
            );
        }
        assert_eq!(
            proof(&key, &nonce, "/capture", 200, body),
            "5e4cc296073f9c10f4df5cbadf517a1a2b727ff4e0f3dcadf7b440cca94559fd"
        );
    }

    #[test]
    fn nonces_are_fresh_lowercase_hex() {
        let a = new_nonce().unwrap();
        assert!(is_hex64(&a));
        assert_ne!(a, new_nonce().unwrap());
        assert!(!is_hex64(&a.to_uppercase().replace(char::is_numeric, "A")));
        assert!(!is_hex64("g".repeat(64).as_str()));
    }
}
