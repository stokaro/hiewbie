# Compare a generated COFF fixture in an isolated Windows console.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][ValidateSet('Reference','Candidate')][string] $Editor,
    [Parameter(Mandatory = $true)][string] $Executable,
    [Parameter(Mandatory = $true)][string] $Fixture,
    [Parameter(Mandatory = $true)][string] $Report,
    [ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'A dedicated Windows ConPTY is required.' }
if ($Editor -eq 'Candidate' -and !$CandidateCommit) { throw 'Supply the hiewbie source commit.' }
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')
$binary = (Resolve-Path -LiteralPath $Executable).Path
$source = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Fixture).Path)
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$directory = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-coff-help-' + [Guid]::NewGuid().ToString('N'))
$name = 'coff.exe'
$path = Join-Path $directory $name
$ini = Join-Path $directory 'hiew.ini'
$saved = Join-Path $directory 'hiew.sav'
$config = Join-Path $directory 'settings.json'
$size = [PromptConsole]::Dimensions()
if (($size -join 'x') -notin @('80x25','100x35')) { throw 'Select 80x25 or 100x35.' }

function Tap([int]$key,[int]$text=0,[int]$state=0) {
    [PromptConsole]::Key($key,$text,$state)
    Start-Sleep -Milliseconds 140
}

function Frame {
    $previous = ''
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $screen = [PromptConsole]::Screen()
        if ($screen -ceq $previous) { return $screen }
        $previous = $screen
        Start-Sleep -Milliseconds 100
    } until ($clock.ElapsedMilliseconds -gt 5500)
    throw 'Console did not settle.'
}

function Expect([string]$text) {
    $screen = Frame
    if (!$screen.Contains($text)) { throw "Expected '$text'." }
    return $screen
}

[IO.Directory]::CreateDirectory($directory) | Out-Null
try {
    [IO.File]::WriteAllBytes($path, $source)
    [IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    [IO.File]::WriteAllText($config, '{"version":1,"active":"classic","profiles":{}}', [Text.Encoding]::ASCII)
    $stamp = [IO.File]::GetLastWriteTimeUtc($path)
    $arguments = if ($Editor -eq 'Reference') {
        @('/Oh=0', ('/INI="' + $ini + '"'), ('/SAV="' + $saved + '"'), $name)
    } else {
        @('--mode=hex', '--read-only', '--kbd-flush', 'off', '--config', ('"' + $config + '"'), $name)
    }
    $app = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $directory -NoNewWindow -PassThru
    try {
        $machines = [PromptConsole]::ProcessMachines($app.Handle)
        if ($machines[1] -ne 0x8664 -or ($Editor -eq 'Candidate' -and $machines[0] -ne 0)) {
            throw 'Expected a native Windows x64 host and candidate.'
        }
        $clock = [Diagnostics.Stopwatch]::StartNew()
        do {
            $origin = [PromptConsole]::Screen()
            if ($origin -match '(?i)demonstration version|personal keyfile|demo version') {
                throw 'Expected the registered reference.'
            }
            if ($origin.Contains($name)) { break }
            Start-Sleep -Milliseconds 100
        } until ($app.HasExited -or $clock.ElapsedMilliseconds -gt 6000)
        if (!$origin.Contains($name)) { throw 'The fixture did not open.' }
        $origin = Frame
        Tap 119
        $header = Frame
        if ($header -ceq $origin) { throw 'F8 did not open the header.' }
        if ($Editor -eq 'Reference') {
            Tap 78 110
            $symbolFrame = Frame
            Tap 65 97
            $auxFrame = Frame
            $result = [ordered]@{
                n_changed_header_cells=$symbolFrame -cne $header
                n_exposed_generated_symbol=$symbolFrame.Contains('.file')
                a_changed_cells=$auxFrame -cne $symbolFrame
                a_exposed_generated_auxiliary=$auxFrame.Contains('two_aux_records.c')
            }
            for ($i=0; $i -lt 5 -and !$app.HasExited; $i++) { Tap 27 27 }
        } else {
            Tap 78 110
            Expect '.file' | Out-Null
            Tap 117
            $physical = Expect 'Object table'
            Tap 27 27
            Tap 78 110
            Tap 71 7 8
            Expect '[PE metadata]' | Out-Null
            Tap 40 0 256
            Tap 40 0 256
            Tap 32 32
            if ((Frame) -cne $physical) { throw 'Metadata Help differs from the direct F6 action.' }
            Tap 27 27
            Tap 78 110
            Tap 65 97
            Tap 35 0 256
            $auxiliary = Expect 'FO 424+12'
            if (!(($auxiliary -split '\r?\n')[$size[1] - 1]).Contains('Help')) {
                throw 'Auxiliary Help is missing from the footer.'
            }
            foreach ($key in 113,114,119,120,121) { Tap $key }
            if ((Frame) -cne $auxiliary) { throw 'A parent command changed the auxiliary panel.' }
            Tap 112
            $help = Expect '[COFF auxiliary records]'
            Tap 13 13
            if ((Frame) -cne $auxiliary) { throw 'Closing Help changed the auxiliary selection.' }
            Tap 71 7 8
            if ((Frame) -cne $help) { throw 'Ctrl+G opened a different Help frame.' }
            Tap 27 27
            if ((Frame) -cne $auxiliary) { throw 'Escape from Help changed the auxiliary selection.' }
            Tap 13 13
            $destination = (Frame) -split '\r?\n' | Select-Object -First 1
            if ($destination -notmatch '00000424[\u2502|]') { throw 'Enter reached the wrong file offset.' }
            $result = [ordered]@{
                metadata_help_matches_f6=$true
                inactive_parent_keys_preserve_auxiliary_panel=$true
                both_help_routes_preserve_auxiliary_selection=$true
                followed_file_offset=0x424
            }
        }
        if (!$app.HasExited) { Tap 121 }
        if (!$app.WaitForExit(5500)) { throw 'The editor did not exit after cancellation.' }
        if ($app.ExitCode -ne 0) { throw "Editor exited with status $($app.ExitCode)." }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($path)) -cne [Convert]::ToBase64String($source) -or
            [IO.File]::GetLastWriteTimeUtc($path) -ne $stamp) {
            throw 'The replay changed the source fixture.'
        }
        [ordered]@{
            editor=$Editor; candidate_source_commit=$CandidateCommit
            host_build=[Environment]::OSVersion.Version.Build
            dimensions=$size; result=$result; source_unchanged=$true
        } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $reportPath -Encoding UTF8
        Write-Output 'PE METADATA HELP REPLAY PASSED'
    } finally {
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        $app.Dispose()
    }
} finally { [IO.Directory]::Delete($directory, $true) }
