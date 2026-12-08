# Verify Windows pointer gestures on generated PE32 and PE32+ fixtures.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][ValidateSet('Reference','Candidate')][string] $Editor,
    [Parameter(Mandatory = $true)][string] $Executable,
    [Parameter(Mandatory = $true)][string] $Fixtures,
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
$fixturePath = (Resolve-Path -LiteralPath $Fixtures).Path
$console = [PromptConsole]::Dimensions()
$directory = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-offset-pointer-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($directory) | Out-Null
$ini = Join-Path $directory 'local.ini'
[IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`nMouse=On`r`n", [Text.Encoding]::ASCII)
$banner = if ($Editor -eq 'Reference') { 'Hiew 8.63' } else { 'hiewbie' }

function Tap([int]$key,[int]$text=0,[int]$state=0) {
    [PromptConsole]::Key($key,$text,$state)
    Start-Sleep -Milliseconds 110
}
function Shift-F([int]$key) {
    [PromptConsole]::Modifier(16,$true,16)
    Tap $key 0 16
    [PromptConsole]::Modifier(16,$false,0)
}
function Click([int]$x,[int]$y,[int]$flags=0) {
    [PromptConsole]::Mouse($x,$y,1,0,$flags)
    [PromptConsole]::Mouse($x,$y,0,0,0)
    Start-Sleep -Milliseconds 100
}
function Stable-Screen {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $previous = ''
    do {
        $frame = [PromptConsole]::Screen()
        if ($frame -ceq $previous) { return $frame }
        $previous = $frame
        Start-Sleep -Milliseconds 70
    } while ($timer.ElapsedMilliseconds -lt 4000)
    throw 'Console did not settle.'
}
function Cursor([string]$frame) {
    $line = ($frame -split "`r?`n")[0]
    $cell = [regex]::Match($line,'(?i)([0-9a-f]{8}(?:`[0-9a-f]{8})?)[\u2502|]')
    if (!$cell.Success) { return $null }
    return $cell.Groups[1].Value
}
function Top-Row([string]$frame) {
    $line = ($frame -split "`r?`n")[1]
    $cell = [regex]::Match($line,'(?i)^.{0,3}([0-9a-f]{8}(?:`[0-9a-f]{8})?):')
    if (!$cell.Success) { return $null }
    return $cell.Groups[1].Value
}
function Find-Choice([string]$frame,[string]$pattern) {
    $lines = $frame -split "`r?`n"
    for ($y=2; $y -lt $console[1]-1; $y++) {
        $m = [regex]::Match($lines[$y],$pattern)
        if ($m.Success) {
            $capture = $m.Groups['pick']
            return @($capture.Index,$y)
        }
    }
    return $null
}

