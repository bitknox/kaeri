#!/usr/bin/env bash
# The cross-device room session's driver for the Apple Fixtures apps: the Mac app, and the app on
# an iPhone and an iPad Simulator of its own. Each verb prints one line,
# `OK <verb> <epoch ms> [detail]` or `FAIL <verb> <reason>`.
#
#   apple/scripts/session-drive.sh --client mac|iphone|ipad <verb> [args]
#
#   build                    the testing engine, libmpv and the Fixtures app for every client
#   launch [--join <link>] [--sound] [--keep]   a fresh Fixtures home, -KaeriRoomLive 1, the
#                            session media; every player muted inside the app unless --sound.
#                            --keep relaunches on the home the last launch used, as a real
#                            relaunch does: the same database and room member, the app not
#                            reinstalled on a Simulator
#   start [name]             (the starter) open episode 7 and start a room; prints the invite
#   start-closed [name]      the same from the title, before the player opens
#   join <link> [name]       open the invite in the room's place and Join (name defaults to the
#                            client: Mac, iPhone, iPad); a failed join prints its reason. In a
#                            started room it returns once the picture is up within 2 s of the
#                            room's place: OK join <ms> <link> picture=<ms it took> off=<s>
#   play | pause | seek <s> | dont-wait (only waited for) | carry-on (after 20 s) | chat <text> | next | new-invite | leave
#   pos | status             the player's position (and whether a picture is up), the speed button's text (speed=) and mpv's rate; the room as the app holds it
#   place-join <link>        Watch together's Join with the link in its field; asked=yes when it
#                            asks Leave the room? first. answer-leave answers Leave to that question
#   open-invite <link>       an invite opened from outside (the URL handler's path): the room's
#                            place; prints in=yes|no and the Join field
#   move | say-key           Invite ▸ Move to a new room…; C (Say Something…)
#   close-player             the player's chevron in a room: the player closes, the room stays
#   turn sideways|upright    (iPhone) the screen turned, as the room's full screen buttons ask
#   panel sources|episodes   the player's Episodes and Sources panel, open on that tab
#   place-rejoin             Rejoin on the first recent room; asked=yes when it asks to leave first
#   controls [off]           the player's controls held up, or let go
#   open-link <link>         an invite opened from outside: looked into, Watch together up, not joined
#   accept                   Join the room, on the invitation open-link showed
#   place-fill <link>        Watch together with the link in Join a room's field, not pressed
#   type <text>              text inserted where the keys go now; prints the room's draft
#   react laugh|gasp|clap|cry  a reaction, as its button; prints your own line once echoed
#   hover-tick [off]         the pointer over the newest reaction's tick, controls up; prints the bubble's label
#   scrub <seconds>|end      a finger held on the seek line there, the preview settled; end lifts it,
#                            which seeks there (in a room, the room's seek, as a real release)
#   hover <seconds>|off      (Mac, iPad) the pointer resting over the seek line there: the time and
#                            the preview's frame, the playback and the room left alone
#   speed-watch [secs]       waits up to secs (60) for mpv's rate to differ from the speed control's
#                            text (a room's nudge); prints both, or none
#   freeze <secs>            the app stopped (SIGSTOP) for secs, then let go (SIGCONT), as D0/D1 froze
#                            a client; prints the pid and the stop and go times
#   popover invite|details|relays|none    a column popover; column on|off  the bar's room button
#   upscaling off|natural|sharp   the player's upscaling (launch turns it off on the Simulators)
#   size [WxH]               (Mac) the window's content size, 1000x640 unless given
#   shot [name]              a capture of the app's window (Mac; its bounds as a region when the
#                            window id fails and nothing covers it) or the Simulator's screen; the
#                            OK line ends with the method
#   window                   (Mac) the window's id, bounds in points, Space, minimised, covered
#   background [secs]        iPhone/iPad: Settings over the app (home screen), back after secs if given;
#                            Mac: the app hidden
#   foreground               the app in front again
#   log                      the engine's logs and the app's output copied to the shared folder
#   quit                     the app ended
#
# The app takes each verb from a file in its drive folder (-KaeriDrive, SessionDrive.swift) and
# runs it through the room's and player's own actions, the ones its buttons call. Never the real
# app: the bundle is app.kaeri.fixtures, and the Mac app runs on its own home
# (KAERI_HOME_OVERRIDE and -KaeriHome). No real app is installed on these Simulators.
set -uo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
apple="$repo/apple"
state="${KAERI_SESSION_STATE:-$HOME/.cache/kaeri-session}"
shared="${KAERI_SESSION_SHARED:-$HOME/anistream-notes/design/room/session/apple}"
media="${KAERI_SESSION_MEDIA:-$HOME/anistream-notes/design/room/session/media/session.mp4}"
derived="${KAERI_SESSION_DERIVED:-$HOME/kaeri-target-session-apple/derived}"
bundle=app.kaeri.fixtures

