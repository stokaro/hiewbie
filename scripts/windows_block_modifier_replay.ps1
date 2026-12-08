# Replay generated Hex block states with a local HIEW 8.63 or hiewbie binary.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][ValidateSet('Reference','Candidate')][string] $Editor,
    [Parameter(Mandatory = $true)][string] $Executable,
    [Parameter(Mandatory = $true)][string] $Report,
    [ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'A dedicated Windows ConPTY is required.' }
if ($Editor -eq 'Candidate' -and !$CandidateCommit) { throw 'Supply the hiewbie build commit.' }
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')
$binary = (Resolve-Path -LiteralPath $Executable).Path
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$original = [byte[]](0x60..0x6B)
$directory = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-block-probe-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($directory) | Out-Null
$path = Join-Path $directory 'generated.bin'
[IO.File]::WriteAllBytes($path, $original)
$mtime = [IO.File]::GetLastWriteTimeUtc($path)
$ini = Join-Path $directory 'probe.ini'
[IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
$console = [PromptConsole]::Dimensions()
$banner = if ($Editor -eq 'Reference') { 'Hiew 8.63' } else { 'hiewbie' }
$results = [ordered]@{}
$app = $null
function Tap([int]$key,[int]$text=0,[int]$state=0) {
    [PromptConsole]::Key($key,$text,$state)
    Start-Sleep -Milliseconds 110
}
function Move-By([int]$delta) {
    $vk = if ($delta -lt 0) { 37 } else { 39 }
    for ($step = 0; $step -lt [Math]::Abs($delta); $step++) { Tap $vk }
}
function Inspect-Frame([int]$cursor, [int[]]$range, [bool]$live) {
    $frame = [PromptConsole]::Screen()
    $rows = $frame -split "`r?`n"
    $prefix = ($rows[0] -split [regex]::Escape($banner))[0]
    if (!$rows[0].Contains($banner) -or $prefix -notmatch '(?i)([0-9a-f]{8})\W*$') {
        throw 'Missing Hex cursor.'
    }
    $offset = [Convert]::ToInt32($Matches[1],16)
    if ($cursor -ne $offset) { throw "Cursor expected $cursor, got $offset." }
    $row = 0
    while ($row -lt $console[1] -and $rows[$row] -notmatch '00000000:') { $row++ }
    if ($row -eq $console[1]) { throw 'Hex byte row missing.' }
    $first = $rows[$row].IndexOf('00000000:') + 9
    $cells = [regex]::Matches($rows[$row].Substring($first), '(?<![0-9A-F])6[0-9AB](?![0-9A-F])')
    if ($cells.Count -ne $original.Length) { throw 'Unexpected Hex byte row.' }
    $attributes = [PromptConsole]::AttributeRow($row)
    # The cursor covers the selected byte style. The replay observes its
    # underlying style in a separate frame after moving one cell.
    $visible = @(
        for ($byte = 0; $byte -lt $cells.Count; $byte++) {
            $column = $first + $cells[$byte].Index
            if ($attributes[$column] -eq 0x5E -and $attributes[$column+1] -eq 0x5E) { $byte }
        }
    )
    $expected = @()
    if ($range.Length) {
        $expected = @($range[0]..$range[1] | Where-Object { $_ -ne $cursor })
    }
    if (($visible -join ',') -cne ($expected -join ',')) {
        throw "Marked cells expected [$expected], got [$visible] at $cursor."
    }
    $counter = [regex]::Match($frame, '[0-9A-F]{8}/[0-9]+').Value
    $expectedCounter = if ($live) {
        $length = $range[1]-$range[0]+1
        '{0:X8}/{0}' -f $length
    } else { '' }
    if ($counter -cne $expectedCounter) { throw "Unexpected live counter at $cursor." }
    return [ordered]@{ cursor = $offset; range = $range; visible_marked_cells = $visible; live_counter = $counter }
}

try {
    foreach ($case in @(
        @{name='alt-unmarked'; anchor=4; edge=4; kind='none'; cursor=4; key='alt'; result=@()},
        @{name='alt-live-forward'; anchor=3; edge=5; kind='live'; cursor=5; key='alt'; result=@(3,5)},
        @{name='alt-live-reverse'; anchor=5; edge=3; kind='live'; cursor=3; key='alt'; result=@(3,5)},
        @{name='alt-before-fixed'; anchor=3; edge=5; kind='fixed'; cursor=2; key='alt'; result=@(2,5)},
        @{name='alt-after-fixed-reversed'; anchor=5; edge=3; kind='fixed'; cursor=7; key='alt'; result=@(3,7)},
        @{name='alt-on-first'; anchor=3; edge=5; kind='fixed'; cursor=3; key='alt'; result=@(3,5)},
        @{name='alt-inside'; anchor=3; edge=5; kind='fixed'; cursor=4; key='alt'; result=@(3,4)},
        @{name='alt-on-last'; anchor=3; edge=5; kind='fixed'; cursor=5; key='alt'; result=@(3,5)},
        @{name='alt-at-zero'; anchor=5; edge=3; kind='fixed'; cursor=0; key='alt'; result=@(0,5)},
        @{name='alt-at-final-byte'; anchor=3; edge=5; kind='fixed'; cursor=11; key='alt'; result=@(3,11)},
        @{name='ctrl-unmarked'; anchor=4; edge=4; kind='none'; cursor=4; key='ctrl'; result=@(0,11)},
        @{name='ctrl-live-forward'; anchor=3; edge=5; kind='live'; cursor=5; key='ctrl'; result=@(0,11)},
        @{name='ctrl-live-reverse'; anchor=5; edge=3; kind='live'; cursor=3; key='ctrl'; result=@(0,11)},
        @{name='ctrl-fixed-forward'; anchor=3; edge=5; kind='fixed'; cursor=2; key='ctrl'; result=@(0,11)},
        @{name='ctrl-fixed-reverse'; anchor=5; edge=3; kind='fixed'; cursor=7; key='ctrl'; result=@(0,11)},
        @{name='ctrl-native-record'; anchor=4; edge=4; kind='none'; cursor=4; key='ctrl-native'; result=@(0,11); candidateOnly=$true},
        @{name='ctrl-k'; anchor=4; edge=4; kind='none'; cursor=4; key='ctrl-k'; result=@(0,11); candidateOnly=$true}
    )) {
        if ($case.candidateOnly -and $Editor -ne 'Candidate') { continue }
        Write-Output ("Testing " + $case.name)
        $state = Join-Path $directory ($case.name + '.sav')
        $arguments = if ($Editor -eq 'Reference') {
            @('/Oh=0', ('/INI="' + $ini + '"'), ('/SAV="' + $state + '"'), 'generated.bin')
        } else {
            @('--mode', 'hex', '--kbd-flush', 'off', '--', 'generated.bin')
        }
        [PromptConsole]::MarkPrimary('Block probe startup')
        $app = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $directory -NoNewWindow -PassThru
        try {
            $null = $app.Handle
            $watch = [Diagnostics.Stopwatch]::StartNew()
            do {
                $frame = [PromptConsole]::Screen()
                if ($frame -match '(?i)demonstration version|personal keyfile|demo version') { throw 'Unregistered reference.' }
                if ($frame.Contains($banner) -and $frame.Contains('generated.bin') -and $frame.Contains('00000000:')) { break }
                Start-Sleep -Milliseconds 45
            } while ($watch.ElapsedMilliseconds -lt 5000 -and !$app.HasExited)
            $null = Inspect-Frame 0 @() $false
            Move-By $case.anchor
            if ($case.kind -ne 'none') { Tap 106 42 }
            Move-By ($case.edge-$case.anchor)
            if ($case.kind -eq 'fixed') { Tap 106 42 }
            Move-By ($case.cursor-$case.edge)
            $initialRange = @()
            if ($case.kind -ne 'none') { $initialRange = @($case.anchor,$case.edge | Sort-Object) }
            $before = Inspect-Frame $case.cursor $initialRange ($case.kind -eq 'live')
            switch ($case.key) {
                'alt' { Tap 106 42 2 }
                'ctrl' {
                    [PromptConsole]::Modifier(17,$true,8)
                    Tap 106 42 8
                    [PromptConsole]::Modifier(17,$false,0)
                }
                'ctrl-native' { Tap 106 0 8 }
                'ctrl-k' { Tap 75 11 8 }
            }
            $liveAfter = $case.key -eq 'alt' -and $case.kind -eq 'live'
            $after = Inspect-Frame $case.cursor $case.result $liveAfter
            $delta = if ($case.cursor -eq $original.Length-1) { -1 } else { 1 }
            Move-By $delta
            $movedCursor = $case.cursor + $delta
            $movedRange = if ($liveAfter) { @($case.anchor,$movedCursor | Sort-Object) } else { $case.result }
            if ($null -eq $movedRange) { $movedRange = @() }
            $move = Inspect-Frame $movedCursor $movedRange $liveAfter
            if ($case.key -eq 'ctrl') {
                Tap 106 42
                $null = Inspect-Frame $movedCursor @() $false
            }
            $results[$case.name] = [ordered]@{ before=$before; after=$after; after_move=$move }
            Tap 121
            if (!$app.WaitForExit(3500)) { throw ('Timed out leaving ' + $case.name) }
            if ($app.ExitCode -ne 0) { throw ('Editor exit code ' + $app.ExitCode + ' for ' + $case.name) }
            if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($path)) -cne [Convert]::ToBase64String($original) -or
                [IO.File]::GetLastWriteTimeUtc($path) -ne $mtime) { throw 'Read-only block workflow changed the source.' }
        } finally {
            if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
            $app.Dispose()
        }
    }
    [ordered]@{
        editor=$Editor; candidate_source_commit=$CandidateCommit
        host_build=[Environment]::OSVersion.Version.Build
        console_dimensions=$console; fixture_hex='606162636465666768696A6B'
        cases=$results; source_unchanged=$true
    } | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    Write-Output 'BLOCK MODIFIER PROBE PASSED'
} finally {
    [IO.Directory]::Delete($directory, $true)
}
