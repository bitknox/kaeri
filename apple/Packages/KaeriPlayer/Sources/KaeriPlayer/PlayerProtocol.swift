// What a host asks of mpv and what mpv reports back, in mpv's own vocabulary. KaeriPlayerUI
// maps the engine's hosted player protocol (E5: `PlayerOp`, `PlayerReport`) onto these.

import CoreGraphics
import Foundation

#if os(macOS)
import AppKit
#elseif os(iOS)
import UIKit
#endif

/// One thing for mpv to do; `MpvClient.apply(_:)` carries it out. The engine's own `PlayerOp`
/// maps onto these one to one, and its `Close` is `MpvClient.shutdown()`.
public enum MpvOp: Sendable, Equatable {
    /// Replace what is playing, with mpv options for this file only (`start`, `http-header-fields`).
    case load(url: String, options: [String: String])
    /// An external subtitle file, selected or only listed.
    case addSubtitle(url: String, title: String?, language: String?, select: Bool)
    /// Any property, as mpv names it.
    case set(property: String, value: MpvValue)
    case seek(seconds: Double, mode: SeekMode)
    /// The shader chain, as absolute paths in order; empty for none.
    case shaders([String])
    /// An `af` graph, or nil for none (the night mode's compressor and the like).
    case audioFilter(String?)
    case stop
}

public enum SeekMode: String, Sendable, Equatable {
    /// To the second, decoding from the keyframe before it.
    case absolute = "absolute+exact"
    case relative = "relative+exact"
    /// To the nearest keyframe: quick, for scrubbing.
    case keyframe = "absolute+keyframes"
    /// `seconds` is a percentage of the file.
    case percent = "absolute-percent+exact"
}

/// What mpv says, for the engine's `PlayerReport`: a property as mpv names it with its value as
/// JSON, which the engine's parsers read; one of mpv's events by its name; the end of a file;
/// the display.
public enum MpvReport: Sendable, Equatable {
    case property(name: String, json: String)
    case event(String)
    case ended(MpvEnd)
    case display(DisplayInfo)
}

/// The screen the player is on, which mpv cannot find out for itself on Apple's platforms: the
/// moltenvk context answers none of mpv's display queries.
public struct DisplayInfo: Sendable, Equatable, Codable {
    /// The whole screen, in pixels, as the engine's upscaler chooser wants it.
    public var width: Int
    public var height: Int
    /// Points to pixels.
    public var scale: Double
    /// The most frames a second the screen shows (120 on ProMotion).
    public var refreshRate: Double
    /// How far above SDR white the screen can go now, and at most (both 1 without EDR).
    public var edrHeadroom: Double
    public var edrPotential: Double
    public var name: String?

    public init(
        width: Int, height: Int, scale: Double, refreshRate: Double, edrHeadroom: Double = 1,
        edrPotential: Double = 1, name: String? = nil
    ) {
        self.width = width
        self.height = height
        self.scale = scale
        self.refreshRate = refreshRate
        self.edrHeadroom = edrHeadroom
        self.edrPotential = edrPotential
        self.name = name
    }

    /// Whether this tells mpv and the engine anything `told` did not: another screen, size, rate
    /// or name, or the EDR headroom moved by a tenth or more (the stats show it to a tenth).
    /// While the headroom ramps, macOS posts a screen change for each small step, many a second.
    public func differs(from told: DisplayInfo?) -> Bool {
        guard let told else { return true }
        var mine = self, theirs = told
        mine.edrHeadroom = 0
        theirs.edrHeadroom = 0
        return mine != theirs || abs(edrHeadroom - told.edrHeadroom) >= 0.1
    }

    #if os(macOS)
    @MainActor
    public init(screen: NSScreen) {
        let scale = Double(screen.backingScaleFactor)
        self.init(
            width: Int(screen.frame.width * scale), height: Int(screen.frame.height * scale), scale: scale,
            refreshRate: Double(screen.maximumFramesPerSecond),
            edrHeadroom: Double(screen.maximumExtendedDynamicRangeColorComponentValue),
            edrPotential: Double(screen.maximumPotentialExtendedDynamicRangeColorComponentValue),
            name: screen.localizedName)
    }
    #elseif os(iOS)
    @MainActor
    public init(screen: UIScreen) {
        let size = screen.nativeBounds.size
        self.init(
            width: Int(max(size.width, size.height)), height: Int(min(size.width, size.height)),
            scale: Double(screen.nativeScale), refreshRate: Double(screen.maximumFramesPerSecond),
            edrHeadroom: Double(screen.currentEDRHeadroom), edrPotential: Double(screen.potentialEDRHeadroom),
            name: nil)
    }
    #endif
}
