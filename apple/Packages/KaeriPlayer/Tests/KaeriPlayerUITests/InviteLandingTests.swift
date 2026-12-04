// An invitation over the video brings its room in only once its own wait is over (F83): a
// dismissed one's wait never brings in the next.

import Foundation
import Testing

@testable import KaeriPlayerUI

/// A sleep each test ends by hand, in the order the waits began.
private actor Gates {
    private var waiting: [CheckedContinuation<Void, Never>?] = []

    func sleep() async {
        await withCheckedContinuation { waiting.append($0) }
    }

    /// Until `count` waits have begun.
    func started(_ count: Int) async {
        while waiting.count < count { await Task.yield() }
    }

    func open(_ index: Int) {
        waiting[index]?.resume()
        waiting[index] = nil
    }
}

@MainActor
struct InviteLandingTests {
    @Test func aDismissedInvitationsWaitNeverBringsInTheNextOne() async {
        let gates = Gates()
        let landing = InviteLanding(sleep: { _ in await gates.sleep() })
        landing.see("A", pad: true, upright: false)
        let a = landing.pending
        await gates.started(1)
        // A is dismissed, and B comes before A's wait is over.
        landing.see(nil, pad: true, upright: false)
        landing.see("B", pad: true, upright: false)
        let b = landing.pending
        await gates.started(2)
        #expect(!landing.landed)

        await gates.open(0)
        await a?.value
        #expect(!landing.landed, "A's wait brought B in early")
        await gates.open(1)
        await b?.value
        #expect(landing.landed)
    }

    @Test func anInvitationReplacedWithoutADismissWaitsAfresh() async {
        let gates = Gates()
        let landing = InviteLanding(sleep: { _ in await gates.sleep() })
        landing.see("A", pad: false, upright: false)
        let a = landing.pending
        await gates.started(1)
        await gates.open(0)
        await a?.value
        #expect(landing.landed)

        landing.see("B", pad: false, upright: false)
        #expect(!landing.landed, "B has a wait of its own")
        await gates.started(2)
        await gates.open(1)
        await landing.pending?.value
        #expect(landing.landed)
    }

    @Test func theSameInvitationChangingItsNamesKeepsItsPlace() async {
        let gates = Gates()
        let landing = InviteLanding(sleep: { _ in await gates.sleep() })
        landing.see("A", pad: true, upright: false)
        await gates.started(1)
        await gates.open(0)
        await landing.pending?.value
        #expect(landing.landed)
        landing.see("A", pad: true, upright: false)
        #expect(landing.landed)
    }

    @Test func anUprightPhoneBringsItInAtOnceAndTurningUprightEndsTheWait() async {
        let landing = InviteLanding(sleep: { _ in try? await Task.sleep(for: .seconds(60)) })
        landing.see("A", pad: false, upright: true)
        #expect(landing.landed)
        landing.see(nil, pad: false, upright: true)
        #expect(!landing.landed)

        landing.see("B", pad: false, upright: false)
        #expect(!landing.landed)
        landing.turnedUpright()
        #expect(landing.landed)
        #expect(landing.pending == nil)
    }

    @Test func aPlayerBackAgainWaitsAfresh() async {
        let gates = Gates()
        let landing = InviteLanding(sleep: { _ in await gates.sleep() })
        landing.see("A", pad: true, upright: false)
        await gates.started(1)
        landing.stop()
        landing.see("A", pad: true, upright: false)
        await gates.started(2)
        await gates.open(0)
        await gates.open(1)
        await landing.pending?.value
        #expect(landing.landed)
    }
}
