//! W2 with 6-digit codes: put one code account on both keys.
//!
//! Follows the accepted save order
//! (docs/decisions/2026-11-09-secret-save-order.md):
//! first key → save to the secrets file → second key → wipe.
//! The point of the spike is that this logic runs and is tested with no
//! hardware at all, against `FakeKeyPort`.

use crate::port::*;

/// Stand-in for VAULT's `SecretsStore`: only what this flow needs.
pub trait SecretsStore {
    /// Saves the secret. `Ok` means the save has committed.
    fn save_oath(&mut self, account: &NewOathAccount) -> Result<(), String>;
}

/// Why the spare doesn't have the account yet. W4 can finish all of these
/// from the secrets file, because the save committed first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpareGap {
    /// The user skipped the spare at W1.
    NoSpare,
    /// The spare isn't plugged in right now.
    NotPlugged,
    /// The spare has no code space left ("spare missing: no room").
    NoRoom,
    /// The write to the spare failed (key pulled out, other error).
    WriteFailed(KeyError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// On both keys and saved.
    BothKeys,
    /// On the main key and saved; the spare is a checklist item for W4.
    SpareMissing(SpareGap),
    /// On the main key, but the save didn't commit. The secret is still in
    /// memory: the app asks for the spare right away and retries the save,
    /// and never shows the account as on both keys.
    SaveFailed(String),
    /// Nothing was written or saved.
    NotWritten(KeyError),
}

/// Checked before anything is written, so the user can make room first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Precheck {
    Ok,
    /// The first key is full: the write is blocked.
    MainFull,
    /// The spare is full: the user is told now, and can go on anyway.
    SpareFull,
}

pub fn precheck(port: &impl OathPort, main: Serial, spare: Option<Serial>) -> KeyResult<Precheck> {
    if port.oath_space(main)?.is_full() {
        return Ok(Precheck::MainFull);
    }
    // A spare that isn't plugged in is checked by its last-known counts in
    // the real app (stored with the non-secret state); not modelled here.
    if let Some(spare) = spare
        && let Ok(space) = port.oath_space(spare)
        && space.is_full()
    {
        return Ok(Precheck::SpareFull);
    }
    Ok(Precheck::Ok)
}

pub fn add_code_account(
    port: &mut impl OathPort,
    store: &mut impl SecretsStore,
    main: Serial,
    spare: Option<Serial>,
    account: &NewOathAccount,
) -> Outcome {
    // 1. First key. A full first key stops here: nothing written or saved.
    match port.oath_space(main) {
        Ok(space) if space.is_full() => return Outcome::NotWritten(KeyError::Full),
        Ok(_) => {}
        Err(e) => return Outcome::NotWritten(e),
    }
    if let Err(e) = port.oath_add(main, account) {
        return Outcome::NotWritten(e);
    }

    // 2. Save, before touching the spare.
    if let Err(e) = store.save_oath(account) {
        return Outcome::SaveFailed(e);
    }

    // 3. Spare. From here on nothing can be lost: W4 finishes it from the file.
    let Some(spare) = spare else {
        return Outcome::SpareMissing(SpareGap::NoSpare);
    };
    match port.oath_space(spare) {
        Err(KeyError::NotPlugged(_)) => return Outcome::SpareMissing(SpareGap::NotPlugged),
        Err(e) => return Outcome::SpareMissing(SpareGap::WriteFailed(e)),
        Ok(space) if space.is_full() => return Outcome::SpareMissing(SpareGap::NoRoom),
        Ok(_) => {}
    }
    match port.oath_add(spare, account) {
        Ok(()) => Outcome::BothKeys,
        Err(KeyError::NotPlugged(_)) => Outcome::SpareMissing(SpareGap::NotPlugged),
        Err(KeyError::Full) => Outcome::SpareMissing(SpareGap::NoRoom),
        Err(e) => Outcome::SpareMissing(SpareGap::WriteFailed(e)),
    }
    // 4. The caller drops `account`; the real type zeroizes on drop.
}

/// In-memory store for tests and the demo.
#[derive(Debug, Default)]
pub struct MemoryStore {
    pub saved: Vec<String>,
    pub fail_next_save: bool,
}