client=""
if [[ "${1:-}" == --client ]]; then client="${2:-}"; shift 2; fi
verb="${1:-}"; shift || true
ms() { /usr/bin/perl -MTime::HiRes=time -e 'printf "%d\n", time*1000'; }
fail() { echo "FAIL $verb $*"; exit 1; }
case "$client" in mac | iphone | ipad) ;; *) echo "FAIL ${verb:-?} --client mac|iphone|ipad first"; exit 2 ;; esac
[[ -n "$verb" ]] || fail "no verb"

dir="$state/$client"
drive="$dir/drive"
mkdir -p "$dir" "$shared"
case "$client" in
  mac) name=Mac ;;
  iphone) name=iPhone sim="Kaeri Session iPhone" type="com.apple.CoreSimulator.SimDeviceType.iPhone-17" ;;
  ipad) name=iPad sim="Kaeri Session iPad" type="com.apple.CoreSimulator.SimDeviceType.iPad-Pro-11-inch-M5-12GB" ;;
esac
mac_app="$derived/Build/Products/Debug-fixtures/Kaeri Fixtures.app"
ios_app="$derived/Build/Products/Debug-fixtures-iphonesimulator/Kaeri Fixtures.app"

# The Simulator for this client, made from the newest iOS runtime when it is not there yet.
udid() {
  local id
  id="$(xcrun simctl list devices -j | /usr/bin/python3 -I -c '
import json, sys
for devices in json.load(sys.stdin)["devices"].values():
    for d in devices:
        if d["name"] == sys.argv[1] and d["isAvailable"]:
            print(d["udid"]); raise SystemExit
' "$sim")"
  if [[ -z "$id" ]]; then
    local runtime
    runtime="$(xcrun simctl list runtimes -j | /usr/bin/python3 -I -c '
import json, sys
ios = [r for r in json.load(sys.stdin)["runtimes"] if r["platform"] == "iOS" and r["isAvailable"]
       and any(t["identifier"] == sys.argv[1] for t in r.get("supportedDeviceTypes", []))]
ios.sort(key=lambda r: [int(p) for p in r["version"].split(".")])
print(ios[-1]["identifier"] if ios else "")
' "$type")"
    [[ -n "$runtime" ]] || return 1
    id="$(xcrun simctl create "$sim" "$type" "$runtime")"
  fi
  echo "$id"
}

# One verb to the running app: written as cmd-<id>, answered in out-<id>.
ask() {
  local id line wait="${ASK_WAIT:-25}"
  [[ -d "$drive" ]] || fail "not launched"
  id="$(ms)-$$"
  printf '%s\n' "$*" > "$drive/.cmd-$id"
  mv "$drive/.cmd-$id" "$drive/cmd-$id"
  local deadline=$(( $(date +%s) + wait ))
  while [[ ! -f "$drive/out-$id" ]]; do
    if (( $(date +%s) > deadline )); then rm -f "$drive/cmd-$id"; fail "the app did not answer in ${wait} s"; fi
    sleep 0.1
  done
  line="$(cat "$drive/out-$id")"; rm -f "$drive/out-$id"
  echo "$line"
  [[ "$line" == OK* ]]
}

