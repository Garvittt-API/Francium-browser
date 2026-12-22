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
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsChild(IntPtr parent, IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int height, bool repaint);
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
}

# ---- DevTools protocol (locating and reading only) -------------------------
function Invoke-Cdp([string]$url, [string]$expression) {
    $socket = New-Object System.Net.WebSockets.ClientWebSocket
    $token = [Threading.CancellationToken]::None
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
    finally { $socket.Dispose() }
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
function Test-OverlayOpen([string]$name, [string]$selector) {
    $width, $height = Client-Size
    $open = Wait-Until { (Get-Shell).H -eq $height }
    $top = (Get-Children)[0].Handle -eq $script:shell
    Check "$name expands the toolbar WebView" $open "toolbar=$((Get-Shell).W)x$((Get-Shell).H) client=${width}x$height"
    Check "$name raises it above page WebViews" $top
    $x, $y = Locate $selector
    $hit = [Native]::WindowFromPoint((Screen-Point $x $y))
    Check "$name panel is hit-testable on screen" ([Native]::IsChild($script:shell, $hit))
    Start-Sleep -Milliseconds 400
}
function Test-Closed([string]$name) {
    $expected = [int](72 * $script:scale)
    $closed = Wait-Until { (Get-Shell).H -eq $expected }
    Check "$name returns the toolbar to 72px" $closed "height=$((Get-Shell).H) expected=$expected"
}
function Region-Of($page) {
    $box = New-Object Native+RECT
    return [Native]::GetWindowRgnBox($page.Handle, [ref]$box)   # 0: no region
}
function Px([double]$value) { [int][Math]::Round($value * $script:scale) }
function Test-Framed([int]$top = 60) {
    $width, $height = Client-Size
    Wait-Until {
        $p = (Get-Pages)[0]
        $p.X -eq (Px 60) -and $p.Y -eq (Px $top) -and $p.W -eq ($width - (Px 68)) -and $p.H -eq ($height - (Px ($top + 8)))
    }
}
function Read-Settings { Get-Content (Join-Path $data 'Francium\settings.json') -Raw | ConvertFrom-Json }

# ---- Run --------------------------------------------------------------------
$data = Join-Path ([IO.Path]::GetTempPath()) ("francium-smoke-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $data, $Shots -Force | Out-Null
$previous = $env:LOCALAPPDATA, $env:FRANCIUM_SMOKE_PORT
$env:LOCALAPPDATA = $data
$env:FRANCIUM_SMOKE_PORT = "$Port"
$process = $null
try {
    $process = Start-Process -FilePath $Exe -PassThru
    $titled = Wait-Until { $process.Refresh(); $process.MainWindowHandle -ne [IntPtr]::Zero -and $process.MainWindowTitle -eq 'Francium' } 30000
    Check 'window title is Francium' $titled $process.MainWindowTitle
    $script:window = $process.MainWindowHandle
    [void][Native]::MoveWindow($window, 0, 0, 1200, 800, $true)
    [void][Native]::SetForegroundWindow($window)

    $found = Wait-Until {
        foreach ($target in Get-Targets) {
            if (Invoke-Cdp $target.webSocketDebuggerUrl "!!document.getElementById('bar') && !!document.querySelector('.tab')") {
                $script:shellSocket = $target.webSocketDebuggerUrl; return $true
            }
        }
        return $false
    } 30000
    Check 'toolbar started and rendered a tab' $found
    if (-not $found) { throw 'The toolbar WebView never became ready.' }
    $script:scale = [double](Js 'window.devicePixelRatio')
    Start-Sleep -Seconds 2
    $script:shell = (Get-Children | Where-Object { [Math]::Abs($_.H - 72 * $scale) -le 1 } | Select-Object -First 1).Handle
    Check 'toolbar WebView is 72px at start' ($null -ne $shell) "scale=$scale"
    Shot '01-start'

    # 1. Each panel opens by real click and closes with Escape.
    $panels = @(
        @('settings', '#settings', '#settings-card', '02-settings'),
        @('downloads', '#downloads', '#downloads-card', '03-downloads'),
        @('sidebar', '#sidebar-toggle', '#sidebar .quick', '04-sidebar'),
        @('more', '#more', '#more-menu', '05-more'),
        @('shield', '#shield', '#shield-popover', '06-shield'))
    foreach ($panel in $panels) {
        Click $panel[1]
        Test-OverlayOpen $panel[0] $panel[2]
        Shot $panel[3]
        Press @(0x1B)
        Test-Closed "Escape after $($panel[0])"
    }
    Shot '07-closed'

    # 2. Scrim click, and switching between panels without getting stuck.
    Click '#settings'
    $width, $height = Client-Size
    Click-At 20 (($height / $scale) - 20)
    Test-Closed 'scrim click'
    Click '#more'
    Click '#more-menu [data-cmd="sidebar-toggle"], #sidebar-toggle'
    Test-OverlayOpen 'sidebar button while More is open' '#sidebar .quick'
    Click '#settings'
    Test-OverlayOpen 'settings button while sidebar is open' '#settings-card'

    # 3. Controls inside an overlay respond to real clicks and persist.
    Click '#setting-glass_ui'
    Check 'glass switch saves glass_ui=true' (Wait-Until { (Read-Settings).glass_ui -eq $true })
    Start-Sleep -Milliseconds 500
    Shot '08-glass-settings'
    Press @(0x1B)
    Start-Sleep -Milliseconds 500
    Shot '08b-glass-newtab'
    Click '#settings'
    Click '#setting-glass_ui'
    Check 'glass switch saves glass_ui=false' (Wait-Until { (Read-Settings).glass_ui -eq $false })

    Click '#setting-layout_mode'
    Press @(0x23); Press @(0x0D)                    # End, Enter: Slim rail
    Check 'layout select saves rail' (Wait-Until { (Read-Settings).layout_mode -eq 'rail' }) (Read-Settings).layout_mode
    Press @(0x1B)
    Check 'rail frames the page below the address bar' (Test-Framed) "page=$((Get-Pages)[0].X),$((Get-Pages)[0].Y)"
    $width, $height = Client-Size
    Check 'rail chrome sits beneath the page and fills the window' ((Get-Shell).W -eq $width -and (Get-Shell).H -eq $height -and (Get-Children)[-1].Handle -eq $shell)
    Check 'rail page window is clipped to a rounded region' ((Region-Of (Get-Pages)[0]) -ne 0)
    Shot '09-rail'

    $x, $y = Locate '#address'
    Check 'rail address bar is hit-testable' ([Native]::IsChild($shell, [Native]::WindowFromPoint((Screen-Point $x $y))))
    Click '#address'
    foreach ($key in 0x45, 0x58, 0x41, 0x4D, 0x50, 0x4C, 0x45, 0xBE, 0x43, 0x4F, 0x4D) { Press @($key) }
    Press @(0x0D)
    Check 'rail address bar navigates' (Wait-Until { (Js 'window.francium.state().url') -like '*example.com*' } 15000) (Js 'window.francium.state().url')
    Start-Sleep -Seconds 2
    Shot '09b-rail-website'
    Check 'rail back button is enabled' (Wait-Until { -not (Js "document.getElementById('back').disabled") })
    Click '#back'
    Check 'rail back button returns to New Tab' (Wait-Until { (Js 'window.francium.state().url') -notlike '*example.com*' })

    Click '#shield'
    Test-OverlayOpen 'rail shield popover' '#shield-popover'
    Shot '10-rail-shield'
    Press @(0x1B)
    Check 'Escape returns rail chrome beneath the page' (Wait-Until { (Get-Children)[-1].Handle -eq $shell })
    Click '#rail-search'
    Check 'rail search focuses the address bar' (Wait-Until { (Js 'document.activeElement.id') -eq 'address' })
    Press @(0x11, 0x46)
    Check 'rail find bar pushes the page down' (Test-Framed 104) "page.y=$((Get-Pages)[0].Y)"
    Shot '10b-rail-find'
    Click '#find-close'
    Check 'rail find closes' (Test-Framed)

    Click '#rail-tabs'
    Test-OverlayOpen 'rail tabs' '#sidebar .quick'
    Shot '11-rail-sidebar'
    Press @(0x1B)

    Click '#rail-settings'
    Click '#setting-layout_mode'
    Press @(0x24); Press @(0x28); Press @(0x0D)     # Home, Down, Enter: sidebar
    Check 'layout select saves sidebar' (Wait-Until { (Read-Settings).layout_mode -eq 'sidebar' }) (Read-Settings).layout_mode
    Press @(0x1B)
    $docked = Wait-Until { (Get-Pages)[0].X -eq [int](296 * $scale) }
    Check 'docked sidebar insets content to x=296' $docked "content.x=$((Get-Pages)[0].X)"
    Check 'docked toolbar sits below the page' ((Get-Children)[-1].Handle -eq $shell)
    Check 'leaving the rail removes the rounded region' (Wait-Until { (Region-Of (Get-Pages)[0]) -eq 0 })
    Shot '12-docked'
    $before = [int](Js "document.querySelectorAll('.side-tab').length")
    Click '#sidebar [data-quick="new"]'
    Check 'sidebar New tab quick card adds a tab' (Wait-Until { [int](Js "document.querySelectorAll('.side-tab').length") -eq $before + 1 })
    Click '#settings'
    Click '#setting-layout_mode'
    Press @(0x24); Press @(0x0D)                    # Home, Enter: top bar
    Check 'layout select saves topbar' (Wait-Until { (Read-Settings).layout_mode -eq 'topbar' }) (Read-Settings).layout_mode
    Press @(0x1B)
    Test-Closed 'returning to top bar'

    # 4. More-menu actions must not leave an invisible layer over the page.
    Click '#more'
    Click '#more-menu [data-cmd="split-toggle"]'
    Test-Closed 'More > Split view'
    Check 'split view shows two pages' (Wait-Until { (Get-Pages).Count -eq 2 }) "pages=$((Get-Pages).Count)"
    Shot '13-split'
    Click '#more'
    Click '#more-menu [data-cmd="split-toggle"]'
    Check 'split view closes' (Wait-Until { (Get-Pages).Count -eq 1 })

    # 5. Tab strip, context menu, find bar, keyboard.
    $count = [int](Js "document.querySelectorAll('.tab').length")
    Click '#newtab'
    Check 'new-tab button adds a tab' (Wait-Until { [int](Js "document.querySelectorAll('.tab').length") -eq $count + 1 })
    Click '.tab.active .tab-close'
    Check 'tab close button removes it' (Wait-Until { [int](Js "document.querySelectorAll('.tab').length") -eq $count })
    Click '.tab.active .tab-title' -Right
    Test-OverlayOpen 'tab context menu' '#context-menu'
    Shot '14-context'
    Press @(0x1B)
    Test-Closed 'Escape after context menu'
    Click '#address'
    Press @(0x11, 0x46)                              # Ctrl+F
    $find = Wait-Until { (Get-Shell).H -eq [int](116 * $scale) -and (Get-Pages)[0].Y -eq [int](116 * $scale) }
    Check 'find bar is visible above the page' $find "toolbar=$((Get-Shell).H) content.y=$((Get-Pages)[0].Y)"
    Shot '15-find'
    Click '#find-close'
    Test-Closed 'closing find'
    Click '#address'
    Press @(0x11, 0x4B)                              # Ctrl+K
    Test-OverlayOpen 'Ctrl+K' '#tab-search'
    Check 'Ctrl+K focuses tab search' (Wait-Until { (Js 'document.activeElement.id') -eq 'tab-search' })
    Press @(0x1B)

    # 6. Web pages cannot drive privileged commands.
    $page = Get-Targets | Where-Object { $_.webSocketDebuggerUrl -ne $shellSocket } | Select-Object -First 1
    [void](Invoke-Cdp $page.webSocketDebuggerUrl "window.ipc.postMessage(JSON.stringify({cmd:'set-setting',key:'block_ads_trackers',value:false}))")
    Start-Sleep -Seconds 1
    Check 'page IPC cannot change settings' ((Read-Settings).block_ads_trackers -eq $true)

    # 7. Clean shutdown and persisted state.
    [void][Native]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    $exited = $process.WaitForExit(10000)
    Check 'WM_CLOSE exits within 10s' $exited
    Check 'session.json saved' (Test-Path (Join-Path $data 'Francium\session.json'))
    $settings = Read-Settings
    Check 'settings.json has layout_mode=topbar glass_ui=false' ($settings.layout_mode -eq 'topbar' -and $settings.glass_ui -eq $false) ($settings | ConvertTo-Json -Compress)
}
catch {
    Check 'smoke test completed' $false "$($_.Exception.Message) @ line $($_.InvocationInfo.ScriptLineNumber)"
    try { Shot '99-failure' } catch { }
}
finally {
    $log = Join-Path $data 'Francium\ui.log'
    if (Test-Path $log) {
        $entries = Get-Content $log
        foreach ($click in 'click:settings', 'click:downloads-open', 'click:sidebar-toggle', 'click:more', 'click:shield-open') {
            Check "ui.log records $click" ($entries -contains $click)
        }
        $errors = @($entries | Where-Object { $_ -match '^(page-)?error:' })
        Check 'ui.log has no errors' ($errors.Count -eq 0) (($errors | Select-Object -First 5) -join ' / ')
        Copy-Item $log (Join-Path $Shots 'ui.log') -Force
    }
    else { Check 'ui.log exists' $false }
    if ($process -and -not $process.HasExited) { Stop-Process -Id $process.Id -Force }
    $env:LOCALAPPDATA, $env:FRANCIUM_SMOKE_PORT = $previous
    $results.Add("FAILURES: $script:failures")
    Set-Content (Join-Path $Shots 'results.txt') $results
    Write-Host "Screenshots and results: $Shots"
}
if ($script:failures) { exit 1 }