try {
    $cases = foreach ($bits in 32,64) {
        $name = "pointer-$bits.exe"
        $source = Join-Path $directory $name
        [IO.File]::Copy((Join-Path $fixturePath $name),$source)
        $original = [Convert]::ToBase64String([IO.File]::ReadAllBytes($source))
        $stamp = [IO.File]::GetLastWriteTimeUtc($source)
        foreach ($case in @(
            @{name='table-selected'; start='240'; key=120; target='(?<pick>1080)(?=\s+\u2551)'; destination=0x280},
            @{name='table-adjacent'; start='240'; key=120; target='(?<pick>1090)(?=\s+\u2551)'; destination=0x290; adjacent=$true},
            @{name='absolute-selected'; start='240'; key=121; target='(?<pick>1080)\s+\u2502\s+Hex'; destination=0x280},
            @{name='absolute-adjacent'; start='240'; key=121; target='(?<pick>1080)\s+\u2502\s+Code'; destination=0x280; adjacent=$true; decode=$true},
            @{name='relative-selected'; start='250'; key=122; target='\u2551\s+0*(?<pick>40)\s+\u2551'; destination=0x290},
            @{name='relative-adjacent'; start='250'; key=122; target='\u2551\s+0*(?<pick>140)\s+\u2551'; destination=0x390; adjacent=$true},
            @{name='table-partial'; start='A01'; key=120; target='(?<pick>1090)(?=\s+\u2551)'; destination=0x290}
        )) {
            Write-Host ("Testing " + $case.name + " " + $bits)
            $state = Join-Path $directory ($case.name + '-' + $bits + '.sav')
            $arguments = if ($Editor -eq 'Reference') {
                @(('/Oh=' + $case.start), ('/INI="' + $ini + '"'), ('/SAV="' + $state + '"'), $name)
            } else {
                @('--mode','hex','--offset',$case.start,'--kbd-flush','off','--',$name)
            }
            [PromptConsole]::MarkPrimary('H18 pointer probe startup')
            $app = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $directory -NoNewWindow -PassThru
            try {
                $machines = [PromptConsole]::ProcessMachines($app.Handle)
                if ($Editor -eq 'Candidate' -and ($machines[0] -ne 0 -or $machines[1] -ne 0x8664)) {
                    throw 'The H18 replay requires a native Windows x64 hiewbie process.'
                }
                $watch = [Diagnostics.Stopwatch]::StartNew()
                do {
                    $frame = [PromptConsole]::Screen()
                    if ($frame -match '(?i)demonstration version|personal keyfile|demo version') { throw 'Unregistered reference.' }
                    if ($frame.Contains($banner) -and $frame.Contains($name) -and (Cursor $frame)) { break }
                    Start-Sleep -Milliseconds 55
                } while ($watch.ElapsedMilliseconds -lt 5000 -and !$app.HasExited)
                $origin = Stable-Screen
                $outcomes = [ordered]@{}
                foreach ($gesture in 'single-cancel','double') {
                    Shift-F $case.key
                    $open = Stable-Screen
                    if ($open -ceq $origin) { throw 'Failed to open the offset picker.' }
                    $point = Find-Choice $open $case.target
                    if (!$point) { throw "Visible test row missing for $($case.name)." }
                    $attr = [PromptConsole]::AttributeRow($point[1])[$point[0]]
                    Click $point[0] $point[1]
                    $single = Stable-Screen
                    if (!(Find-Choice $single $case.target) -or (Cursor $single) -cne (Cursor $origin)) {
                        throw 'Single click changed the document instead of leaving the dialog open.'
                    }
                    $selected = $attr -ne [PromptConsole]::AttributeRow($point[1])[$point[0]]
                    if ($selected -ne [bool]$case.adjacent) { throw 'Single click selected an unexpected row.' }

                    $end = $single
                    if ($gesture -eq 'single-cancel') {
                        Tap 27 27
                    } else {
                        Click $point[0] $point[1] 2
                        $end = Stable-Screen
                        $stillOpen = [bool](Find-Choice $end $case.target)
                        if ($stillOpen -ne ($case.key -eq 120)) { throw 'Double click took the wrong dialog action.' }
                        if ($stillOpen) {
                            Tap 13 13
                            $end = Stable-Screen
                        }
                        $base = if ($bits -eq 64) { [uint64]0x140000000 } else { [uint64]0x400000 }
                        $expected = $base + 0x1000 + $case.destination - 0x200
                        $landed = [Convert]::ToUInt64(((Cursor $end) -replace '`', ''),16)
                        if ($landed -ne $expected) { throw "Unexpected destination for $($case.name)." }
                        $code = ($end -split "`r?`n")[1] -match '(?i)push\s+'
                        if ($case.key -eq 121 -and $code -ne [bool]$case.decode) {
                            throw 'GoCurs used the wrong view.'
                        }
                        Tap 8 8
                    }
                    $restored = Stable-Screen
                    if ((Cursor $restored) -cne (Cursor $origin) -or (Top-Row $restored) -cne (Top-Row $origin)) {
                        throw "Cancellation or Backspace did not restore $($case.name)."
                    }
                    $outcomes[$gesture] = [ordered]@{
                        selected_adjacent_row = $selected
                        followed_offset_hex = $(if ($gesture -eq 'double') { '{0:X}' -f $case.destination })
                        destination_top_row = Top-Row $end
                        restored_cursor_and_top_row = $true
                    }
                }
                Tap 121
                if (!$app.WaitForExit(3500) -or $app.ExitCode -ne 0) { throw 'Editor exit failed.' }
                if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($source)) -cne $original -or
                    [IO.File]::GetLastWriteTimeUtc($source) -ne $stamp) { throw 'Pointer actions changed the source.' }
                [ordered]@{
                    name=$case.name; bits=$bits; origin=Cursor $origin; top=Top-Row $origin; outcomes=$outcomes
                }
            } finally {
                if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
                $app.Dispose()
            }
        }
    }
    [ordered]@{
        editor=$Editor; candidate_source_commit=$CandidateCommit
        windows_build=[Environment]::OSVersion.Version.Build
        dimensions=$console; cases=@($cases); source_unchanged=$true
    } | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    Write-Output 'OFFSET POINTER PROBE PASSED'
} finally {
    [IO.Directory]::Delete($directory, $true)
}
