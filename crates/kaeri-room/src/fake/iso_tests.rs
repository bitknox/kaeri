//! The fake network is one per process, and the FFI room suite runs many tests in one: what a
//! test sets on its fake reaches its own test's engine alone (each has its own runtime).

use std::sync::Arc;

use super::{FakeRoom, open, relays};
use crate::link::Heard;

fn fake_on(rt: &tokio::runtime::Runtime) -> FakeRoom {
    let _entered = rt.enter();
    FakeRoom::start(Arc::new(|| 0))
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

/// A room a device starts goes to its own test's fake, not to the fake another test started
/// after it.
#[test]
fn a_room_started_goes_to_its_own_tests_fake() {
    let (here, there) = (runtime(), runtime());
    let mine = fake_on(&here);
    let theirs = fake_on(&there);
    let _entered = here.enter();
    assert_eq!(relays(), Some(mine.relays()), "on {:?}", theirs.relays());
}

/// One test's links opening as a pool does (none up first) leaves another test's alone.
#[test]
fn a_pool_like_opening_stays_in_its_test() {
    let (here, there) = (runtime(), runtime());
    let mine = fake_on(&here);
    let theirs = fake_on(&there);
    {
        let _entered = here.enter();
        mine.relays_open_like_a_pool();
    }
    let _entered = there.enter();
    let mut link = open(theirs.secret(), &theirs.relays()).unwrap().unwrap();
    let ups: Vec<u32> = std::iter::from_fn(|| link.heard.try_recv().ok())
        .filter_map(|h| match h {
            Heard::Up { relays_up } => Some(relays_up),
            _ => None,
        })
        .collect();
    assert_eq!(ups.first(), Some(&3), "another test's link opened like a pool: {ups:?}");
}
