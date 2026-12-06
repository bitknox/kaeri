## Playback, downloads, title matching, catalogue and watch party notices from the engine.

# A reason on its own, as a toast or a failed play's explanation. The reason is one of the
# engine's own reasons, so it is translated.
# @arg reason: cause
notice-reason = { $reason }

# Reason: no source is set up, so nothing can be played or downloaded. Shown in a toast.
cause-no-sources = No { -source-pl } are set up. Add one on the { -source-cap-pl } screen.

# Reason: the play waited two minutes for a connection and the device stayed offline. Shown in a toast and on the failure screen.
cause-no-connection = No connection. Try again when you're back online.

# Reason: a play couldn't look the title up on AniList, the metadata service: AniList couldn't be reached or took too long. Shown in a toast and on the failure screen, with Try again.
cause-title-lookup-unreachable = Couldn't reach AniList to look up the title. Try again in a moment.

# Reason: a play couldn't look the title up on AniList, the metadata service: AniList answered with an error of its own. Shown in a toast and on the failure screen, with Try again.
cause-title-lookup-trouble = AniList had trouble looking up the title. Try again in a moment.

# A play's explanation: the episode's broadcast is still ahead. The "when" says today, tomorrow or a date.
# @arg episode: plain
# @arg when: cause
notice-not-aired = Episode { $episode } airs { $when }.

# A play's explanation: the episode is after the next one to air. The "when" says when that one airs.
# @arg episode: plain
# @arg next: plain
# @arg when: cause
notice-not-aired-yet = Episode { $episode } hasn't aired yet. Episode { $next } airs { $when }.

# Part of an air time: the broadcast is later today. The time is the viewer's local time.
# @arg time: text
cause-airs-today = today at { $time }

# Part of an air time: the broadcast is tomorrow. The time is the viewer's local time.
# @arg time: text
cause-airs-tomorrow = tomorrow at { $time }

# Part of an air time: the broadcast is within the next week.
# @arg days: int
# @arg time: text
cause-airs-in-days = { $days ->
    [one] in one day at { $time }
   *[other] in { $days } days at { $time }
 }

# Part of an air time: the broadcast is more than a week away. The date is year-month-day.
# @arg date: text
# @arg time: text
cause-airs-on-date = on { $date } at { $time }

# Reason: the source answered but gave nothing to play.
cause-no-playable-stream = The { -source } answered, but with nothing to play. Try another.

# Reason: no source could be matched to the title. The detail is what each source said.
# @arg detail: text
cause-title-no-match = Couldn't match this title: { $detail }

# Reason: the source the person picked is no longer installed or enabled.
# @arg source: text
cause-source-gone = The { -source } { $source } is no longer available. Choose another.

# Reason: the release the person picked would not start. The detail comes from the source.
# @arg detail: text
cause-release-failed = Couldn't start that { -release }: { $detail }

# Reason: a play waited too long for its sources to give it a stream, and gave up.
cause-sources-timed-out = The { -source-pl } took too long to answer. Try again, or choose another { -source }.

# Reason: some sources asked gave no real answer for the episode: they failed, took too long or were skipped, and the rest don't have it. The names are joined with commas.
# @arg names: text
cause-sources-unreached = Couldn't reach { $names }. Try again, or choose another { -source }.

# Reason: every source asked lacks the episode, and some sources weren't asked while local settings hold them back. The names are joined with commas. The episode is its label.
# @arg count: int
# @arg names: text
# @arg episode: text
cause-sources-not-asked = { $count ->
    [one] No { -source } that was asked has episode { $episode }. { $names } wasn't asked.
   *[other] No { -source } that was asked has episode { $episode }. { $names } weren't asked.
 }

# Reason: every source matched the title but none has the episode. The detail is what each said.
# @arg episode: text
# @arg detail: text
cause-no-source-has-episode = No { -source } has episode { $episode }: { $detail }

# Reason: the source streams episodes but only torrents can be downloaded.
cause-source-cannot-download = This { -source } streams episodes but can't download them.

# Reason: the title was never listed by a source, so it can't be downloaded.
cause-no-source-could-list-show = No { -source } could list this show, so it can't be downloaded.

# Part of a finished download's toast: subtitle files were merged into the video.
# @arg tracks: int
cause-subtitles-merged = { $tracks ->
    [one] One subtitle track was merged in.
   *[other] { $tracks } subtitle tracks were merged in.
 }

# Part of a finished download's toast: merging failed, so the subtitles stay as files beside it.
# @arg reason: text
cause-subtitles-left-apart = The subtitles stay as separate files. { $reason }

