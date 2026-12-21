# Exercise both Hex row limits in an isolated console using generated data.
# Keep the console cells in memory and report only the checked outcomes.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [switch] $IsolatedConsole,
    [switch] $HiewLayout
)
$ErrorActionPreference = 'Stop'
$Binary = (Resolve-Path -LiteralPath $Binary).Path
if (!$IsolatedConsole) {
    $shell = Join-Path $PSHOME 'powershell.exe'
    foreach ($classic in @($false, $true)) {
        $arguments = @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $PSCommandPath,
            '-Binary', $Binary, '-IsolatedConsole')
        if ($classic) { $arguments += '-HiewLayout' }
        & (Join-Path $PSScriptRoot 'run_conpty.ps1') -Executable $shell -Arguments $arguments `
            -Columns 160 -Rows 35 -DiscardTrace -TimeoutSeconds 90
        if ($LASTEXITCODE -ne 0) { throw "Wide Hex console replay failed (classic=$classic)." }
    }
    Write-Output 'PASS: 160x35 Hex rows, both layout settings, pending caret and saved bytes.'
    return
}

$directory = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid()))
try {
    $env:APPDATA = $directory.FullName
    $file = Join-Path $directory.FullName 'wide.bin'
    $original = [Text.Encoding]::ASCII.GetBytes('ABCDEFGHIJKLMNOPQRSTUVWXYZ012345' * 48)
    [IO.File]::WriteAllBytes($file, $original)
    $options = @('--mode', 'hex', '--offset', '0')
    if ($HiewLayout) { $options += '--hiew-layout' }
    $stride = if ($HiewLayout) { 16 } else { 32 }
    $actions = @('Down', 'F3', 'B', 'F1', 'End', 'Space', 'C', 'F9', 'WaitFor=Quit')
    $report = & (Join-Path $PSScriptRoot 'hiew_reference_probe.ps1') -Binary $Binary `
        -Fixture $file -Arguments $options -Actions $actions -ReadyText 'hiewbie' | ConvertFrom-Json
    if ($report.exit_code -ne 0 -or $report.forced_termination -or
            $report.frames.Count -ne ($actions.Count + 1)) { throw 'Incomplete wide Hex replay.' }

    function Assert-Row($Frame, [int] $Bytes) {
        $rows = $Frame.screen.Split([char]10)
        $address = '{0:X8}:' -f $Bytes
        if ($Frame.columns -ne 160 -or $Frame.rows -ne 35 -or !$rows[2].Contains($address)) {
            throw "Expected the second Hex row at $address in a 160x35 console."
        }
    }

    $frames = $report.frames
    Assert-Row $frames[0] $stride
    $glyphs = $frames[0].screen.Split([char]10)[1].Substring((14 + 3 * $stride), $stride)
    if ($glyphs -cne [Text.Encoding]::ASCII.GetString($original, 0, $stride)) {
        throw 'Clipped or misplaced character column.'
    }
    if (!$frames[3].cursor_visible -or ($frames[3].cursor -join ',') -ne '14,2') {
        throw 'Down and an edit did not reach the second row.'
    }
    if (!$frames[5].screen.Contains("up to $stride") -or !$frames[5].screen.Contains('Space to switch')) {
        throw 'Hex Help did not show the current layout.'
    }
    Assert-Row $frames[6] (48 - $stride)
    $caret = if ($HiewLayout) { '62,1' } else { '14,3' }
    if (!$frames[6].cursor_visible -or ($frames[6].cursor -join ',') -ne $caret) {
        throw 'The pending low digit moved to another byte.'
    }
    $original[$stride] = 0xbc
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -cne [Convert]::ToBase64String($original)) {
        throw 'Saving across the layout switch changed the wrong byte or file length.'
    }
} finally {
    Remove-Item -LiteralPath $directory.FullName -Recurse -Force
}
