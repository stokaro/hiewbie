# Run H01/H02/H05, H13, H15, H18, H21, H25, or UX-FRM-01 with locally supplied executables in a Windows ConPTY.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Reference,
    [Parameter(Mandatory = $true)][string] $Candidate,
    [Parameter(Mandatory = $true)][ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')][string] $CandidateTarget,
    [Parameter(Mandatory = $true)][string] $Report,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole,
    [switch] $OffsetHelpOnly,
    [switch] $AccessOnly,
    [switch] $TextDelimitersOnly,
    [switch] $ArgumentsOnly,
    [switch] $BlockPickerOnly,
    [string] $PeSummaryFixtures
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
    F2 = @(113, 0); F3 = @(114, 0); F4 = @(115, 0); F9 = @(120, 0); F10 = @(121, 0)
    Esc = @(27, 27); B = @(66, 66); Insert = @(45, 0)
    Enter = @(13, 13); End = @(35, 0); Right = @(39, 0); Multiply = @(106, 42)
}
$accessOracle = @{
    'startup' = 'FRO'; 'view insert preference' = 'FRI'; 'chooser-canceled' = 'FRO'
    'edit' = 'FWO'; 'high-nibble' = 'FWO'; 'truncate-canceled' = 'FWO'; 'discard' = 'FWO'
    'saved' = 'FUO'; 'reopen' = 'FRO'; 'read-only edit request' = 'FRO'; 'read-only fallback notice' = 'FRO'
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

function Press-ControlKey([int] $Key) {
    [PromptConsole]::Modifier(17, $true, 8)
    try {
        [PromptConsole]::Key($Key, 0, 8)
        Start-Sleep -Milliseconds 125
    } finally { [PromptConsole]::Modifier(17, $false, 0) }
}

function Hex-Frame([string] $Screen, [string] $Phase, [string] $ExpectedBytes, [bool] $Editing) {
    $lines = $Screen -split "`r?`n"
    $title = [regex]::Match($lines[0], '([0-9A-F]{8})[\u2502|]')
    $row = [regex]::Match($lines[1], '^.{0,3}([0-9A-F]{8}):\s+((?:[0-9A-F]{2}[ -]){7}[0-9A-F]{2})')
    $access = [regex]::Match($lines[0], '[FB][RWU][OI](?= )')
    if (!$title.Success -or !$row.Success -or !$access.Success) { throw "Hex addresses or bytes are missing in phase $Phase." }
    $bytes = $row.Groups[2].Value -replace '[ -]', ''
    $editMode = $lines[0].Contains('EDITMODE')
    if ($bytes -cne $ExpectedBytes -or $editMode -ne $Editing) {
        throw "Hex state disagrees with the generated oracle in phase $Phase."
    }
    if ($AccessOnly -and ($access.Value -cne $accessOracle[$Phase] -or
            $title.Groups[1].Value -cne '00000000' -or $row.Groups[1].Value -cne '00000000')) {
        throw "Access token or address disagrees with the generated oracle in phase $Phase."
    }
    return [ordered]@{
        phase = $Phase
        physical_offset_hex = $title.Groups[1].Value
        first_row_offset_hex = $row.Groups[1].Value
        first_eight_bytes_hex = $bytes
        access_token = $access.Value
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
    $lock = $null
    $editor = $null
    try {
        if ($Case -eq 'read-only') {
            $lock = [IO.File]::Open($file, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
            if ($Side -eq 'candidate') { $arguments = @('--read-only') + $arguments }
        }
        $editor = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $workdir -NoNewWindow -PassThru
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
        if ($Case -eq 'read-only') {
            Press-Key F3
            $reason = if ($Side -eq 'reference') { 'Sharing violation' } else { 'open read-only' }
            $refused = Wait-Frame {
                param($screen)
                $screen.Contains($product) -and $screen.Contains($reason)
            } 'read-only edit refusal'
            $frames.Add((Hex-Frame $refused 'read-only edit request' '4142434445464748' $false))
            if ($Side -eq 'reference') {
                Press-Key Esc
                $fallback = Wait-Frame {
                    param($screen)
                    $screen.Contains($product) -and $screen.Contains('Read-only mode')
                } 'read-only fallback notice'
                $frames.Add((Hex-Frame $fallback 'read-only fallback notice' '4142434445464748' $false))
                Press-Key Esc
                $null = Wait-Frame {
                    param($screen)
                    $screen.Contains($product) -and !$screen.Contains('Read-only mode')
                } 'read-only fallback dismissed'
            }
            $null = Check-Bytes $file $originalBytes 'while write sharing is denied'
            if ([IO.File]::GetLastWriteTimeUtc($file) -ne $openingTime) {
                throw "$Side changed the locked fixture timestamp."
            }
            # The reference read-only control measures the refusal, not its quit workflow.
            if ($Side -eq 'reference') { $editor.Kill() } else { Press-Key Esc }
            if (!$editor.WaitForExit(5000)) { throw "$Side did not exit after the read-only control." }
            $null = Check-Bytes $file $originalBytes 'read-only exit'
            if ([IO.File]::GetLastWriteTimeUtc($file) -ne $openingTime) {
                throw "$Side changed the read-only fixture timestamp."
            }
            return [ordered]@{
                editor = $Side
                case = $Case
                process_machine = ('0x{0:X4}' -f $effectiveMachine)
                native_process = ($machines[0] -eq 0)
                source_held_without_write_sharing = $true
                session_read_only = ($Side -eq 'candidate')
                refusal = if ($Side -eq 'reference') { 'sharing_violation' } else { 'read_only_mode' }
                exit = if ($Side -eq 'reference') { 'harness_terminated' } else { 'escape' }
                frames = $frames.ToArray()
                original_bytes_and_mtime_unchanged = $true
            }
        }
        $chooser = $null
        if ($AccessOnly) {
            Press-Key Insert
            $insert = Wait-Frame { param($screen) $screen -match 'FRI(?= )' } 'insertion preference'
            $frames.Add((Hex-Frame $insert 'view insert preference' '4142434445464748' $false))
            Press-Key Insert
            $null = Wait-Frame { param($screen) $screen -match 'FRO(?= )' } 'overwrite preference'
        }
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
        if ($AccessOnly) {
            $expectedTime = if ($Case -eq 'discard') { $openingTime } else { $savedTime }
            if ($exitTime -ne $expectedTime) { throw "$Side changed the expected exit modification time." }
            $editor.Dispose()
            $editor = $null
            $editor = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $workdir -NoNewWindow -PassThru
            $reopened = Wait-Frame {
                param($screen)
                $screen.Contains($product) -and $screen -match '(?m)^.{0,3}00000000:'
            } 'reopen after exit'
            $expectedRow = $expectedFinal -replace '-', ''
            $frames.Add((Hex-Frame $reopened 'reopen' $expectedRow $false))
            Press-Key F10
            if (!$editor.WaitForExit(5000)) { throw "$Side did not exit after reopening." }
            $null = Check-Bytes $file $expectedFinal 'reopen exit'
            if ([IO.File]::GetLastWriteTimeUtc($file) -ne $exitTime) {
                throw "$Side changed the modification time during read-only reopen."
            }
        }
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
        if ($lock) { $lock.Dispose() }
        if ($editor) {
            if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
            $editor.Dispose()
        }
    }
}

function Replay-OffsetHelp([string] $Side) {
    $folder = Join-Path $workspace "$Side-offset-help"
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $file = Join-Path $folder 'pointers.bin'
    $bytes = New-Object byte[] 1024
    $bytes[0] = 0x40
    $bytes[4] = 0x50
    $bytes[8] = 0x60
    $bytes[0x40] = 0x43
    [IO.File]::WriteAllBytes($file, $bytes)
    [IO.File]::SetLastWriteTimeUtc($file, $openingTime)
    $binary = if ($Side -eq 'reference') { $referencePath } else { $candidatePath }
    $product = if ($Side -eq 'reference') { 'Hiew 8.63' } else { 'hiewbie' }
    $arguments = if ($Side -eq 'reference') { @('/Oh=0', ('"' + $file + '"')) }
        else { @('--mode', 'hex', '--raw', '--', ('"' + $file + '"')) }
    $editor = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory (Split-Path -Parent $binary) -NoNewWindow -PassThru
    try {
        $machines = [PromptConsole]::ProcessMachines($editor.Handle)
        $machine = if ($machines[0] -eq 0) { $machines[1] } else { $machines[0] }
        $expected = if ($CandidateTarget -eq 'x86_64-pc-windows-msvc') { 0x8664 } else { 0xaa64 }
        if ($Side -eq 'candidate' -and $machine -ne $expected) {
            throw 'The candidate process architecture disagrees with CandidateTarget.'
        }
        $initial = Wait-Frame { param($frame) $frame.Contains($product) -and $frame.Contains('00000000:') } "$Side Hex"
        if ($Side -eq 'reference' -and $initial -match '(?i)demonstration version|personal keyfile|demo version') {
            throw 'The reference reported a demo or missing-key prompt.'
        }
        [PromptConsole]::Modifier(16, $true, 16)
        Start-Sleep -Milliseconds 100
        [PromptConsole]::Key(120, 0, 16)
        Start-Sleep -Milliseconds 170
        [PromptConsole]::Modifier(16, $false, 0)
        $table = Wait-Frame {
            param($frame)
            $frame -match '00000000:[ ]+00000040' -and $frame -match '00000004:[ ]+00000050'
        } "$Side OffTbl"
        $footer = ($table.TrimEnd([char[]]@(13, 10)) -split [Environment]::NewLine | Select-Object -Last 1)
        if ($footer -notmatch '^[ ]*1Help(?:[ ]+[0-9]+[ ]*)+$') {
            throw "$Side OffTbl did not display Help as its only labeled function key."
        }
        [PromptConsole]::Key(40, 0, 0)
        $selected = Wait-Frame { param($frame) $frame -match '00000004:[ ]+00000050' } "$Side selected pointer"
        $caret = [PromptConsole]::Caret()
        [PromptConsole]::Key(112, 0, 0)
        $help = Wait-Frame {
            param($frame)
            $frame -cne $selected -and ($Side -eq 'reference' -or $frame.Contains('[Offset table]'))
        } "$Side F1"
        Press-Key Esc
        $null = Wait-Frame { param($frame) $frame -ceq $selected } "$Side Help return"
        $fallback = $null
        if ($Side -eq 'candidate') {
            [PromptConsole]::Key(71, 7, 8)
            $null = Wait-Frame { param($frame) $frame -ceq $help } 'candidate Ctrl+G'
            Press-Key Esc
            $null = Wait-Frame { param($frame) $frame -ceq $selected } 'candidate fallback return'
            $fallback = $true
        }
        $restored = [PromptConsole]::Caret()
        [PromptConsole]::Key(8, 8, 0)
        $null = Wait-Frame {
            param($frame)
            ($frame -split [Environment]::NewLine)[0] -match '00000004' -and $frame -notmatch '00000004:[ ]+00000050'
        } "$Side selected physical offset"
        Press-Key F10
        if (!$editor.WaitForExit(5000)) { throw "$Side did not exit after H18." }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -cne [Convert]::ToBase64String($bytes) -or
                [IO.File]::GetLastWriteTimeUtc($file) -ne $openingTime) {
            throw "$Side changed the generated H18 fixture."
        }
        return [ordered]@{
            editor = $Side
            process_machine = ('0x{0:X4}' -f $machine)
            native_process = ($machines[0] -eq 0)
            help_only_footer = $true
            help_returns_to_selected_frame = $true
            ctrl_g_matches_f1 = $fallback
            caret_before_help = $caret
            caret_after_help = $restored
            backspace_physical_offset_hex = '04'
            original_bytes_and_mtime_unchanged = $true
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}

function Replay-TextDelimiters([string] $Side) {
    $folder = Join-Path $workspace "$Side-text-delimiters"
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $file = Join-Path $folder 'delimiters.txt'
    $ini = Join-Path $folder 'replay.ini'
    $state = Join-Path $folder 'replay.sav'
    $source = [Text.Encoding]::ASCII.GetBytes("One`r`nTwo`r`n")
    [IO.File]::WriteAllBytes($file, $source)
    [IO.File]::SetLastWriteTimeUtc($file, $openingTime)
    [IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    if ($Side -eq 'reference') {
        $binary = $referencePath
        $product = 'Hiew 8.63'
        $arguments = @('/Ot=0', ('"/INI=' + $ini + '"'), ('"/SAV=' + $state + '"'), ('"' + $file + '"'))
    } else {
        $binary = $candidatePath
        $product = 'hiewbie'
        $arguments = @('--mode', 'text', '--kbd-flush', 'off', '--', ('"' + $file + '"'))
    }
    $editor = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory (Split-Path -Parent $binary) -NoNewWindow -PassThru
    try {
        $machines = [PromptConsole]::ProcessMachines($editor.Handle)
        $machine = if ($machines[0] -eq 0) { $machines[1] } else { $machines[0] }
        $expected = if ($CandidateTarget -eq 'x86_64-pc-windows-msvc') { 0x8664 } else { 0xaa64 }
        if ($Side -eq 'candidate' -and $machine -ne $expected) {
            throw 'The candidate process architecture disagrees with CandidateTarget.'
        }

        # Expected top rows come from the two literal input lines and the raw
        # offset of each delimiter unit. An LF reached by raw movement is a
        # visible control glyph until row navigation consumes the delimiter.
        $lf = [string][char]0x25d9
        $steps = @(
            @('Startup', 0, 0, 0, 'One', 'Wrap'),
            @('F2 wraps Text', 113, 0, 0, 'One', 'Unwrap'),
            @('Ctrl+Left moves to byte 1', 37, 8, 1, 'ne', ''),
            @('Ctrl+Left moves to byte 2', 37, 8, 2, 'e', ''),
            @('Ctrl+Left selects CR', 37, 8, 3, '', ''),
            @('Up completes CRLF from CR', 38, 0, 5, 'Two', 'Unwrap'),
            @('Ctrl+Right selects LF', 39, 8, 4, ($lf + 'Two'), ''),
            @('Up completes CRLF from LF', 38, 0, 5, 'Two', 'Unwrap'),
            @('Ctrl+Right selects LF before Ctrl+Page Up', 39, 8, 4, ($lf + 'Two'), ''),
            @('Ctrl+Page Up completes CRLF from LF', 33, 8, 5, 'Two', ''),
            @('Ctrl+Right selects LF before F2', 39, 8, 4, ($lf + 'Two'), ''),
            @('F2 unwraps Text at LF', 113, 0, 4, ($lf + 'Two'), 'Wrap'),
            @('Up completes CRLF with wrapping off', 38, 0, 5, 'Two', 'Wrap'),
            @('F2 wraps the second line', 113, 0, 5, 'Two', 'Unwrap'),
            @('Ctrl+Right selects LF before Page Up', 39, 8, 4, ($lf + 'Two'), ''),
            @('Page Up completes CRLF before moving by rows', 33, 0, 0, 'One', 'Unwrap'),
            @('Down selects the second line', 40, 0, 5, 'Two', 'Unwrap'),
            @('Ctrl+Left moves to byte 6', 37, 8, 6, 'wo', ''),
            @('Ctrl+Left moves to byte 7', 37, 8, 7, 'o', ''),
            @('Ctrl+Left selects the final CR', 37, 8, 8, '', ''),
            @('Ctrl+Left selects the final LF', 37, 8, 9, $lf, ''),
            @('Up completes the final CRLF at EOF', 38, 0, 10, '', 'Unwrap'),
            @('Up from EOF returns to the second line', 38, 0, 5, 'Two', 'Unwrap')
        )
        $frames = foreach ($step in $steps) {
            $phase, $key, $control, $offset, $top, $wrapLabel = $step
            $position = '{0:X8}' -f $offset
            if ($control) { [PromptConsole]::Modifier(17, $true, $control) }
            try {
                if ($key) { [PromptConsole]::Key($key, 0, $control) }
                $frame = Wait-Frame {
                    param($screen)
                    $lines = $screen.TrimEnd("`r", "`n") -split "`n"
                    $title = $lines[0] -match ('\b' + $position + '[^0-9A-F]{0,15}' + [regex]::Escape($product))
                    $footer = !$wrapLabel -or $lines[-1] -match ('2' + $wrapLabel + '\b')
                    $title -and $footer -and $lines.Length -eq $geometry[1] -and
                        $lines[1].Substring(1).TrimEnd() -ceq $top
                } "$Side $phase"
            } finally {
                if ($control) { [PromptConsole]::Modifier(17, $false, 0) }
            }
            if ($Side -eq 'reference' -and $frame -match '(?i)demonstration version|personal keyfile|demo version') {
                throw 'The reference reported a demo or missing-key prompt.'
            }
            [ordered]@{ phase = $phase; viewport_offset_hex = $position; first_visible_row = $top }
        }
        Press-Key F10
        if (!$editor.WaitForExit(5000)) { throw "$Side did not exit after H25." }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -cne [Convert]::ToBase64String($source) -or
                [IO.File]::GetLastWriteTimeUtc($file) -ne $openingTime) {
            throw "$Side changed the generated H25 fixture."
        }
        return [ordered]@{
            editor = $Side
            process_machine = ('0x{0:X4}' -f $machine)
            native_process = ($machines[0] -eq 0)
            frames = @($frames)
            original_bytes_and_mtime_unchanged = $true
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}

$argumentNames = @('first.bin', 'second.bin', 'third.bin')
$argumentFixture = @('FIRST_A', 'SECOND_B', 'THIRD_C')

function Replay-Arguments([string] $Side) {
    $folder = Join-Path $workspace "$Side-arguments"
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $ini = Join-Path $folder 'replay.ini'
    $state = Join-Path $folder 'replay.sav'
    $paths = for ($index = 0; $index -lt $argumentNames.Length; $index++) {
        $path = Join-Path $folder $argumentNames[$index]
        [IO.File]::WriteAllText($path, $argumentFixture[$index], [Text.Encoding]::ASCII)
        [IO.File]::SetLastWriteTimeUtc($path, $openingTime)
        $path
    }
    [IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    if ($Side -eq 'reference') {
        $binary = $referencePath
        $product = 'Hiew 8.63'
        $arguments = @('/Oh=0', ('"/INI=' + $ini + '"'), ('"/SAV=' + $state + '"'))
    } else {
        $binary = $candidatePath
        $product = 'hiewbie'
        $arguments = @('/Oh=0', '--kbd-flush', 'off', '--')
    }
    # Relative arguments appear in the list exactly as typed. The fixture
    # directory is separate from the installation and the report destination.
    $editor = Start-Process -FilePath $binary -ArgumentList ($arguments + $argumentNames) -WorkingDirectory $folder -NoNewWindow -PassThru
    try {
        $machines = [PromptConsole]::ProcessMachines($editor.Handle)
        $machine = if ($machines[0] -eq 0) { $machines[1] } else { $machines[0] }
        $expected = if ($CandidateTarget -eq 'x86_64-pc-windows-msvc') { 0x8664 } else { 0xaa64 }
        if ($Side -eq 'candidate' -and $machine -ne $expected) {
            throw 'The candidate process architecture disagrees with CandidateTarget.'
        }
        $checkDocument = {
            param($screen)
            $title = ($screen -split "`n")[0]
            !$screen.Contains('3 files') -and $title.Contains($product) -and
                $title.Contains($argumentNames[$active]) -and $screen.Contains($argumentFixture[$active])
        }
        $active = 0
        $initial = Wait-Frame $checkDocument "$Side first argument"
        if ($Side -eq 'reference' -and $initial -match '(?i)demonstration version|personal keyfile|demo version') {
            throw 'The reference reported a demo or missing-key prompt.'
        }
        $checkList = {
            param($screen)
            $screen.Contains('3 files') -and $screen.Contains($argumentNames[1]) -and $screen.Contains($argumentNames[2])
        }
        Press-ControlKey 120
        $null = Wait-Frame $checkList "$Side argument list"
        [PromptConsole]::Key(40, 0, 0)
        $selected = Wait-Frame $checkList "$Side highlighted second argument"
        $footer = ($selected.TrimEnd("`r", "`n") -split "`n")[-1]
        if ($footer -match '1\s*Help') { throw "$Side labeled Help in the argument list." }
        [PromptConsole]::Key(112, 0, 0)
        $null = Wait-Frame { param($screen) $screen -ceq $selected } "$Side unchanged list after F1"
        [PromptConsole]::Key(13, 13, 0)
        $active = 1
        $null = Wait-Frame $checkDocument "$Side Enter on the second argument"

        Press-ControlKey 120
        $null = Wait-Frame $checkList "$Side reopened argument list"
        [PromptConsole]::Key(40, 0, 0)
        Start-Sleep -Milliseconds 125
        Press-Key Esc
        $null = Wait-Frame $checkDocument "$Side Escape keeps the second argument open"
        Press-ControlKey 123
        $active = 0
        $null = Wait-Frame $checkDocument "$Side Next wraps from the canceled third highlight"
        Press-Key F10
        if (!$editor.WaitForExit(5000)) { throw "$Side did not exit after H15." }

        for ($index = 0; $index -lt $paths.Length; $index++) {
            $expectedBytes = [Text.Encoding]::ASCII.GetBytes($argumentFixture[$index])
            if ([BitConverter]::ToString([IO.File]::ReadAllBytes($paths[$index])) -cne [BitConverter]::ToString($expectedBytes) -or
                    [IO.File]::GetLastWriteTimeUtc($paths[$index]) -ne $openingTime) {
                throw "$Side changed an H15 fixture."
            }
        }
        return [ordered]@{
            editor = $Side
            process_machine = ('0x{0:X4}' -f $machine)
            native_process = ($machines[0] -eq 0)
            footer_labels_help = $false
            f1_preserves_list_cells = $true
            open_after_enter = 2
            open_after_escape = 2
            open_after_next_argument = 1
            original_bytes_and_mtime_unchanged = $true
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}

function Replay-BlockPicker([string] $Side) {
    $folder = Join-Path $workspace "$Side-block-picker"
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $source = Join-Path $folder 'input.bin'
    $destination = Join-Path $folder 'picked.bin'
    $ini = Join-Path $workspace "$Side-block-picker.ini"
    $state = Join-Path $workspace "$Side-block-picker.sav"
    [IO.File]::WriteAllBytes($source, $fixture)
    [IO.File]::WriteAllText($destination, 'OUTPUT', [Text.Encoding]::ASCII)
    [IO.File]::SetLastWriteTimeUtc($source, $openingTime)
    [IO.File]::SetLastWriteTimeUtc($destination, $openingTime)
    [IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    if ($Side -eq 'reference') {
        $binary = $referencePath
        $arguments = @('/Oh=0', ('"/INI=' + $ini + '"'), ('"/SAV=' + $state + '"'), 'input.bin')
    } else {
        $binary = $candidatePath
        $arguments = @('--mode', 'hex', '--kbd-flush', 'off', 'input.bin')
    }
    [PromptConsole]::MarkPrimary('H13 replay start')
    $editor = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $folder -NoNewWindow -PassThru
    try {
        $machines = [PromptConsole]::ProcessMachines($editor.Handle)
        $machine = if ($machines[0] -eq 0) { $machines[1] } else { $machines[0] }
        $expected = if ($CandidateTarget -eq 'x86_64-pc-windows-msvc') { 0x8664 } else { 0xaa64 }
        if ($Side -eq 'candidate' -and $machine -ne $expected) {
            throw 'The candidate process architecture disagrees with CandidateTarget.'
        }
        $start = Wait-Frame {
            param($screen)
            ($screen -split "`n")[0].Contains('input.bin') -and $screen -match '(?m)^.{0,3}00000000:'
        } "$Side Hex startup"
        if ($Side -eq 'reference' -and $start -match '(?i)demonstration version|personal keyfile|demo version') {
            throw 'The reference reported a demo or missing-key prompt.'
        }
        Press-Key Multiply
        Press-Key Right
        Press-Key Multiply
        Press-Key F2
        $form = Wait-Frame { param($screen) $screen.Contains('Offset') } "$Side Write block"
        if (($form.TrimEnd("`r", "`n") -split "`n")[-1] -notmatch '9\s*Files') {
            throw "$Side did not advertise Files in Write block."
        }
        Press-Key F9
        $null = Wait-Frame { param($screen) $screen.Contains('picked.bin') } "$Side output picker"
        Press-Key Esc
        $null = Wait-Frame { param($screen) $screen -ceq $form } "$Side exact form after canceling the picker"

        Press-Key F9
        $null = Wait-Frame { param($screen) $screen.Contains('picked.bin') } "$Side reopened output picker"
        Press-Key End
        Press-Key Enter
        $null = Wait-Frame {
            param($screen)
            $screen.Contains('Offset') -and $screen.Contains('picked.bin') -and
                ($screen -split "`n")[0].Contains('input.bin')
        } "$Side selection fills the output field and retains the source"
        $outputBytes = '4F-55-54-50-55-54'
        $null = Check-Bytes $destination $outputBytes "$Side after selecting the destination"
        if ([IO.File]::GetLastWriteTimeUtc($destination) -ne $openingTime) {
            throw "$Side changed the destination timestamp during selection."
        }
        Press-Key Enter
        Press-Key Enter
        $null = Wait-Frame { param($screen) $screen.Contains('Unicode OEM/Even') -and $screen.Contains('As Is') } "$Side table chooser"
        Press-Key Esc
        $null = Wait-Frame { param($screen) !$screen.Contains('Unicode OEM/Even') } "$Side closed table chooser"
        Press-Key Esc
        Press-Key F10
        if (!$editor.WaitForExit(5000) -or $editor.ExitCode -ne 0) { throw "$Side did not exit after H13." }
        $null = Check-Bytes $source $originalBytes "$Side unchanged source"
        $null = Check-Bytes $destination $outputBytes "$Side unchanged destination after cancellation"
        foreach ($path in @($source, $destination)) {
            if ([IO.File]::GetLastWriteTimeUtc($path) -ne $openingTime) { throw "$Side changed a fixture timestamp." }
        }
        return [ordered]@{
            editor = $Side
            process_machine = ('0x{0:X4}' -f $machine)
            native_process = ($machines[0] -eq 0)
            footer_labels_f9_files = $true
            escape_restores_form_cells = $true
            selection_fills_path_and_retains_source = $true
            enter_presses_from_selection_to_table = 2
            original_bytes_and_mtime_unchanged = $true
            destination_bytes_and_mtime_unchanged = $true
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}

function Pe-SummaryTime([string] $Screen) {
    $match = [regex]::Match($Screen, 'Symbol table\s+00000900\[00000004\]\s+\u2502\s+(?:(UTC)\s+)?([A-Za-z]{3} [A-Za-z]{3} \d{2} \d{2}:\d{2}:\d{2} \d{4})')
    if (!$match.Success) { throw 'The PE COFF timestamp is missing from the summary.' }
    return [ordered]@{ value = $match.Groups[2].Value; utc_label = $match.Groups[1].Success }
}

function Press-AltF9 {
    [PromptConsole]::Modifier(18, $true, 2)
    try {
        [PromptConsole]::Key(120, 0, 2)
        Start-Sleep -Milliseconds 100
    } finally { [PromptConsole]::Modifier(18, $false, 0) }
}

function Replay-PeSummary([string] $Side, [int] $Bits, [uint32] $Timestamp) {
    $folder = Join-Path $workspace "$Side-pe-$Bits"
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $file = Join-Path $folder 'probe.exe'
    $ini = Join-Path $folder 'probe.ini'
    $state = Join-Path $folder 'probe.sav'
    $bytes = [IO.File]::ReadAllBytes((Join-Path $PeSummaryFixtures "coverage-$Bits.exe"))
    [BitConverter]::GetBytes($Timestamp).CopyTo($bytes, 0x88)
    [IO.File]::WriteAllBytes($file, $bytes)
    [IO.File]::SetLastWriteTimeUtc($file, $openingTime)
    [IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    if ($Side -eq 'reference') {
        $binary = $referencePath
        $arguments = @('/Oh=0', ('"/INI=' + $ini + '"'), ('"/SAV=' + $state + '"'), 'probe.exe')
        $product = 'Hiew 8.63'
    } else {
        $binary = $candidatePath
        $arguments = @('--mode', 'hex', '--kbd-flush', 'off', 'probe.exe')
        $product = 'hiewbie'
    }
    [PromptConsole]::MarkPrimary('H21 summary replay start')
    $editor = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $folder -NoNewWindow -PassThru
    try {
        $machines = [PromptConsole]::ProcessMachines($editor.Handle)
        $machine = if ($machines[0] -eq 0) { $machines[1] } else { $machines[0] }
        $expected = if ($CandidateTarget -eq 'x86_64-pc-windows-msvc') { 0x8664 } else { 0xaa64 }
        if ($Side -eq 'candidate' -and $machine -ne $expected) {
            throw 'The candidate process architecture disagrees with CandidateTarget.'
        }
        $start = Wait-Frame { param($screen) $screen.Contains($product) -and $screen.Contains('probe.exe') } "$Side PE Hex startup"
        if ($Side -eq 'reference' -and $start -match '(?i)demonstration version|personal keyfile|demo version') {
            throw 'The reference reported a demo or missing-key prompt.'
        }
        Press-Key Right
        Press-Key Right
        $before = Wait-Frame { param($screen) ($screen -split '\r?\n')[0] -match '00400002[\u2502|]' } "$Side Hex cursor at offset 2"
        [PromptConsole]::Key(119, 0, 0)
        $summary = Wait-Frame { param($screen) $screen.Contains('Count of sections') } "$Side PE summary"
        $local = Pe-SummaryTime $summary
        $instant = [DateTimeOffset]::FromUnixTimeSeconds($Timestamp)
        $format = 'ddd MMM dd HH:mm:ss yyyy'
        $english = [Globalization.CultureInfo]::GetCultureInfo('en-US')
        if ($local.utc_label -or $local.value -cne $instant.ToLocalTime().ToString($format, $english)) {
            throw "$Side showed an unexpected local timestamp."
        }
        Press-AltF9
        $utcScreen = Wait-Frame { param($screen) $screen -match 'Symbol table[^\r\n]+\u2502\s+UTC\s+' } "$Side labeled UTC timestamp"
        $utc = Pe-SummaryTime $utcScreen
        if ($utc.value -cne $instant.UtcDateTime.ToString($format, $english)) {
            throw "$Side showed an unexpected UTC timestamp."
        }
        Press-AltF9
        $null = Wait-Frame { param($screen) $screen -ceq $summary } "$Side local timestamp restored"
        [PromptConsole]::Key(122, 0, 0)
        $tls = Wait-Frame { param($screen) $screen.Contains('Count of sections') } "$Side stays in summary after absent TLS"

        [PromptConsole]::Key(117, 0, 0)
        $objects = Wait-Frame {
            param($screen)
            $screen.Contains('VirtSize') -and $screen -match '1\s+\.text\s+00001000 00001000 00001000 00000200 E0000020'
        } "$Side section labels and file-backed row"
        $header = ($objects -split '\r?\n') | Where-Object { $_.Contains('VirtSize') } | Select-Object -First 1
        Press-Key Esc
        $null = Wait-Frame { param($screen) $screen.Contains('Count of sections') } "$Side returns to PE summary"
        Press-Key Esc
        $null = Wait-Frame { param($screen) $screen -ceq $before } "$Side restores the exact Hex character frame"
        Press-Key F10
        if (!$editor.WaitForExit(5000) -or $editor.ExitCode -ne 0) { throw "$Side did not exit after H21." }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -cne [Convert]::ToBase64String($bytes) -or
                [IO.File]::GetLastWriteTimeUtc($file) -ne $openingTime) {
            throw "$Side changed the generated PE bytes or timestamp."
        }
        return [ordered]@{
            editor = $Side
            pe_bits = $Bits
            process_machine = ('0x{0:X4}' -f $machine)
            native_process = ($machines[0] -eq 0)
            local = $local
            explicit_utc = $utc
            absent_tls_keeps_summary = $true
            absent_tls_reports_refusal = $tls.Contains('No stored TLS callback is available')
            section_header_columns = [ordered]@{
                number = $header.IndexOf($(if ($Side -eq 'reference') { 'Number' } else { '#' }))
                name = $header.IndexOf('Name')
                virtual_size = $header.IndexOf('VirtSize')
                rva = $header.IndexOf('RVA')
                physical_size = $header.IndexOf('PhysSize')
                offset = $header.IndexOf('Offset')
                flags = $header.IndexOf('Flag')
            }
            section_payload = '1 .text 00001000 00001000 00001000 00000200 E0000020'
            hex_offset_before_and_after = 2
            exact_hex_character_frame_restored = $true
            original_bytes_and_mtime_unchanged = $true
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}

try {
    if ($PeSummaryFixtures) {
        $timestamp = [uint32]1704164645
        $cases = foreach ($bits in 32,64) {
            Replay-PeSummary 'reference' $bits $timestamp
            Replay-PeSummary 'candidate' $bits $timestamp
        }
        [ordered]@{
            schema_version = 1
            scenarios = @('H21')
            reference = 'Registered HIEW 8.63'
            candidate_source_commit = $CandidateCommit
            candidate_target = $CandidateTarget
            windows_build = [Environment]::OSVersion.Version.Build
            console = [ordered]@{ transport = 'Win32 console records'; columns = $geometry[0]; rows = $geometry[1] }
            time_zone = (Get-TimeZone).Id
            fixture_generator = 'tests/fixtures/pe_workflows.rs'
            coff_timestamp_at_88h = $timestamp
            cases = @($cases)
        } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $reportPath -Encoding UTF8
        Write-Output 'WINDOWS REFERENCE REPLAY PASSED'
        return
    }
    if ($BlockPickerOnly) {
        $candidateCase = Replay-BlockPicker 'candidate'
        $cases = @(Replay-BlockPicker 'reference'; $candidateCase)
        [ordered]@{
            schema_version = 1
            scenarios = @('H13')
            reference = 'Registered HIEW 8.63'
            candidate_source_commit = $CandidateCommit
            candidate_target = $CandidateTarget
            windows_build = [Environment]::OSVersion.Version.Build
            console = [ordered]@{ transport = 'Win32 console records'; columns = $geometry[0]; rows = $geometry[1] }
            source_hex = $originalBytes
            destination_ascii = 'OUTPUT'
            marked_offsets_inclusive = @(0, 1)
            cases = $cases
        } | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $reportPath -Encoding UTF8
        Write-Output 'WINDOWS REFERENCE REPLAY PASSED'
        return
    }
    if ($ArgumentsOnly) {
        $cases = @(Replay-Arguments 'reference'; Replay-Arguments 'candidate')
        [ordered]@{
            schema_version = 1
            scenarios = @('H15')
            reference = 'Registered HIEW 8.63'
            candidate_source_commit = $CandidateCommit
            candidate_target = $CandidateTarget
            windows_build = [Environment]::OSVersion.Version.Build
            console = [ordered]@{ transport = 'Win32 console records'; columns = $geometry[0]; rows = $geometry[1] }
            fixture_ascii = $argumentFixture
            cases = $cases
        } | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $reportPath -Encoding UTF8
        Write-Output 'WINDOWS REFERENCE REPLAY PASSED'
        return
    }
    if ($TextDelimitersOnly) {
        $cases = @(Replay-TextDelimiters 'reference'; Replay-TextDelimiters 'candidate')
        [ordered]@{
            schema_version = 1
            scenarios = @('H25')
            reference = 'Registered HIEW 8.63'
            candidate_source_commit = $CandidateCommit
            candidate_target = $CandidateTarget
            windows_build = [Environment]::OSVersion.Version.Build
            console = [ordered]@{ transport = 'Win32 console records'; columns = $geometry[0]; rows = $geometry[1] }
            fixture_initial_bytes = '4F-6E-65-0D-0A-54-77-6F-0D-0A'
            cases = $cases
        } | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $reportPath -Encoding UTF8
        Write-Output 'WINDOWS REFERENCE REPLAY PASSED'
        return
    }
    if ($OffsetHelpOnly) {
        $cases = @(Replay-OffsetHelp 'reference'; Replay-OffsetHelp 'candidate')
        [ordered]@{
            schema_version = 1
            scenarios = @('H18')
            reference_version = '8.63'
            candidate_source_commit = $CandidateCommit
            candidate_target = $CandidateTarget
            windows_build = [Environment]::OSVersion.Version.Build
            console = [ordered]@{ transport = 'Win32 console records'; columns = $geometry[0]; rows = $geometry[1] }
            fixture = '1024 bytes with little-endian 40h, 50h, and 60h pointers at offsets 0h, 4h, and 8h'
            fixture_opening_mtime_utc = '2020-02-04T12:00:00Z'
            cases = $cases
        } | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding UTF8
        Write-Output 'WINDOWS REFERENCE REPLAY PASSED'
        return
    }

    $selection = if ($AccessOnly) { @('discard', 'save-f10', 'read-only') }
        else { @('discard', 'save-escape', 'save-f10') }
    $scenarioIds = if ($AccessOnly) { @('H02', 'H05', 'UX-FRM-01') }
        else { @('H01', 'H02', 'H05') }
    $cases = foreach ($case in $selection) {
        Replay 'reference' $case
        Replay 'candidate' $case
    }
    [ordered]@{
        schema_version = 1
        scenarios = $scenarioIds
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
