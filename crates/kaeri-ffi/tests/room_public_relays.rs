//! The Fixtures apps' cross-device session switch ([`testing_room_public_relays`]): a testing
//! engine's rooms on the relays and spares a release has. Its own test binary, since the switch
//! stays on for the process.

#![cfg(all(feature = "testing", feature = "room"))]

use std::{sync::Arc, time::Duration};

use kaeri_ffi::{FfiDirs, FfiEngine, FfiHost, FfiStart, testing_room_public_relays};
use kaeri_model::{
    command::Command,
    event::Event,
    room::{DEFAULT_RELAYS, RoomCommand, RoomRelaySettings, SPARE_RELAYS},
};

struct Quiet;

impl FfiHost for Quiet {
    fn open_url(&self, _url: String) -> bool {
        false
    }
    fn notify(&self, _title: String, _body: String) {}
    fn secret_get(&self, _id: String) -> Option<String> {
        None
    }
    fn secret_set(&self, _id: String, _value: String) -> bool {
        false
    }
    fn secret_delete(&self, _id: String) -> bool {
        true
    }
}

fn relay_settings(engine: &Arc<FfiEngine>) -> RoomRelaySettings {
    engine.send(Command::Room(RoomCommand::LoadRelays));
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        for event in futures::executor::block_on(engine.next_events()) {
            if let Event::RoomRelays(settings) = event {
                return settings;
            }
        }
    }
    panic!("no RoomRelays");
}

#[test]
fn the_session_switch_puts_a_testing_engines_rooms_on_the_release_relays() {
    let root = tempfile::tempdir().expect("a temp dir");
    let dir = |name: &str| root.path().join(name).display().to_string();
    let dirs = FfiDirs { config: dir("config"), data: dir("data"), cache: dir("cache") };
    let engine = FfiEngine::start_testing(dirs, Arc::new(Quiet), FfiStart::default())
        .expect("the engine starts");

    let before = relay_settings(&engine);
    assert!(before.spares.iter().all(|r| r.ends_with(".example")), "{before:?}");
    assert!(before.defaults.iter().all(|r| r.ends_with(".example")), "{before:?}");

    testing_room_public_relays();
    let after = relay_settings(&engine);
    let real = |list: &[&str]| list.iter().map(|r| (*r).to_owned()).collect::<Vec<_>>();
    assert_eq!(after.defaults, real(&DEFAULT_RELAYS));
    assert_eq!(after.default_spares, real(&SPARE_RELAYS));
    assert_eq!(after.spares, real(&SPARE_RELAYS));
}
