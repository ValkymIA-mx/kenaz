//! M0 spike: a draft `KeyPort`, a fake key, and a real one over `yubikit`.
//!
//!   key-port demo     W2 code-account flow on fake keys (no hardware)
//!   key-port detect   list real keys through yubikit (read-only)
//!
//! `cargo test` runs the W2 scenarios against the fake.

// Draft contract: parts of it are only used by tests or by later spikes.
#![allow(dead_code)]

mod fake;
mod flow;
mod port;
mod yubikit_port;

use fake::{FakeKey, FakeKeyPort};
use flow::{MemoryStore, add_code_account, precheck};
use port::*;
use yubikit_port::{YubikitPort, pcsc_status};

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("demo") => demo(),
        Some("detect") => detect(),
        _ => {
            eprintln!("usage: key-port demo | detect");
            std::process::exit(2);
        }
    }
}

fn demo() {
    let account = NewOathAccount {
        issuer: Some("GitHub".into()),
        name: "GitHub:ana@example.com".into(),
        secret: b"12345678901234567890".to_vec(),
        digits: 6,
        period: 30,
        touch: false,
    };
    let (main, spare) = (1001, 1002);
    let fw = Firmware(5, 7, 4);

    let scenarios: Vec<(&str, FakeKeyPort, Option<Serial>, bool)> = vec![
        ("both keys plugged in", pair(fw), Some(spare), false),
        (
            "spare skipped at W1",
            FakeKeyPort::new().with(FakeKey::yubikey5(main, fw)),
            None,
            false,
        ),
        (
            "spare unplugged",
            {
                let mut p = pair(fw);
                p.unplug(spare);
                p
            },
            Some(spare),
            false,
        ),
        (
            "spare full",
            FakeKeyPort::new()
                .with(FakeKey::yubikey5(main, fw))
                .with(FakeKey::yubikey5(spare, fw).with_full_oath()),
            Some(spare),
            false,
        ),
        (
            "main full",
            FakeKeyPort::new()
                .with(FakeKey::yubikey5(main, fw).with_full_oath())
                .with(FakeKey::yubikey5(spare, fw)),
            Some(spare),
            false,
        ),
        ("save fails", pair(fw), Some(spare), true),
        (
            "pcscd not running",
            {
                let mut p = pair(fw);
                p.service_running = false;
                p
            },
            Some(spare),
            false,
        ),
    ];

    for (title, mut port, spare, fail_save) in scenarios {
        let mut store = MemoryStore {
            fail_next_save: fail_save,
            ..MemoryStore::default()
        };
        let pre = precheck(&port, main, spare);
        let out = add_code_account(&mut port, &mut store, main, spare, &account);
        println!("{title:<22} precheck {pre:?}\n{:<22} → {out:?}\n", "");
    }

    fn pair(fw: Firmware) -> FakeKeyPort {
        FakeKeyPort::new()
            .with(FakeKey::yubikey5(1001, fw))
            .with(FakeKey::yubikey5(1002, fw))
    }
}

fn detect() {
    println!("smart card service (pcscd): {:?}", pcsc_status());
    let port = YubikitPort;
    let keys = match port.list_keys() {
        Ok(keys) => keys,
        Err(e) => {
            println!("error: {e}  ({e:?})");
            std::process::exit(1);
        }
    };
    if keys.is_empty() {
        println!("no YubiKey found");
        return;
    }
    for k in keys {
        println!(
            "\n{}  serial {}  firmware {}  {}{}",
            k.name,
            k.serial.map_or("unknown".into(), |s| s.to_string()),
            k.firmware,
            k.form_factor,
            if k.nfc { ", NFC" } else { "" },
        );
        println!("  enabled over USB: {:?}", k.applets);
        println!(
            "  storage: {} passkeys, {} code accounts",
            passkey_capacity(k.firmware),
            oath_capacity(k.firmware)
        );
        let Some(serial) = k.serial else { continue };
        match port.oath_space(serial) {
            Ok(space) => println!("  6-digit codes: {} of {} used", space.used, space.total),
            Err(e) => println!("  6-digit codes: {e}  ({e:?})"),
        }
    }
}
