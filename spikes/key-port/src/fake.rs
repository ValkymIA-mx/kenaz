//! In-memory fake keys for tests and demos. No hardware, no pcscd.
//!
//! Each fake can be set up with the firmware, applets and fill level of a
//! real model, plugged in or out, and told to fail its next write, so flows
//! can be tested on every path, including the ones the test hardware can't
//! reach (pre-5.7 limits, YubiKey 5).

use std::collections::BTreeMap;

use crate::port::*;

#[derive(Debug, Clone)]
pub struct FakeKey {
    pub info: KeyInfo,
    pub oath: Vec<(OathAccount, Vec<u8>)>,
    pub passkeys: u32,
    pub fido_pin_tries: u8,
    /// The next write fails as if the key were pulled out mid-write.
    pub fail_next_write: bool,
}

impl FakeKey {
    fn new(serial: Serial, name: &str, firmware: Firmware, applets: Applets) -> Self {
        Self {
            info: KeyInfo {
                serial: Some(serial),
                name: name.to_owned(),
                firmware,
                form_factor: "USB-C keychain".to_owned(),
                nfc: true,
                applets,
            },
            oath: Vec::new(),
            passkeys: 0,
            fido_pin_tries: 8,
            fail_next_write: false,
        }
    }

    pub fn yubikey5(serial: Serial, firmware: Firmware) -> Self {
        let all = Applets {
            oath: true,
            fido2: true,
            piv: true,
            openpgp: true,
            otp: true,
        };
        Self::new(serial, "YubiKey 5C NFC", firmware, all)
    }

    /// Passkeys only: no codes, PIV, OpenPGP or OTP slots.
    pub fn security_key(serial: Serial) -> Self {
        let fido = Applets {
            fido2: true,
            ..Applets::default()
        };
        Self::new(serial, "Security Key C NFC", Firmware(5, 7, 4), fido)
    }

    /// Fills the code space with dummy accounts.
    pub fn with_full_oath(mut self) -> Self {
        let total = oath_capacity(self.info.firmware);
        for i in self.oath.len() as u32..total {
            let account = OathAccount {
                issuer: None,
                name: format!("filler-{i}"),
                touch: false,
            };
            self.oath.push((account, vec![0; 20]));
        }
        self
    }
}

/// A set of fake keys, some plugged in, plus switches for the system errors.
#[derive(Debug, Default)]
pub struct FakeKeyPort {
    keys: BTreeMap<Serial, FakeKey>,
    plugged: Vec<Serial>,
    pub service_running: bool,
    pub busy_in_another_program: bool,
}

impl FakeKeyPort {
    pub fn new() -> Self {
        Self {
            service_running: true,
            ..Self::default()
        }
    }

    /// Adds a key and plugs it in.
    pub fn with(mut self, key: FakeKey) -> Self {
        let serial = key.info.serial.expect("fake keys have serials");
        self.keys.insert(serial, key);
        self.plugged.push(serial);
        self
    }

    pub fn unplug(&mut self, serial: Serial) {
        self.plugged.retain(|s| *s != serial);
    }

    pub fn plug(&mut self, serial: Serial) {
        assert!(self.keys.contains_key(&serial), "unknown fake key {serial}");
        if !self.plugged.contains(&serial) {
            self.plugged.push(serial);
        }
    }

    pub fn key(&self, serial: Serial) -> &FakeKey {
        &self.keys[&serial]
    }

    pub fn key_mut(&mut self, serial: Serial) -> &mut FakeKey {
        self.keys.get_mut(&serial).expect("unknown fake key")
    }

    /// The plugged-in key, after the system-level checks a real call would hit.
    fn reach(&self, serial: Serial) -> KeyResult<&FakeKey> {
        self.system_check()?;
        if !self.plugged.contains(&serial) {
            return Err(KeyError::NotPlugged(serial));
        }
        Ok(&self.keys[&serial])
    }

    fn reach_mut(&mut self, serial: Serial) -> KeyResult<&mut FakeKey> {
        self.reach(serial)?;
        Ok(self.keys.get_mut(&serial).expect("checked above"))
    }

    fn system_check(&self) -> KeyResult<()> {
        if !self.service_running {
            return Err(KeyError::ServiceNotRunning);
        }
        if self.busy_in_another_program {
            return Err(KeyError::BusyInAnotherProgram);
        }
        Ok(())
    }
}

impl KeyPort for FakeKeyPort {
    fn list_keys(&self) -> KeyResult<Vec<KeyInfo>> {
        self.system_check()?;
        Ok(self
            .plugged
            .iter()
            .map(|s| self.keys[s].info.clone())
            .collect())
    }
}

impl OathPort for FakeKeyPort {
    fn oath_list(&self, serial: Serial) -> KeyResult<Vec<OathAccount>> {
        let key = self.reach(serial)?;
        if !key.info.applets.oath {
            return Err(KeyError::AppletMissing("6-digit codes"));
        }
        Ok(key.oath.iter().map(|(a, _)| a.clone()).collect())
    }

    fn oath_add(&mut self, serial: Serial, account: &NewOathAccount) -> KeyResult<()> {
        let key = self.reach_mut(serial)?;
        if !key.info.applets.oath {
            return Err(KeyError::AppletMissing("6-digit codes"));
        }
        if std::mem::take(&mut key.fail_next_write) {
            return Err(KeyError::Other("key removed during write (fake)".into()));
        }
        let listed = OathAccount {
            issuer: account.issuer.clone(),
            name: account.name.clone(),
            touch: account.touch,
        };
        // Writing an existing name overwrites it, as on a real key.
        if let Some(slot) = key.oath.iter_mut().find(|(a, _)| a.name == account.name) {
            *slot = (listed, account.secret.clone());
            return Ok(());
        }
        if key.oath.len() as u32 >= oath_capacity(key.info.firmware) {
            return Err(KeyError::Full);
        }
        key.oath.push((listed, account.secret.clone()));
        Ok(())
    }

    fn oath_delete(&mut self, serial: Serial, name: &str) -> KeyResult<()> {
        let key = self.reach_mut(serial)?;
        key.oath.retain(|(a, _)| a.name != name);
        Ok(())
    }
}

impl FidoPort for FakeKeyPort {
    fn fido_pin_tries_left(&self, serial: Serial) -> KeyResult<u8> {
        Ok(self.reach(serial)?.fido_pin_tries)
    }

    fn passkey_space(&self, serial: Serial) -> KeyResult<Space> {
        let key = self.reach(serial)?;
        Ok(Space {
            used: key.passkeys,
            total: passkey_capacity(key.info.firmware),
        })
    }
}