# Part of a download toast: how many episodes of the range were in the queue already.
# @arg count: int
cause-already-in-downloads = { $count ->
    [one] One episode is already in downloads.
   *[other] { $count } episodes are already in downloads.
 }

# Job note while a play looks the title up.
status-looking-up-title = Looking up the title…

# Job note while a play waits for the sources to arrive.
status-loading-sources = Loading { -source-pl }…

# Starting screen, step line while the title is looked up.
start-looking-up-title = Looking up the title

# Starting screen, step line while sources still being set up are waited for.
start-getting-sources-ready = Getting your { -source-pl } ready

# Starting screen, step line while one source is asked for the episode. The name is the source's own.
# @arg name: text
start-asking-source = Asking { $name }

# Starting screen, step line once a stream is found and the player opens it.
start-opening-stream = Opening the stream

# Starting screen, step line when a stream showed no video and the next stream of the same source is opened.
start-trying-another-stream = Trying another stream

# Starting screen, step line while a torrent looks for peers that can send it. Never says torrent.
start-finding-peers = Finding peers

# Starting screen, step line while the player waits for data to fill its buffer.
start-buffering = Buffering

# Job note while the sources are asked for an episode. The episode is its label, often a number.
# @arg episode: text
status-searching-sources = Searching { -source-pl } for episode { $episode }…

# Toast when the player cannot be started. The reason comes from the system.
# @arg reason: text
notice-player-failed-to-start = Couldn't start mpv. Check that it runs on its own. ({ $reason })

# Toast when a stream never showed a frame and the next one is tried.
# @arg next: int
# @arg total: int
notice-stream-no-video = No video from that stream. Trying { $next } of { $total }.

# Quiet toast in the player when the stream playing broke off with an error mid-episode and a stream from another source took over at the same second, with the same audio and subtitles. The source is its own name.
# @arg source: text
notice-failed-over = The stream broke off. { $source } took over at the same point.

# Quiet toast in the player when the stream playing broke off with an error mid-episode and another stream from the same source took over at the same second, with the same audio and subtitles. The source is its own name.
# @arg source: text
notice-failed-over-same-source = The stream broke off. Another stream from { $source } took over at the same point.

# Toast when mpv gave up on a file. The reason is mpv's own line.
# @arg reason: text
notice-player-could-not-play = mpv couldn't play this. { $reason }

# Toast when mpv closed without playing and without saying why.
notice-player-exited-silently = mpv exited without playing anything and gave no reason. Try another { -source }.

# Toast when no picture has appeared a while after the player opened.
# @arg seconds: int
notice-player-not-playing = mpv hasn't started playing after { $seconds } s. The { -source } may have no data. Check that mpv plays a file on its own.

# Toast when a play is asked for in a build with no player.
# @allow release
notice-no-player = This version of { -app-name } can't play video.

# Toast at launch when the mpv program is missing. The binary is the name the settings give it.
# Terminal only: the engine never sends it to the apps.
# @arg binary: text
notice-mpv-missing = { $binary } wasn't found. Install mpv to play episodes.

# Toast at launch when mpv is too old for Kaeri's own player.
# Terminal only: the engine never sends it to the apps.
# @arg version: text
notice-mpv-old = mpv { $version } can play, but { -app-name }'s player needs mpv 0.36 or newer for its skip button, { -up-next-cap } card, menus and thumbnails.

# Toast when an episode plays with no subtitles because none of the source's subtitle files
# could be downloaded.
notice-subtitles-unavailable = This { -source }'s subtitles couldn't be loaded. Choose another { -source } to try again.

# Toast after a link was handed to the browser.
notice-opened-in-browser = Opened in your browser.

# Toast when a link could not be opened. The reason comes from the system.
# @arg reason: text
notice-could-not-open = Couldn't open that. { $reason }

# Toast when a trailer plays in mpv.
notice-trailer-playing = Trailer playing in mpv.

# Toast when a trailer opens in the browser.
notice-trailer-opened = Trailer opened in your browser.

# Toast when a trailer could not be opened. The reason comes from the system.
# @arg reason: text
notice-trailer-failed = Couldn't open the trailer. { $reason }

# Toast when the next episode is not the one after this because filler was skipped.
# @arg episode: text
notice-filler-skipped = Skipped filler. { -up-next-cap } is episode { $episode }.

# Toast after switching the audio while playing.
notice-audio-now-subbed = Audio is now { -subbed }.

# Toast after switching the audio while playing.
notice-audio-now-dubbed = Audio is now { -dubbed }.

