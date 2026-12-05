# session-drive for Windows: the cross-device room session's driver, run on the PC (the host).
# The app runs in the Windows test VM. Each verb is a guest job (sdrive.cmd in the build), and
# the app's own driver pipe answers it (MainWindow.Drive.cs). Prints one line:
# OK <verb> <epoch ms> [detail] or FAIL <verb> <reason>. The epoch is the guest's clock at the
# press (`clock` gives the guest's offset from the PC).
#
#   session-drive.cmd vm-up [smp] [--add <dir>] [--dry-run] | vm-status | vm-down
#                                                           the VM session (boot 2-6 min); --add lays a folder over the build
#   session-drive.cmd vm-watch [min-gb]                     beside the session: ends the VM under min-gb (3) free or on the pause flag
#   session-drive.cmd drive <exe> [--dry-run]               Kaeri.Drive's F84 check on the build's <exe> (Kaeri.exe, app\Kaeri.exe)
#   session-drive.cmd launch [--join <invite>] [--plain] [--show <frame>] [--natural] [--free] [--size WxH] [--build <name>]
#                                                           the Fixtures app, fresh home, --room-live
#                                    [--keep | --keep-new]  the home kept in C:\kaeri\keep-home between launches (F5); --keep-new empties it first
#   session-drive.cmd start | join <invite> | play | pause | seek <secs> | dont-wait
#   session-drive.cmd chat <text> | react <reaction> | look <invite> | next | new-invite | leave | pos | state
#   session-drive.cmd tick <secs> | preview <secs> | speed       a tick's label, the seek preview, the chosen speed
#   session-drive.cmd tick-shot <secs> <name>               hover a tick and shoot in one job (label up); real pointer if the hook throws
#   session-drive.cmd preview-shot <secs> <name> [ms]       the seek preview at <secs> and a shot in one job, ms (1500) after
#   session-drive.cmd mem                                   the guest's free memory (MB) and the app's working set
#   session-drive.cmd scrub-hold <secs> | scrub-release     the real pointer pressed and kept down on the seek line (F44), then let go
#   session-drive.cmd shot [name] | log | clock | quit | background <secs> | foreground
#   session-drive.cmd net-off | net-on                      the VM's network adapter only (QMP set_link)
#   session-drive.cmd key f11 | esc | ...                   keys on the VM's keyboard (QMP send-key)
#   session-drive.cmd window max|restore | column | stat | threads | applog
#   session-drive.cmd quiet       Defender exclusions and Update stopped in the guest (the first launch does it)
#
# Never the PC's own network. vm-up refuses while an emulator holds the PC's gui lock or the
# VM lock is held by someone else, and runs through K:\slot\vm-session.ps1 (never vm.ps1).
param([Parameter(Position = 0)][string]$Verb = '', [Parameter(Position = 1, ValueFromRemainingArguments)][string[]]$Rest = @())
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Home_ = 'K:\agents\room-session\windows'
$App = 'K:\agents\room-session\app'
$Agent = 'http://127.0.0.1:8137'
$QmpPort = 4445
$State = Join-Path $Home_ 'vm-out.txt'
New-Item -ItemType Directory -Force $Home_ | Out-Null
function Now { [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }
function Say([string]$line) { Write-Output $line; Add-Content -Path (Join-Path $Home_ 'drive.log') -Value ("{0} {1} {2} -> {3}" -f (Now), $Verb, ($Rest -join ' '), $line) }

function Get-Http([string]$path, [string]$method = 'GET', [string]$body = $null, [string]$outFile = $null, [int]$sec = 10) {
  $p = @{ Uri = "$Agent$path"; Method = $method; UseBasicParsing = $true; TimeoutSec = $sec }
  if ($body) { $p.Body = $body; $p.ContentType = 'application/json' }
  if ($outFile) { $p.OutFile = $outFile }
  try { $r = Invoke-WebRequest @p; if ($outFile) { return 200 }; return [pscustomobject]@{ Code = [int]$r.StatusCode; Text = [Text.Encoding]::UTF8.GetString($r.RawContentStream.ToArray()) } }
  catch { if ($outFile) { return 0 }; return [pscustomobject]@{ Code = 0; Text = $_.Exception.Message } }
}

function Session-Out { if (Test-Path $State) { (Get-Content $State -TotalCount 1).Trim() } else { $null } }
function Build-Tag {
  $out = Session-Out
  if (-not $out -or -not (Test-Path "$out\jobs\session.txt")) { return $null }
  $m = Select-String -Path "$out\jobs\session.txt" -Pattern 'build (build-[0-9A-F]+) in the guest' | Select-Object -Last 1
  if ($m) { return $m.Matches[0].Groups[1].Value } else { return $null }
}

# One QMP command; returns the reply line.
function Qmp([string]$json) {
  $c = New-Object Net.Sockets.TcpClient
  try {
    $c.Connect('127.0.0.1', $QmpPort)
    $c.ReceiveTimeout = 10000
    $s = $c.GetStream(); $r = New-Object IO.StreamReader($s); $w = New-Object IO.StreamWriter($s); $w.AutoFlush = $true
    $null = $r.ReadLine()
    $w.WriteLine('{"execute":"qmp_capabilities"}'); $null = $r.ReadLine()
    $w.WriteLine($json)
    while ($true) { $l = $r.ReadLine(); if ($null -eq $l -or $l -match '"(return|error)"') { return $l } }
  } finally { $c.Close() }
}

# A verb as a guest job: sdrive.cmd <out> <verb> b64:<rest>, then its reply and files.
function Guest-Spec([string]$verb, [string]$text, [string]$tag, [int]$sec) {
  $job = 'sd-{0}-{1}' -f (Now), ($verb -replace '[^A-Za-z0-9-]', '')
  $gout = "C:\kaeri\out\$job"
  $a = "$gout $verb"
  if ($text) { $a += ' b64:' + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($text)) }
  return $job, (@{ build = $tag; exe = 'sdrive.cmd'; name = 'sd'; args = $a; at = '0'; wait = $sec } | ConvertTo-Json -Compress)
}

