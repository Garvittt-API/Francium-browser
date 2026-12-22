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

# ---- Web page helpers -------------------------------------------------------
# The visible page only; hidden tabs report visibilityState "hidden".
function Page-Target {
    Get-Targets | Where-Object { $_.webSocketDebuggerUrl -ne $script:shellSocket } | Where-Object {
        (Invoke-Cdp $_.webSocketDebuggerUrl 'document.visibilityState') -eq 'visible'
    } | Select-Object -First 1
}
function Page-Js([string]$expression) {
    $target = Page-Target
    if ($target) { Invoke-Cdp $target.webSocketDebuggerUrl $expression }
}
function Go([string]$url, [string]$expect) {
    Click '#address'
    [void](Js "(()=>{const a=document.getElementById('address');a.value='$url';a.focus();return 1})()")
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
    Check 'split view shows two pages' (Wait-Until { @(Get-Pages).Count -eq 2 }) "pages=$(@(Get-Pages).Count)"
    Shot '13-split'
    Click '#more'
    Click '#more-menu [data-cmd="split-toggle"]'
    Check 'split view closes' (Wait-Until { @(Get-Pages).Count -eq 1 })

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
    [void](Invoke-Cdp $page.webSocketDebuggerUrl "window.ipc.postMessage(JSON.stringify({cmd:'set-site-exception',origin:'https://evil.example',enabled:true}))")
    Start-Sleep -Seconds 1
    Check 'page IPC cannot add a shield exception' (-not (Test-Path (Join-Path $data 'Francium\exceptions.json')))

    # 7. Per-site shield exceptions (real clicks on the switch and reload).
    $reload = '#bar [data-cmd="reload"]'
    Go 'https://example.com' 'example.com'
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Check 'shield counts a tracker request on example.com' ([int](State 'privacy.trackers') -eq $before + 1) "$before -> $(State 'privacy.trackers')"
    Click '#shield'
    Test-OverlayOpen 'shield popover on a site' '#shield-exception'
    Click '#shield-exception'
    $saved = Wait-Until { @((Read-Data 'exceptions.json').ads) -contains 'https://example.com' }
    $file = Read-Data 'exceptions.json'
    Check 'switch writes the origin to ads, trackers and cookies' ($saved -and @($file.trackers) -contains 'https://example.com' -and @($file.cookies) -contains 'https://example.com') ($file | ConvertTo-Json -Compress)
    Check 'popover says paused on this site' (Wait-Until { (Js "document.getElementById('shield-status').textContent") -eq 'Paused on this site' })
    Check 'shield button shows the paused dot' (Js "document.getElementById('shield').classList.contains('site-paused')")
    Shot '20-shield-exception'
    Press @(0x1B)
    Click $reload
    Start-Sleep -Seconds 3
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Send-Tracker
    Check 'after reload the count stops increasing on that origin' ([int](State 'privacy.trackers') -eq $before) "$before -> $(State 'privacy.trackers')"
    Go 'https://example.org' 'example.org'
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Check 'another origin is still blocked and counted' ([int](State 'privacy.trackers') -eq $before + 1) "$before -> $(State 'privacy.trackers')"
    Check 'a page with the same title as the last one does not stay Loading' (Wait-Until { (Js "document.querySelector('.tab.active .tab-title').textContent") -eq 'Example Domain' })
    Check 'shield is not paused on the other origin' (-not (Js "document.getElementById('shield').classList.contains('site-paused')"))
    Click '#settings'
    Check 'settings lists the exception' ((Js "document.querySelector('.exception .row-title')?.textContent") -eq 'https://example.com')
    Click '.exception button'
    Check 'Remove deletes the exception' (Wait-Until { @((Read-Data 'exceptions.json').ads).Count -eq 0 })
    Shot '21-settings-exceptions'
    Press @(0x1B)
    Go 'https://example.com' 'example.com'
    $before = [int](State 'privacy.trackers')
    Send-Tracker
    Check 'blocking resumes after Remove' ([int](State 'privacy.trackers') -eq $before + 1)

    # 8. F12 Eruda and More > Developer tools.
    Click-Page 'body'
    Press @(0x7B)
    Check 'F12 from the page opens Eruda' (Wait-Until { (Page-Js "typeof window.eruda==='object' && !!document.getElementById('eruda')") -eq $true })
    Shot '22-eruda'
    Press @(0x7B)
    Start-Sleep -Seconds 1
    Click '#more'
    Click '#more-menu [data-cmd="devtools"]'
    Check 'More > Developer tools opens Eruda' (Wait-Until { (Page-Js "!!document.getElementById('eruda')") -eq $true })
    Click '#more'
    Click '#more-menu [data-cmd="devtools"]'
    Check 'More > Developer tools closes Eruda' (Wait-Until { (Page-Js "!document.getElementById('eruda')") -eq $true })

    # 9. Downloads.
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
    Click '#downloads'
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

    # 10. PDF.
    $count = @(Downloads-Json).Count
    Go 'https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf'
    Start-Sleep -Seconds 7
    Shot '26-pdf'
    Check 'the PDF opens in the built-in viewer, not as a download' (@(Downloads-Json).Count -eq $count -and (State 'url') -like '*dummy.pdf') "tab='$(Js "document.querySelector('.tab.active .tab-title')?.textContent")'"

    # 11. Error page.
    Go 'https://example.com' 'example.com'
    Go 'https://nonexistent.invalid/'
    Check 'an unknown host shows the Francium error page' (Wait-Until { (Page-Js "document.getElementById('error-url')?.textContent") -eq 'https://nonexistent.invalid/' } 15000)
    Start-Sleep -Seconds 1
    Shot '27-error-page'
    Click-Page '#retry-btn'
    Check 'Retry reloads and shows the error again' (Wait-Until { (Page-Js "!!document.getElementById('retry-btn')") -eq $true } 15000)
    Click '#back'
    Check 'Back leaves the error page' (Wait-Until { (Page-Js 'location.href') -like '*example.com*' } 15000) (Page-Js 'location.href')

    # 12. Permissions.
    $button = '#notifications'
    Go 'https://permission.site' 'permission.site'
    Click-Page $button
    Check 'notification request shows the Francium card' (Wait-Until { (State 'prompt.type') -eq 'permission' })
    Shot '28-permission-card'
    Press @(0x1B)
    Check 'Escape denies' (Wait-Until { (Page-Js 'Notification.permission') -ne 'granted' -and (State 'prompt') -eq $null })
    Check 'Escape remembers nothing' (-not (Read-Data 'permissions.json'))
    Click $reload; Start-Sleep -Seconds 3
    Click-Page $button
    [void](Wait-Until { (State 'prompt.type') -eq 'permission' })
    Click '[data-choice="once"]'
    Check 'Allow once grants' (Wait-Until { (Page-Js 'Notification.permission') -eq 'granted' }) (Page-Js 'Notification.permission')
    Check 'Allow once remembers nothing' (-not (Read-Data 'permissions.json'))
    Click $reload; Start-Sleep -Seconds 3
    Click-Page $button
    Check 'Allow once asks again after reload' (Wait-Until { (State 'prompt.type') -eq 'permission' })
    Click '[data-choice="site"]'
    Check 'Allow on this site is saved' (Wait-Until { (Read-Data 'permissions.json').notifications.'https://permission.site' -eq 'allow' })
    Click $reload; Start-Sleep -Seconds 3
    Click-Page $button
    Start-Sleep -Seconds 2
    Check 'a saved site is granted without asking' ((State 'prompt') -eq $null -and (Page-Js 'Notification.permission') -eq 'granted') (Page-Js 'Notification.permission')
    Shot '29-notification-granted'

    $row = "document.querySelector('.permission .row-title')"
    Click '#settings'
    Check 'settings lists the saved permission' (Wait-Until { (Js "$row`?.textContent") -eq 'https://permission.site' })
    [void](Js "document.querySelector('.permission button').scrollIntoView({block:'center'})")
    Start-Sleep -Milliseconds 500
    Shot '29b-settings-permissions'
    Click '.permission button'
    Check 'Remove deletes the saved permission' (Wait-Until { -not (Read-Data 'permissions.json').notifications.'https://permission.site' })
    Check 'the list shows its empty state' (Wait-Until { (Js "document.body.textContent.includes('No saved site permissions.')") -and -not (Js "!!$row") })
    Press @(0x1B)
    Click $reload; Start-Sleep -Seconds 3
    Click-Page $button
    Check 'a removed site is asked again' (Wait-Until { (State 'prompt.type') -eq 'permission' })
    Press @(0x1B)

    foreach ($name in 'camera', 'microphone', 'location', 'read-text') {
        Click $reload; Start-Sleep -Seconds 3
        Click-Page "#$name"
        Start-Sleep -Seconds 3
        Shot "30-native-$name"
        $results.Add("INFO  $name class='$(Page-Js "document.getElementById('$name').className")' card=$(State 'prompt.type')")
        Press @(0x1B)
        Start-Sleep -Seconds 1
    }

    # 13. Clean shutdown and persisted state.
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
        foreach ($click in 'click:settings', 'click:downloads-open', 'click:sidebar-toggle', 'click:more', 'click:shield-open',
            'click:set-site-exception', 'click:set-setting:layout_mode=rail', 'click:set-setting:glass_ui=true',
            'click:devtools', 'eruda:on', 'eruda:off', 'find:open') {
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
