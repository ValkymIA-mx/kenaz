# Spike: draft `KeyPort`, fake keys, and `yubikit` (KEY lane)

M0 throwaway code ([phase 0](../../docs/roadmap/phase-0-spikes.md)), **groundwork for M1**: a draft of the `KeyPort` contract, in-memory fake keys, and the W2 two-key write flow tested against them. Report: [2026-12-07 M0 KeyPort draft](../../docs/reports/2026-12-07-m0-key-port.md).

It complements [`spikes/key`](../key/), which is the phase 0 transport and discovery experiment ([report](../../docs/reports/2026-11-09-m0-key.md)). This spike claims no phase 0 hardware gate: the fake proves logic, not keys. The real `crates/key` and the frozen `KeyPort` contract come in M1.

## Run

From the repository root:

```sh
cargo test --locked --manifest-path spikes/key-port/Cargo.toml              # W2 scenarios against fake keys
cargo run --locked --manifest-path spikes/key-port/Cargo.toml -- demo       # the same flow, printed
cargo run --locked --manifest-path spikes/key-port/Cargo.toml -- detect     # real keys through yubikit (read-only)
```

## What's here

| File | What it is |
|---|---|
| `src/port.rs` | Draft `KeyPort` contract: discovery and device info, `OathPort` (6-digit codes), `FidoPort` (passkey space, PIN tries), the typed errors from the [roadmap](../../docs/roadmap/overview.md#contracts-frozen-in-m1), and storage limits by firmware (25/100 passkeys, 32/64 code accounts) |
| `src/fake.rs` | `FakeKeyPort`: YubiKey 5 and Security Key fakes with any firmware, plug/unplug, full code space, a write that fails as if the key were pulled out, pcscd stopped, scdaemon holding the key |
| `src/flow.rs` | W2 with 6-digit codes, following the [save order decision](../../docs/decisions/2026-11-09-secret-save-order.md): first key → save → spare. 13 tests |
| `src/yubikit_port.rs` | `YubikitPort` over `yubikit = "=1.0.0-beta.0"`: list keys, read device info, list code accounts. **Read-only: nothing is written to a real key.** Opens each USB smart card reader in shared mode (`PcscSmartCardConnection::new(reader, false)`) and never calls `list_devices` or `open_smartcard`, which can kill `scdaemon` without asking (see findings). Smart card discovery only: a FIDO-only Security Key isn't listed yet |

## What the tests cover (no hardware)

Both keys · spare skipped at W1 · spare unplugged · main key full (blocks everything) · spare full (never blocks the main key) · pre-5.7 spare fills at 32 · Security Key spare has no codes · spare pulled out mid-write · main key pulled out mid-write · save fails (stops before the spare, never "both keys") · pcscd not running · scdaemon holds the key · passkey capacity by firmware.

The fake doesn't count as passing the pair flows on hardware (roadmap → hardware test matrix); it proves the logic, not the keys.

## Findings so far (no key yet)

- **`yubikit` builds on Fedora 45** with Rust 1.100.1, default features (`pcsc` + `hid`), no extra system packages beyond the runbook's.
- **Sessions are generic over the transport** (`SmartCardConnection`, `FidoConnection`), so recorded sessions from a real key could later be replayed in CI without hardware.
- **`list_devices` and `open_smartcard` can kill `scdaemon`.** Both reach `PcscSmartCardConnection::open`, whose recovery runs `pkill -9 scdaemon` (or signals `yubikey-agent`) when the card is busy, without asking. `list_devices` also discards the PC/SC error that says why nothing was found. Found in `spikes/key` ([report](../../docs/reports/2026-11-09-m0-key.md)); an earlier version of this spike called both, and now uses direct shared connections instead.
- **"pcscd not running" now comes through.** Listing readers directly (`yubikit::platform::pcsc::list_readers`) keeps the `NoService` error, mapped to `ServiceNotRunning`. Checked with an unreachable socket (`PCSCLITE_CSOCK_NAME=/nonexistent/kenaz-m0-pcsc.sock`): `detect` prints "the smart card service (pcscd) isn't running" and exits 1. That simulates the error; it isn't the real daemon stopped.
- **"Another program holds the key"** arrives as a PC/SC sharing violation (`PcscError::is_sharing_violation`), mapped to `BusyInAnotherProgram`. The error doesn't say which program holds the card; to confirm with GnuPG on a real key.
- **No free-space read for code accounts.** The key doesn't report free OATH space, so the total comes from the firmware (32 or 64) and "used" from the list.
- `detect` with no key plugged in: `pcscd: Running`, `no YubiKey found`.

## When the first YubiKey arrives

Use a dedicated project key only, never a personal one.

1. `detect`: model, serial, firmware, form factor, NFC, enabled applets, code accounts used. Compare with `ykman info`.
2. pcscd really stopped: `sudo systemctl stop pcscd.socket pcscd.service`, run `detect` (expect "the smart card service (pcscd) isn't running"), then `sudo systemctl start pcscd.socket`.
3. scdaemon holding the key: run `gpg --card-status`, then `detect` straight away (expect "another program is using the key", and `scdaemon` still running afterwards: `pgrep scdaemon`). `gpgconf --kill scdaemon` frees it, done by you, not by the app.
4. Then extend, on the test key only: OATH add/calculate/delete, CTAP2 `getInfo` and the passkey list, discovery of the FIDO-only Security Key over HID. The phase 0 applet checks themselves belong to `spikes/key`.
