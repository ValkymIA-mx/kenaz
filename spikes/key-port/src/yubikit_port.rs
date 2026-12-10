//! `KeyPort` over the real `yubikit` crate (1.0.0-beta.0).
//!
//! Read-only in this spike: discovery, device info and listing 6-digit code
//! accounts. Writes and the passkey reads come after these reads are proven
//! on a real key (phase 0: "one real operation per applet").
//!
//! **Never call `list_devices` or `open_smartcard` here.** Both reach
//! `PcscSmartCardConnection::open`, whose automatic recovery can run
//! `pkill -9 scdaemon` (or signal `yubikey-agent`) without asking, and
//! `list_devices` also discards the PC/SC error that says why nothing was
//! found. Finding from `spikes/key` (docs/reports/2026-11-09-m0-key.md).
//! This module lists the readers itself and opens each one in shared mode
//! with `PcscSmartCardConnection::new(reader, false)`, which keeps the
//! original error and never touches other programs.
//!
//! Scope: smart card (CCID) discovery only, so a FIDO-only Security Key
//! isn't listed yet (it has no smart card interface).

use yubikit::core::Transport;
use yubikit::device::{DeviceError, get_name, read_info_ccid};
use yubikit::management::{Capability, DeviceInfo};
use yubikit::oath::OathSession;
use yubikit::platform::pcsc::{PcscError, PcscSmartCardConnection, is_reader_usb, list_readers};

use crate::port::*;

pub struct YubikitPort;

/// What the smart card service said, for the `detect` printout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PcscStatus {
    Running,
    NotRunning,
    Other(String),
}

pub fn pcsc_status() -> PcscStatus {
    match pcsc::Context::establish(pcsc::Scope::User) {
        Ok(_) => PcscStatus::Running,
        Err(pcsc::Error::NoService) | Err(pcsc::Error::ServiceStopped) => PcscStatus::NotRunning,
        Err(e) => PcscStatus::Other(e.to_string()),
    }
}

fn map_pcsc_error(e: PcscError) -> KeyError {
    if e.is_sharing_violation() {
        // Another program holds the card, usually GnuPG's scdaemon. The
        // sharing error alone doesn't say which program; to confirm on a key.
        return KeyError::BusyInAnotherProgram;
    }
    match e {
        PcscError::Pcsc(pcsc::Error::NoService | pcsc::Error::ServiceStopped) => {
            KeyError::ServiceNotRunning
        }
        other => KeyError::Other(other.to_string()),
    }
}

fn map_device_error(e: DeviceError) -> KeyError {
    match e {
        DeviceError::NotYubiKey => KeyError::NotYubiKey,
        DeviceError::InUse => KeyError::BusyInAnotherProgram,
        other => KeyError::Other(other.to_string()),
    }
}

fn has(caps: Capability, which: Capability) -> bool {
    caps.0 & which.0 != 0
}

fn key_info(info: &DeviceInfo) -> KeyInfo {
    let usb = info
        .config
        .enabled_capabilities
        .get(&Transport::Usb)
        .copied()
        .unwrap_or(Capability::NONE);
    let v = info.version;
    KeyInfo {
        serial: info.serial,
        name: get_name(info),
        firmware: Firmware(v.0, v.1, v.2),
        form_factor: format!("{:?}", info.form_factor),
        nfc: info.supported_capabilities.contains_key(&Transport::Nfc),
        applets: Applets {
            oath: has(usb, Capability::OATH),
            fido2: has(usb, Capability::FIDO2),
            piv: has(usb, Capability::PIV),
            openpgp: has(usb, Capability::OPENPGP),
            otp: has(usb, Capability::OTP),
        },
    }
}

impl YubikitPort {
    /// USB smart card readers that belong to a YubiKey. A stopped pcscd
    /// comes back as `ServiceNotRunning`, not as an empty list.
    fn usb_readers(&self) -> KeyResult<Vec<String>> {
        Ok(list_readers()
            .map_err(map_pcsc_error)?
            .into_iter()
            .filter(|r| is_reader_usb(r))
            .collect())
    }

    /// Opens one reader in shared mode and reads the key's device info.
    /// Returns the connection too, so the caller can keep using it.
    fn open(&self, reader: &str) -> KeyResult<(DeviceInfo, PcscSmartCardConnection)> {
        let conn = PcscSmartCardConnection::new(reader, false).map_err(map_pcsc_error)?;
        read_info_ccid(conn, None).map_err(map_device_error)
    }

    /// The open connection to the key with this serial.
    fn connect(&self, serial: Serial) -> KeyResult<(DeviceInfo, PcscSmartCardConnection)> {
        for reader in self.usb_readers()? {
            let (info, conn) = self.open(&reader)?;
            if info.serial == Some(serial) {
                return Ok((info, conn));
            }
        }
        Err(KeyError::NotPlugged(serial))
    }
}

impl KeyPort for YubikitPort {
    fn list_keys(&self) -> KeyResult<Vec<KeyInfo>> {
        self.usb_readers()?
            .iter()
            .map(|reader| self.open(reader).map(|(info, _)| key_info(&info)))
            .collect()
    }
}

impl OathPort for YubikitPort {
    fn oath_list(&self, serial: Serial) -> KeyResult<Vec<OathAccount>> {
        let (info, conn) = self.connect(serial)?;
        if !key_info(&info).applets.oath {
            return Err(KeyError::AppletMissing("6-digit codes"));
        }
        let mut session =
            OathSession::new(conn).map_err(|(e, _)| KeyError::Other(e.to_string()))?;
        let creds = session
            .list_credentials()
            .map_err(|e| KeyError::Other(e.to_string()))?;
        Ok(creds
            .into_iter()
            .map(|c| OathAccount {
                issuer: c.issuer,
                name: c.name,
                touch: c.touch_required.unwrap_or(false),
            })
            .collect())
    }

    fn oath_add(&mut self, _serial: Serial, _account: &NewOathAccount) -> KeyResult<()> {
        Err(KeyError::Other(
            "writes aren't wired to real keys in this spike".into(),
        ))
    }

    fn oath_delete(&mut self, _serial: Serial, _name: &str) -> KeyResult<()> {
        Err(KeyError::Other(
            "writes aren't wired to real keys in this spike".into(),
        ))
    }
}