function Guest([string]$verb, [string]$text, [string[]]$fetch = @(), [int]$sec = 60) {
  $tag = Build-Tag
  if (-not $tag) { return "FAIL $verb the VM session has no build in the guest yet (vm-status)" }
  $job, $spec = Guest-Spec $verb $text $tag $sec
  $r = Get-Http "/jobs/$job" 'POST' $spec -sec 30
  if ($r.Code -ne 202) { return "FAIL $verb the guest agent didn't take the job: $($r.Code) $($r.Text)" }
  $deadline = (Get-Date).AddSeconds($sec + 15)
  while ((Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 250
    $st = Get-Http "/jobs/$job"
    if ($st.Code -ne 200) { continue }
    $j = $st.Text | ConvertFrom-Json
    if (@($j.files) -contains 'reply.txt') {
      $reply = (Get-Http "/jobs/$job/reply.txt").Text.Trim([char]0xFEFF, "`r", "`n", ' ')
      $script:GuestFiles = @($j.files | Where-Object { $_ -notin @('reply.txt', 'run.log', 'run.err') })
      $script:GuestJob = $job
      return $reply
    }
    if ($j.state -eq 'done') {
      $log = (Get-Http "/jobs/$job/run.log").Text -replace '\s+', ' '
      return "FAIL $verb the guest job ended without a reply: $log"
    }
  }
  return "FAIL $verb no reply from the guest within $($sec + 15) s"
}

function Fetch([string]$file, [string]$to) {
  New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
  if ((Get-Http "/jobs/$script:GuestJob/$file" -outFile $to -sec 120) -ne 200) { return $false }
  return $true
}

# vm-watch: whether the VM must end now, from the PC's free memory and the pause flag. The VM's
# own guard ends it under 2 GB; R2 (5 December) went from 3.6 GB to under 2 GB unseen, so the
# session's watch ends it first, at 3 GB by default, as t2y set.
$PauseFlag = 'C:\ProgramData\kaeri\paused'
function Watch-Verdict([double]$freeGb, [double]$minGb, [bool]$paused) {
  if ($paused) { return "the PC is paused ($PauseFlag)" }
  if ($freeGb -lt $minGb) { return [string]::Format([Globalization.CultureInfo]::InvariantCulture, 'the PC has {0:N1} GB free, under {1:N1} GB', $freeGb, $minGb) }
  return 'ok'
}
function Pc-Free {
  Add-Type -AssemblyName Microsoft.VisualBasic
  (New-Object Microsoft.VisualBasic.Devices.ComputerInfo).AvailablePhysicalMemory / 1GB
}

$text = ($Rest -join ' ').Trim()
try {
  switch ($Verb) {
    'vm-up' {
      # vm-up [smp] [--add <dir>] [--dry-run]. smp: the guest's vCPUs, 2 by default (the sessions'
      # default; see the VM's README). --add: a folder laid over the build in the guest
      # (vm-session.ps1 -Add), such as K:\agents\room-session\f84 with app\ and drive\ in it.
      # --dry-run: checks the arguments and the build, prints the session's command line, and
      # starts nothing (no lock probe, no folder, no state).
      $smp = '2'; $add = ''; $dry = $false; $bad = @()
      for ($i = 0; $i -lt $Rest.Count; $i++) {
        switch -Regex ($Rest[$i]) {
          '^[1-8]$' { $smp = $Rest[$i] }
          '^--add$' { if ($i + 1 -lt $Rest.Count -and $Rest[$i + 1] -notlike '--*') { $i++; $add = $Rest[$i] } else { $add = $null } }
          '^--dry-run$' { $dry = $true }
          default { $bad += $Rest[$i] }
        }
      }
      if ($null -eq $add) { Say 'FAIL vm-up --add needs a folder'; break }
      if ($bad.Count -gt 0) { Say "FAIL vm-up unknown argument $($bad -join ' '): vm-up [1-8] [--add <dir>] [--dry-run]"; break }
      if ($add) {
        if (-not (Test-Path -LiteralPath $add -PathType Container)) { Say "FAIL vm-up --add: no folder $add"; break }
        $add = (Resolve-Path -LiteralPath $add).ProviderPath
        # Laid over the build: nothing in it may replace the build's own files.
        $clash = @(Get-ChildItem -LiteralPath $add -Force | Where-Object { Test-Path -LiteralPath (Join-Path $App $_.Name) } | ForEach-Object Name)
        if ($clash.Count -gt 0) { Say "FAIL vm-up --add: $add would replace $($clash.Count) of the build's files and folders ($(($clash | Select-Object -First 5) -join ', '), ...)"; break }
      }
      if (-not $dry) {
        $vm = (& powershell -NoProfile -ExecutionPolicy Bypass -File K:\slot\lock.ps1 probe vm 2>&1 | Out-String).Trim()
        $gui = (& powershell -NoProfile -ExecutionPolicy Bypass -File K:\slot\lock.ps1 probe gui 2>&1 | Out-String).Trim()
        if ($gui -notmatch '^free') { Say "FAIL vm-up the PC's gui lock is held ($gui): the emulators (or another VM) run; no VM boot beside them"; break }
        if ($vm -notmatch '^free') { Say "FAIL vm-up the PC's vm lock is held ($vm)"; break }
      }
      if (-not (Test-Path "$App\Kaeri.exe") -or -not (Test-Path "$App\sdrive.cmd") -or -not (Test-Path "$App\session.mp4")) { Say "FAIL vm-up the staged build in $App is incomplete"; break }
      $out = Join-Path $Home_ ('vm-' + (Get-Date -Format 'MMdd-HHmmss'))
      $jobs = Join-Path $out 'jobs.txt'
      $addArg = if ($add) { " -Add `"$add`"" } else { '' }
      # Outside the caller's job object (as wsl-keepalive.ps1 starts its loop): Windows OpenSSH
      # kills a session's whole process tree when it ends, which is what hc exec's call is, and
      # on 29 November that ended the first vm-up's session the moment the call returned.
      $line = "cmd.exe /c powershell.exe -NoProfile -ExecutionPolicy Bypass -File K:\slot\vm-session.ps1 -Build `"$App`"$addArg -Jobs `"$jobs`" -Out `"$out\jobs`" -Smp $smp -MaxMin 250 -Timeout 14700 -WaitMin 120 > `"$out\vm-session.out`" 2> `"$out\vm-session.err`""
      if ($dry) { Say "OK vm-up $(Now) dry-run: $line"; break }
      New-Item -ItemType Directory -Force $out | Out-Null
      # One job, hold: keeps the VM up until vm-down (4 h at most); every verb is a job beside it.
      Set-Content -Path $jobs -Value 'hold|sdrive.cmd|C:\kaeri\out\hold hold|0|14400|'
      Set-Content -Path $State -Value $out
      if (-not ('SdBreakaway' -as [type])) {
        Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class SdBreakaway {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct SI { public int cb; public string r, d, t; public int x, y, xs, ys, xc, yc, fa, fl; public short sw, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr hp, ht; public int pid, tid; }
  [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
  static extern bool CreateProcess(string app, string cmd, IntPtr pa, IntPtr ta, bool inh, uint flags, IntPtr env, string cwd, ref SI si, out PI pi);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  // CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP: 0 when refused.
  public static int Run(string cmd) {
    var si = new SI(); si.cb = Marshal.SizeOf(si); PI pi;
    if (!CreateProcess(null, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x01000000u | 0x08000000u | 0x00000200u, IntPtr.Zero, null, ref si, out pi)) return 0;
    CloseHandle(pi.hp); CloseHandle(pi.ht); return pi.pid;
  }
}
'@
      }
      $vmPid = [SdBreakaway]::Run($line)
      if ($vmPid -eq 0) { Say "FAIL vm-up Windows refused to start the VM session outside this call's job; it would end with the call"; break }
      Set-Content -Path (Join-Path $out 'pid.txt') -Value $vmPid
      Say "OK vm-up $(Now) starting (pid $vmPid): boot and upload take 3-8 min; vm-status says when the build is in the guest ($out)"
    }
    'vm-status' {
      $out = Session-Out
      $alive = Get-Http '/alive' -sec 5
      $tag = Build-Tag
      $last = if ($out -and (Test-Path "$out\vm-session.out")) { ((Get-Content "$out\vm-session.out" -Tail 1) -replace '\s+', ' ') } else { '-' }
      $vmPid = if ($out -and (Test-Path "$out\pid.txt")) { [int](Get-Content "$out\pid.txt") } else { 0 }
      if ($vmPid -and -not (Get-Process -Id $vmPid -ErrorAction SilentlyContinue)) { $last = "the VM session (pid $vmPid) has ended; $last" }
      if ($alive.Code -eq 200 -and $tag) { Say "OK vm-status $(Now) ready build=$tag" }
      else { Say "FAIL vm-status not ready: agent=$(if ($alive.Code -eq 200) { 'up' } else { 'down' }) build=$(if ($tag) { $tag } else { '-' }) last: $last" }
    }
    # vm-watch [min-gb]: runs beside the session (start it right after vm-up, in the background)
    # and ends the VM at once, with QMP quit as the VM's own guard does (a frozen guest can't
    # answer vm-down), when the PC's free memory falls under min-gb (3 by default) or the pause
    # flag appears. Checks every 2 s; ends by itself when the session does. Prints one line.
    # --dry-run --free-gb N [--paused]: the verdict for those readings, touching nothing.
    'vm-watch' {
      $min = 3.0; $dry = $false; $fake = $null; $fakePaused = $false; $bad = @()
      for ($i = 0; $i -lt $Rest.Count; $i++) {
        switch -Regex ($Rest[$i]) {
          '^\d+(\.\d+)?$' { $min = [double]::Parse($Rest[$i], [Globalization.CultureInfo]::InvariantCulture) }
          '^--dry-run$' { $dry = $true }
          '^--paused$' { $fakePaused = $true }
          '^--free-gb$' { if ($i + 1 -lt $Rest.Count) { $i++; $fake = [double]::Parse($Rest[$i], [Globalization.CultureInfo]::InvariantCulture) } }
          default { $bad += $Rest[$i] }
        }
      }
      if ($bad.Count -gt 0) { Say "FAIL vm-watch unknown argument $($bad -join ' '): vm-watch [min-gb] [--dry-run --free-gb N [--paused]]"; break }
      if ($dry) {
        if ($null -eq $fake) { Say 'FAIL vm-watch --dry-run needs --free-gb N'; break }
        Say "OK vm-watch $(Now) dry-run: min=$min free=$fake paused=$fakePaused -> $(Watch-Verdict $fake $min $fakePaused)"
        break
      }
      $out = Session-Out
      $vmPid = if ($out -and (Test-Path "$out\pid.txt")) { [int](Get-Content "$out\pid.txt") } else { 0 }
      if (-not $vmPid -or -not (Get-Process -Id $vmPid -ErrorAction SilentlyContinue)) { Say 'FAIL vm-watch no VM session is running'; break }
      $lowest = 999.0
      while ($true) {
        if (-not (Get-Process -Id $vmPid -ErrorAction SilentlyContinue)) { Say ([string]::Format([Globalization.CultureInfo]::InvariantCulture, 'OK vm-watch {0} the session ended by itself; lowest free {1:N1} GB', (Now), $lowest)); break }
        $free = Pc-Free
        if ($free -lt $lowest) { $lowest = $free }
        $v = Watch-Verdict $free $min (Test-Path $PauseFlag)
        if ($v -ne 'ok') {
          $q = try { Qmp '{"execute":"quit"}' } catch { "no QMP: $($_.Exception.Message)" }
          Say "OK vm-watch $(Now) ended the VM: $v (QMP quit: $q)"
          break
        }
        Start-Sleep -Seconds 2
      }
    }
    'vm-down' {
      $r = Guest 'unhold' ''
      Say ($r -replace '^OK unhold', 'OK vm-down')
    }
    'net-off' { $l = Qmp '{"execute":"set_link","arguments":{"name":"n0","up":false}}'; if ($l -match '"return"') { Say "OK net-off $(Now) the VM's adapter is down (the guest's jobs wait until net-on)" } else { Say "FAIL net-off $l" } }
    'net-on' { $l = Qmp '{"execute":"set_link","arguments":{"name":"n0","up":true}}'; if ($l -match '"return"') { Say "OK net-on $(Now)" } else { Say "FAIL net-on $l" } }
    # key <qcode> [...]: keys pressed on the VM's keyboard (QMP send-key), to whichever window
    # has focus: f11 for full screen, esc for a dialog. Letters, digits, f1-f12, esc, ret, spc.
    'key' {
      $keys = @($Rest | Where-Object { $_ -match '^(f([1-9]|1[0-2])|[a-z0-9]|esc|ret|spc|tab)$' })
      if ($keys.Count -eq 0) { Say 'FAIL key name a key: f11, esc, ret, spc or a letter'; break }
      $r = foreach ($k in $keys) { Qmp ('{"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"' + $k + '"}]}}'); Start-Sleep -Milliseconds 300 }
      if (@($r | Where-Object { $_ -notmatch '"return"' }).Count -eq 0) { Say "OK key $(Now) $($keys -join ' ')" } else { Say "FAIL key $($r -join ' ')" }
    }
    'clock' {
      $t0 = Now; $r = Guest 'clock' ''; $t1 = Now
      if ($r -match '^OK clock (\d+)') { $g = [int64]$Matches[1]; Say ("OK clock {0} guest_minus_pc_ms~{1} (job round trip {2} ms)" -f $g, ($g - [int64](($t0 + $t1) / 2)), ($t1 - $t0)) } else { Say $r }
    }
    { $_ -in 'tick-shot', 'preview-shot' } {
      $r = Guest $Verb $text
      if ($r -match "^OK $Verb (\d+) (\S+\.png) ?(.*)$") {
        $to = Join-Path $Home_ "shots\$($Matches[2])"; $rest = $Matches[3]; $at = $Matches[1]
        if (Fetch $Matches[2] $to) { Say "OK $Verb $at $to $rest" } else { Say "FAIL $Verb taken in the guest but not fetched ($rest)" }
      } else { Say $r }
    }
    'shot' {
      $r = Guest 'shot' $text
      if ($r -match '^OK shot (\d+) (\S+)$') {
        $to = Join-Path $Home_ "shots\$($Matches[2])"
        if (Fetch $Matches[2] $to) { Say "OK shot $($Matches[1]) $to" } else { Say "FAIL shot taken in the guest but not fetched" }
      } else { Say $r }
    }
    'log' {
      $r = Guest 'log' ''
      if ($r -like 'OK log *') {
        $dir = Join-Path $Home_ ('logs\' + (Get-Date -Format 'MMdd-HHmmss'))
        foreach ($f in $script:GuestFiles) { $null = Fetch $f (Join-Path $dir $f) }
        Say "OK log $(($r -split ' ')[2]) $dir"
      } else { Say $r }
    }
    'applog' {
      $r = Guest 'applog' ''
      if ($r -like 'OK applog *') {
        $dir = Join-Path $Home_ ('logs\app-' + (Get-Date -Format 'MMdd-HHmmss'))
        foreach ($f in $script:GuestFiles) { $null = Fetch $f (Join-Path $dir $f) }
        Say "OK applog $(($r -split ' ')[2]) $dir"
      } else { Say $r }
    }
    # drive <exe> [--dry-run]: Kaeri.Drive's room-invited check (F84) in the guest, on the build's
    # <exe>: Kaeri.exe, or app\Kaeri.exe laid over it by vm-up --add. The reply has Drive's exit
    # (1 when a check failed) and its PASS/FAIL F84 lines; report.md and the note shots land in
    # $Home_\drive\<time>. --dry-run prints the guest job and the command it runs there, and sends
    # nothing. Drive starts and quits its own copy of the app: quit the session's first.
    'drive' {
      $dry = $Rest -contains '--dry-run'
      $exe = @($Rest | Where-Object { $_ -ne '--dry-run' })
      if ($exe.Count -ne 1 -or $exe[0] -notmatch '^(?!.*\.\.)[A-Za-z0-9_.\\-]+\.exe$') { Say 'FAIL drive name the app in the build: drive Kaeri.exe | drive app\Kaeri.exe [--dry-run]'; break }
      if ($dry) {
        $job, $spec = Guest-Spec 'drive' "$($exe[0]) --dry-run" '<build>' 330
        $guestLine = (& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'guest\sdrive.ps1') (Join-Path $env:TEMP "sd-dry-$(Now)") drive "$($exe[0]) --dry-run" | Select-Object -Last 1)
        Say "OK drive $(Now) dry-run: job $job $spec; there: $guestLine"
        break
      }
      $r = Guest 'drive' $exe[0] -sec 330
      if ($r -like 'OK drive *') {
        $dir = Join-Path $Home_ ('drive\' + (Get-Date -Format 'MMdd-HHmmss'))
        foreach ($f in $script:GuestFiles) { $null = Fetch $f (Join-Path $dir $f) }
        Say "$r ($dir)"
      } else { Say $r }
    }
    # scrub-hold <secs> [--dry-run --rect L,T,R,B --dur S [--dpi N]]: the guest's pointer pressed
    # and kept down on the seek line at <secs> (F44); scrub-release lets go. The dry run computes
    # the point here, from the guest's own code, and sends nothing.
    'scrub-hold' {
      if ($Rest -contains '--dry-run') {
        Say (& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'guest\sdrive.ps1') (Join-Path $env:TEMP "sd-dry-$(Now)") scrub-hold $text | Select-Object -Last 1)
        break
      }
      Say (Guest $Verb $text)
    }
    # launch ... --dry-run: the app's command line as the guest's own code builds it, run here
    # (the guest's dry run touches no window and starts nothing).
    { $_ -eq 'launch' -and $Rest -contains '--dry-run' } {
      Say (& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'guest\sdrive.ps1') (Join-Path $env:TEMP "sd-dry-$(Now)") launch $text | Select-Object -Last 1)
      break
    }
    { $_ -in 'launch', 'start', 'join' } { Say (Guest $Verb $text -sec 100) }
    '' { Say 'FAIL - usage: session-drive.cmd <verb> [args] (see the head of session-drive.ps1)' }
    default { Say (Guest $Verb $text) }
  }
} catch {
  Say "FAIL $Verb $($_.Exception.Message -replace '\s+', ' ')"
}
