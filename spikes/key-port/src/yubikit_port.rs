//! `KeyPort` over the real `yubikit` crate (1.0.0-beta.0).
//!
//! Read-only in this spike: discovery, device info and listing 6-digit code
//! accounts. Writes and the passkey reads come after these reads are proven
//! on a real key (phase 0: "one real operation per applet").

use yubikit::core::Transport;
use yubikit::device::DeviceError;
use yubikit::management::{Capability, DeviceInfo, UsbInterface};
use yubikit::oath::OathSession;
use yubikit::platform::device::{LocalYubiKeyDevice, list_devices};

use crate::port::*;

pub struct YubikitPort;

/// What the smart card service said, checked separately because
/// `yubikit::platform::device::list_devices` swallows "service not running"
/// and reports it the same as "no key plugged in".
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

fn map_device_error(e: DeviceError) -> KeyError {
    match e {
        DeviceError::NotYubiKey => KeyError::NotYubiKey,
        DeviceError::InUse => KeyError::BusyInAnotherProgram,
        // yubikit returns this for a PC/SC sharing violation when opening the
        // smart card, which is what scdaemon holding the key looks like.
        // To confirm on hardware (phase 0 scdaemon item).
        DeviceError::CcidUnavailable => KeyError::BusyInAnotherProgram,
        other => KeyError::Other(other.to_string()),
    }
}

fn has(caps: Capability, which: Capability) -> bool {
    caps.0 & which.0 != 0
}

fn key_info(name: String, info: &DeviceInfo) -> KeyInfo {
    let usb = info
        .config
        .enabled_capabilities
        .get(&Transport::Usb)
        .copied()
        .unwrap_or(Capability::NONE);
    let v = info.version;
    KeyInfo {
        serial: info.serial,
        name,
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
    fn devices(&self) -> KeyResult<Vec<LocalYubiKeyDevice>> {
        let all = UsbInterface::CCID | UsbInterface::OTP | UsbInterface::FIDO;
        let devices = list_devices(all).map_err(map_device_error)?;
        // Nothing found and pcscd down: say so, instead of "no key".
        // (A Security Key is found over HID even without pcscd.)
        if devices.is_empty() && pcsc_status() == PcscStatus::NotRunning {
            return Err(KeyError::ServiceNotRunning);
        }
        Ok(devices)
    }

    fn device(&self, serial: Serial) -> KeyResult<LocalYubiKeyDevice> {
        self.devices()?
            .into_iter()
            .find(|d| d.info().serial == Some(serial))
            .ok_or(KeyError::NotPlugged(serial))
    }
}

impl KeyPort for YubikitPort {
    fn list_keys(&self) -> KeyResult<Vec<KeyInfo>> {
        Ok(self
            .devices()?
            .iter()
            .map(|d| key_info(d.name(), d.info()))
            .collect())
    }
}

impl OathPort for YubikitPort {
    fn oath_list(&self, serial: Serial) -> KeyResult<Vec<OathAccount>> {
        let dev = self.device(serial)?;
        if !key_info(dev.name(), dev.info()).applets.oath {
            return Err(KeyError::AppletMissing("6-digit codes"));
        }
        let conn = dev.open_smartcard().map_err(map_device_error)?;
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
