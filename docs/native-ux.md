# Kaeri native UX

Written 20 October 2026. The behaviour spec for every native client.

The apps behave like Apple's own apps and look like Kaeri. Navigation, controls, menus and glass are the system's; the identity sits in the Obi & Silk palette, show titles in Zen Kaku Gothic New, cover art and Nagare. Motion is continuous and depth-led, and the player fades to bare video whenever nobody is touching it. This spec covers behaviour; the design canvas covers the look. The numbers are the values to build with, tuned on device by screenshot and screen recording.

Later decisions win where they disagree with this text:

- The design review settled: Settings sits inside the Mac and iPad main window, a ⌘K palette is built, torrents run on every device, and Up next counts down 10 s, then crossfades from the last frame straight into the next episode.
- Copy, 1 November 2026, with books added on 7 November: the legal line is "Kaeri doesn't host any shows or books. You add your own sources." In the apps it appears only in About, beside Legal and contact. Three notices stay where a choice is made: the plugin warning (`plugin-risk-warning`), the store owner line (`stores-join-owner-responsible`) and the torrent playback sharing note. No other screen carries a legal line.
- Home, 31 October 2026: Home replaces Continue as the first section, as the Home section below sets out. Patterns F1 and A1 on the canvas now read: only the viewer's own next thing sits above their queue, or a plainly labelled popular pick when they have none.
- Android TV, Windows and Linux follow the same principles, states, motion tokens and copy rules through their own platform's controls. Their own notes are `docs/desktop-*.md`.
- Desktop apps, 6 November 2026: Windows and Linux are good apps on their own system, not copies of the Mac app. They share this spec's behaviour, states and copy, and Kaeri's identity: the palette, show titles in Zen Kaku Gothic New, cover art, Nagare and the spacing. Their controls, window chrome, menus, flyouts, dialogs, focus visuals, keyboard conventions and scrollbars are the platform's own. The Mac sets the bar for polish, not the look: nothing jumps, a click answers at once, what changes moves, and one element looks the same everywhere. Where Windows or Linux has a convention and the Mac does it differently, the app follows its own platform. Motion is the exception: Kaeri's own motion follows the Mac's tokens, as the Motion section says.

## Principles

1. System first. A system control or pattern wins over a custom one. We build our own only where the system has none: the player's controls, the notice capsule, the starting screen.
2. One accent. Amber marks what you can do next. Vermilion appears only with an error.
3. Nothing pops. Elements fade or move continuously. Nothing scales up from zero, bounces or overshoots, and every spring has zero bounce.
4. Everything moving can be interrupted. A gesture drives its motion one to one, then hands off to a spring that keeps the gesture's velocity.
5. Waiting is silent for 600 ms. Work that answers inside that shows nothing. Past it, the wait shows where its result will land, never as a spinner over the whole screen.
6. Haptics answer the hand. They confirm what a finger did, never what the app did on its own.
7. Thin chrome, generous targets. Lines and icons stay light, text stays readable, and every target is at least 44 × 44 pt on touch and 28 pt tall on Mac.

## Interaction model

One SwiftUI app with three shapes: a split view on Mac, the same split view on iPad that collapses as its window narrows, and a tab bar on iPhone. The sections are the canvas's: Home, Calendar, Seasonal, Search, Library, Downloads, Watch together, then Providers and Plugin stores under Sources, then Accounts. Watch together is a place of its own: the room you're in on top, Join a room with an invite link, and the last ten rooms. A room starts from an episode, in the player or on a title's page, and the player becomes the room. Its behaviour is in `docs/room-protocol.md`; the terminal calls it Together.

### Mac

