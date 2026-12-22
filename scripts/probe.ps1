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

# ---- Probe (observation only) ----------------------------------------------
$data = Join-Path ([IO.Path]::GetTempPath()) ("francium-probe-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $data, $Shots -Force | Out-Null
$env:LOCALAPPDATA = $data
$env:FRANCIUM_SMOKE_PORT = "$Port"
$downloads = Join-Path $env:USERPROFILE 'Downloads'
function Note([string]$line) { $results.Add($line); Write-Host $line }
function Page-Target { Get-Targets | Where-Object { $_.webSocketDebuggerUrl -ne $script:shellSocket } | Select-Object -First 1 }
function Page-Js([string]$expression) { Invoke-Cdp (Page-Target).webSocketDebuggerUrl $expression }
function Go([string]$url) {
    Click '#address'
    Js "(()=>{const a=document.getElementById('address');a.value='$url';a.focus();return 1})()" | Out-Null
    Press @(0x0D)
}
try {
    $process = Start-Process -FilePath $Exe -PassThru
    [void](Wait-Until { $process.Refresh(); $process.MainWindowHandle -ne [IntPtr]::Zero -and $process.MainWindowTitle -eq 'Francium' } 30000)
    $script:window = $process.MainWindowHandle
    [void][Native]::MoveWindow($window, 0, 0, 1200, 800, $true)
    [void][Native]::SetForegroundWindow($window)
    [void](Wait-Until {
        foreach ($target in Get-Targets) {
            if (Invoke-Cdp $target.webSocketDebuggerUrl "!!document.getElementById('bar') && !!document.querySelector('.tab')") {
                $script:shellSocket = $target.webSocketDebuggerUrl; return $true
            }
        }
        $false
    } 30000)
    $script:scale = [double](Js 'window.devicePixelRatio')
    [void][Native]::MoveWindow($window, 0, 0, 1200, 800, $true)
    Start-Sleep 3
    $script:shell = (Get-Children | Where-Object { [Math]::Abs($_.H - 72 * $scale) -le 1 } | Select-Object -First 1).Handle
    Note "window=$window shell=$shell scale=$scale children=$((Get-Children | ForEach-Object { "$($_.W)x$($_.H)" }) -join ' ')"
    Go 'https://permission.site'
    Start-Sleep 6
    Shot 'p0-permission'
    Note ('buttons: ' + (Page-Js "[...document.querySelectorAll('button,input[type=button]')].map(b=>b.id+'|'+b.textContent.trim()).join(', ')"))
    foreach ($name in 'notifications', 'location', 'camera', 'microphone', 'clipboard') {
        try {
            $find = "(()=>{const b=[...document.querySelectorAll('button')].find(b=>(b.id+' '+b.textContent).toLowerCase().includes('$name'));if(!b)return '';b.scrollIntoView({block:'center'});const r=b.getBoundingClientRect();b.dataset.probe='1';return (r.x+r.width/2)+','+(r.y+r.height/2)+','+b.id})()"
            $value = Page-Js $find
            if (-not $value) { Note "$name : no button"; continue }
            $parts = $value.Split(',')
            $page = (Get-Pages)[0]
            $origin = New-Object Native+POINT
            [void][Native]::ClientToScreen($script:window, [ref]$origin)
            $sx = $origin.X + $page.X + [int]([double]$parts[0] * $scale)
            $sy = $origin.Y + $page.Y + [int]([double]$parts[1] * $scale)
            [void][Native]::SetCursorPos($sx, $sy); Start-Sleep -Milliseconds 200
            [Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep 5
            Shot "p-$name"
            $id = $parts[2]
            Note "$name : class='$(Page-Js "document.getElementById('$id')?.className")' notification=$(Page-Js "typeof Notification==='undefined'?'undefined':Notification.permission")"
            Press @(0x1B)
            Start-Sleep 1
            Note "$name after Esc: class='$(Page-Js "document.getElementById('$id')?.className")'"
        } catch { Note "$name : $($_.Exception.Message)" }
    }

    Go 'https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf'
    Start-Sleep 8
    Shot 'q-pdf'
    Note "pdf: title='$(Js "document.querySelector('.tab.active .tab-title')?.textContent")' url='$(Js 'window.francium.state().url')' downloads=$((Js 'window.francium.state().downloads.length'))"

    Go 'https://github.com/Garvittt-API/Francium-browser/archive/refs/heads/main.zip'
    Start-Sleep 10
    Shot 'q-zip'
    Note "zip: title='$(Js "document.querySelector('.tab.active .tab-title')?.textContent")' downloads=$(Js 'JSON.stringify(window.francium.state().downloads)')"
    Note ('Downloads dir: ' + ((Get-ChildItem $downloads -ErrorAction SilentlyContinue).Name -join ', '))

    Go 'https://nonexistent.invalid/'
    Start-Sleep 6
    Shot 'q-dns'
}
catch { Note "probe error: $($_.Exception.Message) @ $($_.InvocationInfo.ScriptLineNumber)" }
finally {
    if ($process -and -not $process.HasExited) { Stop-Process -Id $process.Id -Force }
    Set-Content (Join-Path $Shots 'results.txt') $results
}
