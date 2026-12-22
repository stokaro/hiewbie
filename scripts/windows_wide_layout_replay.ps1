# Exercise both Hex row limits in an isolated console using generated data.
# Keep the console cells in memory and report only the checked outcomes.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [switch] $IsolatedConsole,
    [switch] $HiewLayout,
    [string] $Failure
)
$ErrorActionPreference = 'Stop'
$Binary = (Resolve-Path -LiteralPath $Binary).Path
if (!$IsolatedConsole) {
    $shell = Join-Path $PSHOME 'powershell.exe'
    # The console output is discarded, so the replay leaves its error in a file.
    $Failure = Join-Path ([IO.Path]::GetTempPath()) "$([Guid]::NewGuid()).txt"
    try {
        foreach ($classic in @($false, $true)) {
            $arguments = @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $PSCommandPath,
                '-Binary', $Binary, '-IsolatedConsole', '-Failure', $Failure)
            if ($classic) { $arguments += '-HiewLayout' }
            & (Join-Path $PSScriptRoot 'run_conpty.ps1') -Executable $shell -Arguments $arguments `
                -Columns 160 -Rows 35 -DiscardTrace -TimeoutSeconds 150
            if ($LASTEXITCODE -ne 0) {
                $reason = 'The replay left no error.'
                if (Test-Path -LiteralPath $Failure) { $reason = [IO.File]::ReadAllText($Failure) }
                throw "Wide Hex console replay failed (classic=$classic). $reason"
            }
        }
    } finally {
        Remove-Item -LiteralPath $Failure -Force -ErrorAction SilentlyContinue
    }
    Write-Output 'PASS: 160x35 Hex rows, layout switch, row ends, Unicode OEM and saved bytes.'
    return
}

$directory = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid()))
try {
    $env:APPDATA = $directory.FullName
    $env:LOCALAPPDATA = $directory.FullName
    $options = @('--mode', 'hex', '--offset', '0')
    if ($HiewLayout) { $options += '--hiew-layout' }
    $stride = if ($HiewLayout) { 16 } else { 32 }

    function Invoke-HexCase([string] $Name, [byte[]] $Before, [string[]] $Keys, [byte[]] $Expected) {
        $file = Join-Path $directory.FullName "$Name.bin"
        [IO.File]::WriteAllBytes($file, $Before)
        $actions = $Keys + @('WaitFor=Quit')
        $report = & (Join-Path $PSScriptRoot 'hiew_reference_probe.ps1') -Binary $Binary `
            -Fixture $file -Arguments $options -Actions $actions -ReadyText 'hiewbie' | ConvertFrom-Json
        if ($report.exit_code -ne 0 -or $report.forced_termination -or
                $report.frames.Count -ne ($actions.Count + 1)) { throw "Incomplete Hex replay for $Name." }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -cne [Convert]::ToBase64String($Expected)) {
            throw "Unexpected saved bytes or file length for $Name."
        }
        return $report.frames
    }

    function Assert-Caret($Frame, [int] $Column, [int] $Row) {
        if (!$Frame.cursor_visible -or ($Frame.cursor -join ',') -ne "$Column,$Row") {
            throw "Expected the caret at $Column,$Row after $($Frame.action), found $($Frame.cursor -join ',') visible=$($Frame.cursor_visible)."
        }
    }

    function Assert-Row($Frame, [int] $Bytes) {
        $rows = $Frame.screen.Split([char]10)
        $address = '{0:X8}:' -f $Bytes
        if ($Frame.columns -ne 160 -or $Frame.rows -ne 35 -or !$rows[2].Contains($address)) {
            throw "Expected the second Hex row at $address in a 160x35 console."
        }
    }

    $original = [Text.Encoding]::ASCII.GetBytes('ABCDEFGHIJKLMNOPQRSTUVWXYZ012345' * 48)
    $expected = $original.Clone()
    $expected[$stride] = 0xbc
    $keys = @('Down', 'F3', 'B', 'F1', 'End', 'Space', 'C', 'F9')
    $frames = Invoke-HexCase 'wide' $original $keys $expected
    Assert-Row $frames[0] $stride
    $glyphs = $frames[0].screen.Split([char]10)[1].Substring((14 + 3 * $stride), $stride)
    if ($glyphs -cne [Text.Encoding]::ASCII.GetString($original, 0, $stride)) {
        throw 'Clipped or misplaced character column.'
    }
    Assert-Caret $frames[3] 14 2
    if (!$frames[5].screen.Contains("up to $stride") -or !$frames[5].screen.Contains('Space to switch')) {
        throw 'Hex Help did not show the current layout.'
    }
    Assert-Row $frames[6] (48 - $stride)
    if ($HiewLayout) { Assert-Caret $frames[6] 62 1 } else { Assert-Caret $frames[6] 14 3 }

    # Sixteen bytes fill the classic row. In a wider row End during edit reaches EOF.
    $row = $original[0..15]
    $overwritten = $row[0..14] + @(0x58)
    $frames = Invoke-HexCase 'view' $row @('End', 'F3', '5', '8', 'F9') $overwritten
    Assert-Caret $frames[2] 58 1
    $expected = if ($HiewLayout) { $overwritten } else { $row + @(0x58) }
    $column = if ($HiewLayout) { 58 } else { 61 }
    $frames = Invoke-HexCase 'edit' $row @('F3', 'End', '5', '8', 'F9') $expected
    Assert-Caret $frames[2] $column 1
    Assert-Caret $frames[3] ($column + 1) 1

    $words = @(0x41, 4, 0x41, 4, 0x41, 4)
    $edit = @('Alt+F8', 'End', 'Up', 'Enter', 'F3', 'Tab')
    $column = if ($HiewLayout) { 54 } else { 94 }
    $frames = Invoke-HexCase 'words' $words ($edit + @('X', 'Y', 'F9')) @(0x58, 0, 0x59, 0, 0x41, 4)
    foreach ($step in 0..2) { Assert-Caret $frames[6 + $step] ($column + $step) 1 }
    $keys = $edit + @('End', 'X', 'Y', 'Backspace', 'F9')
    $frames = Invoke-HexCase 'partial' $words[0..4] $keys @(0x41, 4, 0x41, 4, 0x58)
    Assert-Caret $frames[7] ($column + 2) 1
    Assert-Caret $frames[8] ($column + 3) 1
    Assert-Caret $frames[9] ($column + 4) 1
    Assert-Caret $frames[10] ($column + 3) 1
} catch {
    if ($Failure) { [IO.File]::WriteAllText($Failure, "$($_.Exception.Message)`n$($_.ScriptStackTrace)") }
    throw
} finally {
    Remove-Item -LiteralPath $directory.FullName -Recurse -Force
}