impl SecretsStore for MemoryStore {
    fn save_oath(&mut self, account: &NewOathAccount) -> Result<(), String> {
        if std::mem::take(&mut self.fail_next_save) {
            return Err("disk full (fake)".into());
        }
        self.saved.push(account.name.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeKey, FakeKeyPort};

    const MAIN: Serial = 1001;
    const SPARE: Serial = 1002;
    const NEW_FW: Firmware = Firmware(5, 7, 4);
    const OLD_FW: Firmware = Firmware(5, 4, 3);

    fn github() -> NewOathAccount {
        NewOathAccount {
            issuer: Some("GitHub".into()),
            name: "GitHub:ana@example.com".into(),
            secret: b"12345678901234567890".to_vec(),
            digits: 6,
            period: 30,
            touch: false,
        }
    }

    fn pair() -> FakeKeyPort {
        FakeKeyPort::new()
            .with(FakeKey::yubikey5(MAIN, NEW_FW))
            .with(FakeKey::yubikey5(SPARE, NEW_FW))
    }

    fn on(port: &FakeKeyPort, serial: Serial) -> bool {
        port.key(serial)
            .oath
            .iter()
            .any(|(a, _)| a.name == github().name)
    }

    #[test]
    fn both_keys_plugged() {
        let (mut port, mut store) = (pair(), MemoryStore::default());
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert_eq!(out, Outcome::BothKeys);
        assert!(on(&port, MAIN) && on(&port, SPARE));
        assert_eq!(store.saved, [github().name]);
    }

    #[test]
    fn spare_skipped_at_w1() {
        let mut port = FakeKeyPort::new().with(FakeKey::yubikey5(MAIN, NEW_FW));
        let mut store = MemoryStore::default();
        let out = add_code_account(&mut port, &mut store, MAIN, None, &github());
        assert_eq!(out, Outcome::SpareMissing(SpareGap::NoSpare));
        assert_eq!(store.saved.len(), 1, "saved, so W4 can finish it later");
    }

    #[test]
    fn spare_not_plugged_in() {
        let (mut port, mut store) = (pair(), MemoryStore::default());
        port.unplug(SPARE);
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert_eq!(out, Outcome::SpareMissing(SpareGap::NotPlugged));
        assert!(on(&port, MAIN) && !on(&port, SPARE));
        assert_eq!(store.saved.len(), 1);
    }

    #[test]
    fn full_main_key_blocks_everything() {
        let mut port = FakeKeyPort::new()
            .with(FakeKey::yubikey5(MAIN, NEW_FW).with_full_oath())
            .with(FakeKey::yubikey5(SPARE, NEW_FW));
        let mut store = MemoryStore::default();
        assert_eq!(precheck(&port, MAIN, Some(SPARE)), Ok(Precheck::MainFull));
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert_eq!(out, Outcome::NotWritten(KeyError::Full));
        assert!(!on(&port, SPARE) && store.saved.is_empty());
    }

    #[test]
    fn full_spare_never_blocks_the_main_key() {
        let mut port = FakeKeyPort::new()
            .with(FakeKey::yubikey5(MAIN, NEW_FW))
            .with(FakeKey::yubikey5(SPARE, NEW_FW).with_full_oath());
        let mut store = MemoryStore::default();
        assert_eq!(precheck(&port, MAIN, Some(SPARE)), Ok(Precheck::SpareFull));
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert_eq!(out, Outcome::SpareMissing(SpareGap::NoRoom));
        assert!(on(&port, MAIN));
        assert_eq!(store.saved.len(), 1);
    }

    #[test]
    fn old_firmware_spare_fills_at_32() {
        // A pair is limited by its smaller key: 5.7 main (64) + 5.4 spare (32).
        let mut port = FakeKeyPort::new()
            .with(FakeKey::yubikey5(MAIN, NEW_FW))
            .with(FakeKey::yubikey5(SPARE, OLD_FW).with_full_oath());
        assert_eq!(port.oath_space(SPARE).unwrap().total, 32);
        assert_eq!(port.oath_space(MAIN).unwrap().total, 64);
        let out = add_code_account(
            &mut port,
            &mut MemoryStore::default(),
            MAIN,
            Some(SPARE),
            &github(),
        );
        assert_eq!(out, Outcome::SpareMissing(SpareGap::NoRoom));
    }

    #[test]
    fn security_key_spare_has_no_codes() {
        let mut port = FakeKeyPort::new()
            .with(FakeKey::yubikey5(MAIN, NEW_FW))
            .with(FakeKey::security_key(SPARE));
        let out = add_code_account(
            &mut port,
            &mut MemoryStore::default(),
            MAIN,
            Some(SPARE),
            &github(),
        );
        assert_eq!(
            out,
            Outcome::SpareMissing(SpareGap::WriteFailed(KeyError::AppletMissing(
                "6-digit codes"
            )))
        );
    }

    #[test]
    fn spare_pulled_out_mid_write() {
        let (mut port, mut store) = (pair(), MemoryStore::default());
        port.key_mut(SPARE).fail_next_write = true;
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert!(matches!(
            out,
            Outcome::SpareMissing(SpareGap::WriteFailed(_))
        ));
        assert_eq!(store.saved.len(), 1, "already saved, nothing lost");
    }

    #[test]
    fn main_key_pulled_out_mid_write() {
        let (mut port, mut store) = (pair(), MemoryStore::default());
        port.key_mut(MAIN).fail_next_write = true;
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert!(matches!(out, Outcome::NotWritten(_)));
        assert!(store.saved.is_empty() && !on(&port, SPARE));
    }

    #[test]
    fn failed_save_stops_before_the_spare() {
        let (mut port, mut store) = (pair(), MemoryStore::default());
        store.fail_next_save = true;
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert!(matches!(out, Outcome::SaveFailed(_)));
        assert!(
            on(&port, MAIN) && !on(&port, SPARE),
            "never 'both keys' while saved nowhere"
        );
    }

    #[test]
    fn pcscd_not_running() {
        let (mut port, mut store) = (pair(), MemoryStore::default());
        port.service_running = false;
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert_eq!(out, Outcome::NotWritten(KeyError::ServiceNotRunning));
    }

    #[test]
    fn scdaemon_holds_the_key() {
        let (mut port, mut store) = (pair(), MemoryStore::default());
        port.busy_in_another_program = true;
        let out = add_code_account(&mut port, &mut store, MAIN, Some(SPARE), &github());
        assert_eq!(out, Outcome::NotWritten(KeyError::BusyInAnotherProgram));
    }

    #[test]
    fn passkey_capacity_follows_firmware() {
        let port = FakeKeyPort::new()
            .with(FakeKey::yubikey5(MAIN, NEW_FW))
            .with(FakeKey::yubikey5(SPARE, OLD_FW));
        assert_eq!(port.passkey_space(MAIN).unwrap().total, 100);
        assert_eq!(port.passkey_space(SPARE).unwrap().total, 25);
        assert_eq!(port.fido_pin_tries_left(MAIN).unwrap(), 8);
    }
}