quit_app() {
  if [[ "$client" == mac ]]; then
    if [[ -f "$dir/pid" ]]; then
      local pid; pid="$(cat "$dir/pid")"
      # Only the Fixtures app this script started.
      if ps -p "$pid" -o command= 2>/dev/null | grep -q 'Kaeri Fixtures.app/Contents/MacOS/'; then
        kill "$pid" 2>/dev/null
        for _ in $(seq 50); do ps -p "$pid" >/dev/null || break; sleep 0.1; done
        ps -p "$pid" >/dev/null && kill -9 "$pid" 2>/dev/null
      fi
      rm -f "$dir/pid"
    fi
  else
    local u; u="$(udid)" && xcrun simctl terminate "$u" "$bundle" 2>/dev/null
  fi
  true
}

case "$verb" in
  build)
    "$apple/scripts/engine.sh" testing macos ios-sim || fail "engine"
    "$apple/scripts/mpv.sh" macos ios-sim || fail "libmpv"
    (cd "$apple" && xcodegen generate --quiet) || fail "xcodegen"
    xcodebuild -project "$apple/Kaeri.xcodeproj" -scheme "Kaeri Fixtures" -destination 'platform=macOS' \
      -derivedDataPath "$derived" CODE_SIGNING_ALLOWED=NO build -quiet || fail "the Mac app"
    xcodebuild -project "$apple/Kaeri.xcodeproj" -scheme "Kaeri Fixtures" \
      -destination "id=$(sim="Kaeri Session iPhone" type="com.apple.CoreSimulator.SimDeviceType.iPhone-17" udid)" -derivedDataPath "$derived" build -quiet || fail "the iOS app"
    echo "OK build $(ms) $derived"
    ;;
  launch)
    join="" muted=1 keep=0
    while (( $# )); do
      case "$1" in
        --join) join="${2:-}"; [[ -n "$join" ]] || fail "--join needs a link"; shift 2 ;;
        --sound) muted=0; shift ;;
        --keep) keep=1; shift ;;
        *) fail "launch takes --join <link>, --sound and --keep" ;;
      esac
    done
    [[ -f "$media" ]] || fail "no media at $media"
    # The home the last launch used, which --keep runs on again. Each launch writes it below.
    kept=""
    if (( keep )); then
      kept="$(cat "$dir/home" 2>/dev/null)"
      [[ -n "$kept" && -d "$kept" ]] || fail "no home to keep; launch once without --keep"
    fi
    quit_app
    rm -rf "$drive"; mkdir -p "$drive"
    # Muted inside the app's own player (mpv's mute), the audio output still running.
    args=(-KaeriScene watching -KaeriMedia "$media" -KaeriRoomLive 1 -KaeriDrive "$drive" -KaeriMuted "$muted")
    if [[ "$client" == mac ]]; then
      [[ -d "$mac_app" ]] || fail "no Mac app; run build"
      if [[ -n "$kept" ]]; then
        home="$kept"
      else
        rm -rf "$dir"/home-*
        home="$dir/home-$(ms)"; mkdir -p "$home"
      fi
      KAERI_HOME_OVERRIDE="$home" nohup "$mac_app/Contents/MacOS/Kaeri Fixtures" -KaeriHome "$home" "${args[@]}" \
        > "$dir/app.log" 2>&1 &
      echo $! > "$dir/pid"
    else
      [[ -d "$ios_app" ]] || fail "no iOS app; run build"
      u="$(udid)" || fail "no Simulator runtime for $type"
      xcrun simctl boot "$u" 2>/dev/null
      xcrun simctl bootstatus "$u" -b >/dev/null || fail "the Simulator did not boot"
      if [[ -n "$kept" ]]; then
        # The app's own home in its container, which a launch without a home sweeps away once
        # its process is gone: named outright, it stays, and nothing is reinstalled.
        args+=(-KaeriHome "$kept")
      else
        xcrun simctl install "$u" "$ios_app" || fail "install"
      fi
      xcrun simctl launch --terminate-running-process --stdout="$dir/app.log" --stderr="$dir/app.log" \
        "$u" "$bundle" "${args[@]}" >/dev/null || fail "simctl launch"
    fi
    deadline=$(( $(date +%s) + 90 ))
    while [[ ! -f "$drive/out-ready" ]]; do
      (( $(date +%s) > deadline )) && fail "the app was not ready in 90 s (log: $dir/app.log)"
      sleep 0.2
    done
    ready="$(cat "$drive/out-ready")"; rm -f "$drive/out-ready"
    printf '%s\n' "${ready#OK ready * }" > "$dir/home"
    echo "OK launch $(ms) home=${ready#OK ready * }$( (( keep )) && echo " kept")"
    # Upscaling off on the Simulators: their emulated GPU builds and runs its shaders too slowly to
    # keep up, so the player falls behind for the Simulator's sake, not the room's.
    if [[ "$client" != mac ]]; then verb=upscaling; ask upscaling off >/dev/null || exit 1; verb=launch; fi
    if [[ -n "$join" ]]; then verb=join; ASK_WAIT="${ASK_WAIT:-70}" ask join "$join" "$name"; fi
    ;;
  start) ask start "${1:-Ada}" ;;
  start-closed) ask start-closed "${1:-Ada}" ;;
  join)
    [[ -n "${1:-}" ]] || fail "join needs an invite link"
    # The invite has 18 s to show, the join 25 s to be in or to fail, then the picture 20 s
    # to come up within 2 s of the room's place.
    ASK_WAIT="${ASK_WAIT:-70}" ask join "$1" "${2:-$name}"
    ;;
  upscaling) ask upscaling "${1:-off}" ;;
  size) [[ "$client" == mac ]] || fail "size is for the Mac window"; ask size "${1:-1000x640}" ;;
  window) [[ "$client" == mac ]] || fail "window is for the Mac"; ask window ;;
  play | pause | dont-wait | carry-on | next | new-invite | leave | pos | status | move | say-key | close-player) ask "$verb" ;;
  turn) ask turn "${1:-sideways}" ;;
  panel) ask panel "${1:-sources}" ;;
  controls) ask controls "${1:-on}" ;;
  react) ASK_WAIT="${ASK_WAIT:-10}" ask react "${1:-laugh}" ;;
  hover-tick) ask hover-tick "${1:-on}" ;;
  scrub) [[ -n "${1:-}" ]] || fail "scrub needs seconds or end"; ASK_WAIT="${ASK_WAIT:-20}" ask scrub "$1" ;;
  hover) [[ "$client" != iphone ]] || fail "the iPhone has no pointer: scrub"
    [[ -n "${1:-}" ]] || fail "hover needs seconds or off"; ASK_WAIT="${ASK_WAIT:-20}" ask hover "$1" ;;
  speed-watch) ASK_WAIT="${ASK_WAIT:-$(( ${1:-60} + 10 ))}" ask speed-watch "${1:-60}" ;;
  place-rejoin) ASK_WAIT="${ASK_WAIT:-10}" ask place-rejoin ;;
  place-join) [[ -n "${1:-}" ]] || fail "place-join needs a link"; ask place-join "$1" ;;
  place-fill) [[ -n "${1:-}" ]] || fail "place-fill needs a link"; ask place-fill "$1" ;;
  open-link) [[ -n "${1:-}" ]] || fail "open-link needs a link"; ask open-link "$1" ;;
  accept) ASK_WAIT="${ASK_WAIT:-30}" ask accept ;;
  type) [[ -n "${1:-}" ]] || fail "type needs text"; ask type "$1" ;;
  open-invite) [[ -n "${1:-}" ]] || fail "open-invite needs a link"; ask open-invite "$1" ;;
  answer-leave) ASK_WAIT="${ASK_WAIT:-35}" ask answer-leave ;;
  popover) ask popover "${1:-none}" ;;
  column) ask column "${1:-on}" ;;
  seek) [[ -n "${1:-}" ]] || fail "seek needs seconds"; ask seek "$1" ;;
  chat) [[ -n "$*" ]] || fail "chat needs text"; ask chat "$*" ;;
  shot)
    file="$shared/$client-${1:-shot}-$(ms).png"
    if [[ "$client" == mac ]]; then
      # The window by its id; when that fails, its bounds as a region, but only while it is on
      # this Space, not minimised and under no other window (a region shows whatever is there).
      w="$(ask window)" || exit 1
      read -r _ _ _ id rect space mini covered <<< "$w"
      # SHOT_REGION=1 skips the window id, to check the region path.
      if [[ -z "${SHOT_REGION:-}" ]] && err="$(screencapture -x -o -l"$id" "$file" 2>&1)" && [[ -s "$file" ]]; then
        method="window $id"
      else
        if [[ -n "${SHOT_REGION:-}" ]]; then why="-l $id skipped"; else why="-l $id failed (${err:-no file})"; fi
        why="$why; $space $mini $covered"
        [[ "$space $mini $covered" == "space=active mini=no covered=no" ]] || fail "$why, no region capture"
        err2="$(screencapture -x -R"$rect" "$file" 2>&1)" && [[ -s "$file" ]] || fail "$why; -R $rect failed too (${err2:-no file})"
        method="region $rect after $why"
      fi
    else
      u="$(udid)" || fail "no Simulator"
      xcrun simctl io "$u" screenshot "$file" >/dev/null 2>&1 || fail "simctl screenshot"
      method="simctl"
    fi
    echo "OK shot $(ms) $file $method"
    ;;
  background)
    if [[ "$client" == mac ]]; then ask background; exit; fi
    u="$(udid)" || fail "no Simulator"
    xcrun simctl launch "$u" com.apple.Preferences >/dev/null || fail "could not open Settings over the app"
    echo "OK background $(ms)"
    if [[ -n "${1:-}" ]]; then
      (sleep "$1"; xcrun simctl launch "$u" "$bundle" >/dev/null 2>&1) >/dev/null 2>&1 &
    fi
    ;;
  foreground)
    if [[ "$client" == mac ]]; then ask foreground; exit; fi
    u="$(udid)" || fail "no Simulator"
    xcrun simctl launch "$u" "$bundle" >/dev/null || fail "could not bring the app back"
    echo "OK foreground $(ms)"
    ;;
  log)
    h="$(ask home)" || exit 1
    home="${h#OK home * }"
    out="$shared/$client-logs-$(ms)"
    mkdir -p "$out"
    find "$home" -type d -name logs -exec cp -R {} "$out/" \; 2>/dev/null
    cp "$dir/app.log" "$out/app-output.log" 2>/dev/null
    echo "OK log $(ms) $out"
    ;;
  quit) quit_app; echo "OK quit $(ms)" ;;
  freeze)
    secs="${1:-}"
    [[ "$secs" =~ ^[0-9]+([.][0-9]+)?$ ]] || fail "freeze needs seconds"
    if [[ "$client" == mac ]]; then
      pid="$(cat "$dir/pid" 2>/dev/null)"
      ps -p "${pid:-0}" -o command= 2>/dev/null | grep -q 'Kaeri Fixtures.app/Contents/MacOS/' || fail "the Mac app is not running"
    else
      u="$(udid)" || fail "no Simulator"
      pid="$(ps -axwwo pid=,command= | grep "Devices/$u/data/Containers/Bundle/Application/.*/Kaeri Fixtures.app/Kaeri Fixtures" \
        | grep -v grep | awk '{print $1}' | head -1)"
      [[ -n "$pid" ]] || fail "the app is not running on $sim"
    fi
    stopped=$(ms)
    # Whatever ends this script, the app goes on.
    trap 'kill -CONT "$pid" 2>/dev/null' EXIT INT TERM
    kill -STOP "$pid" || fail "could not stop $pid"
    sleep "$secs"
    kill -CONT "$pid"
    echo "OK freeze $(ms) pid=$pid stopped=$stopped went=$(ms)"
    ;;
  net-off | net-on) fail "the Mac and the Simulators share the Mac's network; nothing here cuts one client off without touching the host" ;;
  throttle) fail "not on Apple: the Simulators and the Mac app use the host's network" ;;
  doze) fail "Android only" ;;
  *) fail "unknown verb" ;;
esac
