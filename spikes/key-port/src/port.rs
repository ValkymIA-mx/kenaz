//! Draft of the `KeyPort` contract (roadmap: frozen in M1).
//!
//! Everything above this module (CORE, UI) talks to keys only through these
//! traits, so it can run against the in-memory fake while the real
//! `yubikit` implementation is still being proven on hardware.
//!
//! Draft scope: discovery and device info, 6-digit code accounts (OATH),
//! and the passkey reads the storage rules need (FIDO2). PIV, OpenPGP and
//! OTP slots get their own sub-traits later.

use std::fmt;

/// A key's serial number, which is how the app recognises the same key
/// when it is unplugged and plugged in again.
pub type Serial = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Firmware(pub u8, pub u8, pub u8);

impl Firmware {
    /// Firmware 5.7 raised the on-key storage (IDEA.md → Key storage limits).
    pub fn has_large_storage(self) -> bool {
        self >= Firmware(5, 7, 0)
    }
}

impl fmt::Display for Firmware {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Which parts of the key are enabled over USB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Applets {
    pub oath: bool,
    pub fido2: bool,
    pub piv: bool,
    pub openpgp: bool,
    pub otp: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    /// `None` when the key doesn't report one (some Security Key models).
    pub serial: Option<Serial>,
    pub name: String,
    pub firmware: Firmware,
    pub form_factor: String,
    pub nfc: bool,
    pub applets: Applets,
}

/// Used and total spaces for something stored on the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    pub used: u32,
    pub total: u32,
}

impl Space {
    pub fn left(self) -> u32 {
        self.total.saturating_sub(self.used)
    }
    pub fn is_full(self) -> bool {
        self.left() == 0
    }
}

/// 6-digit code accounts a key can hold, by firmware (IDEA.md table).
pub fn oath_capacity(fw: Firmware) -> u32 {
    if fw.has_large_storage() { 64 } else { 32 }
}

/// Passkeys a key can hold, by firmware (IDEA.md table).
pub fn passkey_capacity(fw: Firmware) -> u32 {
    if fw.has_large_storage() { 100 } else { 25 }
}

/// One 6-digit code account as listed on a key (no secret: it can't be read back).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OathAccount {
    pub issuer: Option<String>,
    pub name: String,
    pub touch: bool,
}

/// What it takes to write a 6-digit code account to a key.
/// Spike only: the real type keeps `secret` in a zeroizing buffer.
#[derive(Clone, PartialEq, Eq)]
pub struct NewOathAccount {
    pub issuer: Option<String>,
    pub name: String,
    pub secret: Vec<u8>,
    pub digits: u8,
    pub period: u32,
    pub touch: bool,
}

impl fmt::Debug for NewOathAccount {
    // Never print the secret, not even in debug output.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("NewOathAccount")
            .field("issuer", &self.issuer)
            .field("name", &self.name)
            .field("secret", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// Errors the UI turns into plain-language screens (roadmap → `KeyPort` contract).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// Something is plugged in, but it isn't a YubiKey.
    NotYubiKey,
    /// Another program (usually GnuPG's scdaemon) holds the key.
    BusyInAnotherProgram,
    /// The smart card service (pcscd) isn't running.
    ServiceNotRunning,
    /// The user isn't allowed to open the key's device file.
    NoPermission,
    /// The key the flow needs isn't plugged in.
    NotPlugged(Serial),
    /// This key model doesn't have the feature (e.g. codes on a Security Key).
    AppletMissing(&'static str),
    /// Wrong PIN; `tries_left` drives the "careful" warnings (W7).
    WrongPin { tries_left: u8 },
    /// No space left for another entry of this kind.
    Full,
    /// Anything else, kept as text for the advanced details view.
    Other(String),
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotYubiKey => write!(f, "not a YubiKey"),
            Self::BusyInAnotherProgram => write!(f, "another program is using the key"),
            Self::ServiceNotRunning => write!(f, "the smart card service (pcscd) isn't running"),
            Self::NoPermission => write!(f, "no permission to open the key"),
            Self::NotPlugged(s) => write!(f, "key {s} isn't plugged in"),
            Self::AppletMissing(a) => write!(f, "this key has no {a}"),
            Self::WrongPin { tries_left } => write!(f, "wrong PIN, {tries_left} tries left"),
            Self::Full => write!(f, "no space left on the key"),
            Self::Other(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for KeyError {}

pub type KeyResult<T> = Result<T, KeyError>;

/// Discovery: which keys are plugged in right now.
/// (Hotplug events come later; the spike polls.)
pub trait KeyPort {
    fn list_keys(&self) -> KeyResult<Vec<KeyInfo>>;

    fn find(&self, serial: Serial) -> KeyResult<KeyInfo> {
        self.list_keys()?
            .into_iter()
            .find(|k| k.serial == Some(serial))
            .ok_or(KeyError::NotPlugged(serial))
    }
}

/// 6-digit code accounts (OATH).
pub trait OathPort: KeyPort {
    fn oath_list(&self, serial: Serial) -> KeyResult<Vec<OathAccount>>;
    fn oath_add(&mut self, serial: Serial, account: &NewOathAccount) -> KeyResult<()>;
    fn oath_delete(&mut self, serial: Serial, name: &str) -> KeyResult<()>;

    /// Used and total code spaces. The key doesn't report free OATH space,
    /// so the total comes from the firmware.
    fn oath_space(&self, serial: Serial) -> KeyResult<Space> {
        let info = self.find(serial)?;
        let used = self.oath_list(serial)?.len() as u32;
        Ok(Space {
            used,
            total: oath_capacity(info.firmware),
        })
    }
}

/// Passkey reads the storage rules and W7 need (FIDO2).
pub trait FidoPort: KeyPort {
    fn fido_pin_tries_left(&self, serial: Serial) -> KeyResult<u8>;
    fn passkey_space(&self, serial: Serial) -> KeyResult<Space>;
}
