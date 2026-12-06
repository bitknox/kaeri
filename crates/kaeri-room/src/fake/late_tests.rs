//! The fake's delays (session F88c): answers a device sends together each come one delay late,
//! as answers sent together over a relay do, not one after another.

use std::{sync::Arc, time::Duration};

use super::{FakeRoom, open};
use crate::link::{Heard, Out};
use crate::room::Room;
use crate::wire::{Body, Message, Status, VERSION};

/// Two answers sent back to back with `device_answers_late` at 1.5 s both arrive 1.5 s after
/// they went: queued in the sender's one send task, the second came 3 s late, after the next
/// device in turn had taken its own place (engine-all-14: two places of their own).
#[test]
fn answers_sent_together_each_come_one_delay_late() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let fake = FakeRoom::start(Arc::new(|| 0));
        fake.device_answers_late(1_500);
        let sender = open(fake.secret(), &fake.relays()).unwrap().unwrap();
        let mut hearer = open(fake.secret(), &fake.relays()).unwrap().unwrap();
        let room = Room::new("a", "Ada", "pa", 0);
        let answer = |ctr: u64, nonce: &str| Body {
            v: VERSION,
            from: "pa".into(),
            mid: "a".into(),
            ctr,
            t: 0,
            st: Status::default(),
            m: room.sync_answer(nonce, 0),
        };
        let sent = tokio::time::Instant::now();
        sender.out.send(Out::Body(answer(1, "n1"))).unwrap();
        sender.out.send(Out::Body(answer(2, "n2"))).unwrap();
        let mut came = Vec::new();
        while came.len() < 2 {
            match tokio::time::timeout(Duration::from_secs(10), hearer.heard.recv()).await {
                Ok(Some(Heard::Body(body))) if matches!(body.m, Message::SyncAns { .. }) => {
                    came.push(sent.elapsed());
                }
                Ok(Some(_)) => {}
                _ => panic!("the answers didn't all come: {came:?}"),
            }
        }
        // One after another, the second came at 3 s.
        for at in &came {
            assert!(
                *at >= Duration::from_millis(1_500) && *at < Duration::from_millis(2_500),
                "each answer should come 1.5 s late, together: {came:?}"
            );
        }
    });
}