- The main window is a `NavigationSplitView`. Home is one scrolling page beside the sidebar, with no preview column, and a title pushes onto it. Library shows the same poster grid for every list, Watching included, with the hover preview on a cover. Seasonal, Calendar and Search use two columns, and a title pushes onto the content column. Section changes are instant (M1).
- The window's minimum size is 960 × 600 pt, and it restores its frame, sidebar width, section and scroll position (`SceneStorage`). The toolbar holds the search field (`searchable(placement: .toolbar)`) and the sync status, which opens a popover of running jobs.
- The player has its own single-instance `Window` (M4), so browsing goes on during playback. It remembers its size and position, opening the first time at the video's size capped at 70% of the screen, and resizes at the video's aspect ratio. The title bar is transparent and hides with the controls, and dragging the video moves the window.
- A book opens in the main window, not a window of its own. The sidebar and toolbar give way to the page, the traffic lights stay, and the window keeps its size, position and full screen. It crossfades in and out, and with Reduce Motion it swaps at once. Esc and the Back button in its bar return to exactly where the book was opened, scroll position included. Opening a second book replaces the first, and the player window goes on beside it.
- The reader takes the keys as soon as it shows, with no click, and takes them back when a sheet or the page prompt closes. The Go menu and the reader share one key table. On pages, Left and Right follow the page, so in right to left Left goes forward; Up and Down, Space and Shift-Space, Page Down and Page Up turn pages; Home and End go to the first and last page; ] and [ change chapter. In a strip, Down and Up scroll a short step, Space, Shift-Space, Page Down and Page Up scroll a screen less a little overlap, Home and End go to the top and bottom, and Left and Right do nothing. Scrolling by key is smooth, and instant with Reduce Motion. A turn past a chapter's last page, or a scrolled chapter's foot, shows the end page, in a novel as on a comic's pages, and the next turn forward opens the next chapter, by key, click zone or swipe alike; a turn back returns to the last page.
- As in the companion, a click on the video pauses after the double-click interval, a double-click toggles full screen, and a drag of more than 8 pt never pauses. ⌘W stops playback with the position saved.
- Rows highlight on press and selection only, with no hover highlight and no scale. A truncated title shows whole in a `help(_:)` tooltip.
- Every cover and row has a `contextMenu` with the same items as the iPhone's long-press menu.
- In the Home, Seasonal, Search and Library grids, and on Library's Airing today cards, a cover the pointer rests on grows into a 384 pt card: a 16:9 band with the title over a scrim, then the format, episodes and season, two lines of synopsis and the main action. It opens after 450 ms with the pointer slowed, and a click opens the title. The trailer plays muted in the band once the card has grown, with a sound toggle in its corner. On the Mac and Windows it starts loading, silent and unseen, once the pointer has rested on the cover 150 ms, and the player is loaded once a run ahead of the first hover and played a moment with the first cover's trailer, so the video can show as soon as the card has grown. Resting 150 ms over a neighbour's column hands the card across. Leaving it, a scroll, a key press or the window losing focus closes it. After a scroll the wait starts again from the last scroll, so the cover that comes to rest under a still pointer opens 450 ms after the page stops; after a key press nothing opens until the pointer moves. The wait counts from the pointer arriving on the cover, and moves inside it do not restart it. With Reduce Motion the card crossfades in place. Expand covers on hover (`HoverCards`, on by default) turns the card off, leaving the hover highlight and the click; Play trailers stays separate, so with trailers off the card shows its art only. On Home the card also says the full reason above the synopsis, or “Not found in your sources” with Add to Planning in place of Play, and a More button holds Not interested for a suggestion.
- Wide art never stretches a cover. Where a banner belongs (the hover band, calendar tiles, the title page header), a title with none shows the still of an episode already watched, then its cover cropped around what Vision finds salient, then, when the cover is too small to crop sharply, a blurred enlargement of it. The engine sends the seen still with each title, so it shows from the first frame. Where no still is known yet, the cover's colour holds the frame for 600 ms at most while the episodes load; a still that lands after the cover fades in over it.
- Settings is the system Settings window (⌘,). See Decisions for you.

### iPad

- The root is a `TabView` with `.tabViewStyle(.sidebarAdaptable)`: the Mac's sidebar on iPad and the tab bar on iPhone, from one definition. In Library, every list is the same poster grid on Mac, iPad and iPhone. Home scrolls as one page at every width.
- A window made narrow keeps the section on screen. A section the bar has no tab for is pushed onto the tab that leads to it, with a Back button: Downloads onto Library, Calendar, Seasonal and Updates onto Home or Read, and Sources, Plugin stores and Settings onto the first tab. A resize never opens or closes a sheet. Made wide again while the section is still pushed, the window selects it in the sidebar; after Back or another tab, the selection stays.
- Touch works as on iPhone. The pointer gets the system's button effects, rows highlight on press and selection only, and secondary click opens context menus.
- The keyboard has the same `.commands` as Mac, shown in iPadOS 26's menu bar and by holding ⌘.
- The player is a full-screen cover zoomed from the banner (T2), and it follows the window in Stage Manager.

### iPhone

- Five tabs: Home, Calendar, Seasonal, Library and Search (`Tab(role: .search)`, with its field at the bottom). Downloads is Library's first row. Accounts, Sources, Plugin stores and Settings open as a sheet from the account button on Home, Read, Updates and Library. Watch together is a people button in Home's toolbar, before the account button, and not a sixth tab; while the phone is in a room a bar above the tabs shows it. On iPad it is a sidebar item that the floating tab bar leaves out, so it keeps five tabs.
- The tab bar minimises on scroll and the large title collapses, both the system's (T6).
- The main action sits low. When a title page's Resume button scrolls away, a Resume capsule fades into the bottom toolbar. Sheets open at the medium detent with their action at the bottom.
- Long press opens `contextMenu(menuItems:preview:)` with the banner as the preview. Pull to refresh (`refreshable`) works on Home, Calendar, Seasonal, Library (where it also syncs) and Downloads, and its spinner lasts until the engine's job ends, at most 15 s.
- The app runs in portrait. The player rotates to landscape when it opens (T2). The one exception is the room: on a phone the room opens upright, with the video on top and the room under it. Turning the phone is full screen, and with the rotation lock on the full screen button turns the player to landscape. The reader follows the phone's sensor in portrait and landscape while it is open, and keeps the current orientation while the system's rotation lock is on. The rest of the app stays portrait, and closing the reader returns it to portrait.

Swipe actions on iPhone and iPad:

| Row | Leading | Trailing | Full swipe |
| --- | --- | --- | --- |
| Episode | Watched or Unwatched | Download | Leading |
| Download | none | Cancel, Delete | None. Delete asks first |
| A source in Sources | none | none | Reordered by drag in edit mode |

Home's cards and posters have no swipe actions, as they sit in rows that scroll sideways. Their actions are in the long-press menu.

## Light dismiss

A surface with nothing to lose closes on a click or tap outside it, as well as on Esc, Back or its own Done. A surface that holds what the person typed, or asks a question they have to answer, stays open until one of its buttons, Esc or Back closes it, as the sections above and below say. Once the person has typed or changed something, a surface stops closing on a click outside. The rule is the same on every platform with a pointer: Mac, iPad with a pointer, Windows, Linux, and Android with a mouse.

Nothing to lose: More about this show, Messages, the show's own settings and the source picker (each change applies as it is made), a sign-in code (closing it leaves the wait running), Keyboard Shortcuts, controller help, About, the trailer, an invite link to share, popovers such as running jobs and the room's Invite and Details, and the hover card, which closes as it always has.

Holds input: the torrent sheet and the proxy form, Kitsu sign-in, joining a plugin store, a new invite, publishing a store, Move to a new room's list, the match picker's search, a comment being written, and the invite field on first launch. Where the platform's sheet closes on a tap outside (iPhone, iPad, Android), it does so only until the person types or changes something.

Asks a question: confirmations (leave, remove, delete, reset, update a plugin, allow installs), sync conflicts, Go along in a room, and first launch. A click outside does nothing.

How each platform does it:

- On the Mac a sheet never closes on a click outside, so the surfaces with nothing to lose are cards in the window instead: centred, inside the window by 32 pt, over the window dimmed to the ground at 35 %, as the ⌘K palette dims it. A click on the dimming, Esc or Done closes the card. It fades in (fade-in) and out (fade-out), and VoiceOver treats it as modal. Everything else stays a sheet.
- On iPhone and iPad a sheet keeps the system's swipe down, and on iPad the tap outside a form or page sheet, until the person types or changes something; from then on `interactiveDismissDisabled` holds it and only its buttons close it. A swipe down is a sheet's Cancel, so a sheet that asks a question but holds nothing typed keeps it.
- On Android a sheet closes on a tap on its scrim until it holds something typed, and a sheet that asks a question never does (`shouldDismissOnClickOutside`). A dialog that asks a question sets `dismissOnClickOutside` to false. Back and the drag down still close a sheet, and Back is a dialog's Cancel.
- On Windows a `ContentDialog` has no light dismiss, so More about this show and Keyboard Shortcuts are a light-dismiss `Popup` (`IsLightDismissEnabled`) styled as the app's dialogs, over the same 35 % dim. Dialogs that ask or hold input stay `ContentDialog`s.
- On Linux popovers hide by themselves. A floating `AdwDialog` with nothing to lose closes on a click on the dimmed window around it, as libadwaita's own bottom sheet does on its dimming. The rest close on Esc and their buttons only.

## Keyboard and menus

Every action is a menu bar item, so the Help menu's search (⇧⌘/) is the command palette and no custom palette is built. Frequent actions get a shortcut; the rest are menu items without one, as in Apple's apps. Mac and iPad share one `.commands` definition. The menus are Kaeri, File (Join Plugin Store…), Edit, View (sidebar, sections, Refresh), Title (actions on the selected title, including Watch together), Playback, Window (Mini Player, Messages) and Help (Keyboard Shortcuts).

Bare-letter keys work only in the player window, and in lists only while no text field has focus. This is the TUI's rule that `d` in a search box must not start a download.

### Main window

| Action | Mac and iPad | TUI key |
| --- | --- | --- |
| Keyboard shortcuts | ⌘/ (also ? in a list) | ? |
| Find any command | ⇧⌘/ (system Help search) | : or Ctrl-K |
| Go to section | ⌘1 to ⌘9 in sidebar order | 1 to 9 |
| Toggle sidebar | ⌃⌘S | Tab |
| Search | ⌘F (also / in a list) | / |
| Search filters | ⌥⌘F | Ctrl-F |
| Back | ⌘\[ | Esc, q |
| Refresh | ⌘R | r |
| Force a full resync | ⇧⌘R | R |
| Open the selection | Return, ⌘↓ | Enter |
| Play next unwatched | Space while nothing plays, ⌘Return | Space |
| Mark as Watched or Unwatched | ⇧⌘U | u |
| Remove from Continue | ⌘⌫ on a focused Continue card | x |
| Move through Home | ← → along a shelf, ↑ ↓ between shelves | ↑ ↓ ← → |
| Move source up or down | ⌥⌘↑, ⌥⌘↓ | K, J |
| Delete download and its file | ⌘⌫ on Downloads, then confirm | X |
| Sub or Dub | ⌥⌘T | t |
| Messages (recent notices) | ⌥⌘L | ! |
| Settings | ⌘, | 9 |
| Quit | ⌘Q | Q, Ctrl-C |

Not interested (on a discovery card, the hover card and the spotlight's More menu), Set Status, Rate, Episodes, Sources, Source for This Title, Fix Match, Download, Download Range, Watch Order, Recommendations, Play Trailer, Open on AniList, Watch Together, Mark All Previous as Watched and Clear Finished Downloads are menu items without shortcuts.

### Player window

The keys follow the mpv companion, so the same hands work in both players.

| Action | Mac and iPad | Companion or TUI |
| --- | --- | --- |
| Play or pause | Space, click on the video | Space |
| Back or forward 5 s, exact | ←, → (repeat while held) | ←, → |
| Back or forward 30 s | ⇧←, ⇧→ | H, L |
| Volume up or down 5% | ↑, ↓; scroll 2% per notch | 0, 9, wheel |
| Mute | M | none |
| Next or previous episode | N, ⇧N | n, N (TUI) |
| Skip opening or ending | S, or Return while the button shows | S |
| Undo an automatic skip | ⌘Z, or U while the note shows | u |
| Up next: Play now or Cancel | Return, Esc | Enter, Esc |
| Stall: Switch source or Keep waiting | Return, Esc | Enter, Esc |
| Faster, slower, normal speed | \], \[, ⌫ | \], \[ |
| Full screen | F, ⌃⌘F, double-click | F |
| Mini Player | ⌥⌘M | Alt-M |
| Picture in Picture | ⌥⌘P | none |
| Sync Subtitles | ⌥Z | Alt-Z |
| Episodes, Subtitles, Audio | E, ⌥S, ⌥A (open their popovers) | menu |
| Stats for nerds | I | I, ⇧I (mpv's own) |
| Show the main window, keep playing | ⌘0 | q |
| Stop | ⌘. or ⌘W | x |

Esc answers the top thing first: an open menu or popover closes, then a card is answered (Up next is cancelled, the stall prompt keeps waiting), then full screen ends. Any key or pointer movement shows the controls; arrow keys and S act without showing them, and their result shows in a small time or label flash for 1.2 s, as the companion's volume pill does.

## Haptics

Haptics confirm what the hand did while the eye is elsewhere: a control pressed on the video, a threshold crossed in a drag, a state flipped in a list. Most actions get none. iPhone plays them. iPad has no Taptic Engine, so the calls do nothing there and no iPad behaviour depends on them. On Mac, SwiftUI's `.alignment` and `.levelChange` reach a Force Touch trackpad through `NSHapticFeedbackManager`, and nothing plays on a mouse. The System Haptics setting turns them all off.

1. Only the user's own touch, drag or press triggers one. Engine events never do: an automatic skip, Up next rolling on, a finished download, a notice.
2. A button that navigates gets none, because the new screen confirms it. A control that changes playback in place (Skip, Undo, Play now) and a watched mark get a light impact (`.impact(weight: .light)`).
3. One per threshold, never a continuous buzz, at most one per 80 ms.
4. Where a system control already plays one (a full swipe, a context menu lifting, a wheel picker, `Toggle`), we add nothing.
5. Each is a `sensoryFeedback(_:trigger:)` keyed to the value that changed, so a redraw cannot fire it.

| Action | iPhone | Mac trackpad | Why |
| --- | --- | --- | --- |
| Scrub crosses an opening or ending mark (T4) | `.selection` | `.alignment` | A boundary the eye can miss |
| Scrub precision step, reorder slot passed | `.selection` | none | A step inside a drag |
| Player dismiss drag crosses its threshold (T3) | light impact | none | The point of no return |
| Skip opening or ending, Undo, Play now (T4, T5) | light impact | none | Acts in place on the video |
| Marking watched by check, swipe or menu (T9) | light impact | none | A small change in a dense list. A full swipe plays the system's instead |
| Long press reaches 2× speed | light impact | none | A hold shows no press under the finger |
| Pinch reaches Fill or Fit | `.alignment` | none | A snap |
| Mark all previous as watched | `.success` | none | A bulk change the screen may only partly show |
| Own input rejected in place: invite link, sign-in, episode range | `.error` | none | The failure belongs to the action |
| Volume slider reaches 0 or 100% | none | `.levelChange` | The end of a range |
| Navigation, starting playback (T2), Cancel, double-tap seek | none | none | The screen shows it |
| Engine events and notices | none | none | Rule 1 |
| Pull to refresh, pickers, toggles, context menus | none added | none | Rule 4 |

## Motion

Transitions are cited here by id: T1 to T9 on iPhone and iPad, M1 to M5 on Mac.

- Springs for anything spatial, always with zero bounce. Fades for anything that only appears or leaves.
- Depth comes from planes moving at different speeds, such as the banner scrolling at half speed behind the title page (T1). Never from shadows, glow or scale pops.
- On Android, nothing on a scrolled title page runs under the status bar: a top bar in the page's ground fills in behind the status bar and the buttons with the show's name on one line, in step with the scroll, over the last stretch before the banner has gone up from under it, and solid just as it has. With reduced motion it switches at once, at that point. A head with no banner fills as the title passes under the bar. iPhone keeps its floating buttons over the page with no bar.
- The player's controls fade and never slide (T4, M5).
- Every spring is interruptible and input is never blocked during a transition. A gesture moves its view one to one and hands its velocity to the spring on release.
- No staggered list entrances, no shimmer, no bounce or overshoot.

| Token | SwiftUI | Used for |
| --- | --- | --- |
| quick | `.spring(duration: 0.2, bounce: 0)` | Selection tint, segmented control, toggles, row dim after marking watched |
| standard | `.spring(duration: 0.3, bounce: 0)` | Content changes inside a screen: progress bars, cards appearing (Skip opening, Up next), list insert and remove, Mac banner morph |
| fade-in | `.easeOut(duration: 0.2)` | Player controls appearing, artwork arriving, first video frame over the poster |
| reveal | `.easeOut(duration: 0.3)` | A trailer coming out from under the art |
| fade-out | `.easeIn(duration: 0.3)` | Player controls hiding |
| linear | `.linear(duration: n)` | Countdowns only (Up next 8 s) |
| system | The platform's own | Navigation push and zoom, sheets, menus, tab bar, window open, full screen |

Windows and Linux use these tokens as they stand, zero-bounce springs included, for Kaeri's own motion: content changes, the hover card, the spotlight, opening a title, rows coming and going. The system row stays the platform's: on Windows, `ContentDialog`, flyouts and menus, and the navigation selection indicator.

Reduce Motion: zoom and matched geometry become crossfades (standard), parallax and the banner stretch are off, the player dismiss drag fades instead of scaling, and draw-on becomes an instant change. Numeric text and fades stay.

Three motions belong to surfaces only this spec defines, and use the same tokens:

- The notice capsule fades in (fade-in) and out (fade-out). A newer notice crossfades over the current one.
- The double-tap seek label (“+10 s”) fades in (fade-in), counts up with each tap and fades out (fade-out) 0.6 s after the last one.
- The Mac mini player moves the window frame to its corner and back with the system window animation (system); with Reduce Motion it jumps.

Home uses the same tokens and no curves of its own:

| Moment | Token | Timing |
| --- | --- | --- |
| Local sections arrive | fade-in | At about 90 ms, with no placeholders |
| Covers arrive | fade-in | As each arrives |
| Discovery placeholders | fade-in | From 600 ms, held at least 0.3 s |
| Activity line | fade-in | From 4 s, “Loading suggestions” |
| Placeholders to content | standard | One crossfade, with no reflow |
| The spotlight changes case | standard | A crossfade in place |
| A card leaves Continue | fade-out | Then the shelves below close the gap on standard |
| Paging arrows | fade-in, fade-out | While the pointer is over a shelf |
| A shelf pages | standard | By the whole cards that fit, landing on a card edge |
| Trackpad or wheel scrolling | system | Free, with no snapping. On Windows a mouse wheel glides each notch into place over about 130 ms, starting on the next frame (Smooth scrolling, on by default) |
| TV focus | quick | The ring and a 1.05 scale come in, and the old card goes out |
| TV shelf or page scroll | standard | One card at the safe area edge; a shelf change scrolls the page |
| Hover card | As the hover card decided | 450 ms dwell, grow on standard, banner at grow start, details from 100 ms, trailer at the first frame after the grow, leave on quick |
| Not interested | fade-out, then standard | The poster fades and its neighbours close the gap; Undo reverses it |
| Notice | fade-in, fade-out | Holds 8 s with a button |

With Reduce Motion, Home keeps its fades and turns every move into a fade-out at the old place and a fade-in at the new one. TV keeps the focus ring and drops the scale.

## Player

libmpv draws into the app's own view and SwiftUI controls sit on top, which keeps MKV, ASS subtitles, upscaling shaders and HDR. The companion's drawn interface becomes native controls driven by the same engine events: `SkipAvailable`, `SkipCleared`, `PrefetchNext`, `PlaybackStaged`, `PlaybackEnded { rolling_on }` and `Resumed`.

### Controls

- At rest the screen is bare video. Controls fade in on a tap, pointer movement or key press, and fade out after 3 s idle on touch (T4) or 2 s on Mac with the pointer hidden (M5). They stay while scrubbing, while a menu is open, while the pointer is over the bar and while VoiceOver runs.
- Bottom: the seek line at full width, with elapsed and remaining time at its ends in 15 pt monospaced digits, in silk. Below it, play/pause and volume on the leading side, always there. On the trailing side: Subtitles, Audio, Episodes, AirPlay, Picture in Picture and Full Screen (Mac), and a More menu with Speed, Upscaling, Night mode, Sources and Sync subtitles. iPhone merges Subtitles and Audio. Top: the show and episode, and on iPhone a close button that runs the same close as the swipe down (T3).
- Each bar sits on a gradient of the ground colour that reaches 72% at the screen edge and fades out over about 110 pt (128 dp, 120 dp on TV). Between the bars the picture keeps its 35% dim. Silk holds 5:1 on a white frame. Every platform draws it. Labels over bright video get a 1 px dark outline.
- The bottom trailing corner holds one card at a time: the stall prompt, then the Undo note, then Up next, then the Skip button. Skip dims after 8 s and returns to full strength under a finger or pointer.

### Gestures on iPhone and iPad

| Gesture | Result |
| --- | --- |
| Tap on the video | Show or hide the controls. A tap never pauses |
| Double tap on the left or right third | Back or forward 10 s. Each further tap within 0.6 s adds 10 s |
| Long press on the right half | 2× speed while held, with a “2×” label at the top |
| Swipe down | The video follows the finger and closes into the banner past 120 pt or on a fast flick, otherwise springs back (T3). Playback stops with its position saved |
| Pinch out or in | Fill (mpv `panscan=1`) or Fit (`panscan=0`), snapping at each end |
| Drag on the seek line | Scrub |

### Pointer on Mac

| Input | Result |
| --- | --- |
| Click | Play or pause, after the double-click interval |
| Double-click | Full screen |
| Move | Show the controls; they and the cursor hide 2 s after the pointer stops (`NSCursor.setHiddenUntilMouseMoves`) |
| Vertical scroll | Volume, 2% per notch, gathered from small trackpad movements |
| Horizontal two-finger scroll | Seek, 0.25 s per point, momentum ignored |
| Any scroll over a menu or panel | Scrolls it, never the volume or the position |
| Secondary click | Play/Pause, Skip, Subtitles, Audio, Episodes, Mini Player, Picture in Picture |

### Scrubbing

- The hit band is 44 pt tall on touch and 36 pt on Mac, around a 3 pt line that grows to 6 pt when touched (quick). The track is silk at 25%, buffered stretches at 45%, openings and endings water, played time amber.
- While dragging, a time label with the chapter's name sits above the thumb with a 160 × 90 pt frame preview from a second, hidden libmpv instance, off in Low Power Mode. The video follows with keyframe seeks and lands with an exact seek on release.
- Crossing an opening or ending mark gives a selection haptic (T4).
- Moving the finger up off the line slows scrubbing to half speed past 48 pt and quarter speed past 96 pt, labelled “Half-speed scrubbing” and “Quarter-speed scrubbing”. On Mac, ⌥-drag scrubs at quarter speed.
- Arrow keys and double taps seek exactly, because mpv's keyframe seeks turned 5 s into 7 or 8 s on HLS streams.

### Up next and auto-next

- The card fades in when the ending starts (T5), or 30 s before the end of anything over 2 minutes when there is no ending data. The engine is already finding the next episode's streams by then (`PrefetchNext`), so Play now usually starts within a second.
- It shows Up next, Episode 8, “A Town Without Night”, the episode's still at 160 × 90 pt, Play now and Cancel.
- With auto-play next on, the last 8 s count down (“Plays in 8 s”) on a linear bar. At zero, or on Play now, the last frame stays on screen in the same player until the next episode's first frame has rendered, then crossfades into it (standard, 0.3 s). Nothing between them is black or empty, and no starting screen shows. A next episode slow to come keeps the frame, with the loading line along its top edge from 1 s. A roll that fails or is stopped lets the frame go at once, for the player's error or close. Reduce Motion keeps the crossfade. A room's Up next rolls on the same way. The countdown pauses with the video.
- Cancel fades the card out (quick) for the rest of the episode. Up next outranks the ending's Skip button, and S still skips. After the last available episode the player closes to the title page.

### Skip and Undo

- “Skip opening” or “Skip ending” fades in at the segment's start and out at its end (T4). Pressing it seeks past the segment, and the button leaves at once.
- With skip opening automatically on, the corner shows “Skipped opening · Undo” for 6 s of playback, at most 15 s while paused. Undo seeks back to where the skip started. On Mac it is also Edit > Undo (⌘Z).

### Subtitles and audio

- Subtitles lists Off, then each track by language with its title below (“English · Signs & Songs”). Audio lists its tracks the same way. A pick applies at once and is remembered per series and translation, as the engine does today.
- Sub and Dub is a segmented picker at the top. Switching restarts the episode where it was, behind the starting screen.
- On Mac these are popovers on their buttons and submenus of the Playback menu. On iPhone they share one Audio and subtitles sheet that morphs out of its button (T7). Sync subtitles is the companion's two-point sync: four steps at the top of the video, with Mark (Return) and Cancel (Esc).

### Stall prompt

- Buffering for under 1 s shows nothing. From 1 s a system `ProgressView` sits in the middle of the video.
- After 8 s, the engine's threshold, the corner card reads “Source is buffering · 9 s” and counts up, with Switch source as the primary button and Keep waiting. Switching resumes at the same position behind the starting screen. With no other stream found, the sources after the one playing are asked, and with none of those the same stream opens again. Keep waiting hides the card until the next stall. With no first frame after 20 s, the starting screen offers Choose source and Stop.

### Resume

- A stored position plays from there, and the top leading corner shows “Resumed at 12:04” with Start over for 6 s of playback.
- The title page's button reads “Resume episode 7”, with “14 min left” beside the progress bar; its context menu has Play from the beginning. An episode counts as watched at 85%.

### Starting an episode

- From `PlaybackStaged` to the first frame, the banner art holds the screen behind a small spinner and “Starting episode 7”, and the first frame fades in over it (T2, M4). After 3 s the line admits the wait, “Finding a source · 4 s”, using the engine's job note when there is one.
- This screen does the terminal eyecatch's job of covering stream resolution. Nagare never appears in the player.

### Picture in Picture

libmpv draws with the GPU into its own layer, and Picture in Picture accepts only an `AVPlayerLayer` or an `AVSampleBufferDisplayLayer`, so frames have to be handed over one at a time.

- Mac, in v1: `AVPictureInPictureController` with `ContentSource(sampleBufferDisplayLayer:playbackDelegate:)`. While PiP is open, mpv renders each frame into an IOSurface-backed `CVPixelBuffer` at the PiP window's size, which is wrapped in a `CMSampleBuffer` and enqueued. Subtitles are burned in and HDR is tone-mapped to SDR. It costs one extra render per frame, only while PiP is open.
- iPhone and iPad: the same path works while the app is in front. In the background, iOS refuses GPU work from the app, which stops libmpv's renderer. Frames would have to come from mpv's software renderer (`MPV_RENDER_API_TYPE_SW`) at 960 × 540 or less with upscaling off, which is CPU-heavy and untested on iPhone. iOS v1 ships without PiP and a spike decides it.
- The Mac mini player is separate from PiP. The player window shrinks to a quarter of the screen's width in the bottom right corner, floats above other windows and keeps play/pause, volume and the seek line. Leaving restores the exact frame, as in the companion.

### AirPlay

- Audio: an AirPlay button (`AVRoutePickerView`) sends mpv's audio to AirPlay speakers and headphones.
- Video: AirPlay video needs `AVPlayer` and a stream the receiver fetches by itself, which rules out MKV, ASS subtitles and the local stream proxy, so v1 has none. Screen mirroring works from Control Center, and a later external display scene will put the video full screen on a mirrored Apple TV while the phone shows the controls.

### Casting

Casting to a TV with Chromecast built in has its own section, Casting, after this one.

### Now Playing and remote commands

`MPNowPlayingInfoCenter` and `MPRemoteCommandCenter` are set while a playback exists and cleared on Stop.

| Item | Value |
| --- | --- |
| Title and artist | Episode 7 · The Lantern Road; Hoshikuzu no Tabibito |
| Artwork | The episode's still, otherwise the banner |
| Timing | Media type `.video`. Duration, elapsed time and rate are written on play, pause, seek, speed and episode change, never on a timer |
| Everywhere | Play, pause, toggle, and change playback position, so the lock screen scrubs |
| iPhone and iPad | Skip forward and back 10 s |
| Mac | Next and previous track as next and previous episode (F7, F9), and `playbackState` set |

### Background

- iPhone and iPad use the `.playback` category, the `.moviePlayback` mode and the audio background mode, which free signing allows. Locking or going home keeps the audio and turns the video track off (`vid=no`); coming back re-syncs in under 0.5 s.
- Calls and Siri pause, and playback resumes when the interruption allows it. Unplugging headphones pauses.
- While playing, Mac keeps the display awake (`ProcessInfo.beginActivity` with `.idleDisplaySleepDisabled`) and iPhone disables the idle timer. Pausing releases both.

## Casting

Written 16 November 2026. The Android phone and tablet, iPhone, iPad, Mac, Windows and Linux apps cast to TVs with Chromecast built in. Android TV and the terminal do not cast. The engine's own Cast v2 sender (`crates/kaeri-cast`) talks to the TV, and Kaeri's own receiver (`website/src/cast-receiver`) draws what the TV shows. No app uses Google's Cast library. The apps draw what the engine reports (the cast session, its card, its notices) and send commands; they keep no cast rules of their own.

Google's Cast design checklist for senders is a list to compare against, not the rule. Kaeri's design language and each platform's conventions decide, and where Kaeri differs on purpose the line says so. A TV running Kaeri's Android TV app is reached through Play on TV and keeps its own remote sheet; the mini player and the remote below are for Chromecast only.

Words used here: the cast button is the toolbar button with the cast glyph. The picker lists TVs. The mini player is the bar that shows a cast while browsing. The remote is the full controller the mini player opens (the code calls it the controller). The connected dialog is what the cast button opens while a TV is held. A TV is held while the app is connected to it, whether or not anything plays.

### Rules

1. The TV is the truth. The apps show what the TV reports, within a second, and never a guess of their own. The clock stops while the TV waits.
2. Only the viewer stops the TV: Stop casting, Play here, the TV's own remote, another sender, or quitting a desktop app after its question. Leaving the app, locking the phone, closing the remote, a swipe from Recents and a dropped connection all leave the TV playing.
3. Every end says why and offers a way on: Play here, Choose another TV, Choose source or Try again. Nothing needs a second try, a restart or picking the TV again. A state that never resolves is a bug of the highest severity.
4. A cast that did not play never lowers a resume point.

### Cast button

| Platform | Where it shows |
| --- | --- |
| Android | The top bar of Home, Library, Calendar and Seasonal, and the title page in a 40 dp circle while the title can play. Not in Search |
| iPhone and iPad | The trailing toolbar of each tab's root screen and of the title page |
| Mac | The window toolbar and the title page |
| Windows | The title bar, before the sync status |
| Linux | The header bar of each page and the title page |

- Hidden: no TV with Chromecast built in has answered, or Show TVs with Chromecast built in is off. It fades in when the first TV answers and out when the last leaves (fade-in, fade-out). On Windows its slot stays, so the title bar never shifts.
- Available: the outline glyph.
- Connecting: the dot and the two waves light in turn, each from 30% to full over 1.2 s, 0.2 s apart. With reduced motion they hold still at full.
- Connected: the screen filled inside its outline frame. Playing looks the same; the mini player says what plays.
- There is no searching state. The apps look for TVs while they are in front, and the button appears once one answers.
- A tap opens the picker with no TV held, the connected dialog with one held, and a Kaeri TV's own remote when that is what is held.
- A cast started from Play on TV holds its TV too, so the button opens the connected dialog while it plays, never the remote.
- The spoken label is “Play on TV”, “Connecting to Living room” or “Connected to Living room” (`tv-play-on`, `cast-button-connecting`, `cast-button-connected`). Connecting and Connected are announced once each.
- While a TV is held, the title page's main button carries the cast glyph with “Plays on Living room” under it (`cast-plays-on`), Play plays there, and the separate Play on TV button hides.
- Every other Play button that would play on the held TV carries the same cast glyph in place of its play glyph, at the same size: Home's spotlight, a hover card's Play, and Play in a Continue menu where the menu shows glyphs. The “Plays on” line stays on the title page.
- Kaeri differs from Google here: Google keeps the button on screen whenever the device is on Wi-Fi. Kaeri hides it with no TV, as an empty picker helps nobody, and Play on TV on a title or an episode still reaches the picker and its local network row.
- There is no first-time hint or overlay on the cast button.

### Picker

| Platform | Form |
| --- | --- |
| Android | A dialog from the cast button; the Play on TV bottom sheet from a title, an episode or the player |
| iPhone | A sheet at the medium detent with a grabber, growing to large |
| iPad and Mac | A popover from the button, 380 pt wide on iPad and 280 pt on Mac |
| Windows | A `ContentDialog` |
| Linux | A dialog, a bottom sheet in a narrow window |

- From the cast button, the Chromecast group comes first, then On this network with the Kaeri TVs. From Play on TV, On this network comes first, then Chromecast.
- Each row is the TV's own name. The line under it is “Plays through this phone” (tablet, iPhone, iPad, Mac, PC, computer) when the last cast to that TV went through this device, or the TV's model otherwise. It is a forecast from the last cast, and the engine still picks the route each time.
- Only TVs that show video are listed. Speaker groups and audio-only speakers are left out.
- An empty picker shows nothing for 600 ms, then “Looking for TVs on this network” (`tv-looking`), and after 10 s “No TVs found” with its check line and “TVs with Chromecast built in show here too.” (`cast-none-found-extra`).
- With local network access turned down, the picker holds one row, “Allow Kaeri to find devices on your local network” (`cast-local-network`), with Open Settings.
- A TV that leaves the network stays 4 s, dimmed, reading “That TV is no longer on the network.” (`notice-cast-no-device`).
- The TV that plays carries the filled glyph and a check, spoken as Connected (`tv-status-connected`).
- On Windows, “Windows will ask to let Kaeri reach your TV.” (`tv-cast-firewall-ahead`) shows until the first cast has played.
- A pick closes the picker. The cast button goes to Connecting, and when the pick came with an episode the remote opens at once in its starting state.
- Picking the TV that already plays joins its cast and opens the remote. It never starts the episode again.

### Connected dialog

- The title is “Connected to Living room”. Under it, a row with the art, show and episode that opens the remote, or “Nothing playing yet” (`cast-idle`). Then the TV volume row, then one button.
- While something plays, the button is Stop casting (`cast-stop`). It stops the episode and the receiver, and the TV goes back to its own screen.
- While nothing plays, the button is Disconnect (`action-disconnect`). It lets go of the TV, and the cast button goes back to Available.

### Starting a cast

- A title page's Play plays on the held TV. Play on TV on a title or in an episode's menu opens the picker with that episode.
- From the local player, Play on TV sits in the player's top bar. The player pauses, and the cast starts at the player's position once it is past 5 s. The player closes only once the TV plays, so a cast that fails leaves the player where it was. An iPhone or Android phone then turns back to portrait and shows the remote in portrait; on Mac, Windows and Linux the player window closes.
- The mini player only drives the cast that runs; nothing starts from it.
- “Play next on Living room” (`cast-play-next-on`) in an episode's menu queues it after the one playing. It shows once the engine can queue on a TV, and stays hidden until then.
- The remote's line says how the start goes. For the first 4 s it reads “Starting on Living room” (`cast-phase-starting`); past that the line counts: “Starting on Living room · 6 s”, “Preparing the stream · 6 s” while this device readies the stream, or “Waiting for Living room · 6 s” while the TV opens it (`cast-phase-starting-for`, `cast-phase-preparing`, `cast-phase-waiting`).
- The aim is the first frame on the TV within 5 s of the pick when the receiver has to start, and within 1 s when it already runs. A start that fails ends in the failed state with its reason and actions (see Errors) within 60 s, never later.
- The cast plays at the speed the player keeps (Remember speed). The remote has no speed control.

### Mini player

| Platform | Where |
| --- | --- |
| Android | A 66 dp bar at the bottom of the window, above the tab bar on phones |
| iPhone and iPad | The tab bar's bottom accessory (`tabViewBottomAccessory`). Inline, it keeps only the title and play or pause |
| Mac | A 200 × 60 pt card at the sidebar's foot |
| Windows | A 76 epx bar at the bottom of the window |
| Linux | The bottom bar of the window's `AdwBottomSheet` |

- It holds the art, the show, a line with the TV's name or its state (“Paused on Living room”, “Reconnecting to Living room” beside a small spinner), play or pause, Next, and a 2 pt line of the position along its edge.
- It shows on every screen while a cast plays or is paused, except while the local player or the remote is up. With a TV held and nothing playing it hides, and the cast button stays Connected.
- A tap anywhere outside its buttons opens the remote, and on touch a drag up opens it too. While it reconnects, tap and drag do nothing.
- On Android the mini ends with the filled cast glyph. A tap on it opens the connected dialog, with Stop casting, as the cast button does, and the same holds for the glyph in the remote's header.

### Remote

- From the top: Close (a chevron, `cast-controller-close`), the status line and the cast glyph, the art at 16:9, the show (it opens its title page, spoken “Open Hoshikuzu no Tabibito”, `cast-open-show`) and the episode, the seek line with elapsed and remaining time, then back 10 s, play or pause, forward 10 s and Next. Then the corner card (Skip opening, the Undo note or Up next), Subtitles, Audio, TV volume, and the footer: the state's two actions, and More with Choose another TV… and Stop casting.
- Subtitles lists Off and each track, applied on the TV at once. Audio shows only with more than one track; a change reloads at the same position. A track list with nothing in it reads None and cannot be opened.
- Every row is there from the first frame of the starting state. Between starting, playing, paused, reconnecting and ended, rows dim or change their words in place and never move. The art shrinks to make room for Up next on standard.
- Commands reach the TV within a second, and the remote shows the TV's answer, not the tap.

| Platform | Form |
| --- | --- |
| iPhone | A full screen cover grown from the mini player |
| iPad | Full screen, with the art beside the controls at regular width and above them in portrait |
| Android | The whole window, grown from the mini player or the button that started the cast |
| Mac | A 400 pt panel over the content, grown from the sidebar card. A click outside closes it |
| Windows | A panel morphing from the mini bar, the art flying across. Below 1000 epx the controls stack under the art |
| Linux | The bottom sheet grown from its bar, 440 px wide, or full width in a narrow window |

- The drawer: on every touch platform the remote opens and closes by drag as well as by tap. Up from the mini player opens it, and down on the remote outside its sliders closes it. It follows the finger one to one and settles with the release's speed on the standard spring, open past half the way or on a flick. It can be caught while it moves either way. Sliders and a list not scrolled to its top keep their own drags.
- Back on Android, the escape gesture on iPhone and iPad, and Esc on Mac, Windows and Linux close the remote. Closing it never stops the cast.
- On Mac, Windows and Linux, Space plays or pauses and Left and Right step 10 s while the remote is open.
- Kaeri differs from Google here: Google's mini controller and expanded controller are separate screens. Kaeri's are one surface, the drawer, so the move between them follows the hand.

The status line, from the engine's state:

| State | Line |
| --- | --- |
| Starting | “Starting on Living room”, counting past 4 s |
| The TV loads or waits for the stream | “Waiting for Living room · 6 s”, under the seek line, with the clock stopped |
| Playing | “Playing on Living room” (`tv-status-playing`) |
| Paused | “Paused on Living room” (`cast-status-paused`) |
| Reconnecting | “Reconnecting to Living room” (`tv-status-reconnecting`) |
| Held, nothing playing | “Connected to Living room” (`cast-button-connected`), with no spinner |
| Never played | “Couldn't start on Living room” (`cast-couldnt-start`) |
| Played, then ended | “Casting stopped” (`cast-stopped`) |
| Up next counting | “Up next · plays in 8 s” (`cast-up-next-plays-in`) |

### System surfaces

These show while a cast plays or is paused and the local player is down, and go when the cast ends or the local player takes over. Commands from them reach the TV within a second.

| Platform | Surface | Holds |
| --- | --- | --- |
| Android | A Media3 `MediaSession` in a `mediaPlayback` foreground service: the notification, the media card in the shade and on the lock screen | The art, the show, the episode and “Casting to Living room” (`cast-notification-line`). Back 10 s, play or pause, forward 10 s, Next and Stop. A tap opens the remote. The session is a remote one, so the volume keys reach the TV |
| iPhone and iPad | Now Playing on the lock screen and in Control Center (`MPNowPlayingInfoCenter`, `MPRemoteCommandCenter`) | Title, episode and “Casting to Living room” as the album. Play, pause, toggle, change position, skip 10 s |
| Mac | Now Playing and the media keys | As iPhone, with next and previous episode in place of the 10 s skips |
| Windows | System media transport controls and the taskbar thumbnail buttons, as video | The show, the episode and “Casting to Living room”. Play, pause, seek, and Previous and Next as the previous and next episode, as on the Mac. The remote keeps its 10 s steps |
| Linux | MPRIS | The show, the episode and the art. Play, pause, Next, Seek. Stop stops the cast, Raise opens the remote, Volume sets the TV |

- Every one of these follows the title page's spoiler rule: an episode title the title page hides shows as “Episode 8”. Private mode hides the show too, as for local playback.
- Android's notification stays while the TV is paused.
- Kaeri differs from Google here: Google says a lock screen is not possible for a cast on iOS. Kaeri holds a silent audio session while a cast runs (see Background), so iOS gives the cast a lock screen and Control Center like any player.
- Android's output switcher: once the routing spike lands (a `MediaRoute2ProviderService`, or Media3's routing controller id), the media card's output chip names the TV and the switcher can stop the cast or move it back to the phone. Until then the chip stays as it is.

### Volume

- The remote and the connected dialog hold the TV volume row. A TV that takes a level gets a slider, sent when the finger or pointer lets go, and a Mute button. A TV whose volume only its own remote sets (fixed volume, often over HDMI-CEC) reads “Set on the TV” (`cast-volume-fixed`) with no slider and no Mute: such a TV says it took a level or a mute, but its sound stays where the TV has it.
- A TV that refuses a level or a mute loses that control for the rest of the cast. The engine reports both from the TV's receiver status and its answers (`volume_control`, `can_mute`), and the apps show only what it reports.
- With a fixed-volume TV, no key, button or system control sends the TV a level or a mute, and the volume keys keep the platform's own behaviour: Android shows the TV's fixed row and changes nothing, iPhone, iPad and the Mac change only the device, and Windows and Linux change only the computer.
- Mute shows the TV's own mute, read from the TV's receiver status, never from the stream's volume. A change made with the TV's remote or another sender shows within a second.
- Kaeri never sets a level of its own. Only the viewer's changes are sent.
- Android: the volume keys step the TV by 5% while it takes a level, in the app and, through the media session, with the screen locked or the app in the background. The system's volume panel shows the TV's row.
- iPhone and iPad: the volume buttons change only the phone. The TV's volume is set from the remote's slider and Mute. iOS gives apps no dependable way to take the buttons in the background or on the lock screen, and Google's own iOS guide no longer supports it either. The lock screen's volume slider is the phone's.
- Android with a fixed-volume TV: the volume keys show the system's volume panel with the TV's fixed row and change nothing, in the app and through the media session alike. The remote has no Mute.
- Windows and Linux: the keyboard's volume keys stay the computer's. The remote's slider sets the TV.

### Next episode and the end of a show

- Up next follows Auto-play next, as in the player. The remote's corner card reads “Up next · plays in 8 s” with Cancel and Play now, and the TV shows its own Up next card with the same count. With Auto-play next off, the card waits for Play now.
- The engine finds the next episode ahead, so the next one plays within about 2 s, in the background and with the phone locked too.
- Skip opening, Skip ending and the automatic skip's Undo work as in the player, and the TV shows “Skipped opening” for 3 s.
- After the last episode the TV shows “Finished episode 12”, the remote closes, the mini player hides, the cast button stays Connected and the connected dialog reads “Nothing playing yet”.
- Kaeri's receiver waits 10 minutes with nothing playing. In its last 30 s it counts down, “Closing in 30 s. Choose an episode on the iPhone to stay.”, then it closes and the cast button goes back to Available.
- A cast paused for 10 minutes ends as if stopped, with its position saved.

### Background and lock

A TV that fetches the stream itself needs nothing from the device once it plays. A stream that goes through this device (a remux, a local file, a torrent) needs the app running for as long as the TV plays, so each platform keeps it running.

| Platform | While a cast plays |
| --- | --- |
| Android | A `mediaPlayback` foreground service holds a low-latency Wi-Fi lock and a partial wake lock. The cast counts as playing, so torrents keep running with the screen off. Swiping Kaeri away from Recents leaves the cast and its notification |
| iPhone and iPad | A silent, non-mixable `.playback` audio session keeps the app running with the phone locked or Kaeri in the background (Johan's “Take over”, 16 November). Other apps' audio stops when a cast starts. The idle timer is off only while the remote is up |
| Mac | Idle sleep is held off while a cast plays |
| Windows | Closing the window hides Kaeri in the notification area while a cast plays, and says so the first time. The system stays awake while the stream goes through this PC; the display may sleep |
| Linux | Suspend is inhibited while the stream goes through this computer, with the reason “Sending an episode to a TV” (`tv-cast-inhibit-reason`) |

- When an app can't stay running and the stream goes through it, it tells the TV it is away and the TV pauses. Kaeri's receiver holds the picture with “Waiting for the iPhone” and “Open Kaeri on the iPhone to keep watching.” (`receiver-sender-gone-*`), and plays on when the app is back.
- A Mac quit while casting asks “Stop casting to Living room?”, “Quitting Kaeri stops the episode on Living room.”, with Cancel and Stop and quit (`cast-quit-*`). Windows and Linux ask “Stop casting and quit?”, “Hoshikuzu no Tabibito is playing on Living room. Quitting stops it.” (`desktop-cast-quit-*`). Cancel is the default and Esc.
- Kaeri differs from Google here: Google leaves the TV playing when a sender goes. A desktop app usually sends the stream itself, so quitting would cut it off anyway, and the question says so first.

### Leaving and coming back

- Back in front, the app joins the receiver session that runs, never launching the receiver again. The cast button shows Connected and the mini player is back within 1 s, at the TV's position.
- After the system ended the app, or after it was closed or force quit mid-cast, opening it finds the cast it left and joins it the same way. On Android the notification comes back. A stream that went through the ended app is loaded again on the TV where it stopped.
- Quitting the app leaves the cast running too. The engine's exit closes its connection to the TV without telling it to stop and keeps the record, so an iPhone swiped away, an app the system ends and a desktop app closed with nothing on the TV are joined at the next launch. Only Stop casting ends the TV's session on the way out: a desktop's quit question sends it ahead of the quit, and the exit waits up to 2 s for the TV to take it.
- While a cast runs, the engine keeps a small record of it in its data folder (`remote/cast-session.json`): the TV with its last address, the receiver's session and the episode on the TV. The record follows the cast from episode to episode, and goes when the cast ends, is stopped, is taken over, or Play here runs.
- The record counts for 15 minutes after the TV was last heard, plus what was left of the episode then. Kaeri's receiver plays the episode to its end on its own and closes 10 minutes after it has nothing playing or stays paused, so past that there is nothing left to join. The 5 minutes over cover the time between the record's updates.
- At launch, and only when a record that still counts is there, the engine tries that TV at its last address for up to 10 s. Without a record, a launch looks for no TV on the network. With Show TVs with Chromecast built in turned off, nothing is tried and the record goes.
- Only the app opened in front does this. An engine started for a background task, such as a scheduled refresh, a notification's action or a widget's update, neither reaches for the TV nor touches the record.
- When the TV's receiver still runs that session with the same episode, or with nothing playing when the record has none, the app joins it quietly. There is no Connecting state: the cast button shows Connected, and the mini player and the remote are back at the TV's position, as if the app had never left.
- When the TV runs another episode or another app, has closed the session, or doesn't answer within those 10 s, the record is dropped with no notice and no error, and the app opens as if no cast had run.
- This lives in the engine, so every platform resumes the same way with no step of its own.
- While a backgrounded app joins again, the mini player and the remote read “Reconnecting to Living room” with a small spinner.
- A silence that spans a suspension, such as an iPhone frozen in the background, is a reconnect and not a loss: “Casting stopped” never flashes on the way back.

### Dropped connection

- The engine pings the TV every 5 s, and 15 s without a word closes the connection. It then connects again for 20 s, joining the same receiver session. The TV plays on meanwhile, and only after those 20 s does the cast count as lost.
- From the moment the connection closes, the mini player and the remote read “Reconnecting to Living room” (`tv-status-reconnecting`) with a small spinner, for the engine's 20 s.
- A lost cast reads “Casting stopped” with the notice “Lost Living room, so casting stopped.” (`notice-cast-lost`), and offers Play here and Choose another TV. With the remote closed, the notice carries Play here.
- A device on another network than the TV, or behind a VPN, gets “This phone isn't on the network Living room is on, or reaches it through a VPN. Connect both to the same network to cast.” (`notice-cast-not-same-network`).

### A stop from outside and another sender

- A stop on the TV (its remote, another phone's cast card or the system's own cast controls) ends the cast. While the engine learns why the receiver left, up to 4 s, the clock stops and the line reads “Waiting for Living room”. Nothing starts on the TV again afterwards.
- The cast then ends with “Living room stopped the cast.” (proposed) and Play here, for 8 s.
- Another sender starting something on the TV ends the cast at once with “Another phone started something on Living room, so casting stopped.” (`notice-cast-taken-over`) and Play here. The notice goes after 8 s, and at once when a new cast starts. Another Kaeri device loading its own episode on the same receiver counts as taking the TV. Kaeri never takes the TV back.

### Receiver fallback

- Kaeri's receiver has 8 s to say it is ready. If it doesn't launch or doesn't answer, the TV's Default Media Receiver plays the episode instead. Every cast tries Kaeri's receiver first and falls back only when it fails on that cast; no TV is remembered as one that fails.
- Only a receiver that fails while an episode loads falls back. One that played and then left ends the cast, and a TV where the viewer stopped the receiver is never handed to another app.
- On the Default Media Receiver the TV shows none of Kaeri's screens: no Ready, Waiting or Up next cards on the TV, and subtitles show plain. The remote on the device works the same.
- Kaeri differs from Google here: Kaeri uses its own receiver for its screens, typeset subtitles and formats the Default Media Receiver can't read, and falls back to Google's only to keep the episode playing.
- Each fallback shows a notice, also kept in Messages: “Living room plays this in its own player. Subtitles show as plain text.” (proposed).

### Errors

The remote's line says whether the cast ever played: “Couldn't start on Living room” before the first frame, “Casting stopped” after it. The notice under it says why, and the footer offers two actions, the first in amber. Vermilion marks the glyph or dot only.

| Cause | Notice | Actions |
| --- | --- | --- |
| The TV can't decode the video | `notice-cast-video-codec` | Choose source, Play here |
| The TV can't play the audio and this device can't convert it | `notice-cast-audio-codec` | Choose source, Play here |
| A kind of file the TV can't read | `notice-cast-container` | Choose source, Play here |
| The TV played none of the ways tried | `notice-cast-refused` | Choose source, Play here |
| The TV never started reading the stream | `notice-cast-never-fetches` | Try again, Play here |
| The source stopped answering mid-episode | `notice-cast-segment` | Choose source, Play here |
| The TV lost the stream from this device | `notice-cast-lost-stream` | Try again, Play here |
| The episode opens in another app | `notice-cast-deep-link` | Choose source |
| Another network or a VPN | `notice-cast-not-same-network` | Play here, Choose another TV |
| The TV stopped answering | `notice-cast-lost` | Play here, Choose another TV |
| The TV left the network | `notice-cast-no-device` | Play here, Choose another TV |

- When a segment does not come, Kaeri's receiver tries it six times over about 12 s, then skips past it and plays on. Three missed in a row end the cast with `notice-cast-segment`.
- When the TV can't keep up with typeset subtitles, it shows them plain and says so once per TV (`notice-cast-subtitles-plain`). The episode plays on.
- Kaeri's receiver shows its own error screen on the TV: “Couldn't play episode 8”, the reason (“This TV can't play HEVC video.”) and “Choose another source on the iPhone.” (`receiver-error-*`).
- Choose source opens the source picker for the episode and casts the new pick to the same TV.

### Play here

- Play here (`cast-play-here`) stops the TV and opens the episode in the player on this device at the TV's last position, behind the starting screen, within about 2 s. On a phone the player turns to landscape as usual.
- It works after the cast ended, from a lost TV or a takeover too, at the last position the TV reported.

### Progress

- A cast saves its position as local playback does, from the TV's reports: the resume point, the watched mark at 85% and the trackers.
- The TV's reports count only once it has played or paused. A cast that never played, or ended before the TV moved, leaves the resume point as it was and never saves 0 s over it. A stop from outside keeps the last position the TV reported.
- After a rejoin the position played meanwhile comes from the TV.

### Accessibility

- The mini player is one element. Its label is the show and the line (“Hoshikuzu no Tabibito, Playing on Living room”), its hint “Opens the controls” (`cast-mini-opens`), and play or pause and Next are its custom actions.
- The remote's seek line adjusts in 10 s steps and reads as in the player. The volume slider reads its level. An empty track row reads None.
- Connecting and Connected are announced once. A cast joined quietly at launch announces Connected at most once, and never Connecting. An end is announced with its notice, a failure at high priority. Up next is announced when it appears and once at “Plays in 8 seconds”, as in the player.
- On Mac, Windows and Linux, focus goes to play or pause when the remote opens and back to what opened it when it closes.
- Reduced motion: the drawer and the morphs become a crossfade in place (standard), a drag on touch no longer follows the finger and opens or closes past a fifth of the way or on a flick, and the connecting glyph holds still. Linux follows libadwaita, which cuts at once. The app tells Kaeri's receiver, and the TV's moving scene stands still too.
- Haptics follow the Haptics table: Skip, Undo and Play now on the remote get the light impact, nothing else.

### Kaeri's way against Google's checklist

Google's checklist is a lookup, not the authority. These are the places Kaeri goes its own way.

| Topic | Google's checklist | Kaeri |
| --- | --- | --- |
| Receiver | Any receiver | Kaeri's own, with the Default Media Receiver as the fallback |
| Cast button with no TV | Shown whenever on Wi-Fi | Hidden; Play on TV reaches the picker |
| First-time hint | An overlay on the cast button | None |
| Mini player and remote | Separate bar and screen | One drawer, opened and closed by drag or tap |
| Fixed-volume TVs | Not covered | “Set on the TV” with Mute |
| Volume buttons on iOS | No longer supported | The phone's only; the TV from the remote |
| Lock screen on iOS | Not possible | Now Playing, through the cast's audio session |
| Local playback | Not covered | Play here moves the episode back at the TV's position |
| Leaving a desktop app | The TV plays on | The app asks, then stops the cast |
| Desktop volume keys | Not covered | The computer's; the TV from the remote |

## Home

The behaviour the Home board sets for every app (31 October 2026). The engine sends Home whole (`Event::Home`): the spotlight, then the sections in order with their headings, cards, lines and counts. No app decides what goes where, which section shows or how many cards it holds.

- The order is the spotlight, Continue (up to twelve, with View all), Starting in the next season (in the two weeks before it starts), This week, Up next for you, This season, Because you finished a title, More of a genre, then the closing line. With no list and nothing watched, This week and Trending now follow This season. That This week shows, for each day, up to three of the season's most popular shows, premieres first, from the airing schedule of the next seven days. Trending now is a poster shelf of what is trending across seasons. With a list or a show watched, This week holds only the shows followed and Trending now is left out.
- An empty section is left out with its heading. Home has no empty state of its own.
- The spotlight is the viewer's own next thing: a show in Continue with an episode waiting, else the first of Up next for you. Only when they have neither is it this season's most popular title they can start, labelled “Popular this season”, never “for you”. It changes when the pick changes, never on a timer, and a show in it stays first in Continue.
- One amber per view: the spotlight's main action. Progress fills on cards are silk. Water marks a new episode, always with words (“out today”).
- Text never sits on art. On desktops the spotlight's text comes first and the art sits on its right, 16:9 at radius 16, the text centred on it: 560 of a 992 pt column on a Mac, 620 of 1116 on an iPad across and 392 of 772 upright. Where that leaves the text under 320 pt, as in a narrow window, the spotlight stacks as on phones: the art above, then the text, the main action full width with Details and More in a row under it. There is no scrim and no gradient behind text.
- The spotlight's text is its label, the title on up to two lines, its other title, the facts line in small capitals (“TV · 24 episodes · Autumn 2026”), the synopsis, then the progress track with the time left, “Episode 5 is out” with the water dot while the show airs and that episode is its newest, or “Episode 5 next” otherwise, and the actions. “Not found in your sources” goes under the actions.
- Spotlight actions are the main action (Resume episode 3, Play episode 1, or Add to Planning when no source has it), Details, Trailer and More. More holds Not interested for a suggestion or the popular pick, and Mark episode 3 as watched and Remove from Continue for a show in Continue. On TV the tonal Title page button stays beside the main action.
- Continue cards are 272 pt wide on a Mac, 300 on an iPad across, and 260 on an iPad upright and on phones, all 16:9. Posters are 128 pt wide on a Mac, 140 on an iPad across, 128 upright, 112 on phones and 118 × 177 dp on TV. A poster shows the short reason; the hover card and the accessibility label carry the full one.
- Headings are 17 pt semibold on a Mac and 22 pt (phones 20) bold on touch. The words beside a heading (“Autumn 2026” beside This season, “15 shows” beside a long Continue) are secondary text in haze, worded by each app with its own season names from the season the engine sends. Links at the end of a heading are silk with a chevron.
- This week sits under a faint rule: seven columns from today on desktops (four on an iPad upright), and on phones a strip of all seven days in 150 pt columns that scrolls sideways. Each broadcast shows its cover, the time first (“Out 2 h ago” with the water dot once it has aired), the title on up to two lines and the episode. A day shows three entries. When Today has more, it shows the window around the current time: the most recent broadcast that is out, then the next ones still to come, and when too few are left to come it fills from the earlier ones so the column stays full, always in time order. “N more” counts what is hidden and opens the full day in the calendar. Other days show their first three.
- A title appears once across the discovery shelves, and Up next for you leaves out the title the spotlight shows.
- Desktop shelves page with arrows that show while the pointer is over the shelf.
- On TV, focus starts on the spotlight's main action. A focused card gets the silk 3 dp ring 3 dp outside its art and scales to 1.05; the spotlight never scales.
- Text AniList marks as a spoiler shows as the Discussions spoiler bar in the spotlight and the hover card, and opens for the visit on click, tap, Space or OK.
- When the queue changes while Home is open, Home updates in place: the spotlight crossfades, the card leaves Continue and the shelves close the gap.
- Not interested takes the title off every shelf at once, with Undo in the notice for 8 s. Settings, Hidden titles lists what is hidden, with Restore. A title hidden before it aired comes back when it airs.
- When someone shows interest in a title (the spotlight on screen, a hover card, a focused TV card, a title page), the app asks whether its sources have it. Only a miss is marked: “Not found in your sources”, and the main action becomes Add to Planning, or Details for a title on the list in any status or in Continue, as it is the viewer's already (the engine's `home_checked_action`). A check that cannot tell shows nothing. A miss found this way never shows a notice; notices are for an action that fails, such as Play.
- Signed out, the shelves carry no sign-in prompt. Only the closing line has Sign in to AniList. With no source installed, the closing line says to add one. The demo counts as a source here, so with only the demo on, Home ends as it does for anyone else.
- Home ships dark, like the rest of the app. In a future light appearance, the main action keeps the amber fill with an ink label.

## Calendar

The behaviour the calendar board sets for every app. The engine owns the range: `CalendarWindow` carries `floor` (90 days before the anchor) and `ceiling` (28 days after it), and no app keeps those numbers.

- All airing is the default and comes first in the control, then My list. The pick is the `CalendarMine` setting (off by default), so Calendar opens on All and remembers the last choice. The label is "My list" everywhere.
- The first load is about a week each way. Anything else pages in with `LoadCalendarPast` and `LoadCalendarAhead`, asked when the loaded edge is one screen (a week on a grid) away, and with `through` set to the day a grid is stepping to. Pages are numbered from the last page held plus one. A refresh the person asks for sends `RefreshCalendar`.
- Desktops keep Previous, Today and Next together, always present. Today is turned off while the current week shows, which also says where you are. Ctrl or Command with the left and right arrows steps a week, and with T goes to today.
- Today is marked by words and place, never amber: the word Today leads the day's label and the column stays raised. The only amber in the calendar is a selection.
- The now line is silk, 1 px, with the time beside it. It sits between the last broadcast out and the next, today only, and is spoken as "Now, 16:42". Nothing aired yet: under the Today heading. Everything aired: closing the day. Nothing airing today: no line.
- Where the calendar stops, days keep their headers in haze, one line spans them ("The calendar goes back 3 months.", "The calendar goes 4 weeks ahead.") and the arrow on that side is turned off.
- A week that is not loaded follows the States rules: nothing for 600 ms, placeholders, then the activity line after 4 s. A failed page keeps what arrived and puts one line with Try again in the week's place, with the vermilion on the glyph only.
- My list with nothing airing is a line in place with Show all airing, not a full-page state.

## Search

What is typed and every filter are one `SearchQuery`. The engine owns the rules: what a click on a genre does (`picking_genre`), what a chip says (`active`), what it takes off (`without`), what Clear filters leaves (`cleared`) and the count on the Filters button (`advanced_count`). No app keeps its own copy of these rules. The genres, tags and streaming sites come from the engine's facets (`LoadSearchFacets`, `Event::Facets`).

- The results follow the field as it is typed in. Return or Enter searches at once, in place, without a page for Back. While AniList's limit holds typing back, one line says so and Return or Enter still searches.
- A row of the common filters sits above the results: genre, year, season, format, status and Available, then the sort and Filters. Each says its name until set, then what it has. Where the row does not fit it scrolls sideways, and Filters stays at its end.
- Under the row, each filter set is a chip that takes it off, in the engine's order and words. A genre or tag left out reads “Not Romance”.
- Filters opens every filter: genres, tags by category or found by name with the tag rank, years, episodes and episode length with presets, the least score, Hide obscure titles, source material, country, streaming sites, Licensed only, and Titles on my list while AniList is signed in. A click on a genre or tag includes it, a second leaves it out, a third lets it go, and a context menu offers each. Each change searches; there is nothing to apply. Reset clears the filters and keeps the sort.
- On a Mac the filters are a 340 pt panel at the trailing edge (⌥⌘F); on an iPad an inspector and on an iPhone a sheet. Windows has a 340 epx panel at the right edge, opened by Filters or Ctrl+Shift+F, since Ctrl+F and Ctrl+E go to the search box. Esc closes it.
- A genre or tag typed in the field is offered as a filter. Choosing it adds the filter and clears the words it was found by.
- The Trending rail scrolls sideways with no scrollbar, as Home's shelves do.

## Reading

### Chapter lists open on the current chapter

Decided 10 November 2026. A chapter list that opens on its own opens with the current chapter in the middle. That covers the reader's chapter list in every form (the Mac and Linux popover, the iPhone and Android sheets, iPad, tablet and e-ink) and Choose chapters, the download picker on the series page. The series page itself still opens at its header.

- In the reader, the current chapter is the one open. Outside it, it is the chapter in progress, or else the one after the last chapter read: the same place Choose chapters starts its picks from. With nothing read, or everything read, the list opens at its top.
- The row sits as near the middle as the list allows. Near either end it stops at that end, and a list short enough to fit does not move.
- Nothing scrolls into place. The list is positioned before its first frame is drawn, or under a crossfade of the window, never by a fade through an empty screen.
- On e-ink, Contents opens on the page that holds the current chapter, with no scrolling.
- VoiceOver, TalkBack and the keyboard on Mac, Windows and Linux start on the current chapter's row.
- Mark read up to is an action on a chapter's row, and a volume on the series page opens in place, so neither opens a list of its own.

### Look on e-ink

Manga and webtoons on e-ink are drawn on paper only, as the e-ink board draws them, so their reader settings offer no Look. Novels on e-ink offer Paper and an opt-in Dark.

### Tap zones

Decided 10 November 2026, with the Android review on 11 November. Where a tap lands on the page decides whether it turns forward, turns back or shows the controls. The engine owns the zones and the hit test (`tap_action` and `tap_map` in `kaeri-model`), and every front end asks it rather than keeping fractions of its own.

- Paged reading offers Auto, Sides, L shape, Wide next, Top and bottom, Next on both sides and Off. Auto is Sides, or L shape for vertical pages. Scrolling reading, the strip and the scrolled novel, offers the same six without Auto. Paged starts on Auto on phones and tablets and on Sides on e-ink and desktop. Scrolling starts on Off, where a tap shows the controls.
- Zone size is Standard (thirds) or Small (quarters), and two switches flip the zones left and right or top and bottom. The zones mirror with the reading direction. Flips never change which way the page moves.
- The settings belong to the device, whatever the series or medium, and are not synced.
- The Tap zones row (Click zones on Mac, Windows and Linux) opens a page of its own inside the reader's settings, on the kind of reading that is open. It has Paged and Scrolling segments, a tile for each layout as a radio group, Zone size, the two flips, Show zones and a line such as "Stays on this phone". Every change applies at once. Show zones is off for Off and hidden under a screen reader.
- On pages a tap acts at once. On a zoomed page every tap shows or hides the controls. A spread takes its zones from the whole screen, not from each page.
- In a strip a tap waits out the double tap time. Next and Previous scroll 90% of the visible height over 300 ms, at once with Reduce Motion or in Paper mode, and a second tap during a step adds its own step. A touch on a strip that is moving by itself only stops it. A tap up to 120 ms after the strip came to rest by itself counts as a normal tap.
- The guide draws the zones over the page the first time each kind of reading opens on a device, and again when the layout, size, flips, flow or sideways direction differ from what was last seen. It also shows when the settings close after a tap zone change, and from Show zones. It never shows for Off, on a zoomed page or under a screen reader.
- The guide paints Next in the zone blue at 86%, Previous in pale blue and Controls in cream at 82%, with a hairline only where two kinds meet. One cell of each kind carries its name and arrow, and "Change in Reader settings" sits under Controls. On desktop the key for each arrow replaces that line.
- The guide fades in over 200 ms and stays with no timer. The first touch clears it with a 300 ms fade out and also does what it touched, as a crossfade, never through an empty page. The guide counts as seen once that finger lifts. In Paper mode it comes and goes at once. A guide that comes back takes the controls away.
- On desktop a click in Next or Previous turns the page whether the controls are up or not, and only the Controls zone shows or hides them. While the controls are up, an arrow button sits at each edge. They are real buttons, reachable with Tab, and fade with the controls. A drag over 8 pt is not a click, and on the Mac a two-finger sideways swipe turns.
- Screen readers get no zones and no guide. The page is one element with the actions Next page, Previous page and Show controls, or Scroll down and Scroll up in a strip.

On e-ink:

- One choice covers all reading, strips included. The page lists the layouts as radio rows, each with a small diagram and a line saying where its zones are. The line follows the size and the flips. Sides at Standard gives Next 40% of the width on the reading side, Controls the middle 30% and Previous the other 30%.
- Swipes turn pages is on at first. Off, swipes stop turning while taps and page buttons still turn, and a drag is neither a turn nor a tap.
- Off with Swipes turn pages off is allowed, with a warning in place of a block: the line under Off reads "Only page buttons turn pages". On a device without page buttons, that says nothing will turn the page.
- The Tap zones page covers the whole screen and fits without a scroll. It has no rule over it, and a 2 dp ink rule runs under its header from edge to edge, as on the other full e-ink pages.
- The guide is opaque black, grey and white with 2 dp rules. It notes at its foot that page buttons also turn pages, and on sideways pages Next says "Tap, or swipe" with the direction.
- The guide comes in one refresh. The first touch clears it in that touch's own refresh, and the device decides the kind: a full refresh only when full refreshes on image pages are on.
- E-ink never glides. Turns, strip steps and the guide all jump in one refresh.

## States

Every screen has loading, content, empty, offline and failed states. All of them follow the TUI's rule: nothing for the first 600 ms, then the state shows where it applies.

### Loading

- Under 600 ms the previous content stays, or the ground stays empty on a first visit. Most loads end here.
- Past 600 ms, static placeholder rows appear in the real layout (`.redacted(reason: .placeholder)`, T8). They stay at least 0.3 s and are replaced in one crossfade (standard). Past 4 s the job's activity line appears below them: “Loading this season”.
- Covers fade in when they arrive (fade-in). Until then, or if they fail, a Raised plate stands in, with no broken-image glyph, and failed covers retry later.
- Home's sections load separately. What is local (the spotlight from Continue, Continue, and anything kept from the last half hour) shows at once with no placeholders. A discovery section still on its way gets placeholders from 600 ms in its own place, so nothing above it moves when it lands, and the activity line reads “Loading suggestions”.
- A title page opened from a list shows the head and main actions the list knew at once. The rest waits for the page under placeholders that take their room from the first frame, and the page replaces them in one crossfade where they stand, so nothing below the actions moves when it lands. The title page is the one exception to the 600 ms rule: its placeholders show with the page from the first frame, and the content replaces them the moment it lands, with no minimum hold. The services line under the actions keeps its room the same way until it is known where the title is listed, and closes in that crossfade when there is nothing to say.

### Empty

Nagare (cell 5, 100 × 160 pt) stands above a title, one line and at most one button. Small, frequent empties such as a filtered list or a search use `ContentUnavailableView` without Nagare. Nagare appears only here, on first launch and in the About window.

| Screen | Title | Line | Button |
| --- | --- | --- | --- |
| Library, signed out | Your AniList list shows here | Sign in to sync what you watch and where you stopped. | Sign in to AniList |
| Downloads | No downloads | Downloaded episodes play without a connection. | none |
| Sources, no sources | No sources yet | Sources are where episodes come from: folders on this device, your media server, and plugins from plugin stores you join. | Join a plugin store |
| Search, no results | `ContentUnavailableView.search(text:)` |  |  |

Home has no empty state. Its empty sections are left out, and with nothing watched it still has the popular pick, This season, This week and Trending now. Nagare stays for Home offline with nothing saved (see Offline).

### Offline

- `NWPathMonitor` drives one app-wide state. Cached screens stay usable, with “Offline. Downloaded episodes still play.” under the title in haze beside a `wifi.slash` glyph, not a coloured banner.
- A screen with nothing cached shows `ContentUnavailableView` (“You're offline”) with Show downloads. Nothing is disabled ahead of time. When the connection returns, the line fades and the screen refreshes once.
- Home offline shows what it last loaded, whatever its age, with “Offline. Showing Home from 14:20.” in the same place and style. The time is when the oldest part shown was loaded. With nothing saved it shows Nagare, “You're offline”, “Home needs a connection the first time it opens. Downloads still play.” and Open Downloads.

### Errors

- Errors show where the action happened. A screen that failed to load shows `ContentUnavailableView` with the reason and Try again. A failed row action restores the row and a notice says why. A failed playback shows “Couldn't play episode 8” in the player with Choose source and Close.
- The second line of a failed start says, when every source asked said it lacks the episode, why and who was asked: “No source has episode 8. Alpha and Brook were asked.” Only then does it say no source has the episode. Otherwise it says what each source did, as the Details rows do: “Couldn't reach Alpha. Brook doesn't have episode 8. Harbor isn't asked while torrent playback is off.” A source that didn't answer, took too long or was skipped is one the start couldn't reach, and Try again is the primary button. A source held back by a setting or a check (torrent playback off, the proxy check not passed, torrents off on cellular) is never asked, never counts as asked and never counts as one the start couldn't reach. Its Details row comes after the asked ones with a hollow mark, no seconds and “Not asked · Torrent playback is off”. A source resting after recent failures is asked last rather than left out, and Try again gives the sources the last start couldn't reach a fresh chance.
- When no source lists a release for the episode, the source picker says “No source lists episode 8.” when every source answered, or “No source that answered lists episode 8.” when any failed, took too long or wasn't asked, and one line for each source by the name it goes by: “Alpha didn't answer”, “Brook doesn't have episode 8”, “Harbor isn't asked while torrent playback is off”. Try again is the primary button when any of them failed or was held back, and Open sources otherwise. Each release names its source by its display name, never its id. A single release is picked as the list arrives, so Play works at once.
- Vermilion colours the error glyph (`exclamationmark.triangle.fill`) and nothing else. The full error chain goes to Messages, and the screen shows its first clause in plain words.
- On Home a section that failed to load is left out, or keeps what it showed before, and one notice says “Couldn't load suggestions” with Try again, however many sections failed.
- System alerts only confirm destructive actions: deleting a download and its file, leaving a store, removing a member.

### Notices

Engine notices appear in a notice capsule: glass (`glassEffect(.regular, in: .capsule)`) at the bottom centre, above the tab bar on iPhone and 16 pt above the window's bottom edge on Mac. At the default text size it holds one or two lines, with the hint as a button on its trailing side. On iPhone and iPad the words wrap in full at every text size. Above the default size the capsule becomes a rounded rectangle, and at accessibility sizes the button goes under the words. The system uses this shape for passing confirmations, such as AirPods connecting or “Added to Library” in Music. It stays clear of the toolbar and the Dynamic Island, puts the button within thumb reach and never takes focus. An alert would interrupt for something that needs no answer.

- Info notices stay 4 s, notices with a button 8 s and alerts 8 s, plus 1 s for every 10 words past 12. Timers pause under the pointer or VoiceOver focus and while the app is inactive. The other platforms differ here, see Notice timing on other platforms below. A swipe down or a click dismisses. A newer notice crossfades over the current one.
- `NoticeHint` becomes the button: Stop for `StopPlayback`, Open stores for `OpenStores` (it goes to Plugin stores), Sign in for `KitsuCredentials` (it opens the Kitsu sheet).
- While the player is up, playback notices show in its top leading corner. Notices that arrive in the background wait up to 60 s for the app to become active. All of them go to Messages, the TUI's recent messages.
- Anything that needs an answer is a sheet, not a notice: a device code (up to 15 minutes), a match to choose, credentials.

### Running jobs

A job (`JobStarted`, `JobNote`, `JobDone`) shows where its result will land, after 600 ms, and goes the moment `JobDone` arrives.

| Job | Shown as |
| --- | --- |
| Loading a screen, a title or episodes | Placeholder rows, then the activity line after 4 s |
| Search | A row under the field: Searching for “lantern” |
| Sync | Mac: “Syncing” with a small `ProgressView` in the toolbar status. iPhone: `navigationSubtitle` on Home and Library |
| Starting an episode | The starting screen (T2) |
| Checking sources, installing a plugin, signing in | A `ProgressView` in the affected row or button |
| Queueing downloads | The episode rows show Queued at once; the job shows nothing |
| A `JobNote` with a wait | Added where the job shows, counting down: “Waiting for AniList · 12 s” |

On Mac the toolbar status opens a popover listing every running job with its elapsed time and note: the TUI's activity row, whole.

## First launch

First launch is three short pages and then the app. It never mentions torrents. On iPhone it is a full-screen cover; on Mac and iPad it is a sheet, 560 × 480 pt on Mac. Every page can be skipped, and each step is in Settings afterwards.

1. Welcome. Nagare, the name, and one line: “Keep track of anime and play it from your own sources.” Button: Continue.
2. AniList. “Sign in to AniList to sync your list and where you stopped.” Buttons: Sign in to AniList, Not now. A smaller line says other trackers are in Accounts. Sign-in uses the system web authentication sheet, or the device code sheet when the tracker needs one.
3. Sources. “Join a plugin store with an invite from its owner.” A field takes a pasted invite link, with Join. Below it: “Plugins are written by other people and run on your device. Install only plugins you trust, for sources you're entitled to use.” Button: Skip for now. An invite link opened from Messages or Mail (`kaeri://` URL scheme) jumps straight to this step, filled in.

The app then opens on Home.

### Torrents

Torrents are off by default and live in Settings > Sources as “Torrent playback”, on Mac, iPad and iPhone. The switch turns them on straight away, with no sheet and no question: torrents connect directly unless a proxy is set. Under the switch, off says “Off by default. Torrents connect directly unless you route them through a proxy.”, and on says where traffic goes (“Connecting directly, without a proxy.” or “Through a SOCKS5 proxy at host:port.”).

- “Route torrent traffic through a proxy” is an optional privacy setting, off by default, and shown whether torrents are on or off, so a proxy can be set before the first torrent starts. Its line: “Torrent traffic goes through a SOCKS5 proxy you run or rent. While this is off, torrents connect directly.”
- Turning it on opens the proxy form (host, port, user name, password) with “Other people in a torrent can see your IP address. To keep it private, route torrent traffic through a proxy.” and “Kaeri checks that it can reach the proxy before torrents start. Torrents wait while that check fails.” Cancel leaves it off. Turning it off saves at once (`SetTorrentProxy` with no proxy) and torrents connect directly.
- Once a proxy is set, “Edit proxy…” opens the same form, filled in. The engine's `CheckTorrentProxy` checks the form's proxy and writes nothing, so a failed check leaves the saved proxy and its password as they were. Only a passed check saves it (`SetTorrentProxy`), and a notice says so. A failed one saves nothing, says “Not saved. The proxy check failed, so the saved proxy stays.”, and the form stays open. The form says “Checking the proxy” while it runs, and VoiceOver hears both lines as they come. One check runs at a time.
- While a proxy is set, a “Proxy check” row shows Checking, Passed or Failed (`Event::TorrentProxy`). A failed check says “The proxy check failed. Torrents start once it passes.” and offers Check now (`CheckProxy`). Torrents wait while it fails, and start once it passes.
- The seeding settings (seed after watching, seed for at most, upload limit) appear only once the source is on.

The switch turns on torrent playback, not a source. Kaeri finds no torrents: a source plugin that declares the `torrents` capability names them, and they play through this switch. There is no index address. Such a plugin's row on Sources says “Plays through torrent playback”, and the release picker shows each candidate's own line (`label`) as the plugin wrote it, in the plugin's order.

### Opening your own link

“Open link or file” opens a magnet link or a torrent file the viewer has. It is in the File menu on Mac, Windows and Linux, under the + button on phones and tablets, and on a TV a paired phone sends it (`open_link` in the remote protocol). The apps are the system handler for `magnet:` links and `.torrent` files, so opening one elsewhere lands here.

- The commands are `Command::Opened(OpenedCommand)`. A pasted link or hash goes to `OpenLink`, and a picked file's bytes to `OpenTorrentFile` (a desktop may send the path to `OpenLink`). The engine answers `LinkOpened`, or a notice when it isn't a link.
- The sheet asks “Is this Hoshikuzu no Tabibito, episode 3?” with the title's cover, and three actions: Play, Change and Play without tracking. With no episode in the name it asks for the title and an episode field, and with no guess it says it couldn't tell and opens Change.
- Change lists the guess's candidates and has a search field (`Find`, answered by `OpenedChoices`) and the episode field.
- Play (`Play`) plays it as that episode: history, resume, trackers and sync as any episode. Download (`Download`) queues it for offline as any episode.
- Play without tracking (`PlayUntracked`) records nothing, and says so under the button. Its playback's events carry id 0, and nothing opens a title page for it.
- While torrent playback is off, Play and Download give way to “Turn on torrent playback”, which turns the switch on.

On iPhone and iPad, torrents run while the app is open:

- Streaming and downloading run in the foreground. When the app goes to the background, the torrent session pauses, and it resumes when the app comes back.
- Seeding happens only while the app is open, so seed after watching is best effort. Its row says so and names the device: “On this iPhone, seeding happens only while Kaeri is open.”
- A “Torrents on mobile data” row, off by default, appears on devices with mobile data. While it is off, torrents pause on mobile data and resume on Wi-Fi.
- A torrent episode playing with the phone locked is open; see Decisions for you.

## Accessibility

### VoiceOver

- A cover or row is one element. Its label is the show title, then the English title when it differs (“Hoshikuzu no Tabibito, Stardust Wayfarer”). Its value is the progress in words (“Episode 7, 14 minutes left”). The context menu's items are its custom actions (Mark as watched, Remove from Continue, Download), and the default action opens the title. The Japanese title is read in Japanese (`accessibilitySpeechLanguage` set to `ja`).
- A title page reads title, metadata, main button, progress, episodes, then synopsis (`accessibilitySortPriority`). Section headings are headers, for the headings rotor. Custom rotors (`accessibilityRotor`) give Unwatched episodes on a title page, Days on Calendar and In progress on Downloads.
- In the player the controls stay up while VoiceOver runs. The seek line adjusts in 10 s steps, with the value “12 minutes 4 seconds of 23 minutes 40 seconds”. The magic tap plays or pauses, and the escape gesture closes the player.
- Up next is announced when it appears and once at “Plays in 8 seconds”, never every second. A skip offer is announced once. Every notice is announced (`AccessibilityNotification.Announcement`), alerts at high priority.
- For Voice Control, icon-only controls get `accessibilityInputLabels` (“Skip”, “Subtitles”).
- On Home the spotlight is one element, its label first: “Continue watching. Hoshikuzu no Tabibito. Episode 3, 12 minutes left.” The synopsis is its hint, its default action is the main action, and its other actions are custom actions. The main action follows as its own element, so Switch Control reaches it. Shelf headings are headers, with View all as a button after each. A poster's label carries the full reason (“Because you finished Kumo no Ue no Toshokan”), and a Continue card's progress is said as “46 percent watched”.

### Dynamic Type

App text uses the system text styles. Show titles use Zen Kaku Gothic New through `Font.custom(_:size:relativeTo:)`, so they scale with the style beside them. Mac has no Dynamic Type and follows the system's sizes.

| Surface | Largest size | Past it |
| --- | --- | --- |
| Title page show title | `.accessibility3` | Wraps to at most 4 lines |
| Show title in a list row | `.accessibility2` | 2 lines, 3 at accessibility sizes |
| Grid captions | `.xxxLarge` | Grids become one-column lists with 60 pt covers |
| Metadata lines | `.accessibility1` | Letter spacing drops to 0 |
| Notices | None | Wrap in full, with the button under the words at accessibility sizes |
| Player controls, cards and labels | `.xxxLarge` | Capped, so they never cover the picture |

### Contrast and colour

On the ground (`#161A2E`): silk 13.0:1, water 9.1:1, amber 8.5:1 (and ground on amber 8.5:1), haze 6.0:1, vermilion 5.2:1. Haze on Raised is 5.3:1. All pass 4.5:1 at body size.

- Haze is `#A3A9C4`: 7.4:1 on the ground and 4.8:1 on the selected raised fill (`#343A57`), where it is the text of fields, tonal buttons and selected rows. It is the same hex on every platform.
- Rule (`#434653`) is for dividers. The edge of anything you need to see to use a control, such as a progress track, a slider track or an outline chip, is the control edge, `#727892`: 3.9:1 on the ground and 3.4:1 on Raised (WCAG 1.4.11 asks 3:1). Every platform uses it, Apple included. Faint rule (`#2F3242`) stays for hairlines.
- Increase Contrast (`colorSchemeContrast == .increased`) lifts haze to `#B8BDD6`, the control edge to `#9298B5` and dividers from `#434653` to `#5C6073`.
- The other platforms follow their own high contrast setting and lift the same tokens, with the layout unchanged. Android reads the contrast level (Android 14) and high contrast text live, on the phone and the TV. Windows has a `HighContrast` theme dictionary that maps every app brush to the system colours, with opaque dims and no brand colour. Linux loads a fuller high contrast sheet while libadwaita asks for it: lifted haze and edges, an edge on controls and cards, and near-solid scrims.
- Colour is never the only signal. A watched episode has a checkmark, the water dot comes with “out today”, and an error has a glyph and words.

### Notice timing on other platforms

- Android uses the system's own rule: the times above, or `getRecommendedTimeoutMillis` when the user's time to take action is longer. A notice with a button stays until it is dismissed, acted on or replaced. In the player the Undo and Resume notes also stay past their playback seconds while TalkBack or Switch Access runs.
- On an Android phone or tablet a horizontal swipe dismisses any notice, in either direction, and TalkBack offers Dismiss as an action on every notice. A notice with a button also keeps its close button; an info notice has none, as on the system's own snackbars.
- Windows and Linux use the times above, doubled while a screen reader runs. A notice with a button stays until it is dismissed or acted on. The player's Undo note stays twice as long while a screen reader runs.
- One exception on every platform: the reader's Undo after Not a credit page lasts 8 s, 16 s while a screen reader runs, and then goes by itself. The keep is held until then, and the engine hears of it when the notice times out, at a second keep, or as the chapter closes or another opens.
- Apple keeps its own rule above, which pauses under VoiceOver focus.

### Reduce Motion, Reduce Transparency, captions

- Reduce Motion uses the substitutions in Motion.
- Reduce Transparency turns system glass opaque by itself. The notice capsule and the player's controls switch to solid Raised, and the scrim becomes the ground at 88%, the companion's panel opacity.
- Plain-text subtitles (SRT, WebVTT) follow the system caption size from Subtitles & Captioning, read with `MACaptionAppearanceGetRelativeCharacterSize` and applied as mpv's `sub-scale`. ASS subtitles keep their own styling.

### Keyboard only on Mac

- With Full Keyboard Access every control is reachable, custom cover cells included (`focusable()`). The focus ring is the system's in the accent colour, never hidden.
- Tab moves between sidebar, list and title page; arrows move inside them; Return opens; Space plays. In the player any key shows the controls, Tab walks them, and they do not hide while one has focus.
- Every sheet has a default button on Return and a cancel button on Esc (`keyboardShortcut(.defaultAction)`, `.cancelAction`).

### Keyboard and D-pad on e-ink

- While keys move the focus, the focused control shows a 3 dp ink ring along its own shape with a 2 dp paper line inside it, so the mark shows on paper, on grey, on the ink button and on a cover. A control with its own 2 dp border keeps 2 dp of paper between that border and the ring.
- The mark is one still paint with no motion, drawn in the panel's fast update. It never shows on touch, and the first touch after keys takes it away.
- Enter acts on the focused control, which inverts as it does under a finger. A row whose cover or words start at its very edge, such as a library row or a chapter line, gets the ring just outside it.
- In the reader, while the bars show, the D-pad's arrows move the focus between the bar controls: Up and Down between the top and bottom bars and the bottom bar's rows, Left and Right along a row. The focus never leaves the bars that way, and Space and the page keys still turn the page. Enter acts on the focused control. In a novel, Tab from the page also goes to the bars.
- Bars shown with a key (Enter, the D-pad centre, Menu or G) put the focus on Contents in the top bar, the first control that does not leave the reader. Bars shown by touch take no focus and show no ring; the first arrow then goes to Contents.
- Back, Escape or a middle tap hides the bars, and the D-pad turns the page again. Back goes one step at a time: a sheet to the one it came from, Settings and Contents opened from the bars back to the bars, the bars off the page, and only then out of the reader.
- A sheet keeps the D-pad and Tab inside it. A sheet opened with keys takes the focus to its first control, and Contents to the chapter being read. When it closes, the focus goes back to the control that opened it: Settings or Contents in the bars, More reader settings, or Tap zones. Done closes the sheet and the bars together. In Contents the page keys turn the list's pages, and a turn puts the focus on the page's first chapter.
- Whenever no control can take the focus, as after a touch, when the bars close or when the control that had it goes, such as Try again once the chapter opens, it goes back to the reader, so Escape and the page keys always work and Enter shows the controls again.

### Game controllers

- Desktop clients with a gamepad (Linux first) use the one map in `kaeri-model`'s `input` module: D-pad and left stick move focus, A confirms, B goes back or closes what is open, Menu opens the controller help.
- In the player the D-pad seeks and opens the controls, A pauses, and the Up next and skip cards answer A and B.
- A focus ring shows while a controller is in use and the pointer hides. Moving the pointer or pressing a key returns to normal.
- Settings has a Controller group with a switch to turn it off and one to swap the A and B face buttons.

## Platform integration

v1 takes what a video app is expected to have and what the TUI already does. The rest waits, for the reason beside it.

| Feature | When | Reason |
| --- | --- | --- |
| Now Playing and remote commands | v1 | The lock screen, Control Center, AirPods and media keys are how people pause a video |
| Background audio on iPhone and iPad | v1 | Locking the phone must not stop an episode |
| Menu bar commands and shortcuts | v1 | Keyboard parity with the TUI |
| Mini player and Picture in Picture on Mac | v1 | Parity with the companion's mini player |
| `kaeri://` invite links (`onOpenURL`) | v1 | Plugin stores run on invites. Universal links need an associated domain, which needs a paid team |
| Keychain tokens, state restoration, `ShareLink` | v1 | Expected and small |
| Picture in Picture on iPhone and iPad | After a spike | No GPU work in the background (see Player) |
| Mini player on iPhone | After v1 | T3 closes the player; a live mini player needs its own design |
| External display scene for mirroring | v1.1 | A second render target; mirroring covers it meanwhile |
| HTTP downloads that finish in the background on iPhone | v1.1 | `BGContinuedProcessingTask` (iOS 26) lets user-started work finish, with its own system progress UI |
| Live Activities | v1 | Downloads, the episode playing, and an episode of a show you follow airing within the hour. Local updates only, no push: the views run on dates and a stale date |
| Handoff of the playback position | Later | Handoff needs both apps signed by one team; ad-hoc Mac builds have none |
| Widgets | Later | Needs an app group shared with an extension; check that free signing allows one |
| Shortcuts, App Intents, Spotlight | Later | Once the engine's API settles. App Intents bring Spotlight and Siri with them |
| New-episode notifications | Later | Background refresh is unreliable without a push server |
| SharePlay | Not planned | Syncplay parties exist, and GroupActivities needs an entitlement |

## UI copy

Labels are short and concrete, in the words the platform uses for the same thing.

1. Use the system's words: Sign in, Download, Remove, Up next, Resume, Done, Cancel, Settings, Picture in Picture.
2. Sentence case for every string the app writes: buttons, labels, settings rows, notices. The Mac menu bar is the one exception, in title case like the system menus around it (see Decisions for you).
3. Name the thing and its number: “Episode 7 · 14 min left”, “Plays in 8 s”. Numbers, durations and dates go through the system formatters (`Duration.formatted`, `Date.FormatStyle`), so they follow the locale and its clock.
4. A middle dot joins facts. No dashes, exclamation marks, emoji, “please”, “oops” or “simply”, and no marketing words such as free, unlimited, powerful or seamless.
5. An error says what failed and what to do next. Raw error chains never reach the screen; they go to Messages.
6. Legal-first: “sources you choose”, “doesn't host any shows or books”, “you add your own sources”. Copy stays neutral, never suggests that Kaeri supplies or recommends what to watch, and never puts torrents in a headline.
7. Keys appear only where keys exist. Mac menus show their shortcuts; nothing on iPhone says “press S”. A `NoticeHint` is a button, never a sentence about a key.
8. Engine text arrives in the terminal's lower case. The app capitalises the first letter and changes nothing else (see Decisions for you).

| Surface | Use | Avoid |
| --- | --- | --- |
| Title page main button | Resume episode 7 | Watch now! |
| Continue card | Episode 7 · 14 min left | 42% complete |
| Spotlight label | Continue watching, Popular this season | Featured, Trending for you |
| A title no source has | Not found in your sources | Unavailable |
| After Not interested | Tsuki no Sentakuya is hidden from Up next for you, with Undo | We won't show you this again |
| Episode menu | Mark as watched | Toggle watched (the TUI's palette label) |
| Skip button | Skip opening | Skip intro, Skip OP |
| After an automatic skip | Skipped opening · Undo | Opening skipped automatically for you |
| Up next | Up next · Episode 8 · Play now · Cancel | Next episode starting soon… |
| Stall prompt | Source is buffering · 9 s, Switch source, Keep waiting | The stream stalled. Try another? |
| Notice with a hint | Plugin update ready: alpha, with an Open stores button | Plugin update ready: alpha. Go to Sources and press Enter to open the plugin stores. |
| First frame timeout | Couldn't start episode 8, with Choose source and Stop | mpv has not started playing after 20s — press x to stop; the source may have no data |
| Failed action | Couldn't open the trailer, with Try again | could not open the trailer: error sending request for url (…) |
| Settings row | Counts as watched at · 85% | commit\_threshold = 0.85 |

## Android notes

The Compose app keeps every rule above and changes only the means: Material 3 with dynamic colour off, the Obi & Silk palette as a fixed dark `ColorScheme`, edge to edge.

| Rule | Compose and Material 3 |
| --- | --- |
| Sidebar, tab bar, list and preview | `NavigationSuiteScaffold` (bottom bar on phones, rail or drawer on tablets) |
| Home | A `LazyColumn` of `LazyRow` shelves, on phones, tablets and TV, with the TV brief's focus rules |
| Cover to title (T1) | `SharedTransitionLayout`, with `Modifier.sharedElement` on the cover and banner and `sharedBounds` for the page |
| Back and player dismiss (T3) | Predictive back: the title page shrinks toward its cover, and the player toward its banner, as the gesture progresses (`PredictiveBackHandler`) |
| Motion tokens | quick and standard as `spring(dampingRatio = 1f, stiffness = 1000f)` and `spring(1f, 440f)`, the stiffness of zero-bounce springs of 0.2 s and 0.3 s. fade-in, fade-out and linear as `tween` with `LinearOutSlowInEasing`, `FastOutLinearInEasing` and `LinearEasing`. `MotionScheme.standard()`, never `expressive()`, which overshoots |
| Reduce Motion | Remove animations (`ANIMATOR_DURATION_SCALE` 0) applies the same substitutions, as explicit crossfades |
| Haptics | `.selection` is `SegmentTick` (`SegmentFrequentTick` while reordering). The light impact is `ContextClick` on Skip, Undo and Play now, `ToggleOn` and `ToggleOff` on watched, and `GestureThresholdActivate` at the dismiss threshold and the 2× hold. `.success` and `.error` are `Confirm` and `Reject` |
| Notice capsule | `SnackbarHost`, the hint as `actionLabel`. A notice without a button goes after the time above or the system's accessibility timeout when that is longer (`getRecommendedTimeoutMillis`). One with a button stays until it is dismissed, acted on or replaced, and carries a dismiss action |
| Swipe, long press, pull to refresh | `SwipeToDismissBox`, `combinedClickable(onLongClick)` with a `DropdownMenu`, `PullToRefreshBox` |
| Player and Picture in Picture | libmpv in a `SurfaceView` under Compose controls. Android's PiP (`setAutoEnterEnabled(true)`) takes the `SurfaceView` as it is, so Android gets PiP without the iOS frame copy |
| Now Playing and background audio | Media3 `MediaSession` around a `SimpleBasePlayer` that wraps libmpv, in a `mediaPlayback` foreground service |
| Torrents | The same rules as iPhone: foreground only, Torrents on mobile data off by default |
| Text size, TalkBack, keyboard | Font scale in `sp` with the same caps; `semantics` with `contentDescription`, `stateDescription`, `customActions` and `heading()`; `onPreviewKeyEvent` with the same keys, and `onProvideKeyboardShortcuts` for Meta + / |
| Episode list on phones | An "Episodes" heading in the section style, with the dub line beside it as secondary words. The watched summary has its line to itself. A 1 dp faint rule ends every row, 16 dp under its text. The follower's picture sits on the still's top end corner, so the title gets the full 224 dp, and filler joins the facts line ("E8 · 24 min · Filler"). While a row's details load it keeps the tall room, 182 dp, so nothing jumps. Once they are known it fits them: 114 dp with no synopsis, else the synopsis's own lines up to three, resized in the same fade the text arrives in. Tablets keep the beside row |
| Cards with no banner | Continue cards, the spotlight, the room before play and Watch together show the banner, else the seen still, else the cover cropped around its upper third. A crop may enlarge the cover 1.6 times on frames up to 300 dp wide and 1.33 times on wider ones. A cover too small for that shows blurred behind itself, and a title with no cover shows a plate in its colour with the title. A still that lands late fades in over the cover |
| Glass chrome | No glass. Bars and capsules are solid Raised, with tonal elevation off |
| Orientation on phones | Under 600 dp at its smallest the app holds `SCREEN_ORIENTATION_PORTRAIT`. The player asks for `SENSOR_LANDSCAPE`, except in a room, which opens in portrait and follows the sensor to full screen (`FULL_USER`); its full screen button asks for `SENSOR_LANDSCAPE` under the rotation lock. The reader asks for `FULL_USER`, which follows the sensor and honours the rotation lock, and asks for portrait again as it closes. Its pages lay out again for the new size: spreads, the strip and novels each fit landscape |

## Decisions for you

Each has a recommendation. The spec is written as if you take it.

1. Mac Settings: the system Settings window (⌘,) instead of the sidebar row on the canvas. Recommended, because every Mac app opens settings that way; Accounts stays in the sidebar because sync status lives there.
2. Mac menu bar case: title case in the menu bar only, sentence case everywhere else. Recommended, so our items match Edit, View and Window beside them.
3. Engine notice casing: the engine writes the terminal's lower case. Recommended: write sentence case in the engine's wording and let the TUI lower-case it if it wants. Until then the app capitalises the first letter.
4. Picture in Picture on Mac: the public sample-buffer route, or the private PIP.framework that IINA uses. Recommended: the public route. It survives macOS updates, and it is the same frame path the iOS spike needs.
5. Picture in Picture on iPhone and iPad: a spike of mpv's software renderer at 540p in the background. Recommended: run it once v1's player works, and ship v1 without PiP on iOS.
6. Engine work for torrents on iPhone and iPad: pause the torrent session when the app goes to the background, and resume it on return; plus a mobile data flag the front end passes, so torrents pause on mobile data while Torrents on mobile data is off. Recommended as engine tasks ahead of the iOS torrent screens.
7. A torrent episode playing in the background on iPhone. Background audio keeps the app running, so iOS does not suspend it, and pausing the session would stop the episode once mpv's buffer runs out. Recommended: keep only the playing stream's session running while its audio plays, and pause everything else. The alternative is to pause playback with the session and resume on return.
8. Double-tap seek: 10 s on touch, against 5 s for the arrow keys. Recommended: 10 s. A tap costs more than a key press, and 10 s matches the lock screen's skip buttons.
9. Long press for 2× speed on touch. Recommended: keep it. It is the touch form of the TUI's speed keys.
10. Lock screen buttons on iPhone: skip 10 s, or next and previous episode. Recommended: skip 10 s. The next episode is one tap away in the player and in Up next.
11. iPhone mini player: T3 closes the player, so browsing on iPhone stops playback. Recommended: ship T3 as drawn and add a mini player in `tabViewBottomAccessory` later if you miss it.
