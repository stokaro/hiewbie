# Run H01/H02/H05 with locally supplied executables in a dedicated Windows ConPTY.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Reference,
    [Parameter(Mandatory = $true)][string] $Candidate,
    [Parameter(Mandatory = $true)][ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')][string] $CandidateTarget,
    [Parameter(Mandatory = $true)][string] $Report,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'A dedicated Windows ConPTY is required.' }
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')
$referencePath = (Resolve-Path -LiteralPath $Reference).Path
$candidatePath = (Resolve-Path -LiteralPath $Candidate).Path
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$geometry = [PromptConsole]::Dimensions()
if ($geometry[0] -lt 80 -or $geometry[1] -lt 25) {
    throw 'Select a console with at least 80 columns and 25 rows.'
}
$workspace = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-reference-' + [Guid]::NewGuid().ToString('N'))
$openingTime = [DateTime]::new(2020, 2, 4, 12, 0, 0, [DateTimeKind]::Utc)
[byte[]] $fixture = 0x41,0x42,0x43,0x44,0x45,0x46,0x47,0x48
$originalBytes = '41-42-43-44-45-46-47-48'
$savedBytes = 'B1-42-43-44-45-46-47-48'
$keys = @{
    F3 = @(114, 0); F4 = @(115, 0); F9 = @(120, 0); F10 = @(121, 0)
    Esc = @(27, 27); B = @(66, 66)
}

function Wait-Frame([scriptblock] $Condition, [string] $Phase) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $previous = ''
    while ($timer.ElapsedMilliseconds -lt 5000) {
        $screen = [PromptConsole]::Screen()
        if ($screen -ceq $previous -and (& $Condition $screen)) { return $screen }
        $previous = $screen
        Start-Sleep -Milliseconds 50
    }
    throw "Console did not reach phase $Phase."
}

function Press-Key([string] $Name) {
    $key = $keys[$Name]
    [PromptConsole]::Key($key[0], $key[1], 0)
}

function Hex-Frame([string] $Screen, [string] $Phase, [string] $ExpectedBytes, [bool] $Editing) {
    $lines = $Screen -split "`r?`n"
    $title = [regex]::Match($lines[0], '([0-9A-F]{8})[\u2502|]')
    $row = [regex]::Match($lines[1], '^.{0,3}([0-9A-F]{8}):\s+((?:[0-9A-F]{2}[ -]){7}[0-9A-F]{2})')
    if (!$title.Success -or !$row.Success) { throw "Hex addresses or bytes are missing in phase $Phase." }
    $bytes = $row.Groups[2].Value -replace '[ -]', ''
    $editMode = $lines[0].Contains('EDITMODE')
    if ($bytes -cne $ExpectedBytes -or $editMode -ne $Editing) {
        throw "Hex state disagrees with the generated oracle in phase $Phase."
    }
    return [ordered]@{
        phase = $Phase
        physical_offset_hex = $title.Groups[1].Value
        first_row_offset_hex = $row.Groups[1].Value
        first_eight_bytes_hex = $bytes
        edit_mode = $editMode
        caret = [PromptConsole]::Caret()
    }
}

function Check-Bytes([string] $Path, [string] $ExpectedBytes, [string] $Phase) {
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, $share)
    try {
        $reader = [IO.BinaryReader]::new($stream)
        $bytes = [BitConverter]::ToString($reader.ReadBytes(9))
    } finally { $stream.Dispose() }
    if ($bytes -cne $ExpectedBytes) { throw "Unexpected fixture bytes in phase $Phase." }
    return $bytes
}

