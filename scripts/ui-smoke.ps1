<#
.SYNOPSIS
  Isolated end-to-end UI test for Francium using real mouse and keyboard input.

.DESCRIPTION
  Launches Francium.exe with a temporary LOCALAPPDATA, clicks toolbar controls
  with SetCursorPos + mouse_event, and checks the native WebView windows
  (bounds and Z-order), the saved JSON and ui.log. The WebView2 DevTools port
  is used only to locate elements and read state, never to click them.

  Build the test binary first (normal builds never open a DevTools port):
    cargo build --release --features smoke-test --target-dir target\smoke

  Do not touch the mouse or keyboard while it runs.
#>
param(
    [string]$Exe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'target\smoke\release\Francium.exe'),
    [string]$Shots = (Join-Path ([IO.Path]::GetTempPath()) 'francium-ui-shots'),
    [int]$Port = 9333
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Native {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint command);
  [DllImport("user32.dll")] public static extern int GetWindowRgnBox(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern int GetWindowRgn(IntPtr h, IntPtr region);
  [DllImport("gdi32.dll")] public static extern IntPtr CreateRectRgn(int l, int t, int r, int b);
  [DllImport("gdi32.dll")] public static extern bool PtInRegion(IntPtr region, int x, int y);
  [DllImport("gdi32.dll")] public static extern int GetRegionData(IntPtr region, int size, byte[] data);
  [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsChild(IntPtr parent, IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int height, bool repaint);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int command);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int index);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint message, IntPtr w, IntPtr l);
}
'@
[void][Native]::SetProcessDPIAware()

$results = New-Object System.Collections.Generic.List[string]
$script:failures = 0
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    $line = '{0}  {1}  {2}' -f ($(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $detail)
    if (-not $ok) { $script:failures++ }
    $results.Add($line)
    Write-Host $line
    # Written as it happens, so a run that is stopped still shows how far it got.
    if (Test-Path $Shots) { Add-Content (Join-Path $Shots 'progress.txt') $line }
}

# ---- DevTools protocol (locating and reading only) -------------------------
function Info([string]$text) {
    $results.Add("INFO  $text")
    if (Test-Path $Shots) { Add-Content (Join-Path $Shots 'progress.txt') "INFO  $text" }
}
function Invoke-Cdp([string]$url, [string]$expression) {
    $socket = New-Object System.Net.WebSockets.ClientWebSocket
    # A page that never answers must fail the check, not hang the run.
    $deadline = New-Object Threading.CancellationTokenSource 10000
    $token = $deadline.Token
    try {
        $socket.ConnectAsync([Uri]$url, $token).GetAwaiter().GetResult() | Out-Null
        $request = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $expression; returnByValue = $true } } | ConvertTo-Json -Depth 5 -Compress
        $bytes = [Text.Encoding]::UTF8.GetBytes($request)
        $socket.SendAsync((New-Object ArraySegment[byte] -ArgumentList @(, $bytes)), 'Text', $true, $token).GetAwaiter().GetResult() | Out-Null
        $buffer = New-Object byte[] 65536
        $stream = New-Object IO.MemoryStream
        do {
            $segment = New-Object ArraySegment[byte] -ArgumentList @(, $buffer)
            $received = $socket.ReceiveAsync($segment, $token).GetAwaiter().GetResult()
            $stream.Write($buffer, 0, $received.Count)
        } while (-not $received.EndOfMessage)
        $reply = [Text.Encoding]::UTF8.GetString($stream.ToArray()) | ConvertFrom-Json
        return $reply.result.result.value
    }
    finally { $socket.Dispose(); $deadline.Dispose() }
}
function Get-Targets { @((Invoke-WebRequest "http://127.0.0.1:$Port/json" -UseBasicParsing).Content | ConvertFrom-Json | ForEach-Object { $_ } | Where-Object { $_.type -eq 'page' }) }
function Js([string]$expression) { Invoke-Cdp $script:shellSocket $expression }
function Wait-Until([scriptblock]$condition, [int]$milliseconds = 6000) {
    $deadline = (Get-Date).AddMilliseconds($milliseconds)
    do {
        try { if (& $condition) { return $true } } catch { }
        Start-Sleep -Milliseconds 150
    } while ((Get-Date) -lt $deadline)
    return $false
}