# Alert line on a row of the player's Sources panel, when playing from another source or release
# mid-episode didn't start and the episode plays on from the one before. Both are the names the
# sources go by, and may be the same name when the switch was to another stream of one source.
# @arg source: text
# @arg current: text
player-panel-switch-failed = Couldn't start from { $source }. Still playing from { $current }.

# Line under the player panel's subtitled or dubbed switch, when the dubbed version of the episode
# playing couldn't be found or didn't start, and the episode plays on subtitled.
# @arg episode: text
player-panel-dub-failed = Couldn't find episode { $episode } { -dubbed }. Still playing { -subbed }.

# Line under the player panel's subtitled or dubbed switch, when the subbed version of the episode
# playing couldn't be found or didn't start, and the episode plays on dubbed.
# @arg episode: text
player-panel-sub-failed = Couldn't find episode { $episode } { -subbed }. Still playing { -dubbed }.

# Toast when the previous-episode control is used on the first episode.
notice-already-first-episode = Already at the first episode.

# Toast when the next-episode control is used on the last known episode.
# @arg episode: text
notice-last-episode = There's no next episode. Episode { $episode } is the last.

# Toast when the next-episode control is used and the next episode is not known.
notice-no-next-episode = There's no next episode.

# Toast when the previous-episode control finds no previous episode.
notice-no-previous-episode = There's no previous episode.

# Toast when the title's episode match could not be cleared. The reason comes from the system.
# @arg reason: text
notice-match-reset-failed = Couldn't reset the match. { $reason }

# Toast when the chosen match could not be saved. The reason comes from the system.
# @arg reason: text
notice-match-save-failed = Couldn't save that match. { $reason }

# Toast when a chosen match still left the title undecided.
notice-match-did-not-stick = That match didn't stick. The { -source } may have changed. Try choosing it again.

# Toast when a search of the sources for a title found nothing.
# @arg query: text
notice-source-search-empty = Nothing found for "{ $query }". Try a different search.

# In the list of titles a source offers for a show, in place of how close a title is: it was
# ruled out because its format cannot be the show's, as an OVA for a TV series.
# @max 24
match-ruled-out-format = Different format

# In the list of titles a source offers for a show, in place of how close a title is: it was
# ruled out because it lists more episodes than the show has.
# @max 40
match-ruled-out-episodes = More episodes than this title

# In the list of titles a source offers for a show, in place of how close a title is: it was
# ruled out because it started in another year.
# @max 24
match-ruled-out-year = Different year

# Why a search of a source for a show's match failed, under "Couldn't search" and the source's
# name: the source took too long to answer.
match-search-timed-out = It didn't answer in time.

# Why a search of a source for a show's match failed: the source isn't installed or switched on.
match-search-source-off = It isn't switched on.

# Toast after the person picked a source for one title.
# @arg source: text
notice-source-pinned = This title now plays from { $source }.

# Toast after the person went back to automatic source selection for one title.
notice-source-automatic = Back to automatic { -source } selection.

# Toast when the source choice for a title could not be saved. The reason comes from the system.
# @arg reason: text
notice-source-choice-failed = Couldn't save that choice. { $reason }

# Toast when no source could list a show's episodes. The reason is what the sources said.
# @arg reason: text
notice-no-source-could-list = No { -source } could list this show: { $reason }

# Why a title's episodes could not be loaded at all, shown on its page and as a toast. The
# reason comes from AniList or the network.
# @arg reason: text
notice-episodes-failed = Couldn't load the episodes. { $reason }

# Toast when a source found several shows that could be this one and could not tell which. The
# episodes shown are AniList's until one is picked. The source is its name.
# @arg source: text
notice-match-uncertain = { $source } found more than one show that could be this one, so these episodes are from AniList for now.

# Toast when a title cannot be taken off the Continue row. The reason comes from the system.
# @arg reason: text
notice-continue-hide-failed = Couldn't remove that from { -continue-cap }. { $reason }

# Toast after an episode was added to the download queue.
# @arg title: text
# @arg episode: text
notice-download-queued = Queued episode { $episode } of { $title }.

# Toast when an episode asked for is in downloads already.
# @arg title: text
# @arg episode: text
notice-download-already-queued = Episode { $episode } of { $title } is already in downloads.

# Toast when a waiting or paused download was moved to the front and started.
# @arg title: text
# @arg episode: text
notice-download-starting-now = Starting episode { $episode } of { $title } now.

# Toast after a download was cancelled.
notice-download-cancelled = Download cancelled.

# Toast after a download and its file were deleted.
notice-download-file-deleted = Download and file deleted.

# Toast after a download was removed whose file was already gone.
notice-download-removed-file-gone = Download removed. Its file was already gone.

