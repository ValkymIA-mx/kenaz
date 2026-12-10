# PIV certificate library (D4)

**Date:** 2026-12-07
**Status:** accepted

## Decision

- **Kenaz builds PIV certificates with RustCrypto's `x509-cert`** (0.3.1, `builder` feature), with keys from `p256` (0.14).
- `rcgen` is not used.

## Why

Checked in the M0 spike (`spikes/piv-cert/`, 2026-12-07): the same certificate (P-256 key made in memory, self-signed, `CN=Ana Pérez`, 10 years, key usage "digital signature") built with both libraries.

| | `rcgen` 0.14.12 | `x509-cert` 0.3.1 |
|---|---|---|
| Well formed, valid signature, key matches, SSH public key (openssl, ssh-keygen) | Pass | Pass |
| Name with accents | UTF-8 | UTF-8 |
| Code | ~20 lines | ~45 lines (own self-signed profile) |
| Crypto libraries | Adds `ring` | Same versions `yubikit` already uses (`p256` 0.14, `ecdsa` 0.17, `sha2` 0.11, `spki`/`der` 0.8) |
| Key wiped from memory | Optional `zeroize` feature | Built in (`SecretKey` zeroizes on drop) |

Both certificates are equivalent; the deciding points are one crypto stack instead of two and zeroizing keys by default.

## Consequences

- `crates/vault` keeps a small self-signed profile (issuer = subject, key usage only), since `x509-cert` 0.3 has no ready-made one.
- `sha2` needs its `oid` feature for certificate signing.
- Not yet checked: SSH sign-in and computer sign-in with the certificate on a YubiKey (needs hardware), and the e.firma certificate import (W13), which reuses SAT's certificate and only needs parsing.
- Upgrades of `x509-cert` follow `yubikit`'s RustCrypto versions, so both stay on the same stack.