# ---- Native window helpers -------------------------------------------------
function Get-Children {
    $children = @()
    $h = [Native]::GetWindow($script:window, 5)   # GW_CHILD: topmost first
    while ($h -ne [IntPtr]::Zero) {
        $rect = New-Object Native+RECT
        [void][Native]::GetWindowRect($h, [ref]$rect)
        $origin = New-Object Native+POINT
        [void][Native]::ClientToScreen($script:window, [ref]$origin)
        $children += [pscustomobject]@{
            Handle = $h; Visible = [Native]::IsWindowVisible($h)
            X = $rect.Left - $origin.X; Y = $rect.Top - $origin.Y
            W = $rect.Right - $rect.Left; H = $rect.Bottom - $rect.Top
        }
        $h = [Native]::GetWindow($h, 2)            # GW_HWNDNEXT
    }
    return $children
}
function Get-Shell { Get-Children | Where-Object { $_.Handle -eq $script:shell } }
function Get-Pages { @(Get-Children | Where-Object { $_.Handle -ne $script:shell -and $_.Visible }) }
function Client-Size {
    $rect = New-Object Native+RECT
    [void][Native]::GetClientRect($script:window, [ref]$rect)
    return @($rect.Right, $rect.Bottom)
}
function Screen-Point([double]$x, [double]$y) {
    $point = New-Object Native+POINT
    [void][Native]::ClientToScreen($script:shell, [ref]$point)
    $point.X += [int]($x * $script:scale)
    $point.Y += [int]($y * $script:scale)
    return $point
}
function Click-At([double]$x, [double]$y, [switch]$Right) {
    $point = Screen-Point $x $y
    [void][Native]::SetCursorPos($point.X, $point.Y)
    Start-Sleep -Milliseconds 120
    $down, $up = if ($Right) { 0x0008, 0x0010 } else { 0x0002, 0x0004 }
    [Native]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
    [Native]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 700
}
function Locate([string]$selector) {
    $query = "(()=>{const e=document.querySelector('$selector');if(!e||!e.checkVisibility())return '';const r=e.getBoundingClientRect();return (r.x+r.width/2)+','+(r.y+r.height/2)})()"
    [void](Wait-Until { (Js $query) -ne '' } 4000)
    $value = Js $query
    if (-not $value) { throw "Element not visible: $selector" }
    return $value.Split(',') | ForEach-Object { [double]::Parse($_, [Globalization.CultureInfo]::InvariantCulture) }
}
function Click([string]$selector, [switch]$Right) {
    $x, $y = Locate $selector
    Click-At $x $y -Right:$Right
}
function Press([byte[]]$keys) {
    foreach ($key in $keys) { [Native]::keybd_event($key, 0, 0, [UIntPtr]::Zero) }
    [array]::Reverse($keys)
    foreach ($key in $keys) { [Native]::keybd_event($key, 0, 2, [UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 700
}
function Shot([string]$name) {
    $width, $height = Client-Size
    $origin = New-Object Native+POINT
    [void][Native]::ClientToScreen($script:window, [ref]$origin)
    $bitmap = New-Object System.Drawing.Bitmap $width, $height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($origin.X, $origin.Y, 0, 0, $bitmap.Size)
    $bitmap.Save((Join-Path $Shots "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose(); $bitmap.Dispose()
}
# The shell's window region. $null means no region: the whole window.
function Shell-Region([scriptblock]$use) {
    $region = [Native]::CreateRectRgn(0, 0, 0, 0)
    try {
        if ([Native]::GetWindowRgn($script:shell, $region) -eq 0) { return $null }
        return & $use $region
    }
    finally { [void][Native]::DeleteObject($region) }
}
# The region as the rectangles Windows stores (horizontal bands of the union).
function Region-Rects {
    $rects = Shell-Region {
        param($region)
        $data = New-Object byte[] ([Native]::GetRegionData($region, 0, $null))
        [void][Native]::GetRegionData($region, $data.Length, $data)
        foreach ($i in 0..([BitConverter]::ToInt32($data, 8) - 1)) {
            $at = 32 + 16 * $i
            '({0},{1},{2},{3})' -f (0..3 | ForEach-Object { [BitConverter]::ToInt32($data, $at + 4 * $_) })
        }
    }
    if ($null -eq $rects) { 'full' } else { $rects -join ' ' }
}
# Whether the shell owns a client pixel (physical).
function Shell-Covers([int]$x, [int]$y) {
    $inside = Shell-Region { param($region) [Native]::PtInRegion($region, $x, $y) }
    return ($null -eq $inside) -or $inside
}
# Rail and top strip belong to the shell; everything below and right is the page's.
function Test-Union([int]$rail = 58) {
    $width, $height = Client-Size
    $edge = if ([Native]::IsZoomed($script:window)) { 0 } else { Px 6 }
    ($null -ne (Shell-Region { 1 })) -and
    (Shell-Covers $edge (Px 200)) -and (Shell-Covers ((Px $rail) - 1) (Px 200)) -and
    (-not (Shell-Covers (Px $rail) (Px 200))) -and
    (Shell-Covers (Px 400) $edge) -and (Shell-Covers (Px 400) ((Px 38) - 1)) -and
    (Shell-Covers ($width - $edge - 1) ((Px 38) - 1)) -and
    (-not (Shell-Covers (Px 400) (Px 38))) -and (-not (Shell-Covers ($width - (Px 70)) (Px 38))) -and
    (-not (Shell-Covers ([int]($width / 2)) ([int]($height / 2)))) -and
    ($edge -eq 0 -or -not (Shell-Covers ($edge - 1) (Px 200)))
}
# No page pixel may lie under the strip or be claimed by the shell.
function Test-Unobstructed {
    foreach ($page in Get-Pages) {
        if ($page.Y -lt (Px 38)) { return $false }
        foreach ($fx in 0.0, 0.25, 0.5, 0.75, 1.0) {
            foreach ($fy in 0.0, 0.05, 0.5, 1.0) {
                if (Shell-Covers ([int]($page.X + $fx * ($page.W - 1))) ([int]($page.Y + $fy * ($page.H - 1)))) { return $false }
            }
        }
    }
    return $true
}
function Disabled([string]$id) { Js "document.getElementById('$id').disabled" }
function Nav-State { "back=$(-not (Disabled 'rail-back')) forward=$(-not (Disabled 'rail-forward'))" }
function Check-Url([string]$name, [string]$part) {
    $ok = Wait-Until { (Page-Js "location.href.includes('$part') && document.readyState==='complete'") -eq $true } 15000
    Check $name $ok (Page-Js 'location.href')
    Start-Sleep -Milliseconds 800
}
# The mouse's back (1) or forward (2) button at a client position.
function Side-Click([double]$x, [double]$y, [int]$button) {
    $point = Screen-Point $x $y
    [void][Native]::SetCursorPos($point.X, $point.Y)
    Start-Sleep -Milliseconds 150
    [Native]::mouse_event(0x0080, 0, 0, $button, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [Native]::mouse_event(0x0100, 0, 0, $button, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 900
}

function Test-OverlayOpen([string]$name, [string]$selector) {
    $open = Wait-Until { (Region-Rects) -eq 'full' }
    $top = (Get-Children)[0].Handle -eq $script:shell
    Check "$name gives the shell the whole window" $open "region=$(Region-Rects)"
    Check "$name is above page WebViews" $top
    $x, $y = Locate $selector
    $hit = [Native]::WindowFromPoint((Screen-Point $x $y))
    Check "$name is visible and hit-testable on screen" ([Native]::IsChild($script:shell, $hit))
    Start-Sleep -Milliseconds 400
}
function Test-Closed([string]$name, [int]$rail = 58) {
    $closed = Wait-Until { Test-Union $rail }
    Check "$name restores the rail and window-button region" $closed "region=$(Region-Rects)"
}
function Region-Of($page) {
    $box = New-Object Native+RECT
    return [Native]::GetWindowRgnBox($page.Handle, [ref]$box)   # 0: no region, 3: complex
}
function Px([double]$value) { [int][Math]::Round($value * $script:scale) }
function Test-Framed([int]$left = 66, [int]$top = 46) {
    Wait-Until {
        $width, $height = Client-Size
        $p = (Get-Pages)[0]
        [Math]::Abs($p.X - (Px $left)) -le 1 -and [Math]::Abs($p.Y - (Px $top)) -le 1 -and
        [Math]::Abs($p.W - ($width - (Px ($left + 8)))) -le 1 -and [Math]::Abs($p.H - ($height - (Px ($top + 8)))) -le 1
    }
}
# Colour on screen at a client position, in logical pixels.
function Pixel([double]$x, [double]$y) {
    $point = New-Object Native+POINT
    [void][Native]::ClientToScreen($script:window, [ref]$point)
    $bitmap = New-Object System.Drawing.Bitmap 1, 1
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($point.X + (Px $x), $point.Y + (Px $y), 0, 0, $bitmap.Size)
    $color = $bitmap.GetPixel(0, 0)
    $graphics.Dispose(); $bitmap.Dispose()
    return $color
}
function Hex($color) { '#{0:x2}{1:x2}{2:x2}' -f $color.R, $color.G, $color.B }
function Window-Rect {
    $r = New-Object Native+RECT
    [void][Native]::GetWindowRect($script:window, [ref]$r)
    return $r
}
# Real press, movement and release, in physical screen pixels.
function Drag([int]$x, [int]$y, [int]$dx, [int]$dy) {
    [void][Native]::SetCursorPos($x, $y)
    Start-Sleep -Milliseconds 250
    [Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 150
    foreach ($step in 1..10) {
        [void][Native]::SetCursorPos($x + [int]($dx * $step / 10), $y + [int]($dy * $step / 10))
        [Native]::mouse_event(0x0001, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 40
    }
    Start-Sleep -Milliseconds 150
    [Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 900
}
function Read-Settings { Get-Content (Join-Path $data 'Francium\settings.json') -Raw | ConvertFrom-Json }
function Tab-Count { [int](State 'tabs.length') }
function Active-Title { State 'tabs.find(t=>t.id===window.francium.state().active)?.title' }
# Opens the floating address bar and enters an address with real keys.
function Open-Omnibox {
    if ((State 'panel') -ne 'command') { Click '#rail-search' }
    [void](Wait-Until { (Js 'document.activeElement.id') -eq 'command-input' })
}
function Start-Francium {
    $script:process = Start-Process -FilePath $Exe -PassThru
    $titled = Wait-Until { $process.Refresh(); $process.MainWindowHandle -ne [IntPtr]::Zero -and $process.MainWindowTitle -eq 'Francium' } 30000
    Check 'window title is Francium' $titled $process.MainWindowTitle
    $script:window = $process.MainWindowHandle
    [void][Native]::MoveWindow($window, 100, 60, 1200, 800, $true)
    [void][Native]::SetForegroundWindow($window)
    $found = Wait-Until {
        foreach ($target in Get-Targets) {
            if (Invoke-Cdp $target.webSocketDebuggerUrl "!!document.getElementById('rail') && !!window.francium?.state()") {
                $script:shellSocket = $target.webSocketDebuggerUrl; return $true
            }
        }
        return $false
    } 30000
    Check 'the rail started and received state' $found
    if (-not $found) { throw 'The shell WebView never became ready.' }
    $script:scale = [double](Js 'window.devicePixelRatio')
    Start-Sleep -Seconds 2
    $width, $height = Client-Size
    $script:shell = (Get-Children)[0].Handle
    $top = (Get-Children)[0]
    Check 'the shell fills the window and is on top' ($top.X -eq 0 -and $top.Y -eq 0 -and $top.W -eq $width -and $top.H -eq $height) "scale=$scale dpi=$([Native]::GetDpiForWindow($window))"
}
function Set-Theme([int]$light) {
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    if (-not (Test-Path $key)) { New-Item -Path $key -Force | Out-Null }
    Set-ItemProperty -Path $key -Name AppsUseLightTheme -Value $light -Type DWord
}

# ---- Web page helpers -------------------------------------------------------
# The visible page only; hidden tabs report visibilityState "hidden".
function Page-Target {
    Get-Targets | Where-Object { $_.webSocketDebuggerUrl -ne $script:shellSocket } | Where-Object {
        (Invoke-Cdp $_.webSocketDebuggerUrl 'document.visibilityState') -eq 'visible'
    } | Sort-Object { (State 'is_new_tab') -ne $true -and $_.url -eq 'about:blank' } | Select-Object -First 1
}
function Dump-Tmp([string]$where) {
    foreach ($t in @(Get-Targets | Where-Object { $_.webSocketDebuggerUrl -ne $script:shellSocket })) {
        $v = Invoke-Cdp $t.webSocketDebuggerUrl "[document.visibilityState,location.href,history.length,document.hasFocus(),document.activeElement?.nodeName+'#'+document.activeElement?.id,document.getElementById('typed')?.value].join(' ')"
        $short = "$v"; if ($short.Length -gt 130) { $short = $short.Substring(0, 130) }
        Add-Content (Join-Path $Shots 'progress.txt') "DUMP $where $($t.id.Substring(0,4)) $($t.type) $short"
    }
}
function Page-Js([string]$expression) {
    $target = Page-Target
    if ($target) { Invoke-Cdp $target.webSocketDebuggerUrl $expression }
}
function Go([string]$url, [string]$expect) {
    Open-Omnibox
    [void](Js "(()=>{const a=document.getElementById('command-input');a.value='$url';a.focus();return 1})()")
    Press @(0x0D)
    if ($expect) {
        [void](Wait-Until { (Page-Js "location.href.includes('$expect') && document.readyState==='complete'") -eq $true } 20000)
        Start-Sleep -Milliseconds 800
    }
}
function Click-Page([string]$selector) {
    $find = "(()=>{const e=document.querySelector('$selector');if(!e)return '';e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return (r.x+r.width/2)+','+(r.y+r.height/2)})()"
    [void](Wait-Until { (Page-Js $find) -ne '' } 8000)
    $value = Page-Js $find
    if (-not $value) { throw "Page element not found: $selector" }
    $x, $y = $value.Split(',') | ForEach-Object { [double]::Parse($_, [Globalization.CultureInfo]::InvariantCulture) }
    $view = (Get-Pages)[0]
    $point = New-Object Native+POINT
    [void][Native]::ClientToScreen($script:window, [ref]$point)
    [void][Native]::SetCursorPos($point.X + $view.X + [int]($x * $script:scale), $point.Y + $view.Y + [int]($y * $script:scale))
    Start-Sleep -Milliseconds 150
    [Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
    [Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 900
}
function State([string]$expression) { Js "window.francium.state().$expression" }
function Read-Data([string]$file) {
    $path = Join-Path $data "Francium\$file"
    if (Test-Path $path) { Get-Content $path -Raw | ConvertFrom-Json }
}
function Send-Tracker {
    [void](Page-Js "fetch('https://www.google-analytics.com/collect',{mode:'no-cors'}).catch(()=>1);1")
    Start-Sleep -Seconds 2
}
function Downloads-Json { @((Read-Data 'downloads.json').downloads) }
function Add-Link([string]$href, [string]$name) {
    [void](Page-Js "(()=>{document.getElementById('dl')?.remove();const a=document.createElement('a');a.id='dl';a.textContent='download link';a.href=$href;$(if ($name) { "a.download='$name';" })a.style.cssText='position:fixed;left:40px;top:40px;font-size:30px;z-index:2147483647;background:#fff';document.body.append(a);return 1})()")
}

# ---- Run --------------------------------------------------------------------
$data = Join-Path ([IO.Path]::GetTempPath()) ("francium-smoke-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $data, $Shots -Force | Out-Null
$previous = $env:LOCALAPPDATA, $env:FRANCIUM_SMOKE_PORT
$env:LOCALAPPDATA = $data
$env:FRANCIUM_SMOKE_PORT = "$Port"
$process = $null
try {
    Set-Theme 0
    Start-Francium

    # 1. Frameless window, rail, rounded page.
    $width, $height = Client-Size
    $outer = Window-Rect
    Check 'the window has no title bar or native border' ($outer.Right - $outer.Left -eq $width -and $outer.Bottom - $outer.Top -eq $height) "window=$($outer.Right - $outer.Left)x$($outer.Bottom - $outer.Top) client=${width}x$height"
    Check 'the region is the rail plus the top strip' (Test-Union)
    Check 'no page pixel is under the strip or the shell' (Test-Unobstructed)
    $strip = Pixel 400 20
    Check 'the top strip is opaque #08090b' ((Hex $strip) -eq '#08090b') (Hex $strip)
    Info "normal region $(Region-Rects) client=${width}x$height dpi=$([Native]::GetDpiForWindow($window))"
    Check 'the page is inset at x=66 y=46' (Test-Framed) "page=$((Get-Pages)[0].X),$((Get-Pages)[0].Y) $((Get-Pages)[0].W)x$((Get-Pages)[0].H)"
    Check 'the page window has a rounded region (SetWindowRgn)' ((Region-Of (Get-Pages)[0]) -eq 3)
    Check 'DWM accepted the rounded-corner preference' (@(Get-Content (Join-Path $data 'Francium\ui.log') | Where-Object { $_ -like 'chrome:dwm-corner=0x00000000*' }).Count -eq 1) (@(Get-Content (Join-Path $data 'Francium\ui.log') -TotalCount 1) -join '')
    $gap = Pixel 62 400
    Check 'the outer frame is #08090b in dark mode' ((Hex $gap) -eq '#08090b') (Hex $gap)
    Shot '01-start-dark'
    Go 'https://example.com' 'example.com'
    $corner = Pixel 66.5 46.5
    $inside = Pixel 90 68
    Check 'the page corner is really rounded on screen' ((Hex $corner) -eq '#08090b' -and (Hex $inside) -ne '#08090b') "corner=$(Hex $corner) inside=$(Hex $inside)"
    Shot '02-page-dark'

    # 2. Every rail button opens its card by real click.
    $panels = @(
        @('tabs flyout', '#rail-tabs', '#sidebar .new-tab', '03-tabs'),
        @('omnibox', '#rail-search', '#command-input', '04-omnibox'),
        @('library', '#rail-library', '#bookmarks-card', '05-library'),
        @('downloads card', '#rail-downloads', '#downloads-card', '06-downloads'),
        @('shield popover', '#rail-shield', '#shield-popover', '07-shield'),
        @('More menu', '#rail-more', '#more-menu', '08-more'),
        @('settings modal', '#rail-settings', '#settings-card', '09-settings'))
    foreach ($panel in $panels) {
        Click $panel[1]
        Test-OverlayOpen $panel[0] $panel[2]
        Shot $panel[3]
        Press @(0x1B)
        Test-Closed "Escape after $($panel[0])"
    }
    $width, $height = Client-Size
    $bare = Pixel (($width / $scale) - 40) 100
    Click '#rail-settings'
    $under = Pixel (($width / $scale) - 40) 100
    Check 'the page shows dimmed through the scrim' ($under.GetBrightness() -gt 0 -and $under.GetBrightness() -lt 0.8 * $bare.GetBrightness()) "$(Hex $bare) -> $(Hex $under)"
    Click-At (($width / $scale) - 30) (($height / $scale) - 30)
    Test-Closed 'scrim click'
    Click '#rail-downloads'
    Click '#rail-downloads'
    Test-Closed 'clicking the active rail icon again'
    Click '#rail-more'
    Click '#more-menu [data-cmd="settings"]'
    Test-OverlayOpen 'Settings from the More menu' '#settings-card'
    Press @(0x1B)

    # Window buttons at the top right; the page keeps every other click.
    $width, $height = Client-Size
    $placed = Js "(()=>{const r=i=>document.getElementById(i).getBoundingClientRect();const c=r('win-close'),m=r('win-max'),n=r('win-min');return [n.width,n.height,n.top,innerWidth-c.right,m.left-n.right,c.left-m.right,document.querySelectorAll('#rail .win').length].join()})()"
    Check 'three 42x30 buttons sit at top 6, right 8, outside the rail' ($placed -eq '42,30,6,8,0,0,0') $placed
    foreach ($id in 'win-min', 'win-max', 'win-close') {
        $x, $y = Locate "#$id"
        Check "$id is hit-testable at the top right" ($x -gt ($width / $scale) - 140 -and $y -lt 38 -and [Native]::IsChild($script:shell, [Native]::WindowFromPoint((Screen-Point $x $y))))
    }
    [void](Page-Js "(()=>{window.__hits=[];addEventListener('mousedown',e=>__hits.push(Math.round(e.clientX)+','+Math.round(e.clientY)),true);return 1})()")
    Click-At (($width / $scale) / 2) (($height / $scale) / 2)
    Click-At (($width / $scale) - 70) 70
    Click-At 90 60
    Check 'clicks in the middle, under the buttons and left of them reach the page' ([int](Page-Js '__hits.length') -eq 3) (Page-Js '__hits.join(" ")')
    $before = Window-Rect
    $x, $y = Locate '#win-min'
    $from = Screen-Point $x $y
    Drag $from.X $from.Y -150 90
    $after = Window-Rect
    Check 'dragging from a window button does not move the window' ($before.Left -eq $after.Left -and $before.Top -eq $after.Top -and -not [Native]::IsIconic($window))

    # History buttons, keys and mouse side buttons.
    $width, $height = Client-Size
    $mx = ($width / $scale) / 2; $my = ($height / $scale) / 2
    Go 'https://example.com' 'example.com'
    Go 'https://example.org' 'example.org'
    Check 'back is enabled and forward disabled after navigating' (Wait-Until { (Nav-State) -eq 'back=True forward=False' }) (Nav-State)
    Click '#rail-back'
    Check-Url 'the rail back button goes back' 'example.com'
    Check 'forward is enabled after going back' (Wait-Until { -not (Disabled 'rail-forward') }) (Nav-State)
    Click '#rail-forward'
    Check-Url 'the rail forward button goes forward' 'example.org'
    foreach ($reload in @(@('the rail reload button', { Click '#rail-reload' }), @('F5', { Press @(0x74) }), @('Ctrl+R', { Press @(0x11, 0x52) }))) {
        [void](Page-Js 'window.__mark=1')
        & $reload[1]
        Check "$($reload[0]) reloads" (Wait-Until { (Page-Js "typeof window.__mark==='undefined' && document.readyState==='complete'") -eq $true } 15000)
        Start-Sleep -Milliseconds 800
    }
    Click '#rail-home'
    Check 'the rail home button opens the new tab page' (Wait-Until { (State 'is_new_tab') -eq $true } 10000)
    Start-Sleep -Seconds 1
    Click '#rail-back'
    Check-Url 'back returns from the new tab page' 'example.org'
    Click-At $mx $my
    Press @(0x12, 0x25)
    Check-Url 'Alt+Left goes back' 'example.com'
    Press @(0x12, 0x27)
    Check-Url 'Alt+Right goes forward' 'example.org'
    Click-At $mx $my
    Press @(0x08)
    Check-Url 'Backspace on a page goes back' 'example.com'
    [void](Page-Js "(()=>{const i=document.createElement('input');i.id='typed';i.value='ab';document.body.prepend(i);i.focus();i.setSelectionRange(2,2);return 1})()")
    Dump-Tmp 'inserted'
    [void](Page-Js "(()=>{window.__hit=[];addEventListener('mousedown',e=>__hit.push([e.clientX,e.clientY,e.target.nodeName].join(' ')),true);return 1})()")
    Click-Page '#typed'
    Info "click: $(Page-Js "const r=document.getElementById('typed').getBoundingClientRect();JSON.stringify([r.x,r.y,r.width,r.height,innerWidth,innerHeight,__hit])") view=$((Get-Pages)[0] | ConvertTo-Json -Compress)"
    # The click gives the page the keyboard; focus() makes sure the field has it.
    [void](Page-Js "(()=>{const i=document.getElementById('typed');i.focus();i.setSelectionRange(2,2);return 1})()")
    Dump-Tmp 'clicked'
    Press @(0x08)
    Dump-Tmp 'typed'
    Check 'Backspace while typing only deletes' ((Page-Js "document.getElementById('typed')?.value") -eq 'a' -and (Page-Js 'location.hostname') -eq 'example.com') (Page-Js "document.getElementById('typed')?.value")
    Click '#rail-forward'
    Check-Url 'forward again' 'example.org'
    $spots = @(@('the page', $mx, $my), @('the rail', 29, 560), @('the frame gap', 62, 400), @('the top strip', 400, 20))
    foreach ($spot in $spots) {
        Side-Click $spot[1] $spot[2] 1
        Check-Url "mouse back button over $($spot[0])" 'example.com'
        Side-Click $spot[1] $spot[2] 2
        Check-Url "mouse forward button over $($spot[0])" 'example.org'
    }
    $before = Window-Rect
    $from = Screen-Point 400 20
    Drag $from.X $from.Y 100 60
    $after = Window-Rect
    Check 'dragging the empty top strip moves the window' ([Math]::Abs($after.Left - $before.Left - 100) -le 20 -and [Math]::Abs($after.Top - $before.Top - 60) -le 20) "moved $($after.Left - $before.Left),$($after.Top - $before.Top)"
    Start-Sleep -Seconds 1
    $point = Screen-Point 400 20
    [void][Native]::SetCursorPos($point.X, $point.Y)
    foreach ($i in 1..2) {
        [Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero); [Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
    }
    Check 'double-clicking the top strip maximizes' (Wait-Until { [Native]::IsZoomed($window) })
    Start-Sleep -Seconds 1
    Click '#win-max'
    [void](Wait-Until { -not [Native]::IsZoomed($window) })
    [void][Native]::MoveWindow($window, 100, 60, 1200, 800, $true)
    Start-Sleep -Seconds 1

    # 3. Floating omnibox.
    Click-Page 'body'
    Press @(0x11, 0x4C)
    Check 'Ctrl+L opens the omnibox with the address selected' (Wait-Until { (Js "(e=>e.id==='command-input'&&e.value.includes('example.com')&&e.selectionEnd-e.selectionStart===e.value.length)(document.activeElement)") -eq $true })
    $box = Js "(()=>{const r=document.querySelector('.command-box').getBoundingClientRect();return [r.width,r.height,r.left+r.width/2,innerWidth/2].join()})()"
    $bw, $bh, $mid, $half = $box.Split(',') | ForEach-Object { [double]::Parse($_, [Globalization.CultureInfo]::InvariantCulture) }
    Check 'the omnibox is a centred 44px pill' ($bh -eq 44 -and $bw -ge 560 -and $bw -le 680 -and [Math]::Abs($mid - $half) -le 1) $box
    Shot '10-omnibox-url'
    Press @(0x1B)
    Info "before Alt+D panel='$(State 'panel')' focus='$(Js 'document.activeElement.id')'"
    Press @(0x12, 0x44)
    Info "after Alt+D panel='$(State 'panel')' focus='$(Js 'document.activeElement.id')'"
    Check 'Alt+D opens the omnibox' (Wait-Until { (State 'panel') -eq 'command' })
    Press @(0x2E)
    Press @(0x10, 0x31)
    foreach ($key in 0x47, 0x48, 0x20, 0x52, 0x55, 0x53, 0x54) { Press @($key) }
    Info "typed '$(Js "document.getElementById('command-input').value")' panel='$(State 'panel')'"
    Press @(0x0D)
    Check '!gh rust searches GitHub' (Wait-Until { (State 'url') -like '*github.com/search*q=rust*' } 20000) (State 'url')
    Test-Closed 'Enter closes the omnibox'
    Start-Sleep -Seconds 2
    Open-Omnibox
    Click '#nav-back'
    Check 'the omnibox back button works' (Wait-Until { (State 'url') -like '*example.com*' } 15000) (State 'url')

    # 4. Find bar, reader mode, focus mode, split view.
    Click-Page 'body'
    Press @(0x11, 0x46)
    Check 'find moves the page below the find bar' (Test-Framed 66 98) "page.y=$((Get-Pages)[0].Y)"
    Shot '11-find'
    $width, $height = Client-Size
    $x, $y = Locate '#find-input'
    Check 'the find bar is part of the region' ([Native]::IsChild($script:shell, [Native]::WindowFromPoint((Screen-Point $x $y))) -and -not (Shell-Covers ([int]($width / 2)) ([int]($height / 2)))) "region=$(Region-Rects)"
    Click '#find-close'
    Check 'closing find restores the page' (Test-Framed)
    Test-Closed 'closing find'
    Click '#rail-reader'
    Check 'the rail reader button turns reader mode on' (Wait-Until { (State 'reader_mode') -eq $true })
    Shot '12-reader'
    Click '#rail-reader'
    Check 'and off again' (Wait-Until { (State 'reader_mode') -eq $false })
    Press @(0x7A)
    Check 'F11 focus mode leaves only home and More' (Wait-Until { [int](Js "[...document.querySelectorAll('.rail-btn')].filter(b=>b.checkVisibility()).length") -eq 2 })
    Shot '13-focus'
    Press @(0x7A)
    Check 'F11 again restores the rail' (Wait-Until { [int](Js "[...document.querySelectorAll('.rail-btn')].filter(b=>b.checkVisibility()).length") -eq 13 })
    Click '#rail-more'
    Click '#more-menu [data-cmd="split-toggle"]'
    Check 'split view shows two rounded pages' (Wait-Until { @(Get-Pages).Count -eq 2 -and @(Get-Pages | Where-Object { (Region-Of $_) -eq 3 }).Count -eq 2 }) "pages=$(@(Get-Pages).Count)"
    Test-Closed 'More > Split view'
    Shot '14-split'
    Click '#rail-more'
    Click '#more-menu [data-cmd="split-toggle"]'
    Check 'split view closes' (Wait-Until { @(Get-Pages).Count -eq 1 })

    # 5. Tabs, workspaces, groups.
    $count = Tab-Count
    Click '#rail-tabs'
    Click '#sidebar .new-tab'
    Check 'a new tab has no history' (Wait-Until { (Nav-State) -eq 'back=False forward=False' }) (Nav-State)
    Check 'New Tab adds a tab and opens an empty omnibox' (Wait-Until { (Tab-Count) -eq $count + 1 -and (State 'panel') -eq 'command' -and (Js "document.getElementById('command-input').value") -eq '' })
    Shot '15-new-tab'
    Press @(0x1B)
    Press @(0x11, 0x54)
    Check 'Ctrl+T does the same' (Wait-Until { (Tab-Count) -eq $count + 2 -and (State 'panel') -eq 'command' })
    Press @(0x1B)
    Press @(0x11, 0x57)
    Check 'Ctrl+W closes a tab' (Wait-Until { (Tab-Count) -eq $count + 1 })
    Click '#rail-tabs'
    Click '.side-tab.active .side-tab-close'
    Check 'the close button in the flyout closes a tab' (Wait-Until { (Tab-Count) -eq $count })
    Click '.side-tab-open'
    Check 'choosing a tab closes the flyout' (Wait-Until { (State 'panel') -eq '' })
    Click '#rail-tabs'
    Click '.side-tab.active .side-tab-open' -Right
    Test-OverlayOpen 'tab context menu' '#context-menu'
    Shot '16-context'
    Press @(0x1B)
    Press @(0x11, 0x4B)
    Check 'Ctrl+K focuses tab search' (Wait-Until { (Js 'document.activeElement.id') -eq 'tab-search' })
    Press @(0x1B)
    Press @(0x11, 0x10, 0x41)
    Check 'Ctrl+Shift+A opens the tabs flyout' (Wait-Until { (State 'panel') -eq 'sidebar' })
    Click '#workspace-add'
    Click '#sidebar .side-create button'
    Check 'a workspace can be added' (Wait-Until { [int](State 'workspaces.length') -eq 2 })
    if ((State 'panel') -ne 'sidebar') { Click '#rail-tabs' }
    Shot '17-workspaces'
    Click '.space:not(.current)'
    Check 'a workspace pill switches workspace' (Wait-Until { (State 'active_workspace') -eq 'Default' })
    if ((State 'panel') -ne 'sidebar') { Click '#rail-tabs' }
    Press @(0x1B)

    # 6. Pinned vertical tabs.
    Click '#rail-settings'
    Click '#setting-vertical_tabs'
    Check 'the setting is saved' (Wait-Until { (Read-Settings).vertical_tabs -eq $true })
    Press @(0x1B)
    Test-Closed 'pinned vertical tabs' 318
    Check 'pinned tabs leave the page unobstructed' (Test-Unobstructed)
    Check 'pinned tabs shift the page to x=326' (Test-Framed 326) "page.x=$((Get-Pages)[0].X)"
    Shot '18-pinned'
    Click '#rail-more'
    Click '#more-menu [data-cmd="vertical-tabs-toggle"]'
    Check 'More unpins them' (Wait-Until { (Read-Settings).vertical_tabs -eq $false })
    Test-Closed 'unpinning'
    Check 'the page returns to x=66' (Test-Framed)

    # 7. All eight resize edges and corners, with real drags.
    [void][Native]::MoveWindow($window, 300, 150, 900, 600, $true)
    Start-Sleep -Seconds 1
    $edges = @(
        @('left', 0, 0.5, -40, 0), @('right', 1, 0.5, 40, 0), @('top', 0.5, 0, 0, -30), @('bottom', 0.5, 1, 0, 30),
        @('top-left', 0, 0, -40, -30), @('top-right', 1, 0, 40, -30), @('bottom-left', 0, 1, -40, 30), @('bottom-right', 1, 1, 40, 30))
    foreach ($edge in $edges) {
        $name, $fx, $fy, $dx, $dy = $edge
        [void][Native]::MoveWindow($window, 300, 150, 900, 600, $true)
        Start-Sleep -Milliseconds 600
        $r = Window-Rect
        $x = if ($fx -eq 0) { $r.Left + 2 } elseif ($fx -eq 1) { $r.Right - 3 } else { [int](($r.Left + $r.Right) / 2) }
        $y = if ($fy -eq 0) { $r.Top + 2 } elseif ($fy -eq 1) { $r.Bottom - 3 } else { [int](($r.Top + $r.Bottom) / 2) }
        Drag $x $y $dx $dy
        $n = Window-Rect
        $dw = ($n.Right - $n.Left) - 900
        $dh = ($n.Bottom - $n.Top) - 600
        $ok = [Math]::Abs($dw - [Math]::Abs($dx)) -le 3 -and [Math]::Abs($dh - [Math]::Abs($dy)) -le 3
        Check "resize from the $name" ($ok -and (Test-Framed) -and (Region-Of (Get-Pages)[0]) -eq 3 -and (Test-Unobstructed) -and (Get-Shell).H -eq (Client-Size)[1] -and (Get-Shell).W -eq (Client-Size)[0] -and (Test-Union)) "grew by $dw x $dh region=$(Region-Rects)"
    }
    Shot '19-resized'
    # The smallest window must still reach every rail button.
    [void][Native]::MoveWindow($window, 100, 60, 640, 420, $true)
    Start-Sleep -Seconds 1
    $rail = Js "(()=>{const r=document.getElementById('rail'),b=[...r.querySelectorAll('.rail-btn')];r.scrollTop=r.scrollHeight;const last=b.at(-1).getBoundingClientRect().bottom;r.scrollTop=0;return [b.length,b[0].getBoundingClientRect().top>=0,last<=innerHeight-6,r.scrollHeight,r.clientHeight].join()})()"
    Check 'every rail button is reachable at 640x420' ($rail -like '13,true,true,*') $rail
    Shot '23-minimum'

    # 8. Moving, maximizing, minimizing.
    [void][Native]::MoveWindow($window, 100, 60, 1200, 800, $true)
    Start-Sleep -Seconds 1
    $x, $y = Locate '.rail-spacer'
    $from = Screen-Point $x $y
    Drag $from.X $from.Y 120 70
    $moved = Window-Rect
    Check 'dragging the empty rail moves the window' ([Math]::Abs($moved.Left - 220) -le 20 -and [Math]::Abs($moved.Top - 130) -le 20) "now at $($moved.Left),$($moved.Top)"
    Start-Sleep -Seconds 1
    $x, $y = Locate '.rail-spacer'
    Click-At $x $y
    $x, $y = Locate '.rail-spacer'
    $point = Screen-Point $x $y
    [void][Native]::SetCursorPos($point.X, $point.Y)
    foreach ($i in 1..2) {
        [Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero); [Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
    }
    Check 'double-clicking the rail maximizes' (Wait-Until { [Native]::IsZoomed($window) })
    Start-Sleep -Seconds 1
    Add-Type -AssemblyName System.Windows.Forms
    $work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $width, $height = Client-Size
    Check 'maximized fills exactly the work area' ($width -eq $work.Width -and $height -eq $work.Height) "client=${width}x$height work=$($work.Width)x$($work.Height)"
    Check 'the maximized page is framed' (Test-Framed)
    Check 'the maximized page is unobstructed' (Test-Unobstructed)
    Check 'the maximized region moves the button box and drops the inset' (Test-Union)
    Info "maximized region $(Region-Rects) client=${width}x$height"
    Check 'the maximize button shows the restore icon' (Wait-Until { (Js "document.querySelector('#win-max use').getAttribute('href')+document.getElementById('win-max').getAttribute('aria-label')") -eq '#i-win-restoreRestore' })
    Shot '20-maximized'
    Click '#win-max'
    Check 'the restore button restores' (Wait-Until { -not [Native]::IsZoomed($window) })
    Click '#win-max'
    Check 'the maximize button maximizes' (Wait-Until { [Native]::IsZoomed($window) })
    Click '#win-max'
    [void](Wait-Until { -not [Native]::IsZoomed($window) })
    Click '#win-min'
    Check 'the minimize button minimizes' (Wait-Until { [Native]::IsIconic($window) })
    [void][Native]::ShowWindow($window, 9)
    [void][Native]::SetForegroundWindow($window)
    Start-Sleep -Seconds 1
    Check 'restoring brings the page back' (Test-Framed)
    [void][Native]::MoveWindow($window, 100, 60, 1200, 800, $true)
    Start-Sleep -Seconds 1
    $x, $y = Locate '#win-close'
    [void][Native]::SetCursorPos((Screen-Point $x $y).X, (Screen-Point $x $y).Y)
    Start-Sleep -Seconds 1
    Shot '21-close-hover'
    Check 'close hover is #e81123' ((Js "getComputedStyle(document.getElementById('win-close')).backgroundColor") -eq 'rgb(232, 17, 35)')

    # 9. Web pages cannot drive privileged commands.
    $page = Get-Targets | Where-Object { $_.webSocketDebuggerUrl -ne $shellSocket } | Select-Object -First 1
    foreach ($message in "{cmd:'set-setting',key:'block_ads_trackers',value:false}", "{cmd:'set-site-exception',origin:'https://evil.example',enabled:true}", "{cmd:'window_close'}") {
        [void](Invoke-Cdp $page.webSocketDebuggerUrl "window.ipc.postMessage(JSON.stringify($message))")
    }
    Start-Sleep -Seconds 1
    Check 'page IPC cannot change settings' ((Read-Settings).block_ads_trackers -eq $true)
    Check 'page IPC cannot add a shield exception' (-not (Test-Path (Join-Path $data 'Francium\exceptions.json')))
    Check 'page IPC cannot close the window' (-not $process.HasExited)

    # 10. Per-site shield exceptions (real clicks on the switch and reload).
    Go 'https://example.com' 'example.com'
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Check 'shield counts a tracker request on example.com' ([int](State 'privacy.trackers') -eq $before + 1) "$before -> $(State 'privacy.trackers')"
    Click '#rail-shield'
    Test-OverlayOpen 'shield popover on a site' '#shield-exception'
    Click '#shield-exception'
    $saved = Wait-Until { @((Read-Data 'exceptions.json').ads) -contains 'https://example.com' }
    $file = Read-Data 'exceptions.json'
    Check 'switch writes the origin to ads, trackers and cookies' ($saved -and @($file.trackers) -contains 'https://example.com' -and @($file.cookies) -contains 'https://example.com') ($file | ConvertTo-Json -Compress)
    Check 'popover says paused on this site' (Wait-Until { (Js "document.getElementById('shield-status').textContent") -eq 'Paused on this site' })
    Check 'shield button shows the paused dot' (Js "document.getElementById('rail-shield').classList.contains('site-paused')")
    Shot '20-shield-exception'
    Press @(0x1B)
    Press @(0x74)
    Start-Sleep -Seconds 3
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Send-Tracker
    Check 'after reload the count stops increasing on that origin' ([int](State 'privacy.trackers') -eq $before) "$before -> $(State 'privacy.trackers')"
    Go 'https://example.org' 'example.org'
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Check 'another origin is still blocked and counted' ([int](State 'privacy.trackers') -eq $before + 1) "$before -> $(State 'privacy.trackers')"
    Check 'a page with the same title as the last one does not stay Loading' (Wait-Until { (Active-Title) -eq 'Example Domain' })
    Check 'shield is not paused on the other origin' (-not (Js "document.getElementById('rail-shield').classList.contains('site-paused')"))
    Click '#rail-settings'
    Check 'settings lists the exception' ((Js "document.querySelector('.exception .row-title')?.textContent") -eq 'https://example.com')
    Click '.exception button'
    Check 'Remove deletes the exception' (Wait-Until { @((Read-Data 'exceptions.json').ads).Count -eq 0 })
    Shot '21-settings-exceptions'
    Press @(0x1B)
    Go 'https://example.com' 'example.com'
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Check 'blocking resumes after Remove' ([int](State 'privacy.trackers') -eq $before + 1)

    # 11. F12 Eruda and More > Developer tools.
    Click-Page 'body'
    Press @(0x7B)
    Dump-Tmp 'f12'
    Check 'F12 from the page opens Eruda' (Wait-Until { (Page-Js "typeof window.eruda==='object' && !!document.getElementById('eruda')") -eq $true })
    Shot '22-eruda'
    Press @(0x7B)
    Start-Sleep -Seconds 1
    Click '#rail-more'
    Click '#more-menu [data-cmd="devtools"]'
    Check 'More > Developer tools opens Eruda' (Wait-Until { (Page-Js "!!document.getElementById('eruda')") -eq $true })
    Click '#rail-more'
    Click '#more-menu [data-cmd="devtools"]'
    Check 'More > Developer tools closes Eruda' (Wait-Until { (Page-Js "!document.getElementById('eruda')") -eq $true })

    # 12. Downloads.
    $folder = Join-Path $env:USERPROFILE 'Downloads'
    $zip = "'https://github.com/Garvittt-API/Francium-browser/archive/refs/heads/main.zip'"
    Add-Link $zip
    Click-Page '#dl'
    Check 'clicking a .zip link downloads it' (Wait-Until { @(Downloads-Json | Where-Object { $_.status -eq 'done' }).Count -eq 1 } 30000) ((Downloads-Json) | ConvertTo-Json -Compress)
    $first = (Downloads-Json)[0]
    Check 'the file is in the Downloads folder' (($first.path -like "$folder\*.zip") -and (Test-Path $first.path)) $first.path
    Click-Page '#dl'
    Check 'a second copy is numbered (1)' (Wait-Until { @(Downloads-Json | Where-Object { $_.status -eq 'done' -and $_.filename -like '* (1).zip' }).Count -eq 1 } 30000) (((Downloads-Json).filename) -join ', ')

    Add-Link 'URL.createObjectURL(new Blob([`echo hi`]))' 'sample.bat'
    $bat = Join-Path $folder 'sample.bat'
    Click-Page '#dl'
    Check 'a .bat download asks first' (Wait-Until { (State 'prompt.type') -eq 'download' })
    Check 'Discard has keyboard focus' (Wait-Until { (Js "document.activeElement.dataset.choice") -eq 'discard' })
    Shot '23-download-warning'
    Press @(0x1B)
    Check 'Escape discards' (Wait-Until { @(Downloads-Json | Where-Object { $_.status -eq 'discarded' }).Count -eq 1 })
    Start-Sleep -Seconds 2
    Check 'the discarded file does not exist' (-not (Test-Path $bat))
    Click-Page '#dl'
    Check 'the warning appears again' (Wait-Until { (State 'prompt.type') -eq 'download' })
    Click '[data-choice="keep"]'
    Check 'Keep saves the file' (Wait-Until { (Test-Path $bat) -and @(Downloads-Json | Where-Object { $_.filename -eq 'sample.bat' -and $_.status -eq 'done' }).Count -eq 1 } 15000) (((Downloads-Json) | ForEach-Object { "$($_.filename)=$($_.status)" }) -join ', ')

    $results.Add("INFO  after Keep: $((Get-ChildItem $folder | ForEach-Object { "$($_.Name) $($_.Length)" }) -join ', ')")
    Add-Link "'https://registry.npmjs.org/typescript/-/typescript-5.6.3.tgz'"
    Click-Page '#dl'
    Check 'a download with a known size records it' (Wait-Until { @(Downloads-Json | Where-Object { $_.filename -like 'typescript*' -and $_.status -eq 'done' -and $_.total -gt 0 }).Count -eq 1 } 60000)

    Add-Link "'https://proof.ovh.net/files/10Gb.dat'"
    Click-Page '#dl'
    [void](Wait-Until { [long](State "downloads.find(d=>d.filename.startsWith('10Gb'))?.received") -gt 0 } 120000)
    Click '#rail-downloads'
    Start-Sleep -Seconds 2
    $one = [long](State "downloads.find(d=>d.filename.startsWith('10Gb'))?.received")
    Start-Sleep -Seconds 2
    $two = [long](State "downloads.find(d=>d.filename.startsWith('10Gb'))?.received")
    $percent = Js "document.querySelector('.download[data-status=downloading] .row-sub')?.textContent"
    Check 'the panel reports progress' ($two -gt $one -and $percent -match '%') "$one -> $two bytes; $percent"
    Shot '24-download-progress'
    Click '[data-action="cancel"]'
    Check 'Cancel stops the download' (Wait-Until { @(Downloads-Json | Where-Object { $_.status -eq 'cancelled' }).Count -eq 1 } 10000) (((Downloads-Json) | ForEach-Object { "$($_.filename)=$($_.status)" }) -join ', ')
    Check 'the cancelled file is not left in Downloads' (Wait-Until { -not (Get-ChildItem $folder -Filter '10Gb*') } 8000)
    $count = @(Downloads-Json).Count
    Click '#downloads-card [data-action="remove"]'
    Check 'Remove drops one entry' (Wait-Until { @(Downloads-Json).Count -eq $count - 1 })
    Shot '25-downloads'
    Click '#downloads-card button[aria-label="Show in folder"]'
    $shellApp = New-Object -ComObject Shell.Application
    $opened = Wait-Until { @($shellApp.Windows() | Where-Object { $_.LocationURL -like '*Downloads*' }).Count -gt 0 } 10000
    Check 'Show in folder opens Explorer at Downloads' $opened
    $shellApp.Windows() | Where-Object { $_.LocationURL -like '*Downloads*' } | ForEach-Object { $_.Quit() }
    Start-Sleep -Seconds 1
    [void][Native]::SetForegroundWindow($window)
    Press @(0x1B)

    # 13. PDF.
    $count = @(Downloads-Json).Count
    Go 'https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf'
    Start-Sleep -Seconds 7
    Shot '26-pdf'
    Check 'the PDF opens in the built-in viewer, not as a download' (@(Downloads-Json).Count -eq $count -and (State 'url') -like '*dummy.pdf') "tab='$(Active-Title)'"

    # 14. Error page.
    Go 'https://example.com' 'example.com'
    Go 'https://nonexistent.invalid/'
    Check 'an unknown host shows the Francium error page' (Wait-Until { (Page-Js "document.getElementById('error-url')?.textContent") -eq 'https://nonexistent.invalid/' } 15000)
    Start-Sleep -Seconds 1
    Shot '27-error-page'
    Click-Page '#retry-btn'
    Check 'Retry reloads and shows the error again' (Wait-Until { (Page-Js "!!document.getElementById('retry-btn')") -eq $true } 15000)
    Press @(0x12, 0x25)
    Check 'Back leaves the error page' (Wait-Until { (Page-Js 'location.href') -like '*example.com*' } 15000) (Page-Js 'location.href')

    # 15. Permissions.
    $button = '#notifications'
    Go 'https://permission.site' 'permission.site'
    Click-Page $button
    Check 'notification request shows the Francium card' (Wait-Until { (State 'prompt.type') -eq 'permission' })
    Shot '28-permission-card'
    Press @(0x1B)
    Check 'Escape denies' (Wait-Until { (Page-Js 'Notification.permission') -ne 'granted' -and (State 'prompt') -eq $null })
    Check 'Escape remembers nothing' (-not (Read-Data 'permissions.json'))
    Press @(0x74); Start-Sleep -Seconds 3
    Click-Page $button
    [void](Wait-Until { (State 'prompt.type') -eq 'permission' })
    Click '[data-choice="once"]'
    Check 'Allow once grants' (Wait-Until { (Page-Js 'Notification.permission') -eq 'granted' }) (Page-Js 'Notification.permission')
    Check 'Allow once remembers nothing' (-not (Read-Data 'permissions.json'))
    Press @(0x74); Start-Sleep -Seconds 3
    Click-Page $button
    Check 'Allow once asks again after reload' (Wait-Until { (State 'prompt.type') -eq 'permission' })
    Click '[data-choice="site"]'
    Check 'Allow on this site is saved' (Wait-Until { (Read-Data 'permissions.json').notifications.'https://permission.site' -eq 'allow' })
    Press @(0x74); Start-Sleep -Seconds 3
    Click-Page $button
    Start-Sleep -Seconds 2
    Check 'a saved site is granted without asking' ((State 'prompt') -eq $null -and (Page-Js 'Notification.permission') -eq 'granted') (Page-Js 'Notification.permission')
    Shot '29-notification-granted'

    $row = "document.querySelector('.permission .row-title')"
    Click '#rail-settings'
    Check 'settings lists the saved permission' (Wait-Until { (Js "$row`?.textContent") -eq 'https://permission.site' })
    [void](Js "document.querySelector('.permission button').scrollIntoView({block:'center'})")
    Start-Sleep -Milliseconds 500
    Shot '29b-settings-permissions'
    Click '.permission button'
    Check 'Remove deletes the saved permission' (Wait-Until { -not (Read-Data 'permissions.json').notifications.'https://permission.site' })
    Check 'the list shows its empty state' (Wait-Until { (Js "document.body.textContent.includes('No saved site permissions.')") -and -not (Js "!!$row") })
    Press @(0x1B)
    Press @(0x74); Start-Sleep -Seconds 3
    Click-Page $button
    Check 'a removed site is asked again' (Wait-Until { (State 'prompt.type') -eq 'permission' })
    Press @(0x1B)

    foreach ($name in 'camera', 'microphone', 'location', 'read-text') {
        Press @(0x74); Start-Sleep -Seconds 3
        Click-Page "#$name"
        Start-Sleep -Seconds 3
        Shot "30-native-$name"
        $results.Add("INFO  $name class='$(Page-Js "document.getElementById('$name').className")' card=$(State 'prompt.type')")
        Press @(0x1B)
        Start-Sleep -Seconds 1
    }

    # 16. Light theme, close button, session restore and clean shutdown.
    Go 'https://example.com' 'example.com'
    $before = Tab-Count
    Click '#win-close'
    Check 'the close button exits' ($process.WaitForExit(10000))
    Check 'session.json saved' (Test-Path (Join-Path $data 'Francium\session.json'))

    Set-Theme 1
    Start-Francium
    Check 'the session is restored' ((Tab-Count) -eq $before) "$(Tab-Count) of $before"
    Start-Sleep -Seconds 3
    $gap = Pixel 62 400
    Check 'the outer frame is #f3f4f6 in light mode' ((Hex $gap) -eq '#f3f4f6') (Hex $gap)
    $strip = Pixel 400 20
    Check 'the light top strip is #f3f4f6' ((Hex $strip) -eq '#f3f4f6') (Hex $strip)
    Shot '31-light'
    Click '#rail-tabs'
    Test-OverlayOpen 'light tabs flyout' '#sidebar .new-tab'
    Shot '32-light-tabs'
    Press @(0x1B)
    Click '#rail-settings'
    Shot '33-light-settings'
    Press @(0x1B)
    [void][Native]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    Check 'WM_CLOSE exits within 10s' ($process.WaitForExit(10000))
    $settings = Read-Settings
    Check 'settings.json saved' ($settings.vertical_tabs -eq $false -and $settings.glass_ui -eq $false) ($settings | ConvertTo-Json -Compress)
}
catch {
    Check 'smoke test completed' $false "$($_.Exception.Message) @ line $($_.InvocationInfo.ScriptLineNumber)"
    try { Shot '99-failure' } catch { }
}
finally {
    try { Set-Theme 1 } catch { }
    $log = Join-Path $data 'Francium\ui.log'
    if (Test-Path $log) {
        $entries = Get-Content $log
        foreach ($click in 'click:settings', 'click:downloads-open', 'click:sidebar-toggle', 'click:more', 'click:shield-open',
            'click:command-open', 'click:bookmarks-open', 'click:reader-toggle', 'click:set-site-exception',
            'click:set-setting:vertical_tabs=true', 'click:devtools', 'click:window_drag', 'click:window_toggle_maximize',
            'click:window_minimize', 'click:window_close', 'eruda:on', 'eruda:off', 'find:open') {
            Check "ui.log records $click" ($entries -contains $click)
        }
        $errors = @($entries | Where-Object { $_ -match '^(page-)?error:' })
        Check 'ui.log has no errors' ($errors.Count -eq 0) (($errors | Select-Object -First 5) -join ' / ')
        Copy-Item $log (Join-Path $Shots 'ui.log') -Force
        $diag = Join-Path ([IO.Path]::GetTempPath()) 'francium-diag.txt'
        if (Test-Path $diag) { Copy-Item $diag $Shots -Force }
    }
    else { Check 'ui.log exists' $false }
    if ($process -and -not $process.HasExited) { Stop-Process -Id $process.Id -Force }
    $env:LOCALAPPDATA, $env:FRANCIUM_SMOKE_PORT = $previous
    $results.Add("FAILURES: $script:failures")
    Set-Content (Join-Path $Shots 'results.txt') $results
    Write-Host "Screenshots and results: $Shots"
}
if ($script:failures) { exit 1 }