# Toast after a download was removed but its file could not be deleted. The reason comes from the system.
# @arg reason: text
notice-download-removed-file-kept = Removed the download, but couldn't delete its file. { $reason }

# Toast after a download with no file was removed.
notice-download-removed = Download removed.

# Toast after finished downloads were cleared from the list.
# @arg count: int
notice-downloads-cleared = { $count ->
    [one] Cleared one finished download.
   *[other] Cleared { $count } finished downloads.
 }

# Toast after the skip times the viewer marked were cleared, from Settings.
# @arg count: int
notice-skip-marks-cleared = { $count ->
    [one] Cleared the one skip time you marked.
   *[other] Cleared { $count } skip times you marked.
 }

# Toast after clearing skip times from Settings when none were marked.
notice-skip-marks-none = You haven't marked any skip times.

# Toast when clearing the skip times the viewer marked failed. The reason comes from the local database.
# @arg reason: text
notice-skip-marks-not-cleared = Couldn't clear your skip times. { $reason }

# Toast when an episode finished downloading.
# @arg title: text
# @arg episode: text
notice-download-finished = Downloaded episode { $episode } of { $title }.

# Toast when an episode finished downloading and the note says what happened to its subtitles.
# @arg title: text
# @arg episode: text
# @arg note: cause
notice-download-finished-note = Downloaded episode { $episode } of { $title }. { $note }

# Toast when a download could not start. The reason comes from the torrent client.
# @arg title: text
# @arg episode: text
# @arg reason: text
notice-download-failed = Couldn't download episode { $episode } of { $title }. { $reason }

# Toast after a range was asked for and nothing was queued.
notice-downloads-none-queued = Nothing queued.

# Toast after a range was asked for and nothing was queued, and the reason it stopped.
# @arg reason: cause
notice-downloads-none-queued-stopped = Nothing queued. { $reason }

# Toast after a range was asked for and every episode was in the queue already. `existing` is the sentence of `cause-already-in-downloads`.
# @arg existing: cause
notice-downloads-none-new = Nothing new queued. { $existing }

# Toast as above, with the reason the range stopped. `existing` is the sentence of `cause-already-in-downloads`; `reason` is a sentence saying why the range stopped.
# @arg existing: cause
# @arg reason: cause
notice-downloads-none-new-stopped = Nothing new queued. { $existing } { $reason }

# Toast after a range was asked for, some episodes were queued and some were there already. `existing` is the sentence of `cause-already-in-downloads`.
# @arg count: int
# @arg existing: cause
notice-episodes-queued-existing = { $count ->
    [one] Queued one episode. { $existing }
   *[other] Queued { $count } episodes. { $existing }
 }

# Toast as above, with the reason the range stopped.
# @arg count: int
# @arg reason: cause
notice-episodes-queued-stopped = { $count ->
    [one] Queued one episode, then it stopped. { $reason }
   *[other] Queued { $count } episodes, then it stopped. { $reason }
 }

# Toast as above, with some episodes in the queue already and the reason the range stopped. `existing` is the sentence of `cause-already-in-downloads`; `reason` is a sentence saying why the range stopped.
# @arg count: int
# @arg existing: cause
# @arg reason: cause
notice-episodes-queued-existing-stopped = { $count ->
    [one] Queued one episode, then it stopped. { $existing } { $reason }
   *[other] Queued { $count } episodes, then it stopped. { $existing } { $reason }
 }

# Toast when keep next found no room for another episode.
notice-keep-next-full = Not enough free space to keep the next episodes downloaded. Free up some space to download more.

# Why a look into a room (an invite before joining, or a recent room) found nothing. Shown
# where the look's answer would be; the room this device is in carries on.
room-look-unreachable = Couldn't reach this room's relays. Ask for a new invite.

# Why a join ended: a new invite replaced the one used.
room-look-replaced = This invite was replaced by a new one. Ask whoever sent it for a new invite.

# Why a join ended: no one in the room answered.
room-look-no-answer = No one in this room answered. The invite may have been replaced: ask whoever sent it for a new one.

# Why a look into a room found nothing: the pasted text is no room's invite.
room-look-not-an-invite = That isn't a room's invite.

# Why a look into a recent room found nothing: it's no longer in this device's recent rooms.
room-look-not-kept = That room isn't kept any more.

# Why a look into a room found nothing: the invite comes from an older version.
room-look-old-invite = This invite is from an older version of { -app-name }. Ask for a new one.

# Why a room couldn't start: it has no episode yet. Shown where the room would open.
room-needs-episode = Choose an episode for the room first.

# Toast when a watch party is asked for in a build without watch parties.
# @allow release
notice-no-party = { -watch-party-cap-pl } aren't available in this version of { -app-name }.
