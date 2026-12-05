//! A late seat asked for by one test's engine is taken by that engine's playback alone, never
//! by another test's playback of the same episode in the same process.

use super::{seat_late, testing_seat_late};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

#[test]
fn a_late_seat_goes_to_the_engine_that_asked() {
    let (here, there) = (runtime(), runtime());
    {
        let _entered = here.enter();
        testing_seat_late(900_001, "9", 500);
    }
    {
        let _entered = there.enter();
        assert_eq!(seat_late(900_001, "9"), None, "another engine took it");
    }
    let _entered = here.enter();
    assert!(seat_late(900_001, "9").is_some(), "the engine that asked lost it");
}
