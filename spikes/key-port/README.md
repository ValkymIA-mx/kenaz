# Spike: draft `KeyPort`, fake keys, and `yubikit` (KEY lane)

M0 throwaway code ([phase 0](../../docs/roadmap/phase-0-spikes.md)). It lets key-dependent work start before the test YubiKeys arrive, and is ready to run on the first one that does. The real `crates/key` and the frozen `KeyPort` contract come in M1.

## Run

```sh
cargo test                       # W2 code-account scenarios against fake keys
cargo run -- demo                # the same flow, printed
cargo run -- detect              # real keys through yubikit (read-only)
```

## What's here

| File | What it is |
|---|---|
| `src/port.rs` | Draft `KeyPort` contract: discovery and device info, `OathPort` (6-digit codes), `FidoPort` (passkey space, PIN tries), the typed errors from the [roadmap](../../docs/roadmap/overview.md#contracts-frozen-in-m1), and storage limits by firmware (25/100 passkeys, 32/64 code accounts) |
| `src/fake.rs` | `FakeKeyPort`: YubiKey 5 and Security Key fakes with any firmware, plug/unplug, full code space, a write that fails as if the key were pulled out, pcscd stopped, scdaemon holding the key |
| `src/flow.rs` | W2 with 6-digit codes, following the [save order decision](../../docs/decisions/2026-11-09-secret-save-order.md): first key → save → spare. 13 tests |
| `src/yubikit_port.rs` | `YubikitPort` over `yubikit = "=1.0.0-beta.0"`: list keys, read device info, list code accounts. **Read-only: nothing is written to a real key** |

## What the tests cover (no hardware)

Both keys · spare skipped at W1 · spare unplugged · main key full (blocks everything) · spare full (never blocks the main key) · pre-5.7 spare fills at 32 · Security Key spare has no codes · spare pulled out mid-write · main key pulled out mid-write · save fails (stops before the spare, never "both keys") · pcscd not running · scdaemon holds the key · passkey capacity by firmware.

The fake doesn't count as passing the pair flows on hardware (roadmap → hardware test matrix); it proves the logic, not the keys.

## Findings so far (no key yet)

- **`yubikit` builds on Fedora 45** with Rust 1.100.1, default features (`pcsc` + `hid`), no extra system packages beyond the runbook's.
- **Sessions are generic over the transport** (`SmartCardConnection`, `FidoConnection`), so recorded sessions from a real key could later be replayed in CI without hardware.
- **"pcscd not running" looks like "no key".** `list_devices` ignores the error from listing smart card readers. The spike asks PC/SC directly (`pcsc::Context::establish`) and reports `ServiceNotRunning` when nothing is found and the service is down. Not yet seen live (needs `sudo` to stop the service, see below).
- **"Another program holds the key"** comes back from `yubikit` as `DeviceError::CcidUnavailable` (it maps PC/SC sharing violations to that when opening the smart card). The spike maps it to `BusyInAnotherProgram`; to confirm with scdaemon on a real key.
- **No free-space read for code accounts.** The key doesn't report free OATH space, so the total comes from the firmware (32 or 64) and "used" from the list.
- `detect` with no key plugged in: `pcscd: Running`, `no YubiKey found`.

## When the first YubiKey arrives

1. `cargo run -- detect`: model, serial, firmware, form factor, NFC, enabled applets, code accounts used. Compare with `ykman info`.
2. pcscd stopped: `sudo systemctl stop pcscd.socket pcscd.service`, run `detect` (expect "the smart card service (pcscd) isn't running"), then `sudo systemctl start pcscd.socket`.
3. scdaemon holding the key: run `gpg --card-status`, then `detect` straight away (expect "another program is using the key"); `gpgconf --kill scdaemon` frees it.
4. Then extend: OATH add/calculate/delete, CTAP2 `getInfo` and the passkey list, PIV and OpenPGP imports, OTP slots (phase 0 KEY list), writing to the test key only.