function Replay([string] $Side, [string] $Case) {
    $folder = Join-Path $workspace "$Side-$Case"
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $file = Join-Path $folder 'probe.bin'
    $ini = Join-Path $folder 'replay.ini'
    $state = Join-Path $folder 'replay.sav'
    [IO.File]::WriteAllBytes($file, $fixture)
    [IO.File]::SetLastWriteTimeUtc($file, $openingTime)
    [IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    if ($Side -eq 'reference') {
        $binary = $referencePath
        $workdir = Split-Path -Parent $binary
        $product = 'Hiew 8.63'
        $arguments = @('/Oh=0', ('"/INI=' + $ini + '"'), ('"/SAV=' + $state + '"'), ('"' + $file + '"'))
    } else {
        $binary = $candidatePath
        $workdir = $folder
        $product = 'hiewbie'
        $arguments = @('--mode', 'hex', '--offset', '0', '--kbd-flush', 'off', '--', ('"' + $file + '"'))
    }
    $editor = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $workdir -NoNewWindow -PassThru
    try {
        # Acquire the process handle before exit so .NET can retain the exit code.
        $machines = [PromptConsole]::ProcessMachines($editor.Handle)
        $effectiveMachine = if ($machines[0] -eq 0) { $machines[1] } else { $machines[0] }
        $expectedMachine = if ($CandidateTarget -eq 'x86_64-pc-windows-msvc') { 0x8664 } else { 0xaa64 }
        if ($Side -eq 'candidate' -and $effectiveMachine -ne $expectedMachine) {
            throw 'The candidate process architecture disagrees with CandidateTarget.'
        }
        $start = Wait-Frame { param($screen) $screen.Contains($product) -and $screen -match '(?m)^.{0,3}00000000:' } 'Hex startup'
        if ($Side -eq 'reference' -and $start -match '(?i)demonstration version|personal keyfile|demo version') {
            throw 'The reference reported a demo or missing-key prompt.'
        }
        $frames = [Collections.Generic.List[object]]::new()
        $startup = Hex-Frame $start 'startup' '4142434445464748' $false
        $frames.Add($startup)
        $chooser = $null
        if ($Case -eq 'discard') {
            Press-Key F4
            $null = Wait-Frame { param($screen) $screen -match '(?i)select mode' } 'mode chooser'
            Press-Key Esc
            $restored = Wait-Frame { param($screen) $screen -notmatch '(?i)select mode' } 'mode chooser cancellation'
            $frame = Hex-Frame $restored 'chooser-canceled' '4142434445464748' $false
            $chooser = ($frame.physical_offset_hex -eq $startup.physical_offset_hex -and $frame.first_row_offset_hex -eq $startup.first_row_offset_hex)
            if (!$chooser) { throw 'Canceling the mode chooser changed the file position.' }
            $frames.Add($frame)
        }
        Press-Key F3
        $edit = Wait-Frame { param($screen) $screen.Contains('EDITMODE') } 'Hex edit'
        $frames.Add((Hex-Frame $edit 'edit' '4142434445464748' $true))
        Press-Key B
        $pending = Wait-Frame { param($screen) $screen -match '(?m)^.{0,3}00000000:\s+B1 42' } 'high nibble'
        $frames.Add((Hex-Frame $pending 'high-nibble' 'B142434445464748' $true))
        $beforeSave = Check-Bytes $file $originalBytes 'pending high nibble'
        $savedTime = $null
        $savedTimeChanged = $null
        if ($Case -eq 'discard') {
            $confirmation = if ($Side -eq 'reference') { 'Truncate file' } else { 'Shorten to 0h bytes' }
            Press-Key F10
            $null = Wait-Frame { param($screen) $screen.Contains($confirmation) } 'truncate confirmation'
            Press-Key Esc
            $restoredEdit = Wait-Frame {
                param($screen) $screen.Contains('EDITMODE') -and !$screen.Contains($confirmation) -and $screen -match '(?m)^.{0,3}00000000:\s+B1 42'
            } 'truncate cancellation'
            $frames.Add((Hex-Frame $restoredEdit 'truncate-canceled' 'B142434445464748' $true))
            $null = Check-Bytes $file $originalBytes 'truncate cancellation'
            Press-Key Esc
            $discarded = Wait-Frame { param($screen) $screen.Contains($product) -and !$screen.Contains('EDITMODE') } 'discard'
            $frames.Add((Hex-Frame $discarded 'discard' '4142434445464748' $false))
        } else {
            Press-Key F9
            $save = Wait-Frame { param($screen) $screen.Contains($product) -and !$screen.Contains('EDITMODE') } 'saved edit'
            $frames.Add((Hex-Frame $save 'saved' 'B142434445464748' $false))
            $null = Check-Bytes $file $savedBytes 'F9'
            $savedTime = [IO.File]::GetLastWriteTimeUtc($file)
            $savedTimeChanged = $savedTime -gt $openingTime
            if (!$savedTimeChanged) { throw 'F9 did not advance the modification time.' }
        }
        if ($Case -eq 'save-escape') { Press-Key Esc } else { Press-Key F10 }
        if (!$editor.WaitForExit(5000)) { throw "Editor did not exit in $Side $Case." }
        $exitCode = $editor.ExitCode
        if ($null -eq $exitCode) { throw "Exit status unavailable in $Side $Case." }
        if ($Side -eq 'candidate' -and $exitCode -ne 0) { throw "Hiewbie exited with code $exitCode in $Case." }
        $expectedFinal = if ($Case -eq 'discard') { $originalBytes } else { $savedBytes }
        $finalBytes = Check-Bytes $file $expectedFinal 'exit'
        $exitTime = [IO.File]::GetLastWriteTimeUtc($file)
        $exitKeepsSavedTime = if ($null -eq $savedTime) { $null } else { $exitTime -eq $savedTime }
        return [ordered]@{
            editor = $Side
            case = $Case
            process_machine = ('0x{0:X4}' -f $effectiveMachine)
            native_process = ($machines[0] -eq 0)
            mode_cancel_preserves_position = $chooser
            frames = $frames.ToArray()
            disk_before_save = $beforeSave
            disk_after_exit = $finalBytes
            exit_code = $exitCode
            saved_time_advanced = $savedTimeChanged
            exit_retains_opening_mtime = ($exitTime -eq $openingTime)
            exit_retains_f9_mtime = $exitKeepsSavedTime
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}

try {
    $cases = foreach ($case in @('discard', 'save-escape', 'save-f10')) {
        Replay 'reference' $case
        Replay 'candidate' $case
    }
    [ordered]@{
        schema_version = 1
        scenarios = @('H01', 'H02', 'H05')
        reference_version = '8.63'
        candidate_source_commit = $CandidateCommit
        candidate_target = $CandidateTarget
        windows_build = [Environment]::OSVersion.Version.Build
        console = [ordered]@{ transport = 'Win32 console records'; columns = $geometry[0]; rows = $geometry[1] }
        fixture_initial_bytes = $originalBytes
        fixture_opening_mtime_utc = '2020-02-04T12:00:00Z'
        reference_keyboard_flush = 'Off'
        candidate_keyboard_flush = 'off'
        cases = @($cases)
    } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    Write-Output 'WINDOWS REFERENCE REPLAY PASSED'
} finally {
    if ([IO.Directory]::Exists($workspace)) { Remove-Item -LiteralPath $workspace -Recurse -Force }
}
