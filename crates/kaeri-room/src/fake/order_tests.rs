//! The fake's members keep the order a scene adds them in, where a device breaks join-time ties
//! on the member id (the folded bar's faces swapped between runs, 0.6.1).

use super::fake_mid;

#[test]
fn members_added_in_one_millisecond_keep_their_order() {
    for n in [1, 2, 9, 255, 4096] {
        let (first, second) = (fake_mid("Mika", n), fake_mid("Ren", n + 1));
        assert!(first < second, "{first} then {second}");
        // Whichever name comes first.
        assert!(fake_mid("Ren", n) < fake_mid("Mika", n + 1));
        assert_eq!(first.len(), 16);
        assert!(first.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
