# The Windows test VM's side of session-drive (the cross-device room session). The host's
# session-drive.ps1 runs it as a guest job (sdrive.cmd, from the build folder):
#
#   sdrive.cmd <out dir> <verb> [args...]
#
# and reads <out dir>\reply.txt, one line: OK <verb> <epoch ms> [detail] or FAIL <verb> <reason>.
# Verbs done here: launch, shot [name], log, clock, threads, applog, stat, mem, drive, scrub-hold,
# scrub-release, window, quit, hold, unhold. Every
# other verb goes to the running app's pipe (kaeri-session-drive, MainWindow.Drive.cs).
# Only the Fixtures build in this folder is started, on a fresh Fixtures home each launch.
param([Parameter(Mandatory)][string]$Out, [Parameter(Mandatory)][string]$Verb,
  [Parameter(ValueFromRemainingArguments)][string[]]$Rest = @())
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$exe = Join-Path $here 'Kaeri.exe'
$media = Join-Path $here 'session.mp4'
$stop = 'C:\kaeri\session-hold.stop'
New-Item -ItemType Directory -Force $Out | Out-Null
# The host sends what follows the verb as one b64:<base64 of UTF-8> token: invites hold & and #,
# which cmd.exe would take apart.
$text = ''
if ($Rest.Count -gt 0 -and $Rest[0] -like 'b64:*') {
  $text = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($Rest[0].Substring(4)))
} elseif ($Rest.Count -gt 0) { $text = $Rest -join ' ' }
$Rest = @($text -split ' ' | Where-Object { $_ })
function Now { [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }
function Reply([string]$line) {
  # Written under another name, then renamed, so the host never reads half a line.
  Set-Content -Encoding utf8 -Path (Join-Path $Out 'reply.tmp') -Value $line
  Move-Item -Force (Join-Path $Out 'reply.tmp') (Join-Path $Out 'reply.txt')
  Write-Output $line
}

# One line to the app's pipe and its answer; $null when the app isn't listening.
function Ask([string]$line, [int]$connectMs = 3000, [int]$answerMs = 30000) {
  $c = New-Object IO.Pipes.NamedPipeClientStream('.', 'kaeri-session-drive', [IO.Pipes.PipeDirection]::InOut)
  try {
    $c.Connect($connectMs)
    $enc = New-Object Text.UTF8Encoding $false
    $bytes = $enc.GetBytes($line + "`n")
    $c.Write($bytes, 0, $bytes.Length); $c.Flush()
    $r = New-Object IO.StreamReader($c, $enc)
    $task = $r.ReadLineAsync()
    if (-not $task.Wait($answerMs)) { return "FAIL $(($line -split ' ')[0]) the app didn't answer within $([int]($answerMs / 1000)) s" }
    return $task.Result
  } catch [TimeoutException] {
    return $null
  } finally { $c.Dispose() }
}

function Kaeri-Procs { @(Get-Process -Name Kaeri -ErrorAction SilentlyContinue) }

# Once a boot (every session starts from the clean snapshot): Defender leaves the app, its
# Fixtures homes under %TEMP% and Kaeri.exe unscanned, and Windows Update stops for the run.
# On 30 November both filled the guest's two cores for 15 minutes and the app took 70-150 s
# to start. Inside the VM only; the PC is never touched.
$quieted = 'C:\kaeri\session-quiet.done'
function Quiet-Guest {
  $did = @()
  try {
    Add-MpPreference -ExclusionPath @($here, $env:TEMP) -ExclusionProcess @($exe, 'Kaeri.exe')
    $did += 'defender-exclusions'
  } catch { $did += "defender-failed:$(($_.Exception.Message -split "`n")[0] -replace '\s+', '_')" }
  foreach ($svc in 'wuauserv', 'UsoSvc', 'WaaSMedicSvc') {
    try { Set-Service -Name $svc -StartupType Disabled -ErrorAction Stop } catch {}
    try { Stop-Service -Name $svc -Force -ErrorAction Stop; $did += "$svc-stopped" } catch { $did += "$svc-left" }
  }
  Get-Process -Name MoUsoCoreWorker, TiWorker -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Set-Content -Path $quieted -Value (Get-Date -Format o)
  $did -join ','
}

# Every job runs in a console the guest agent opens (cmd.exe), and the hold job's stays up for
# the whole session, over the app in every shot (R2, 4 December). Each job hides the consoles,
# its own and any other, before its verb: the app's window is all the screen shows.
function Hide-Consoles {
  if (-not ('SdCon' -as [type])) {
    Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class SdCon {
  delegate bool Each(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
  public static int Hide() {
    int n = 0;
    var own = GetConsoleWindow();
    if (own != IntPtr.Zero && IsWindowVisible(own)) { ShowWindow(own, 0); n++; }
    EnumWindows((h, p) => {
      var s = new StringBuilder(64); GetClassName(h, s, 64);
      if (s.ToString() == "ConsoleWindowClass" && IsWindowVisible(h)) { ShowWindow(h, 0); n++; }
      return true;
    }, IntPtr.Zero);
    return n;
  }
}
'@
  }
  [SdCon]::Hide()
}
# A dry run (drive --dry-run, also run on the PC to check the command) touches no window.
$dry = $Rest -contains '--dry-run'
$hidden = if ($dry) { 0 } else { try { Hide-Consoles } catch { -1 } }

# drive: Kaeri.Drive's command line for the app <exe> in this build (vm-up --add lays app\ and
# drive\ over it). --media is required by Drive and unused by room-invited: this folder.
function Drive-Line([string]$exeRel) {
  $drv = Join-Path $here 'drive\Kaeri.Drive.exe'
  $app = Join-Path $here $exeRel
  $to = Join-Path $Out 'drive'
  return $drv, @('--app', $app, '--media', $here, '--out', $to, '--only', 'room-invited')
}

# drive: the check's verdict from Drive's exit and its output lines. Drive notes a scenario that
# threw ("stopped: ...", such as a window that never came) and still exits 0 (5 December), so only
# exit 0 with a PASS F84 line and no stopped line passes; a run with no F84 line didn't check.
function Drive-Verdict([int]$exit, [string[]]$lines) {
  $stopped = @($lines | Where-Object { $_ -match 'stopped:' })
  $failed = @($lines | Where-Object { $_ -match 'FAIL F84' })
  $passed = @($lines | Where-Object { $_ -match 'PASS F84' })
  if ($stopped.Count -gt 0) { return 'DIDNT-RUN' }
  if ($failed.Count -gt 0 -or $exit -ne 0) { return 'FAIL' }
  if ($passed.Count -gt 0) { return 'PASS' }
  return 'DIDNT-RUN'
}

# scrub-hold: where <secs> is on the player's seek line, in screen pixels, from the window's
# frame (L,T,R,B), its DPI and the file's length. The bar: three buttons and the elapsed time,
# the line, the remaining time and three buttons (volume, settings, full screen); the points are
# inset a little so both ends are on the line (R2's shot, 1920 wide: the line runs 203-1713, the
# points 220-1700); the bar's middle 32 px above the window's bottom.
$Inv = [Globalization.CultureInfo]::InvariantCulture
$held = 'C:\kaeri\scrub-held'
function Scrub-Point([int[]]$rect, [double]$dpi, [double]$dur, [double]$secs) {
  $s = $dpi / 96.0
  $from = $rect[0] + (12 + 3 * 40 + 3 * 6 + 70) * $s
  $to = $rect[2] - (12 + 3 * 40 + 3 * 6 + 70) * $s
  $f = if ($dur -gt 0) { [Math]::Min(1.0, [Math]::Max(0.0, $secs / $dur)) } else { 0.0 }
  return [int][Math]::Round($from + ($to - $from) * $f), [int][Math]::Round($rect[3] - 32 * $s)
}
# The window's own pixels on the screen (the video included, which PrintWindow leaves out), as
# <name>.png in the job's folder; the moment it was taken, or $null when the window is minimised.
# $Settle: how long the player's controls take to fade in before a shot of them.
$Settle = 600
function Capture-App($p, [string]$name) {
  Use-Pointer
  Add-Type -AssemblyName System.Drawing
  $r = New-Object SdScrub+RECT
  [SdScrub]::DwmGetWindowAttribute($p.MainWindowHandle, 9, [ref]$r, 16) | Out-Null
  $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
  if ($w -le 0 -or $h -le 0) { return $null }
  $at = Now
  $bmp = New-Object Drawing.Bitmap $w, $h
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object Drawing.Size $w, $h))
  $g.Dispose()
  $bmp.Save((Join-Path $Out "$name.png"), [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  return $at
}
function Use-Pointer {
  if (-not ('SdScrub' -as [type])) {
    Add-Type @'
using System; using System.Runtime.InteropServices;
public static class SdScrub {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out RECT rect, int size);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  public static void Down() { mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero); }
  public static void Up() { mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero); }
}
'@
  }
  [SdScrub]::SetProcessDPIAware() | Out-Null
}

try {
  switch ($Verb) {
    # mem: the guest's memory, from the OS (MB), and the app's working set.
    'mem' {
      $app = (Kaeri-Procs | Measure-Object WorkingSet64 -Sum).Sum
      try {
        $os = Get-CimInstance Win32_OperatingSystem -ErrorAction Stop
        $free = $os.FreePhysicalMemory * 1KB; $total = $os.TotalVisibleMemorySize * 1KB
      } catch {
        # CIM can be refused; the same figures from .NET.
        Add-Type -AssemblyName Microsoft.VisualBasic
        $ci = New-Object Microsoft.VisualBasic.Devices.ComputerInfo
        $free = $ci.AvailablePhysicalMemory; $total = $ci.TotalPhysicalMemory
      }
      Reply ('OK mem {0} free_mb={1} total_mb={2} app_mb={3} consoles_hidden={4}' -f (Now),
        [int]($free / 1MB), [int]($total / 1MB), [int]($app / 1MB), $hidden)
    }
    'quiet' { Reply "OK quiet $(Now) $(Quiet-Guest)" }
    'launch' {
      $join = $null
      for ($i = 0; $i -lt $Rest.Count; $i++) { if ($Rest[$i] -eq '--join' -and $i + 1 -lt $Rest.Count) { $join = $Rest[$i + 1] } }
      # Muted inside the app's own player (mpv mute=yes, audio output running) unless --sound:
      # never the VM's volume.
      # A list, always: an if that yields one item yields a string, and "+ $size" then glued
      # "--muted--size=..." into one argument the app ignored (R2, 5 December: not muted, not resized).
      [string[]]$mute = if ($Rest -contains '--sound') { @() } else { @('--muted') }
      # --build <name>: another Fixtures build staged beside this one (app\<name>\Kaeri.exe), for
      # a side by side (F27: 0.5.x and the train before its fix). --size WxH: the window, in
      # effective pixels, as the app's own --size takes it.
      $size = @()
      for ($i = 0; $i -lt $Rest.Count - 1; $i++) {
        if ($Rest[$i] -eq '--build' -and $Rest[$i + 1] -match '^[A-Za-z0-9_-]+$') { $exe = Join-Path (Join-Path $here $Rest[$i + 1]) 'Kaeri.exe' }
        if ($Rest[$i] -eq '--size' -and $Rest[$i + 1] -match '^\d+x\d+$') { $size = @("--size=$($Rest[$i + 1])") }
      }
      $mute = $mute + $size
      # --keep: the app's home kept in C:\kaeri\keep-home between launches (the app's --home), so a
      # relaunch finds the last run's store; F5's farewell at launch needs it (R2, 5 December: a
      # fresh home has no seated room to say goodbye to). --keep-new empties it first, for the
      # check's first launch. Without either, a fresh home under %TEMP% every launch.
      $keepHome = 'C:\kaeri\keep-home'
      $keepNew = $Rest -contains '--keep-new'
      if ($keepNew -or $Rest -contains '--keep') { $mute = $mute + @("--home=$keepHome") }
      if ($dry) { Reply "OK launch $(Now) dry-run: `"$exe`" --scene=watching --media=`"$media`" --room-live $($mute -join ' ')$(if ($keepNew) { " (after emptying $keepHome)" })"; break }
      if ($keepNew) { Remove-Item -Recurse -Force -LiteralPath $keepHome -ErrorAction SilentlyContinue }
      if (-not (Test-Path $exe)) { Reply "FAIL launch no $exe"; break }
      if (-not (Test-Path $media)) { Reply "FAIL launch no $media"; break }
      if (-not (Test-Path $quieted)) { $null = Quiet-Guest }
      Kaeri-Procs | Stop-Process -Force
      Start-Sleep -Milliseconds 500
      # --plain: Fixtures playback with no room and no driver pipe (the playing scene, --play),
      # to tell the room's part from the player's; it is measured with stat.
      if ($Rest -contains '--plain') {
        $p = Start-Process -FilePath $exe -WorkingDirectory $here -PassThru `
          -ArgumentList (@('--scene=playing', "--media=`"$media`"", '--play') + $mute)
        if ($Rest -contains '--low') { Start-Sleep -Seconds 3; try { $p.PriorityClass = [Diagnostics.ProcessPriorityClass]::BelowNormal } catch {} }
        Reply "OK launch $(Now) pid=$($p.Id) plain=1 muted=$([int]($mute -contains '--muted'))"
        break
      }
      # --show <state>: a board frame on the engine's fake room (room-invited, room-chat, ...),
      # with no live room and no driver pipe: for shots, taken with `shot`.
      $show = $null
      for ($i = 0; $i -lt $Rest.Count - 1; $i++) { if ($Rest[$i] -eq '--show' -and $Rest[$i + 1] -match '^[a-z0-9-]+$') { $show = $Rest[$i + 1] } }
      if ($show) {
        $p = Start-Process -FilePath $exe -WorkingDirectory $here -PassThru `
          -ArgumentList (@('--scene=watching', "--media=`"$media`"", "--show=$show") + $mute)
        # As below: under the agent's jobs and off the first core, or WARP starves them (F27).
        Start-Sleep -Seconds 2
        try { $p.PriorityClass = [Diagnostics.ProcessPriorityClass]::BelowNormal } catch {}
        $cores = [Environment]::ProcessorCount
        if ($cores -gt 1) { try { $p.ProcessorAffinity = [IntPtr]((1L -shl $cores) - 2) } catch {} }
        Reply "OK launch $(Now) pid=$($p.Id) show=$show"
        break
      }
      # A fresh Fixtures home every launch (the app makes one under %TEMP% for any --scene), or the
      # kept one with --keep.
      $p = Start-Process -FilePath $exe -WorkingDirectory $here -PassThru `
        -ArgumentList (@('--scene=watching', "--media=`"$media`"", '--room-live') + $mute)
      $at = Now
      $deadline = (Get-Date).AddSeconds(90)
      $answer = $null
      while ((Get-Date) -lt $deadline) {
        $p.Refresh(); if ($p.HasExited) { break }
        $answer = Ask 'ping' 1000 5000
        if ($answer) { break }
        Start-Sleep -Milliseconds 300
      }
      if (-not $answer) {
        if ($p.HasExited) { Reply "FAIL launch the app exited with $($p.ExitCode)" } else { Reply "FAIL launch the app's driver pipe didn't open within 90 s (pid $($p.Id))" }
        break
      }
      $up = [int]((Now) - $at)
      # The VM has no GPU: mpv and WinUI draw through WARP, which takes every core it is given,
      # and on 30 November that starved this script's own jobs (pos, shot, quit) for minutes.
      # Below normal, the app still gets all the CPU nobody else wants; the jobs answer first.
      # Upscaling off: the shader chain in software stalled playback itself (pos stood still).
      # --free leaves both alone, to measure the room as plain playback is measured.
      if ($Rest -notcontains '--free') {
        try { $p.PriorityClass = [Diagnostics.ProcessPriorityClass]::BelowNormal } catch {}
        # And off the first core (VM only: this script runs nowhere else), so the agent's jobs
        # always have one that WARP can't take.
        $cores = [Environment]::ProcessorCount
        if ($cores -gt 1) { try { $p.ProcessorAffinity = [IntPtr]((1L -shl $cores) - 2) } catch {} }
      }
      # --natural keeps the default upscaling, to reproduce F27.
      $u = if ($Rest -contains '--natural') { '' } else { Ask 'upscaling off' 3000 10000 }
      if ($join) {
        $j = Ask "join $join" 3000 30000
        if ($j -notlike 'OK *') { Reply "FAIL launch up in $up ms, then: $j"; break }
        Reply "OK launch $at pid=$($p.Id) up_ms=$up muted=$([int]($mute -contains '--muted')) upscaling=$(if ($u -like "OK *") { "off" } else { "?" }) $($j -replace '^OK join \d+ ?', 'joined ')"
      } else {
        Reply "OK launch $at pid=$($p.Id) up_ms=$up muted=$([int]($mute -contains '--muted')) upscaling=$(if ($u -like "OK *") { "off" } else { "?" })"
      }
    }
    'shot' {
      $name = if ($Rest.Count -gt 0 -and $Rest[0] -match '^[A-Za-z0-9._-]+$') { $Rest[0] } else { 'shot-' + (Get-Date -Format 'HHmmss') }
      $p = Kaeri-Procs | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
      if (-not $p) { Reply "FAIL shot the app has no window"; break }
      Add-Type -AssemblyName System.Drawing
      Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class SdWin {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out RECT rect, int size);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
      [SdWin]::SetProcessDPIAware() | Out-Null
      $r = New-Object SdWin+RECT
      [SdWin]::DwmGetWindowAttribute($p.MainWindowHandle, 9, [ref]$r, 16) | Out-Null
      $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
      if ($w -le 0 -or $h -le 0) { Reply "FAIL shot the window is minimised"; break }
      $at = Now
      # The screen's pixels where the window is: the video (mpv's own surface) included, which
      # PrintWindow leaves out.
      $bmp = New-Object Drawing.Bitmap $w, $h
      $g = [Drawing.Graphics]::FromImage($bmp)
      $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object Drawing.Size $w, $h))
      $g.Dispose()
      $bmp.Save((Join-Path $Out "$name.png"), [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
      Reply "OK shot $at $name.png"
    }
    'log' {
      $a = Ask 'log'
      if (-not $a) { Reply 'FAIL log the app is not running'; break }
      if ($a -notlike 'OK *') { Reply $a; break }
      $dir = ($a -split ' ', 4)[3]
      $files = @(Get-ChildItem -LiteralPath $dir -File -ErrorAction SilentlyContinue)
      foreach ($f in $files) {
        # Copied while the app writes: shared reads.
        $src = [IO.File]::Open($f.FullName, 'Open', 'Read', 'ReadWrite')
        $dst = [IO.File]::Create((Join-Path $Out ($f.Name -replace '[^A-Za-z0-9._-]', '_')))
        $src.CopyTo($dst); $dst.Close(); $src.Close()
      }
      Reply "OK log $(Now) $(@($files | ForEach-Object { $_.Name -replace '[^A-Za-z0-9._-]', '_' }) -join ',')"
    }
    'clock' { Reply "OK clock $(Now)" }
    # tick-shot <secs> <name>: hover the reaction tick near <secs> and shoot the window in the same
    # job, while the controls and the label are up (separate tick and shot verbs are ~8 s apart and
    # the controls hide meanwhile). The app's hover hook can throw "Collection was modified" while
    # the ticks redraw (F93): tried three times, then the real pointer hovers the tick instead
    # (its x as on the seek line), and the label is read from the shot.
    'tick-shot' {
      $secs = 0.0
      $name = if ($Rest.Count -gt 1 -and $Rest[1] -match '^[A-Za-z0-9._-]+$') { $Rest[1] } else { '' }
      if ($Rest.Count -lt 1 -or -not [double]::TryParse($Rest[0], [Globalization.NumberStyles]::Float, $Inv, [ref]$secs) -or -not $name) { Reply 'FAIL tick-shot needs seconds and a name: tick-shot 1189.5 r2-2-tick-hover'; break }
      $p = Kaeri-Procs | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
      if (-not $p) { Reply 'FAIL tick-shot the app has no window'; break }
      Use-Pointer
      $label = $null; $tries = @()
      for ($t = 1; $t -le 3 -and -not $label; $t++) {
        $a = Ask ('tick ' + $secs.ToString($Inv))
        if ($a -like 'OK tick *') { $label = ($a -split ' ', 4)[3] } else { $tries += "try$t=$(($a -replace '^FAIL tick ', '') -replace '\s+', '_')"; Start-Sleep -Milliseconds 300 }
      }
      $how = 'hook'
      if (-not $label) {
        # The real pointer: over the video so the controls show, then onto the tick on the line.
        $a = Ask 'pos'
        if ($a -notmatch 'dur=([0-9.]+)') { Reply "FAIL tick-shot the hook failed ($($tries -join ' ')) and the player gave no length: $a"; break }
        $dur = [double]::Parse($Matches[1], $Inv)
        $r = New-Object SdScrub+RECT
        [SdScrub]::DwmGetWindowAttribute($p.MainWindowHandle, 9, [ref]$r, 16) | Out-Null
        $dpi = [double][SdScrub]::GetDpiForWindow($p.MainWindowHandle); if ($dpi -le 0) { $dpi = 96.0 }
        $x, $y = Scrub-Point @($r.Left, $r.Top, $r.Right, $r.Bottom) $dpi $dur $secs
        $null = [SdScrub]::SetForegroundWindow($p.MainWindowHandle)
        $null = [SdScrub]::SetCursorPos($x, $y - [int](120 * $dpi / 96)); Start-Sleep -Milliseconds 400
        $null = [SdScrub]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 700
        $how = "pointer($x,$y)"
      }
      # The controls fade in (Motion.Show): shot once they are up, not mid-fade (R2: no label).
      Start-Sleep -Milliseconds $Settle
      $at = Capture-App $p $name
      if (-not $at) { Reply 'FAIL tick-shot the window is minimised'; break }
      Reply "OK tick-shot $at $name.png via=$how label=$(if ($label) { $label -replace ' ', '_' } else { '(read-the-shot)' }) $($tries -join ' ')"
    }
    # preview-shot <secs> <name> [ms]: the seek preview at <secs> through the app's hook, then the
    # window shot in the same job once the preview has its frame (ms after the hook, 1500 by default:
    # the controls' fade and the preview's exact seek, F36's 200 ms rest included). For R2's step 4,
    # whose preview and shot verbs ran ~8 s apart, after the controls hid.
    'preview-shot' {
      $secs = 0.0; $ms = 1500
      $name = if ($Rest.Count -gt 1 -and $Rest[1] -match '^[A-Za-z0-9._-]+$') { $Rest[1] } else { '' }
      if ($Rest.Count -lt 1 -or -not [double]::TryParse($Rest[0], [Globalization.NumberStyles]::Float, $Inv, [ref]$secs) -or -not $name -or
        ($Rest.Count -gt 2 -and -not [int]::TryParse($Rest[2], [ref]$ms))) { Reply 'FAIL preview-shot needs seconds and a name: preview-shot 5 r2-4-preview-5 [ms]'; break }
      $p = Kaeri-Procs | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
      if (-not $p) { Reply 'FAIL preview-shot the app has no window'; break }
      $a = Ask ('preview ' + $secs.ToString($Inv))
      if ($a -notlike 'OK preview *') { Reply "FAIL preview-shot the hook said: $a"; break }
      Start-Sleep -Milliseconds ([Math]::Max($Settle, $ms))
      Use-Pointer
      $at = Capture-App $p $name
      if (-not $at) { Reply 'FAIL preview-shot the window is minimised'; break }
      Reply "OK preview-shot $at $name.png at=$secs after_ms=$([Math]::Max($Settle, $ms))"
    }
    # scrub-hold <secs>: the real pointer onto the seek line at <secs>, the button pressed and
    # kept down, so the preview shows and nothing is let go (F44: a hold mustn't move the room).
    # scrub-release lets go where it is, which seeks there as a person's release would.
    # --dry-run --rect L,T,R,B --dur S [--dpi N]: the point only, no window, no input.
    'scrub-hold' {
      $secs = 0.0
      if ($Rest.Count -lt 1 -or -not [double]::TryParse($Rest[0], [Globalization.NumberStyles]::Float, $Inv, [ref]$secs) -or $secs -lt 0) { Reply 'FAIL scrub-hold name the seconds: scrub-hold 600'; break }
      $opt = @{}
      for ($i = 1; $i -lt $Rest.Count; $i++) {
        # --rect as L,T,R,B, or as four numbers (PowerShell hands an unquoted 0,0,1920,1032 on as an array).
        if ($Rest[$i] -eq '--rect' -and $i + 4 -lt $Rest.Count -and (@($Rest[($i + 1)..($i + 4)] | Where-Object { $_ -match '^-?\d+$' }).Count -eq 4)) { $opt.rect = $Rest[($i + 1)..($i + 4)] -join ','; $i += 4 }
        elseif ($Rest[$i] -match '^--(rect|dpi|dur)$' -and $i + 1 -lt $Rest.Count) { $opt[$Matches[1]] = $Rest[$i + 1]; $i++ }
      }
      if ($dry) {
        if (-not $opt.rect -or -not $opt.dur -or $opt.rect -notmatch '^-?\d+,-?\d+,-?\d+,-?\d+$') { Reply 'FAIL scrub-hold --dry-run needs --rect L,T,R,B and --dur S (--dpi 96 by default)'; break }
        $rect = [int[]]($opt.rect -split ',')
        $dpi = if ($opt.dpi) { [double]::Parse($opt.dpi, $Inv) } else { 96.0 }
        $dur = [double]::Parse($opt.dur, $Inv)
        $x, $y = Scrub-Point $rect $dpi $dur $secs
        Reply "OK scrub-hold $(Now) dry-run: point=$x,$y (rect $($opt.rect), dpi $dpi, dur $dur, secs $secs)"
        break
      }
      if (Test-Path $held) { Reply "FAIL scrub-hold already held at $(Get-Content $held); scrub-release first"; break }
      $p = Kaeri-Procs | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
      if (-not $p) { Reply 'FAIL scrub-hold the app has no window'; break }
      $a = Ask 'pos'
      if ($a -notmatch 'dur=([0-9.]+)') { Reply "FAIL scrub-hold no length from the player: $a"; break }
      $dur = [double]::Parse($Matches[1], $Inv)
      if ($dur -le 0) { Reply 'FAIL scrub-hold the player has no file open'; break }
      Use-Pointer
      $r = New-Object SdScrub+RECT
      [SdScrub]::DwmGetWindowAttribute($p.MainWindowHandle, 9, [ref]$r, 16) | Out-Null
      $dpi = [double][SdScrub]::GetDpiForWindow($p.MainWindowHandle); if ($dpi -le 0) { $dpi = 96.0 }
      $x, $y = Scrub-Point @($r.Left, $r.Top, $r.Right, $r.Bottom) $dpi $dur $secs
      $null = [SdScrub]::SetForegroundWindow($p.MainWindowHandle)
      # Over the video first, so the controls show, then onto the line, then pressed.
      $null = [SdScrub]::SetCursorPos($x, $y - [int](120 * $dpi / 96)); Start-Sleep -Milliseconds 400
      $null = [SdScrub]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 600
      [SdScrub]::Down()
      Set-Content -Path $held -Value "$x,$y"
      Reply "OK scrub-hold $(Now) point=$x,$y secs=$secs dur=$dur held"
    }
    'scrub-release' {
      if (-not (Test-Path $held)) { Reply 'FAIL scrub-release nothing is held'; break }
      Use-Pointer
      [SdScrub]::Up()
      $at = Get-Content $held; Remove-Item -Force $held
      Reply "OK scrub-release $(Now) let go at $at"
    }
    # drive <exe> [--dry-run]: Kaeri.Drive's room-invited check (F84) on <exe> in this build, its
    # exit and PASS/FAIL F84 lines in the reply, report.md and the note shots beside it.
    'drive' {
      $rel = @($Rest | Where-Object { $_ -ne '--dry-run' })
      if ($rel.Count -ne 1 -or $rel[0] -notmatch '^(?!.*\.\.)[A-Za-z0-9_.\\-]+\.exe$') { Reply 'FAIL drive name the app in the build: Kaeri.exe or app\Kaeri.exe'; break }
      $drv, $dargs = Drive-Line $rel[0]
      $missing = @(@($drv, $dargs[1]) | Where-Object { -not (Test-Path -LiteralPath $_) })
      $quoted = ($dargs | ForEach-Object { if ($_ -match '\s') { "`"$_`"" } else { $_ } }) -join ' '
      if ($dry) { Reply "OK drive $(Now) dry-run: `"$drv`" $quoted$(if ($missing) { " (missing here: $($missing -join ', '))" })"; break }
      if ($missing) { Reply "FAIL drive not in this build: $($missing -join ', ') (vm-up --add K:\agents\room-session\f84)"; break }
      # Drive waits for a copy of the same exe to end; the session's copy is the build's Kaeri.exe.
      if ((Kaeri-Procs).Count -gt 0) { Reply 'FAIL drive the app is running; quit it first'; break }
      $p = Start-Process -FilePath $drv -ArgumentList $quoted -WorkingDirectory $here -NoNewWindow -PassThru `
        -RedirectStandardOutput (Join-Path $Out 'drive.out') -RedirectStandardError (Join-Path $Out 'drive.err')
      $null = $p.Handle
      if (-not $p.WaitForExit(300000)) { $p | Stop-Process -Force; Kaeri-Procs | Stop-Process -Force; Reply 'FAIL drive no end within 300 s; stopped'; break }
      $lines = @(Get-Content (Join-Path $Out 'drive.out') -ErrorAction SilentlyContinue | Where-Object { $_ -match '(PASS|FAIL) F84|stopped:' } | ForEach-Object { $_.Trim() })
      $scen = Join-Path $Out 'drive\room-invited'
      foreach ($f in @(Get-ChildItem -LiteralPath (Join-Path $Out 'drive') -Filter 'report.md' -ErrorAction SilentlyContinue) + @(Get-ChildItem -LiteralPath $scen -Filter 'note-*.png' -ErrorAction SilentlyContinue)) {
        Copy-Item -LiteralPath $f.FullName (Join-Path $Out $f.Name)
      }
      $verdict = Drive-Verdict $p.ExitCode $lines
      $said = ($lines | Where-Object { $_ -notmatch '^- ' }) -join ' | '
      if ($verdict -eq 'DIDNT-RUN') { Reply "FAIL drive the check didn't run (exit=$($p.ExitCode)): $said"; break }
      Reply "OK drive $(Now) result=$verdict exit=$($p.ExitCode) $said"
    }
    # The app's busiest threads over 2 s (100% is one core), with their state, for a spin.
    'threads' {
      $p = Kaeri-Procs | Select-Object -First 1
      if (-not $p) { Reply 'FAIL threads the app is not running'; break }
      $before = @{}
      foreach ($t in $p.Threads) { try { $before[$t.Id] = $t.TotalProcessorTime.TotalMilliseconds } catch {} }
      Start-Sleep -Seconds 2
      $p.Refresh()
      $rows = foreach ($t in $p.Threads) {
        try {
          if ($before.ContainsKey($t.Id)) {
            $why = if ($t.ThreadState -eq 'Wait') { "$($t.WaitReason)" } else { "$($t.ThreadState)" }
            [pscustomobject]@{ Id = $t.Id; Cpu = ($t.TotalProcessorTime.TotalMilliseconds - $before[$t.Id]) / 20; Why = $why; Pri = $t.CurrentPriority; Start = '{0:X}' -f [int64]$t.StartAddress }
          }
        } catch {}
      }
      $top = ($rows | Sort-Object Cpu -Descending | Select-Object -First 8 | ForEach-Object { '{0}:{1:N0}%:{2}:p{3}:{4}' -f $_.Id, $_.Cpu, $_.Why, $_.Pri, $_.Start }) -join ' '
      $mods = ($p.Modules | Where-Object { $_.ModuleName -match 'mpv|d3d|warp|kaeri' } | ForEach-Object { '{0}@{1:X}' -f $_.ModuleName, [int64]$_.BaseAddress }) -join ' '
      Reply "OK threads $(Now) n=$($p.Threads.Count) $top modules: $mods"
    }
    # The app's own logs from its Fixtures home (any --scene makes one under %TEMP%), newest first.
    'applog' {
      $dir = Get-ChildItem $env:TEMP -Directory -Recurse -Filter logs -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match 'kaeri' } | Sort-Object LastWriteTime -Descending | Select-Object -First 1
      if (-not $dir) { Reply 'FAIL applog no logs folder under %TEMP%'; break }
      $files = @(Get-ChildItem -LiteralPath $dir.FullName -File)
      foreach ($f in $files) {
        $src = [IO.File]::Open($f.FullName, 'Open', 'Read', 'ReadWrite')
        $dst = [IO.File]::Create((Join-Path $Out ($f.Name -replace '[^A-Za-z0-9._-]', '_')))
        $src.CopyTo($dst); $dst.Close(); $src.Close()
      }
      Reply "OK applog $(Now) $($dir.FullName) $(@($files | ForEach-Object { $_.Name -replace '[^A-Za-z0-9._-]', '_' }) -join ',')"
    }
    # The guest's load, for a hang: each process's CPU over 2 s (100% is one core), busiest first.
    'stat' {
      $before = @{}
      foreach ($p in Get-Process) { try { $before[$p.Id] = $p.TotalProcessorTime.TotalMilliseconds } catch {} }
      $t0 = Get-Date
      Start-Sleep -Seconds 2
      $ms = ((Get-Date) - $t0).TotalMilliseconds
      $used = foreach ($p in Get-Process) {
        try { if ($before.ContainsKey($p.Id)) { [pscustomobject]@{ Name = $p.ProcessName; Cpu = ($p.TotalProcessorTime.TotalMilliseconds - $before[$p.Id]) / $ms * 100 } } } catch {}
      }
      $used = @($used | Sort-Object Cpu -Descending)
      $all = ($used | Measure-Object Cpu -Sum).Sum
      $top = ($used | Select-Object -First 6 | ForEach-Object { '{0}={1:N0}%' -f $_.Name, $_.Cpu }) -join ' '
      Reply ('OK stat {0} cores={1} all={2:N0}% {3}' -f (Now), [Environment]::ProcessorCount, $all, $top)
    }
    # window max|restore: the app's window, as its caption button would (any build).
    'window' {
      $p = Kaeri-Procs | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
      if (-not $p) { Reply 'FAIL window no app window'; break }
      $show = @{ max = 3; restore = 9 }[$text]
      if (-not $show) { Reply 'FAIL window max or restore'; break }
      if (-not ('SdWin' -as [type])) { Add-Type 'using System; using System.Runtime.InteropServices; public static class SdWin { [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); }' }
      $null = [SdWin]::ShowWindow($p.MainWindowHandle, $show)
      $null = [SdWin]::SetForegroundWindow($p.MainWindowHandle)
      Reply "OK window $(Now) $text"
    }
    'quit' {
      # A scrub-hold left pressed would hold the next window's pointer: let go first.
      if (Test-Path $held) { Use-Pointer; [SdScrub]::Up(); Remove-Item -Force $held }
      $n = (Kaeri-Procs).Count; Kaeri-Procs | Stop-Process -Force; Reply "OK quit $(Now) stopped=$n"
    }
    # The session's first job: keeps the VM up until unhold (or 4 hours).
    'hold' {
      Remove-Item -Force $stop -ErrorAction SilentlyContinue
      $end = (Get-Date).AddHours(4)
      while (-not (Test-Path $stop) -and (Get-Date) -lt $end) { Start-Sleep -Seconds 2 }
      Kaeri-Procs | Stop-Process -Force
      Reply "OK hold $(Now) released"
    }
    'unhold' { Set-Content $stop 'stop'; Reply "OK unhold $(Now)" }
    default {
      $line = if ($text) { "$Verb $text" } else { $Verb }
      $a = Ask $line
      if (-not $a) { Reply "FAIL $Verb the app is not running (no driver pipe)" } else { Reply $a }
    }
  }
} catch {
  Reply "FAIL $Verb $($_.Exception.Message -replace '\s+', ' ')"
}
