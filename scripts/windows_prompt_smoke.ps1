# Run in a dedicated Windows test console. This replaces its clipboard.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole,
    [Parameter(Mandatory = $true)][string] $ExpectedTarget,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64', 'aarch64')][string] $ExpectedMachine,
    [Parameter(Mandatory = $true)][string] $Commit,
    [Parameter(Mandatory = $true)][string] $Inspection,
    [Parameter(Mandatory = $true)][string] $Report,
    [ValidateSet('NativeConsole', 'RawConPTY', 'WindowsTerminal')]
    [string] $TerminalBackend = 'NativeConsole',
    [ValidateSet('Full', 'Windows1809Minimum')]
    [string] $ScenarioProfile = 'Full',
    [string] $VtInputDirectory,
    [string] $ResizeRequestDirectory,
    [switch] $DeviceFixtures,
    # The editor's test program. Its console session test needs a console host
    # that encodes key records for win32-input-mode, as Windows Terminal's does.
    [string] $SessionTests,
    [string] $HostInspectionDirectory,
    [string] $SharedP0Directory
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'An isolated test console is required.' }
if ($Commit -notmatch '^[0-9a-f]{40}$') { throw 'Commit must be a complete lowercase Git object ID.' }
if ($TerminalBackend -eq 'WindowsTerminal' -and !$env:WT_SESSION) {
    throw 'Windows Terminal evidence requires a live WT_SESSION.'
}
if ($SessionTests) {
    if ($TerminalBackend -ne 'WindowsTerminal') {
        throw 'The console session test requires Windows Terminal.'
    }
    $SessionTests = (Resolve-Path -LiteralPath $SessionTests).Path
}
if ($ScenarioProfile -eq 'Windows1809Minimum') {
    if ($TerminalBackend -ne 'RawConPTY') {
        throw 'The Windows 1809 minimum profile requires raw ConPTY.'
    }
    if ($VtInputDirectory) {
        throw 'Windows 1809 ConPTY cannot preserve bracketed-paste framing.'
    }
    if (!$ResizeRequestDirectory) {
        throw 'The Windows 1809 minimum profile requires ConPTY resize coordination.'
    }
    if ([Environment]::OSVersion.Version.Build -ne 17763) {
        throw 'The Windows 1809 minimum profile requires OS build 17763.'
    }
}
$Binary = (Resolve-Path -LiteralPath $Binary).Path
$Inspection = (Resolve-Path -LiteralPath $Inspection).Path
$Report = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$inspectionRecord = Get-Content -LiteralPath $Inspection -Raw | ConvertFrom-Json
$binaryHash = (Get-FileHash -LiteralPath $Binary).Hash.ToLowerInvariant()
if ($inspectionRecord.identity.target -ne $ExpectedTarget -or
        $inspectionRecord.identity.source_commit -ne $Commit -or
        $inspectionRecord.identity.sha256 -ne $binaryHash -or
        $inspectionRecord.metadata.machine -ne $ExpectedMachine) {
    throw 'PE inspection identity does not match the candidate under test.'
}

$hostInspection = 'not_run'
if ($HostInspectionDirectory) {
    & (Join-Path $PSScriptRoot 'windows_host_inspection.ps1') -Binary $Binary -Fixtures $HostInspectionDirectory
    $hostInspection = 'passed'
}

. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')

$initialDimensions = [PromptConsole]::Dimensions()
if ($initialDimensions[0] -ne 80 -or $initialDimensions[1] -ne 25) {
    throw "The Windows console suite requires 80x25 cells; saw $($initialDimensions[0])x$($initialDimensions[1])."
}

function Send-Key([ConsoleKey] $Key, [int] $Text = 0, [int] $Flags = 0) {
    [PromptConsole]::Key([uint16] $Key, $Text, $Flags)
}
function Send-HostKey([ConsoleKey] $Key, [int] $Flags = 0) {
    if ($TerminalBackend -ne 'WindowsTerminal') {
        throw 'Host-delivered input requires Windows Terminal.'
    }
    [PromptConsole]::PhysicalKey([uint16] $Key, $Flags)
}
# Presses and releases each key in turn with one call, as SendKeys does.
function Send-HostKeys([ConsoleKey[]] $Keys) {
    if ($TerminalBackend -ne 'WindowsTerminal') {
        throw 'Host-delivered input requires Windows Terminal.'
    }
    [PromptConsole]::PhysicalKeys([uint16[]] $Keys)
}
# The shell reads the console input after the editor. Keys that the editor got,
# such as the release of its last key, must not wait there.
function Assert-NoShellInput([string] $LastKey) {
    $pending = [PromptConsole]::PendingInput()
    if ($pending) { throw "After $LastKey the shell would read '$pending'." }
}
# The line that cmd.exe reads now, after Enter follows the waiting keys.
function Read-ShellLine {
    Send-Key Enter 13
    $line = & cmd.exe /d /v:on /c 'set /p line=& echo [!line!]'
    if ($LASTEXITCODE -ne 0) { throw "cmd.exe could not read a line: $LASTEXITCODE" }
    return [string] $line
}
function Send-MouseClick([int] $X, [int] $Y, [uint32] $Button = 1) {
    [PromptConsole]::Mouse($X, $Y, $Button, 0, 0)
    [PromptConsole]::Mouse($X, $Y, 0, 0, 0)
}
function Send-MouseDrag([int] $StartX, [int] $StartY, [int] $EndX, [int] $EndY) {
    [PromptConsole]::Mouse($StartX, $StartY, 1, 0, 0)
    [PromptConsole]::Mouse($EndX, $EndY, 1, 0, 1)
    [PromptConsole]::Mouse($EndX, $EndY, 0, 0, 0)
}
function Send-MouseWheel([int] $X, [int] $Y, [int] $Delta) {
    [PromptConsole]::MouseWheel($X, $Y, $Delta)
}
function Expect-Screen([string] $Marker, [string] $Absent = '', [int] $Seconds = 15) {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($editor.HasExited) { throw "Editor exited before showing '$Marker'." }
        $frame = [PromptConsole]::Screen()
        if ($frame.Contains($Marker) -and (!$Absent -or !$frame.Contains($Absent))) { return }
        Start-Sleep -Milliseconds 40
    } while ($deadline.Elapsed.TotalSeconds -lt $Seconds)
    throw ("Timed out waiting for '{0}' (without '{1}').{2}{3}" -f $Marker, $Absent, $newline, $frame)
}
# With the keyboard flush on, the editor drops the keys that arrive before it
# has drawn the last one, so a key right after a burst can need another press.
function Send-KeyUntil([string] $Marker, [ConsoleKey] $Key, [int] $Flags = 0) {
    foreach ($attempt in 1..5) {
        Send-Key $Key 0 $Flags
        $deadline = [Diagnostics.Stopwatch]::StartNew()
        while ($deadline.Elapsed.TotalSeconds -lt 3) {
            if ([PromptConsole]::Screen().Contains($Marker)) { return }
            Start-Sleep -Milliseconds 40
        }
    }
    Expect-Screen $Marker
}
function Expect-Caret([string] $Position) {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        $actual = [PromptConsole]::Caret()
        if ($actual -eq $Position) { return }
        Start-Sleep -Milliseconds 40
    } while ($deadline.Elapsed.TotalSeconds -lt 15)
    throw "Timed out waiting for caret $Position. Saw $actual."
}
# After a save or a reload the editor or a scanner of the system can still have
# the file open for a moment.
function Read-Fixture {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        try { return ,[IO.File]::ReadAllBytes($file) } catch [IO.IOException] {
            if ($deadline.Elapsed.TotalSeconds -ge 5) { throw }
        }
        Start-Sleep -Milliseconds 40
    }
}
function Assert-Bytes([byte[]] $Expected) {
    if ([Convert]::ToBase64String((Read-Fixture)) -ne
        [Convert]::ToBase64String($Expected)) { throw 'Unexpected fixture bytes.' }
}
function Assert-Unchanged {
    if ($LogicalLength) {
        if ((Get-FileHash -LiteralPath $file).Hash -ne $sourceHash) {
            throw 'Unexpected bytes in the zero-extended fixture.'
        }
    } else {
        Assert-Bytes $Bytes
    }
    if ([IO.File]::GetLastWriteTimeUtc($file) -ne $stamp) { throw 'Fixture timestamp changed.' }
}
function Assert-NativeEditor([Diagnostics.Process] $Process) {
    $machines = [PromptConsole]::ProcessMachines($Process.Handle)
    $expected = if ($ExpectedMachine -eq 'x86_64') { 0x8664 } else { 0xAA64 }
    if ($machines[1] -ne $expected) {
        throw ('Editor native machine 0x{0:X4} does not match expected {1}.' -f
            $machines[1], $ExpectedMachine)
    }
    if ($machines[0] -ne 0) {
        throw ('Editor is emulated (process machine 0x{0:X4}, native machine 0x{1:X4}).' -f
            $machines[0], $machines[1])
    }
    if ($null -eq $script:architectureProof) {
        $script:architectureProof = [ordered]@{
            expected = $ExpectedMachine
            process_machine = ('0x{0:X4}' -f $machines[0])
            native_machine = ('0x{0:X4}' -f $machines[1])
            native_process = $true
        }
    }
}
function Register-Scenario([string] $Name, [string] $Status,
        [Diagnostics.Stopwatch] $Timer, [string] $Error = '') {
    $entry = [ordered]@{
        name = $Name
        status = $Status
        duration_ms = [long] $Timer.Elapsed.TotalMilliseconds
    }
    if ($Error) { $entry.error = $Error }
    $script:scenarioResults.Add([pscustomobject] $entry)
}
function Invoke-Check([string] $Name, [scriptblock] $Check) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    try {
        & $Check
        Register-Scenario $Name 'passed' $timer
    } catch {
        Register-Scenario $Name 'failed' $timer $_.Exception.GetBaseException().Message
        throw
    }
}
function Request-Resize([int] $Columns, [int] $Rows) {
    if (!$ResizeRequestDirectory) { throw 'This scenario requires ConPTY resize coordination.' }
    $number = $script:resizeRequestNumber++
    $path = Join-Path $ResizeRequestDirectory "resize-${number}.txt"
    [IO.File]::WriteAllText("$path.tmp", "${Columns}x${Rows}", [Text.Encoding]::ASCII)
    [IO.File]::Move("$path.tmp", $path)
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        $size = [PromptConsole]::Dimensions()
        if ($size[0] -eq $Columns -and $size[1] -eq $Rows) { return }
        Start-Sleep -Milliseconds 40
    } while ($deadline.Elapsed.TotalSeconds -lt 15)
    throw "ConPTY did not resize to ${Columns}x${Rows}."
}
function Exercise([string] $Name, [byte[]] $Bytes, [scriptblock] $Scenario, [byte[]] $SavedBytes = $null,
        [switch] $DefaultStartup, [string] $HexOptions = '', [long] $LogicalLength = 0,
        [string] $FixtureDirectory = '', [switch] $Reopen) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $outcome = 'failed'
    $failure = ''
    $fixtureRoot = if ($FixtureDirectory) { $FixtureDirectory } else { $root }
    $file = Join-Path $fixtureRoot $Name
    if ($Reopen) { Assert-Bytes $Bytes } else { [IO.File]::WriteAllBytes($file, $Bytes) }
    if ($LogicalLength) {
        $stream = [IO.File]::OpenWrite($file)
        try { $stream.SetLength($LogicalLength) } finally { $stream.Dispose() }
        $sourceHash = (Get-FileHash -LiteralPath $file).Hash
    }
    $stamp = [IO.File]::GetLastWriteTimeUtc($file)
    $inheritedInputMode = [PromptConsole]::InputMode()
    # Shrinking to 64x20 can scroll the top of the primary buffer off screen
    # when previous PASS lines put the cursor near the bottom. Keep a distinct
    # marker for this launch in a row visible throughout all three resizes.
    $primary = "HIEWBIE PROMPT TEST CONSOLE $($script:scenarioResults.Count)."
    $middleRow = [int][Math]::Floor([PromptConsole]::Dimensions()[1] / 2)
    [PromptConsole]::MarkPrimary($primary, $middleRow)
    if (![PromptConsole]::Screen().Contains($primary)) { throw 'Unable to mark primary console.' }
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Binary
    $start.Arguments = if ($DefaultStartup) { $Name } else { "--mode hex $HexOptions $Name" }
    $start.WorkingDirectory = $fixtureRoot
    $start.UseShellExecute = $false
    $editor = [Diagnostics.Process]::Start($start)
    try {
        Assert-NativeEditor $editor
        # The 80-column title cuts a name longer than 15 cells to 14 and a mark.
        Expect-Screen ($Name.Substring(0, [Math]::Min($Name.Length, 14)))
        & $Scenario
        Send-Key F10 # F10
        if (!$editor.WaitForExit(15000)) { throw 'Editor did not exit.' }
        if ($editor.ExitCode -ne 0) { throw "Editor exited with $($editor.ExitCode)." }
        Assert-NoShellInput 'F10'
        if ([PromptConsole]::InputMode() -ne $inheritedInputMode) { throw 'Console input mode was not restored.' }
        if (![PromptConsole]::Screen().Contains($primary)) { throw 'Primary console buffer was not restored.' }
        if ($null -eq $SavedBytes) { Assert-Unchanged } else { Assert-Bytes $SavedBytes }
        $outcome = 'passed'
    } catch {
        $failure = $_.Exception.GetBaseException().Message
        throw
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
        Register-Scenario $Name $outcome $timer $failure
    }
    Write-Output "PASS $Name"
}
function Send-VtFixture([int] $Number, [string] $Text) {
    $path = Join-Path $VtInputDirectory "input-${Number}.bin"
    [IO.File]::WriteAllBytes("$path.tmp", [Text.Encoding]::UTF8.GetBytes($Text))
    [IO.File]::Move("$path.tmp", $path)
}
function Check-KeyReport {
    $inheritedInputMode = [PromptConsole]::InputMode()
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Binary
    $start.Arguments = '--key-report'
    $start.WorkingDirectory = $root
    $start.UseShellExecute = $false
    $editor = [Diagnostics.Process]::Start($start)
    try {
        Assert-NativeEditor $editor
        Expect-Screen 'Windows console input with VT'
        $esc = [string][char]27
        $privateText = [string][char]0xE9
        $privatePaste = 'private-paste-fixture'
        Send-VtFixture 6 ($privateText + $esc + '[99~' + $esc + '[200~' + $privatePaste +
            $esc + '[99~' + $esc + '[201~' +
            $esc + '[1;3R' + $esc + 'p')
        Expect-Screen "modifiers=KeyModifiers(ALT)"
        Send-Key Escape 27
        Send-Key Escape 27
        if (!$editor.WaitForExit(15000)) { throw 'Key report did not exit.' }
        if ($editor.ExitCode -ne 0) { throw "Key report exited with $($editor.ExitCode)." }
        Assert-NoShellInput 'Esc'
        $report = [PromptConsole]::Screen().Replace($newline, '')
        foreach ($entry in @('VT bytes 1B 5B 31 3B 33 52', 'VT bytes 1B 70',
                'unknown VT sequence (content omitted)',
                'text key (content omitted)', 'bracketed paste (content omitted)')) {
            if (!$report.Contains($entry)) { throw "Key report lacks '$entry'. $report" }
        }
        if ($report.Contains($privateText) -or $report.Contains($privatePaste) -or
                $report.Contains('VT bytes C3 A9') -or $report.Contains('VT bytes 1B 5B 39 39 7E')) {
            throw 'Key report exposed private input.'
        }
        if ([PromptConsole]::InputMode() -ne $inheritedInputMode) {
            throw 'Key report did not restore the original console input mode.'
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
    Write-Output 'PASS VT KEY REPORT'
}
# Send a key to the key report, and wait until the report has it.
function Send-ReportedKey([ConsoleKey] $Key, [int] $Flags, [string] $Name) {
    Send-HostKey $Key $Flags
    $modifiers, $code = if ($Name.Contains(' ')) { $Name -split ' ', 2 } else { '0x0', $Name }
    Expect-Screen "key code=$code modifiers=KeyModifiers($modifiers) kind=Press"
    $script:receivedKeys.Add($Name)
}
function Check-WindowsTerminalModifiedKey {
    $inheritedInputMode = [PromptConsole]::InputMode()
    $primary = 'HIEWBIE WINDOWS TERMINAL KEY REPORT'
    [PromptConsole]::MarkPrimary($primary)
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Binary
    $start.Arguments = '--key-report'
    $start.WorkingDirectory = $root
    $start.UseShellExecute = $false
    $editor = [Diagnostics.Process]::Start($start)
    try {
        Assert-NativeEditor $editor
        Expect-Screen 'Windows console input with VT'
        Send-HostKey F3 $alt
        Expect-Screen 'key code=F(3) modifiers=KeyModifiers(ALT)'
        # Windows Terminal drops a modifier that is pressed alone unless the
        # editor asks for whole key records.
        Expect-Screen 'Windows console input with VT and win32-input-mode'
        Expect-Screen 'console modifier press held=KeyModifiers(ALT)'
        $script:receivedKeys.Add('ALT F(3)')
        Send-ReportedKey F7 $shift 'SHIFT F(7)'
        Send-ReportedKey F7 $control 'CONTROL F(7)'
        Send-ReportedKey P $alt "ALT Char('p')"
        Send-ReportedKey Insert 0 'Insert'
        # Windows Terminal switches to the full screen with F11 and back.
        Send-HostKey F11
        Start-Sleep -Milliseconds 500
        Send-HostKey F11
        Start-Sleep -Milliseconds 500
        Send-ReportedKey F8 $control 'CONTROL F(8)'
        # A key that the terminal takes can still send its release.
        if ([PromptConsole]::Screen().Contains('key code=F(11) modifiers=KeyModifiers(0x0) kind=Press')) {
            $script:receivedKeys.Add('F(11)')
        }
        Send-HostKey Escape
        Expect-Screen 'key code=Esc'
        # A window that takes the focus for a moment, and the Alt that brings the
        # terminal back, start the count of two Escs again.
        for ($press = 0; $press -lt 3 -and !$editor.HasExited; $press++) {
            Send-HostKey Escape
            [void]$editor.WaitForExit(5000)
        }
        if (!$editor.HasExited) {
            throw "Windows Terminal key report did not exit:`n$([PromptConsole]::Screen())"
        }
        if ($editor.ExitCode -ne 0) {
            throw "Windows Terminal key report exited with $($editor.ExitCode)."
        }
        Assert-NoShellInput 'Esc'
        if ([PromptConsole]::InputMode() -ne $inheritedInputMode) {
            throw 'Windows Terminal key report did not restore the input mode.'
        }
        # The printed report can be longer than the window. It then scrolls the
        # marker out, but the live view with its instructions must be gone.
        $screen = [PromptConsole]::Screen()
        $scrolled = $screen.Contains('key code=Esc') -and !$screen.Contains('Press a test key')
        if (!$screen.Contains($primary) -and !$scrolled) {
            throw "Windows Terminal key report did not restore the primary screen:`n$screen"
        }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}
function Check-WindowsTerminalHostInput {
    $Host.UI.RawUI.WindowTitle = [PromptConsole]::TerminalTitle
    Exercise 'host-input.bin' ([byte[]](65,66,67)) {
        Send-Key F4; Send-Key F2
        Send-Key F7; Send-Key Tab 9
        Expect-Screen 'Forward'
        [PromptConsole]::Clipboard('wt-host-paste')
        Send-HostKey V $control
        Expect-Screen 'wt-host-paste'
        # Windows Terminal removes the escape character itself, so this is text
        # and not F10.
        [PromptConsole]::Clipboard([string][char]27 + '[21~')
        Send-HostKey V $control
        Expect-Screen 'wt-host-paste[21~'
        Send-Key Escape 27
        Expect-Screen 'host-input.bin' 'Forward'
        Assert-Unchanged
    }
    # Alt goes down in the terminal and up in another window, as with Alt+Tab.
    # The function bar must not keep the Alt layer, and Esc must stay Esc.
    Exercise 'alt-tab.bin' ([byte[]](65,66,67)) {
        [PromptConsole]::PressAlt()
        try { Expect-Screen 'Global' 'Files' } finally { [PromptConsole]::ReleaseAltInAnotherWindow() }
        Expect-Screen 'Files' 'Global'
        Send-HostKey F7
        Expect-Screen 'Forward'
        [PromptConsole]::PressAlt()
        Start-Sleep -Milliseconds 300
        [PromptConsole]::ReleaseAltInAnotherWindow()
        Send-HostKey Escape
        Expect-Screen 'alt-tab.bin' 'Forward'
        Assert-Unchanged
    }
    Invoke-Check 'windows-terminal-modified-key' { Check-WindowsTerminalModifiedKey }
    Invoke-Check 'windows-terminal-exit-key-typeahead' { Check-WindowsTerminalExitKey }
    if ($SessionTests) {
        Invoke-Check 'windows-terminal-encoded-keys-after-exit' { Check-EncodedKeysAfterExit }
    }
}
# SendKeys presses and releases F10 with one call, and the typist goes on with
# x for the shell. Windows Terminal encodes the keys for the editor while it
# runs. The shell must read x and nothing of F10.
function Check-WindowsTerminalExitKey {
    $inheritedInputMode = [PromptConsole]::InputMode()
    $name = 'exit-key.bin'
    [IO.File]::WriteAllBytes((Join-Path $root $name), [byte[]](65, 66, 67))
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Binary
    $start.Arguments = "--mode hex $name"
    $start.WorkingDirectory = $root
    $start.UseShellExecute = $false
    $editor = [Diagnostics.Process]::Start($start)
    try {
        Assert-NativeEditor $editor
        Expect-Screen $name
        Send-HostKeys @([ConsoleKey]::F10, [ConsoleKey]::X)
        if (!$editor.WaitForExit(15000)) { throw 'The editor did not exit on F10.' }
        if ($editor.ExitCode -ne 0) { throw "The editor exited with $($editor.ExitCode)." }
        if ([PromptConsole]::InputMode() -ne $inheritedInputMode) {
            throw 'The editor did not restore the input mode.'
        }
        # The x can arrive after the editor has gone.
        $deadline = [Diagnostics.Stopwatch]::StartNew()
        while (![PromptConsole]::PendingInput() -and $deadline.Elapsed.TotalSeconds -lt 5) {
            Start-Sleep -Milliseconds 40
        }
        $pending = [PromptConsole]::PendingInput()
        if ($pending -cne 'x') { throw "After F10 and x the shell would read '$pending'." }
        $line = Read-ShellLine
        if ($line -cne '[x]') { throw "After F10 and x the shell read '$line'." }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
}
# The test gives F10 and x to the editor with one write, then fails while the
# editor has read part of the encoded release. Each time the shell reads x.
function Check-EncodedKeysAfterExit {
    $report = Join-Path $root 'encoded-keys-after-exit.txt'
    $env:HIEWBIE_TEST_SHELL_INPUT_REPORT = $report
    try {
        & $SessionTests --ignored --exact `
            terminal::windows_session_tests::no_win32_input_mode_record_reaches_the_shell_after_exit `
            --color never
        if ($LASTEXITCODE -ne 0) { throw "The console session test exited with $LASTEXITCODE." }
    } finally {
        Remove-Item Env:HIEWBIE_TEST_SHELL_INPUT_REPORT -ErrorAction SilentlyContinue
    }
    if (!(Test-Path -LiteralPath $report -PathType Leaf) -or
            [IO.File]::ReadAllText($report) -cne "passed`n") {
        throw 'The console session test did not report completion.'
    }
}
function Exercise-FilePicker {
    $name = 'picked-Ž.bin'
    $bytes = [Text.Encoding]::ASCII.GetBytes('PICKED-FILE')
    $path = Join-Path $root $name
    [IO.File]::WriteAllBytes($path, $bytes)
    $stamp = [IO.File]::GetLastWriteTimeUtc($path)
    $inheritedInputMode = [PromptConsole]::InputMode()
    $primary = 'HIEWBIE FILE PICKER CONSOLE'
    [PromptConsole]::MarkPrimary($primary)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $outcome = 'failed'
    $failure = ''
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Binary
    $start.WorkingDirectory = $root
    $start.UseShellExecute = $false
    $editor = [Diagnostics.Process]::Start($start)
    try {
        Assert-NativeEditor $editor
        Expect-Screen '>UP---DIR<'
        Send-Key DownArrow
        Send-Key DownArrow
        Send-Key Enter 13
        Expect-Screen 'PICKED-FILE'
        Send-Key F9
        Expect-Screen '>UP---DIR<'
        Send-Key G 7 $control
        Expect-Screen '[FileList]'
        Expect-Screen 'Edit the filename mask'
        for ($row = 0; $row -lt 8; $row++) { Send-Key DownArrow }
        Send-Key Spacebar 32
        Expect-Screen 'Enter filter' '[FileList]'
        Send-Key PageUp
        [PromptConsole]::Clipboard('*.bin')
        Send-Key V 22 $control
        Expect-Screen '*.bin'
        Send-Key Enter 13
        Expect-Screen '>UP---DIR<' 'Enter filter'

        Send-Key F10; Send-Key PageUp
        [PromptConsole]::Clipboard('*.txt')
        Send-Key V 22 $control
        Expect-Screen '*.txt'
        Send-Key LeftArrow
        Expect-Caret '24,12'
        Send-Key G 7 $control
        Expect-Screen '[GetStringPattern]'
        [PromptConsole]::Clipboard('blocked-mask')
        Send-Key V 22 $control
        [PromptConsole]::Clipboard([string][char]13 + [char]27 + '[21~')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen '*.txt' 'blocked-mask'
        Expect-Screen 'Enter filter' '[GetStringPattern]'
        Expect-Caret '24,12'
        Send-Key PageDown
        Expect-Screen 'History' '1Help'
        Send-Key G 7 $control; Send-Key F1
        Expect-Screen 'History' '[GetStringPattern]'
        Send-Key Escape 27
        Expect-Screen '*.txt' 'History'
        Expect-Caret '24,12'
        Send-Key Escape 27
        Expect-Screen '*.bin' 'Enter filter'

        Send-Key G 7 $control
        Expect-Screen '[FileList]'
        for ($row = 0; $row -lt 11; $row++) { Send-Key DownArrow }
        Send-Key Spacebar 32
        Expect-Screen ' Devices ' '[FileList]'
        Send-Key F3
        Expect-Screen 'Open Device' '[FileList]'
        [PromptConsole]::Clipboard('draft-device')
        Send-Key V 22 $control
        Expect-Screen 'draft-device'
        Send-Key LeftArrow
        Expect-Caret '24,9'
        Send-Key G 7 $control
        Expect-Screen '[Device path]'
        [PromptConsole]::Clipboard('blocked-device')
        Send-Key V 22 $control
        Send-Key Escape 27
        Expect-Screen 'draft-device' 'blocked-device'
        Expect-Caret '24,9'
        Send-Key U 21 $control
        Send-Key F3
        Expect-Screen 'Enter an explicit native device path'
        Send-Key G 7 $control
        Expect-Screen '[Device path]'
        Send-Key Spacebar 32
        Expect-Screen 'Enter an explicit native device path' '[Device path]'
        Send-Key Escape 27
        Expect-Screen ' Devices ' 'Open Device'
        Send-Key Escape 27
        Expect-Screen '*.bin' ' Devices '

        Send-Key F9
        Expect-Screen 'Mode  Offset'
        Send-Key Escape 27
        Expect-Screen $name 'Mode  Offset'
        Send-Key F10
        if (!$editor.WaitForExit(15000)) { throw 'Editor did not exit after Files and History.' }
        if ($editor.ExitCode -ne 0) { throw "Editor exited with $($editor.ExitCode)." }
        Assert-NoShellInput 'F10'
        if ([PromptConsole]::InputMode() -ne $inheritedInputMode) {
            throw 'Files and History did not restore the console input mode.'
        }
        if (![PromptConsole]::Screen().Contains($primary)) {
            throw 'Files and History did not restore the primary console buffer.'
        }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($path)) -ne
                [Convert]::ToBase64String($bytes) -or
                [IO.File]::GetLastWriteTimeUtc($path) -ne $stamp) {
            throw 'Files and History changed the Unicode-path fixture.'
        }
        $outcome = 'passed'
    } catch {
        $failure = $_.Exception.GetBaseException().Message
        throw
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
        Register-Scenario 'files-history-unicode-path' $outcome $timer $failure
    }
    Write-Output 'PASS files-history-unicode-path'
}
function Reject-ControlPaste {
    [PromptConsole]::Clipboard([string][char]13 + [char]27 + '[21~')
    Send-Key V 22 $control # Ctrl+V
    Expect-Screen 'Paste contains control characters'
}
function Check-FieldHelp([string] $Topic, [string] $Draft, [switch] $Legacy) {
    if ($Legacy) { Send-Key G 7 $control } else { Send-Key F1 }
    Expect-Screen $Topic
    [PromptConsole]::Clipboard('unexpected clipboard text')
    Send-Key V 22 $control
    Send-Key Escape 27
    Expect-Screen $Draft $Topic
    if ([PromptConsole]::Screen().Contains('unexpected clipboard text')) {
        throw 'Nested Help accepted clipboard text.'
    }
}

$newline = [Environment]::NewLine
$control = 8
$alt = 2
$shift = 16
$script:scenarioResults = New-Object 'Collections.Generic.List[object]'
$script:architectureProof = $null
$script:resizeRequestNumber = 0
$script:receivedKeys = New-Object 'Collections.Generic.List[string]'
$suiteStarted = [DateTime]::UtcNow
$suiteTimer = [Diagnostics.Stopwatch]::StartNew()
$suiteStatus = 'failed'
$suiteError = ''
$root = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-prompts-' + [Guid]::NewGuid())
[IO.Directory]::CreateDirectory($root) | Out-Null
try {
    Exercise 'default-text.bin' ([byte[]](0, 144, 65, 66, 67)) {
        Expect-Screen 'LnFeed' 'PutBlk'
    } -DefaultStartup
    $nesBytes = New-Object byte[] (16 + 32768 + 8192)
    [Array]::Copy([Text.Encoding]::ASCII.GetBytes('NES'), 0, $nesBytes, 0, 3)
    $nesBytes[3] = 0x1A
    $nesBytes[4] = 2; $nesBytes[5] = 1; $nesBytes[6] = 1; $nesBytes[7] = 8
    for ($index = 16; $index -lt (16 + 32768); $index++) { $nesBytes[$index] = 0xEA }
    $nesBytes[16 + 0x4100] = 0x20; $nesBytes[16 + 0x4101] = 0x10; $nesBytes[16 + 0x4102] = 0xC1
    $nesBytes[16 + 0x4110] = 0x60
    [Array]::Copy([Text.Encoding]::ASCII.GetBytes('HB263NES'), 0, $nesBytes, 0x4410, 8)
    [Array]::Copy([Text.Encoding]::ASCII.GetBytes('HELLO'), 0, $nesBytes, 0x4510, 5)
    $nesBytes[0x4515] = 0
    $nesBytes[0x4C30] = 0
    $nesBytes[0x4C31] = 0xC5
    $nesBytes[16 + 32768 - 4] = 0x00; $nesBytes[16 + 32768 - 3] = 0xC1
    $chrStart = 16 + 32768
    for ($row = 0; $row -lt 8; $row++) {
        $nesBytes[$chrStart + $row] = 0xF0
        $nesBytes[$chrStart + 8 + $row] = 0x0F
    }
    $nesSaved = [byte[]] $nesBytes.Clone()
    $nesSaved[$chrStart + 8] = 0x8F
    $nesRoot = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-nes-' + [Guid]::NewGuid())
    # The plugin is all the NES support there is. The editor loads it from the
    # extension directory of a configuration that only these scenarios use.
    $nesExtensions = Join-Path $nesRoot 'config\hiewbie\extensions'
    $null = [IO.Directory]::CreateDirectory($nesExtensions)
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\plugins\nes-cartridge\nes-cartridge.hxe') `
        -Destination $nesExtensions
    $userConfiguration = $env:APPDATA
    $env:APPDATA = Join-Path $nesRoot 'config'
    Exercise 'nes-cartridge.nes' $nesBytes {
        Send-Key F8
        Expect-Screen 'NES 2.0 cartridge'
        Expect-Screen '0000800C   $C100' 'F5  Reset'
        Send-Key F2
        Expect-Screen 'Flags 6'
        Send-Key DownArrow
        Expect-Screen '2Flags' 'Flags 6'
        Send-Key F3
        Expect-Screen '0000000F: Default expansion device'
        Send-Key Escape 27
        Expect-Screen '2Flags' 'Default expansion device'
        Send-Key F5
        Expect-Screen '.0000C100:  20 10 C1' 'JSR         $C110'
        Send-Key Enter 13
        Expect-Screen '2A03'
        Expect-Screen 'JSR         $C110'
        Send-Key D1 49
        Expect-Screen 'RTS'
        Send-Key D0 48
        Expect-Screen 'JSR         $C110'
        Send-Key F8
        Expect-Screen '2Flags'
        Send-Key F6
        Expect-Screen 'PRG bank  Offset'
        Send-Key F7
        Expect-Screen 'NES CHR tiles'
        Send-Key D3 51
        Expect-Screen 'Review pixel (0,0): 1 -> 3'
        Send-Key Escape 27
        Expect-Screen 'NES CHR tiles' 'Review pixel'
        Assert-Unchanged
        Send-Key D3 51
        Expect-Screen 'Review pixel (0,0): 1 -> 3'
        Send-Key Enter 13
        Expect-Screen 'NES edit staged'
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'Quit' 'EDITMODE'
        Assert-Bytes $nesSaved
    } -SavedBytes $nesSaved -FixtureDirectory $nesRoot
    Exercise 'nes-read-only.nes' $nesSaved {
        Send-Key F8
        Expect-Screen 'NES 2.0 cartridge'
        Send-Key F7
        Expect-Screen 'NES CHR tiles'
        # Every extension edit is refused before its review.
        Send-Key D1 49
        Expect-Screen 'the document is open read-only' 'Review pixel'
        Assert-Unchanged
        Send-Key Escape 27
        Expect-Screen 'NES CHR tiles' 'the document is open read-only'
        Send-Key Escape 27
        Expect-Screen '2Flags' 'NES CHR tiles'
        Send-Key Escape 27
        Expect-Screen 'Quit' '2Flags'
    } -HexOptions '--read-only' -FixtureDirectory $nesRoot
    $nesProfile = @'
{"version":1,"name":"NES console test","identity":{
"mapper":0,"prg_rom_bytes":32768,"chr_rom_bytes":8192,
"marker_bank":1,"marker_offset":1024,"marker_bytes":[72,66,50,54,51,78,69,83]},
"resources":[
{"name":"pointers","prg_bank":1,"bank_offset":3104,"kind":{"type":"pointer_table","entries":1}},
{"name":"message","prg_bank":1,"bank_offset":1280,"kind":{"type":"text","length":6}}
]}
'@
    [IO.File]::WriteAllText((Join-Path $nesRoot 'assets.json'), $nesProfile, [Text.Encoding]::ASCII)
    $assetSaved = [byte[]] $nesSaved.Clone()
    $assetSaved[0x4511] = 0x41
    Exercise 'nes-assets.nes' $nesSaved {
        Send-Key F8
        Expect-Screen 'NES 2.0 cartridge'
        Send-Key F9
        Expect-Screen 'NES assets'
        Send-Key L 108
        Expect-Screen 'JSON file name'
        [PromptConsole]::Clipboard('assets.json')
        Send-Key V 22 $control
        Expect-Screen 'assets.json'
        Send-Key Enter 13
        Expect-Screen 'Asset 1/2' 'JSON file name'
        Send-Key Enter 13
        Expect-Screen '00004C30   $C500'
        Send-Key Enter 13
        Expect-Screen 'HELLO' 'NES assets'
        Send-Key F8
        Expect-Screen 'NES 2.0 cartridge'
        Send-Key F9
        Expect-Screen 'Asset 1/2'
        Send-Key DownArrow
        Expect-Screen 'Asset 2/2'
        Send-Key Enter 13
        Expect-Screen 'HELLO'
        Send-Key RightArrow
        Expect-Screen '00004511'
        Send-Key F3
        Expect-Screen 'Resource byte'
        [PromptConsole]::Clipboard('41')
        Send-Key V 22 $control
        Expect-Screen '00004511: 41'
        Send-Key Enter 13
        Expect-Screen '00004511: 45 -> 41'
        Assert-Unchanged
        Send-Key Enter 13
        Expect-Screen 'NES edit staged'
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'Quit' 'EDITMODE'
        Assert-Bytes $assetSaved
    } -SavedBytes $assetSaved -FixtureDirectory $nesRoot
    $uxBytes = New-Object byte[] (16 + 3 * 16384)
    [Array]::Copy($nesBytes, 0, $uxBytes, 0, 4)
    $uxBytes[4] = 3
    $uxBytes[6] = 0x20
    $uxBytes[$uxBytes.Length - 5] = 0x80
    $uxBytes[0x4010] = 0xA9
    $uxBytes[0x4011] = 0x42
    Exercise 'nes-uxrom.nes' $uxBytes {
        Send-Key F8
        Expect-Screen 'iNES cartridge'
        Send-Key F6
        Expect-Screen 'CPU $8000-BFFF'
        Expect-Screen 'PRG    -    unresolved'
        Send-Key P 112
        Expect-Screen 'PRG    0    selected'
        Send-Key P 112
        Expect-Screen 'PRG    1    selected'
        Send-Key D1 49
        Expect-Screen 'A9 42 00' 'LDA         #$42'
        Send-Key Enter 13
        Expect-Screen 'LDA         #$42'
    } -FixtureDirectory $nesRoot
    $cnBytes = New-Object byte[] ($nesBytes.Length + 8192)
    [Array]::Copy($nesBytes, $cnBytes, $nesBytes.Length)
    $cnBytes[5] = 2
    $cnBytes[6] = 0x30
    Exercise 'nes-cnrom.nes' $cnBytes {
        Send-Key F8
        Expect-Screen 'NES 2.0 cartridge'
        Send-Key F7
        Expect-Screen 'Select a CNROM CHR bank'
        Send-Key C 99
        Expect-Screen 'FO 00008010'
        Send-Key C 99
        Expect-Screen 'FO 0000A010'
        Send-Key DownArrow
        Expect-Screen 'H 0000A019'
        Send-Key H 104
        Expect-Screen '0000A019' 'NES CHR tiles'
    } -FixtureDirectory $nesRoot
    $env:APPDATA = $userConfiguration
    $workflowSaved = [byte[]](0x90,0x04,0x90,0x90,0x90,0x90,0xC3,0x5A)
    Exercise 'workflow.bin' ([byte[]](0xEB,0x04,0x90,0x90,0x90,0x90,0xC3,0x5A)) {
        Send-Key F4; Send-Key F1
        Expect-Screen 'LnFeed' 'PutBlk'
        Send-Key F4; Send-Key F2
        Expect-Screen 'PutBlk' 'LnFeed'
        Send-Key F5; Send-Key D0 48; Send-Key Enter 13
        Expect-Screen '00000000'
        Send-Key F5; Send-Key D4 52; Send-Key Escape 27
        Expect-Screen '00000000'
        Send-Key F4; Send-Key F3
        Expect-Screen 'jmps'
        Send-Key D1 49
        Expect-Screen '00000006'
        Send-Key Backspace 8
        Expect-Screen '00000000'
        Send-Key F4; Send-Key F2; Send-Key F3
        Send-Key D9 57; Send-Key D0 48
        Expect-Screen '90 04 90'
        Send-Key Escape 27
        Expect-Screen 'EB 04 90'
        Assert-Unchanged
        Send-Key F3; Send-Key D9 57; Send-Key D0 48; Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
        Assert-Bytes $workflowSaved
        Send-Key F4 0 $alt
        Expect-Screen '90 04 90'
        Assert-Bytes $workflowSaved
    } $workflowSaved -HexOptions '--arch x86-32 --raw'
    Exercise-FilePicker
    $fileSetOriginal = [byte[]](0x6D, 0x5F, 0x6D)
    $fileSetOutput = [byte[]](0x6D, 0x5F, 0x62, 0x62)
    $excludedFile = Join-Path $root 'fs-other.bin'
    [IO.File]::WriteAllBytes($excludedFile, [byte[]](0x6D))
    $excludedStamp = [IO.File]::GetLastWriteTimeUtc($excludedFile)
    Exercise 'fs-main.bin' $fileSetOriginal {
        Send-Key F7
        Expect-Screen 'Forward'
        Send-Key F10
        Expect-Screen 'Find in files'
        Send-Key F2; Send-Key F2
        Expect-Screen 'Source: Directory'
        Send-Key Tab 9; Send-Key Tab 9; Send-Key PageUp
        [PromptConsole]::Clipboard('fs-*.bin')
        Send-Key Insert 0 $shift
        Expect-Screen 'Mask: fs-*.bin'
        Send-Key Tab 9
        [PromptConsole]::Clipboard('mx')
        Send-Key V 22 $control
        Expect-Screen 'Query: mx'
        Reject-ControlPaste
        Expect-Screen 'Query: mx'
        Send-Key LeftArrow
        Send-Key F1
        Expect-Screen 'File-set search setup'
        [PromptConsole]::Clipboard('unexpected query text')
        Send-Key V 22 $control
        Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen 'Pattern: UTF-8' 'unexpected query text'
        Send-Key Delete
        Send-Key Enter 13
        Expect-Screen '2 files to scan'
        Expect-Screen 'hiewbie-prompts-'
        Send-Key F1
        Expect-Screen 'File-set review'
        Send-Key Spacebar 32
        Expect-Screen '2 files to scan' 'hiewbie-prompts-'
        Send-Key F8
        Expect-Screen 'hiewbie-prompts-'
        Send-Key Enter 13
        Expect-Screen 'Complete: 2/2 files'
        Expect-Screen '3 hits'
        Send-Key F1
        Expect-Screen 'File-set results'
        Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen 'Review replacements'
        [PromptConsole]::Clipboard('bq')
        Send-Key Insert 0 $shift
        Expect-Screen 'bq'
        Reject-ControlPaste
        Expect-Screen 'bq'
        Send-Key LeftArrow
        Send-Key F1
        Expect-Screen 'Replacement input'
        [PromptConsole]::Clipboard('unexpected replacement text')
        Send-Key V 22 $control
        Send-Key Spacebar 32
        Expect-Screen 'Encoding: UTF-8' 'unexpected replacement text'
        Send-Key Delete
        Send-Key B 98
        Send-Key Enter 13
        Expect-Screen 'Replacement: 2 bytes  62 62'
        Send-Key Spacebar 32
        Send-Key RightArrow
        Expect-Screen 'File 2/2'
        Send-Key F1
        Expect-Screen 'Replacement review'
        Send-Key Spacebar 32
        Expect-Screen 'Excluded'
        Send-Key F1
        Expect-Screen 'Replacement review'
        Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen 'Apply the selected ranges'
        Send-Key F1
        Expect-Screen 'Confirm replacement'
        Send-Key Enter 13
        Expect-Screen 'Apply the selected ranges' 'Confirm replacement'
        Assert-Unchanged
        $backup = Join-Path $root '.fs-main.bin.hiewbie-replace-backup'
        if ([IO.File]::Exists($backup)) { throw 'Closing Help published a replacement backup.' }
        Send-Key Y 121
        Expect-Screen 'Selected files finished.'
        Assert-Bytes $fileSetOutput
        if ([BitConverter]::ToString([IO.File]::ReadAllBytes($backup)) -ne '6D-5F-6D') {
            throw 'The replacement backup did not preserve the source bytes.'
        }
        if ([BitConverter]::ToString([IO.File]::ReadAllBytes($excludedFile)) -ne '6D' -or
                [IO.File]::GetLastWriteTimeUtc($excludedFile) -ne $excludedStamp -or
                [IO.File]::Exists((Join-Path $root '.fs-other.bin.hiewbie-replace-backup'))) {
            throw 'The excluded file or its recovery path changed.'
        }
        Send-Key Escape 27
        Expect-Screen 'Find in files'
        Send-Key Escape 27
        Expect-Screen 'PutBlk' 'Find in files'
    } $fileSetOutput -HexOptions '--kbd-flush off'
    $iniText = "[HiewIni 5.03]`r`nStartMode=Hex`r`nKbdFlush=On`r`n"
    [IO.File]::WriteAllText((Join-Path $root 'settings.ini'), $iniText, [Text.Encoding]::ASCII)
    foreach ($flush in @('on', 'off')) {
        $state = "settings-$flush.json"
        $override = if ($flush -eq 'off') { '--kbd-flush off' } else { '' }
        $offset = if ($flush -eq 'on') { 1 } else { 4 }
        $marker = '{0:X8}' -f $offset
        Exercise "settings-$flush.bin" ([byte[]](0..31)) {
            [PromptConsole]::KeyBurst([uint16][ConsoleKey]::RightArrow, 0, 256, 4)
            Expect-Screen $marker
            Send-KeyUntil 'Save state file name' F10 $control
            Send-Key Enter 13
            Expect-Screen 'PutBlk' 'Save state file name'
        } -HexOptions "/INI=settings.ini /SAV=$state --theme monochrome $override"
        $stored = Get-Content -LiteralPath (Join-Path $root $state) -Raw | ConvertFrom-Json
        if ($stored.version -ne 1 -or $stored.visits[0].offset -ne $offset -or
                $stored.visits[0].mode -ne 'hex') {
            throw "Unexpected saved position with KbdFlush $flush."
        }
        if ([IO.File]::ReadAllText((Join-Path $root 'settings.ini')) -ne $iniText) {
            throw 'The state writer modified the INI source.'
        }
    }
    if ($VtInputDirectory) {
        Exercise 'vt-paste.bin' ([byte[]](65,66,67)) {
            Send-Key F4; Send-Key F2
            Send-Key F7; Send-Key Tab 9
            Expect-Screen 'Forward'
            if (([PromptConsole]::InputMode() -band 0x210) -ne 0x210) {
                throw 'VT input and mouse input must both be active during paste.'
            }
            $esc = [string][char]27
            $begin = $esc + '[200~'
            $end = $esc + '[201~'
            Send-VtFixture 0 ($begin + 'pasted42' + $end)
            Expect-Screen 'pasted42'
            Send-VtFixture 1 ($begin + 'unexpected' + [char]13 + $esc + '[21~' + $end)
            Expect-Screen 'Paste contains control characters'
            Expect-Screen 'pasted42' 'unexpected'
            Send-VtFixture 2 ($begin + ('89' * 16385) + [char]13 + $esc + '[21~' + $end)
            Expect-Screen 'Paste exceeds the field limit' '' 20
            Expect-Screen 'pasted42' '89898989'
            Send-VtFixture 3 ($esc + 'OP')
            Expect-Screen '[FindEdit]'
            Send-Key Escape 27
            Expect-Screen 'pasted42' '[FindEdit]'
            Send-Key Escape 27
            Expect-Screen 'vt-paste.bin' 'Forward'
            Assert-Unchanged
        }
        Exercise 'hex-paste.bin' ([byte[]](65,66,67,68)) {
            Send-Key F4; Send-Key F2; Send-Key F3
            Expect-Screen 'EDITMODE'
            [PromptConsole]::Clipboard('DE AD B')
            Send-Key V 22 $control
            Expect-Screen 'B has an odd number of digits' 'DE AD'
            [PromptConsole]::Clipboard('DE AD, 0xB')
            Send-Key V 22 $control
            Expect-Screen 'DE AD 0B 44'
            Assert-Unchanged
            Send-Key F9
            Expect-Screen 'FUO' 'EDITMODE'
        } ([byte[]](222,173,11,68))
        Exercise 'vt-help-paste.bin' ([byte[]](65,66,67)) {
            Send-Key F4; Send-Key F2; Send-Key F3
            Expect-Screen 'EDITMODE'
            Send-Key A 65
            Expect-Screen 'A1 42 43'
            Send-Key F1
            Expect-Screen '[HexEdit]'
            $esc = [string][char]27
            Send-VtFixture 4 ($esc + '[200~' + [char]13 + $esc + '[20~' + $esc + '[201~' +
                $esc + '[F')
            # End scrolls Help so we can wait until the terminal has handled the paste.
            Expect-Screen 'License panel; F2 or I: file information'
            Assert-Unchanged
            Send-Key Escape 27
            Expect-Screen 'A1 42 43' '[HexEdit]'
            Send-Key D4 52
            Expect-Screen 'A4 42 43'
            Assert-Unchanged
            Send-Key F9
            Expect-Screen 'FUO' 'EDITMODE'
        } ([byte[]](164,66,67))
        Exercise 'vt-edit-paste.bin' ([byte[]](147,147,147)) {
            Send-Key F3
            Expect-Screen 'EDITMODE'
            Send-Key D5 53
            Expect-Screen '53 93 93'
            $caret = [PromptConsole]::Caret()
            $esc = [string][char]27
            Send-VtFixture 5 ($esc + '[200~7' + [char]13 + $esc + '[20~' + $esc + $esc + '[201~')
            Expect-Screen 'Paste rejected'
            Expect-Screen '53 93 93'
            if ([PromptConsole]::Caret() -ne $caret) { throw 'Rejected paste moved the Hex caret.' }
            Assert-Unchanged
            Send-Key F9
            Expect-Screen 'FUO' 'EDITMODE'
        } ([byte[]](83,147,147))
    }
    Exercise 'fill-paste.bin' ([byte[]](65,66,67,68,69,70)) {
        Send-Key RightArrow 0 0x100
        Send-Key Multiply 42
        Send-Key RightArrow 0 0x100; Send-Key RightArrow 0 0x100
        Send-Key Multiply 42
        Send-Key F2 0 $alt
        Expect-Screen 'Hex:'
        [PromptConsole]::Clipboard('C4')
        Send-Key V 22 $control
        Expect-Screen 'Hex: C4'
        $patternCaret = [PromptConsole]::Caret()
        [PromptConsole]::Clipboard('AB?')
        Send-Key V 118 $alt
        Expect-Screen "Nothing pasted: '?' is not a hex digit"
        Expect-Screen 'Hex: C4' 'C4 AB'
        if ([PromptConsole]::Caret() -ne $patternCaret) { throw 'Malformed Hex paste moved the fill caret.' }
        Assert-Unchanged

        Send-Key Tab 9
        [PromptConsole]::Clipboard(('A' + [string][char]0x0416))
        Send-Key Insert 0 (0x100 -bor $shift)
        Expect-Screen 'Character is unavailable in CP437'
        Expect-Screen 'Hex: C4' 'C4 41'
        Assert-Unchanged
        Send-Key Tab 9

        Send-Key F7
        Expect-Screen 'CodeSize: 16'
        [PromptConsole]::Clipboard('stc')
        Send-Key Insert 0 (0x100 -bor $shift)
        Expect-Screen 'stc'
        $assemblyCaret = [PromptConsole]::Caret()
        $rejectedAssembly = [ordered]@{
            'Paste contains control characters' = ('nop' + [char]13 + [char]27 + '[20~')
            'Paste requires ASCII assembly source' = [string][char]0x00E9
            'Paste exceeds the field limit' = ('n' * 257)
        }
        foreach ($attempt in $rejectedAssembly.GetEnumerator()) {
            [PromptConsole]::Clipboard($attempt.Value)
            Send-Key V 22 $control
            Expect-Screen $attempt.Key
            Expect-Screen 'stc' 'C4 F9'
            if ([PromptConsole]::Caret() -ne $assemblyCaret) { throw 'Rejected paste moved the assembly caret.' }
            Assert-Unchanged
        }
        Check-FieldHelp '[Fill assembler]' 'stc'
        if ([PromptConsole]::Caret() -ne $assemblyCaret) { throw 'Closing Help moved the assembly caret.' }
        Send-Key Enter 13
        Expect-Screen 'Hex: C4 F9'
        Assert-Unchanged
        Send-Key Escape 27
        Expect-Screen 'Hex: C4 F9' 'CodeSize:'
        Send-Key Enter 13
        Expect-Screen '41 C4 F9 C4-45 46'
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](65,0xC4,0xF9,0xC4,69,70)) -HexOptions '--arch x86-16 --raw'

    Exercise 'hist-alt.bin' ([byte[]](65,66,67)) {
        $fieldPadding = [string][char]0x2591
        Send-Key F9; Send-Key F9
        Expect-Screen '4AltPth'
        Send-Key Enter 10 $control
        Expect-Screen $fieldPadding '4AltPth'
        Send-Key Escape 27
        Expect-Screen '4AltPth'
        Send-Key F4
        Expect-Screen $fieldPadding '4AltPth'
        Send-Key Escape 27
        Expect-Screen '4AltPth'
        Send-Key G 7 $control
        Expect-Screen '[HistoryFiles]'
        Expect-Screen 'Edit the selected path'
        Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen $fieldPadding '[HistoryFiles]'
        Send-Key PageUp
        [PromptConsole]::Clipboard('missing-alternate.bin')
        Send-Key V 22 $control
        Expect-Screen 'missing-alternate.bin'
        Send-Key Enter 13
        Expect-Screen 'File not found'
        Send-Key Escape 27
        Expect-Screen 'missing-alternate.bin' 'File not found'
        Expect-Screen '1Help'
        $draftCaret = [PromptConsole]::Caret()
        Check-FieldHelp '[History path]' 'missing-alternate.bin'
        if ([PromptConsole]::Caret() -ne $draftCaret) { throw 'Closing Help moved the path caret.' }
        Send-Key G 7 $control
        Expect-Screen '[History path]'
        [PromptConsole]::Clipboard(('wrong.bin' + [char]13 + [char]27 + '[20~'))
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen 'missing-alternate.bin' '[History path]'
        if ([PromptConsole]::Caret() -ne $draftCaret) { throw 'Returning from shortcut Help moved the path caret.' }
        Expect-Screen 'missing-alternate.bin' 'wrong.bin'
        Expect-Screen 'missing-alternate.bin' 'File not found'
        Assert-Unchanged
        Send-Key Escape 27
        Expect-Screen '4AltPth' 'missing-alternate.bin'
        Send-Key Escape 27
        Expect-Screen '41 42 43' 'Mode  Offset'
    }

    $structuralBytes = [byte[]](0x90,0x91,0x92,0x93,0x94,0x95,0x96,0x97)
    Exercise 'block-edit.bin' $structuralBytes {
        Send-Key F5; Send-Key D2 50; Send-Key Enter 13
        Send-Key F3
        Send-Key F3 0 $shift
        Expect-Screen 'byte(s)'
        [PromptConsole]::Clipboard('2 A5')
        Send-Key V 22 $control; Send-Key Enter 13
        Expect-Screen 'Length 8'
        Assert-Unchanged
        Send-Key Z 26 $control; Send-Key Y 25 $control
        Send-Key Escape 27
        Assert-Unchanged

        Send-Key F5; Send-Key D4 52; Send-Key Enter 13; Send-Key Multiply 42
        Send-Key F5; Send-Key D2 50; Send-Key Enter 13; Send-Key Multiply 42
        Send-Key F2 0 $shift
        Expect-Screen 'Delete block'
        Send-Key Escape 27
        Send-Key F2 0 $shift
        Expect-Screen 'Delete block'
        Send-Key Y 89
        Expect-Screen 'Length 8'
        Assert-Unchanged
        Send-Key Z 26 $control; Send-Key Y 25 $control
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](0x90,0x91,0x95,0x96,0x97))

    $decodeTransferBytes = [byte[]](0x90,0x91,0x92,0x93,0x94,0x95,0x96,0x97,0x6A,0x2A,0xC3,0x90)
    Exercise 'decode-copy.bin' $decodeTransferBytes {
        Send-Key F4; Send-Key F3
        Send-Key F5; Send-Key D4 52; Send-Key Enter 13; Send-Key Multiply 42
        Send-Key F5; Send-Key D2 50; Send-Key Enter 13; Send-Key Multiply 42
        Send-Key F5; Send-Key D3 51; Send-Key Enter 13
        Send-Key F5 0 $shift
        Expect-Screen 'Copy and overwrite block'
        Send-Key F1
        Expect-Screen '[Block transfer]'
        Send-Key Enter 13
        Expect-Screen 'Copy and overwrite block'
        Send-Key N 78
        Assert-Unchanged
        Send-Key F5 0 $shift
        Expect-Screen 'Copy and overwrite block'
        Send-Key Y 89
        Expect-Screen 'F9 saves'
        Assert-Unchanged
        Send-Key Z 26 $control; Send-Key Y 25 $control
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](0x90,0x91,0x92,0x92,0x93,0x94,0x96,0x97,0x6A,0x2A,0xC3,0x90)) -HexOptions '--arch x86-64 --raw'

    Exercise 'noop-move.bin' $decodeTransferBytes {
        Send-Key F4; Send-Key F3
        Send-Key F5; Send-Key D4 52; Send-Key Enter 13; Send-Key Multiply 42
        Send-Key F5; Send-Key D2 50; Send-Key Enter 13; Send-Key Multiply 42
        Send-Key F5; Send-Key D3 51; Send-Key Enter 13
        Send-Key Insert
        Send-Key F6 0 $shift
        Expect-Screen 'Move and insert block'
        Send-Key Y 89
        Expect-Screen '00000003' 'Move and insert block'
        Assert-Unchanged
    } -HexOptions '--arch x86-64 --raw'

    $mouseBytes = [byte[]](0..63)
    $mouseSaved = [byte[]](0..63)
    $mouseSaved[0] = 0x1A
    $mouseSaved[17] = 0xD3
    Exercise 'native-mouse.bin' $mouseBytes {
        if (([PromptConsole]::InputMode() -band 0x10) -eq 0) {
            throw 'Native mouse input was not enabled.'
        }
        Send-Key F5; Send-Key D3 51; Send-Key D5 53; Send-Key Enter 13
        Expect-Screen '00000035'
        Send-MouseClick 13 1 4
        Expect-Screen '00000000'
        Send-Key F3
        Send-Key D1 49; Send-Key D1 49
        Send-MouseClick 14 1
        Send-Key A 65
        Expect-Screen '1A 01'
        Send-MouseWheel 13 1 -120
        Send-Key D 68
        Send-Key D3 51
        Expect-Screen 'D3'
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'

        Send-Key F5; Send-Key D0 48; Send-Key Enter 13
        Send-MouseDrag 28 1 22 1
        Send-Key Oem6 93
        Expect-Screen '00000005'
        Send-Key Oem4 91
        Expect-Screen '00000003'
        Send-MouseClick 22 1
        Send-MouseClick 22 1
        Expect-Screen 'cleared'
    } $mouseSaved

    Exercise 'search-help.bin' ([byte[]](65,66,65,36)) {
        Send-Key F4; Send-Key F2
        Send-Key F7; Send-Key Tab 9; Send-Key A 65
        Expect-Screen 'Forward'
        Send-Key G 7 $control
        Expect-Screen '[FindEdit]'
        [PromptConsole]::Clipboard('wrong' + [char]13 + [char]27 + '[21~')
        Send-Key V 22 $control
        Send-Key DownArrow
        Send-Key Spacebar 32
        Expect-Screen 'Block' '[FindEdit]'
        Expect-Screen 'Text:' 'wrong'
        Send-Key F1
        Expect-Screen '[FindEdit]'
        Send-Key Spacebar 32
        Expect-Screen 'Backward' '[FindEdit]'
        Send-Key Enter 13
        Expect-Screen 'Block not marked'
        Assert-Unchanged
        Send-Key Enter 13
    }

    Exercise 'find-recall.bin' ([byte[]](33,65,45,65,66)) {
        Send-Key F4; Send-Key F2
        Send-Key F7; Send-Key Tab 9; Send-Key A 65
        if ($ResizeRequestDirectory) {
            Request-Resize 100 35
            Expect-Screen 'Text: A'
            Request-Resize 64 20
            Expect-Screen 'Text: A'
        }
        Send-Key Enter 13
        Expect-Screen '00000001' 'Text:'
        if ($ResizeRequestDirectory) {
            Request-Resize 80 25
            Expect-Screen '00000001' 'Text:'
        }
        Send-Key F7
        Expect-Screen 'Text: A'
        Expect-Screen 'Hex: 41'
        Send-Key B 66
        Expect-Screen 'Text: B' 'Text: AB'
        Send-Key Escape 27
        Send-Key F7 0 $shift
        Expect-Screen '00000003' 'Text:'
        Send-Key F7
        Expect-Screen 'Text: A'
        Send-Key Z 90
        Send-Key Enter 13
        Expect-Screen 'Target not found'
        Send-Key Escape 27
        Send-Key F7
        Expect-Screen 'Hex: 5A'
        Send-Key PageUp
        Expect-Screen 'Text:' 'Text: Z'
        Send-Key Escape 27
        Assert-Unchanged
    }

    # F2 belongs to block export in view and to the assembler in Code edit.
    $fieldEdge = [string][char]0x2551
    $assemblyBytes = [byte[]](0xb8,1,2,3,4,0xcc,0xc3,0x5a)
    Exercise 'asm-x86.bin' $assemblyBytes {
        Send-Key Enter 13
        Expect-Screen 'B801020304'
        Send-Key F2
        Expect-Screen 'before exporting' 'CommandSelect:'
        Send-Key F3
        Expect-Screen 'EDITMODE'
        Send-Key F2
        Expect-Screen 'CommandSelect: Off'
        Send-Key F4
        Send-Key U 21 $control
        [PromptConsole]::Clipboard('nop')
        Send-Key V 22 $control
        Expect-Screen 'CommandSelect: On'
        Send-Key Enter 13
        Expect-Screen 'Select command'
        Send-Key DownArrow; Send-Key DownArrow
        Send-Key P 16 $control
        Expect-Screen 'After   0F 1F 00 03 04'
        Send-Key Escape 27
        Expect-Screen 'CommandSelect: On' 'Patch preview'
        Assert-Unchanged
        Send-Key Enter 13
        Expect-Screen 'Select command'
        Send-Key DownArrow; Send-Key DownArrow
        Send-Key Enter 13
        Expect-Screen 'CommandSelect: On' 'Select command'
        Send-Key Escape 27
        Expect-Screen '0F1F00' 'CommandSelect:'
        Assert-Unchanged
        Send-Key Z 26 $control
        Expect-Screen 'B801020304' '0F1F00'
        Send-Key Y 25 $control
        Expect-Screen '0F1F00' 'B801020304'
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
        Assert-Bytes ([byte[]](0x0f,0x1f,0,3,4,0xcc,0xc3,0x5a))
        Send-Key F4 0 $alt       # ReLoad in Code view.
        Send-Key F5; Send-Key D0 48; Send-Key Enter 13
        Expect-Screen '0F1F00'
        Send-Key F3; Send-Key F2
        Expect-Screen 'CommandSelect: Off'
        Expect-Screen "$fieldEdge nop          [eax]"
        Send-Key Escape 27; Send-Key Escape 27
        Expect-Screen '0F1F00' 'EDITMODE'
    } ([byte[]](0x0f,0x1f,0,3,4,0xcc,0xc3,0x5a)) -HexOptions '--arch x86-32 --raw'

    Exercise 'asm-hist.bin' ([byte[]](0x90,0x90,0x90,0x90)) {
        Send-Key Enter 13; Send-Key F3; Send-Key Tab 9
        Expect-Screen 'CommandSelect: Off'
        Send-Key PageUp
        [PromptConsole]::Clipboard('int3')
        Send-Key Insert 0 (0x100 -bor $shift)
        Expect-Screen 'int3'
        Send-Key X 120; Send-Key LeftArrow
        Expect-Screen 'int3x'
        Send-Key X 120 $alt
        Expect-Screen 'int3' 'int3x'
        Reject-ControlPaste
        Send-Key Escape 27
        Expect-Screen 'int3' 'Paste contains control characters'
        Assert-Unchanged
        Send-Key Enter 13
        Expect-Screen '00000000: CC'

        Send-Key PageDown
        Expect-Screen ' History '
        Send-Key Escape 27
        Expect-Screen 'CommandSelect: Off' ' History '
        Send-Key PageDown; Send-Key Enter 13
        Expect-Screen 'CommandSelect: Off' ' History '
        Expect-Screen '00000001: 90'
        Send-Key Enter 13
        Expect-Screen '00000000: CCCC'
        Assert-Unchanged
        Send-Key Escape 27; Send-Key Escape 27
        Expect-Screen '00000000: 90' 'EDITMODE'
    } -HexOptions '--arch x86-32 --raw'

    Exercise 'wb-hist.bin' ([byte[]](65,66,67,68)) {
        $output = Join-Path $root 'history-export.bin'
        $draft = Join-Path $root 'discarded.bin'
        Send-Key Multiply 42; Send-Key RightArrow 0 0x100; Send-Key Multiply 42
        Send-Key F2
        Expect-Screen 'Write block'
        [PromptConsole]::Clipboard('history-export.bin')
        Send-Key Insert 0 (0x100 -bor $shift)
        Expect-Screen 'history-export.bin'
        Reject-ControlPaste
        if ([IO.File]::Exists($output)) { throw 'Pasting an output path published a block.' }
        Send-Key Enter 13; Send-Key Enter 13; Send-Key Enter 13
        Expect-Screen 'Exported 2 block bytes'
        if ([BitConverter]::ToString([IO.File]::ReadAllBytes($output)) -ne '41-42') {
            throw 'Write block did not publish the exact selected bytes.'
        }
        $exportStamp = [IO.File]::GetLastWriteTimeUtc($output)

        Send-Key F2; Send-Key PageUp
        [PromptConsole]::Clipboard('discarded.binxx')
        Send-Key V 22 $control
        Expect-Screen 'discarded.binxx'
        Send-Key LeftArrow; Send-Key LeftArrow; Send-Key End 0 (0x100 -bor $control)
        Expect-Screen 'discarded.bin' 'discarded.binxx'
        Send-Key PageDown
        Expect-Screen ' History '
        Send-Key Escape 27
        Expect-Screen 'discarded.bin' ' History '
        Send-Key PageDown; Send-Key Enter 13
        Expect-Screen 'history-export.bin' ' History '
        Expect-Screen 'Write block'
        Send-Key Escape 27
        Expect-Screen 'Block export dialog canceled'
        Send-Key F2 0 $control
        Expect-Screen 'Read block'
        [PromptConsole]::Clipboard('history-export.bin')
        Send-Key Insert 0 (0x100 -bor $shift)
        Expect-Screen 'history-export.bin'
        Check-FieldHelp '[Read block]' 'history-export.bin' -Legacy
        Reject-ControlPaste
        Send-Key Escape 27
        Expect-Screen 'wb-hist.bin' 'Read block'
        $incoming = Join-Path $root 'incoming.bin'
        [IO.File]::WriteAllBytes($incoming, [byte[]](88,89))
        $incomingStamp = [IO.File]::GetLastWriteTimeUtc($incoming)
        Send-Key F2 0 $control
        Expect-Screen 'Read block'
        [PromptConsole]::Clipboard('incoming.bin')
        Send-Key Insert 0 (0x100 -bor $shift)
        Expect-Screen 'incoming.bin'
        Send-Key Enter 13; Send-Key Enter 13; Send-Key Enter 13
        Expect-Screen 'File size:'
        Assert-Unchanged
        Send-Key Enter 13
        Expect-Screen '2 imported bytes'
        Expect-Screen '41 58 59 44'
        Assert-Unchanged
        Send-Key Escape 27
        Expect-Screen '41 42 43 44' 'EDITMODE'
        Assert-Unchanged
        if ([BitConverter]::ToString([IO.File]::ReadAllBytes($incoming)) -ne '58-59' -or
            [IO.File]::GetLastWriteTimeUtc($incoming) -ne $incomingStamp) {
            throw 'Staging and canceling a block import changed its source.'
        }
        if ([IO.File]::Exists($draft) -or [IO.File]::GetLastWriteTimeUtc($output) -ne $exportStamp) {
            throw 'Recalling or canceling a block path changed the published files.'
        }
    }

    Exercise 'put-pick.bin' ([byte[]](65,66,67,68)) {
        $folder = Join-Path $root 'output folder'
        [IO.Directory]::CreateDirectory($folder) | Out-Null
        $output = Join-Path $folder 'picked.bin'
        [IO.File]::WriteAllText($output, 'HEAD----TAIL', [Text.Encoding]::ASCII)
        $outputStamp = [IO.File]::GetLastWriteTimeUtc($output)

        Send-Key K 11 $control
        Send-Key F2
        Expect-Screen 'Write block'
        [PromptConsole]::Clipboard('output folder\picked.bin')
        Send-Key V 22 $control
        Expect-Screen 'output folder\picked.bin'
        $endCaret = [PromptConsole]::Caret()
        Send-Key LeftArrow
        $deadline = [Diagnostics.Stopwatch]::StartNew()
        do {
            $draftCaret = [PromptConsole]::Caret()
            if ($draftCaret -ne $endCaret) { break }
            Start-Sleep -Milliseconds 40
        } while ($deadline.Elapsed.TotalSeconds -lt 15)
        if ($draftCaret -eq $endCaret) { throw 'The output draft caret did not move left.' }
        $draftFrame = [PromptConsole]::Screen()

        Send-Key F9
        Expect-Screen '>UP---DIR<'
        Send-Key F9
        Send-Key F3 0 $alt
        Send-Key Home; Send-Key Enter 13
        Expect-Screen 'output folder' 'picked.bin'
        Send-Key Enter 13
        Expect-Screen 'picked.bin'
        Send-Key Escape 27
        Expect-Screen 'Write block' '>UP---DIR<'
        Expect-Caret $draftCaret
        if ([PromptConsole]::Screen() -cne $draftFrame) { throw 'Escape changed the output draft.' }

        Send-Key G 7 $control
        Expect-Screen 'Choose an output file'
        # F8 Xor is the first command.
        Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen '>UP---DIR<'
        Send-Key Enter 13
        Expect-Screen 'Write block' '>UP---DIR<'
        Expect-Screen 'picked.bin'
        if ([IO.File]::ReadAllText($output) -cne 'HEAD----TAIL' -or
            [IO.File]::GetLastWriteTimeUtc($output) -ne $outputStamp) {
            throw 'Selecting the output file changed it.'
        }

        Send-Key Enter 13; Send-Key D4 52; Send-Key Enter 13; Send-Key Enter 13
        Expect-Screen 'Write into the existing file'
        if ([IO.File]::ReadAllText($output) -cne 'HEAD----TAIL' -or
            [IO.File]::GetLastWriteTimeUtc($output) -ne $outputStamp) {
            throw 'Reviewing the output changed it before confirmation.'
        }
        Send-Key Y 121
        Expect-Screen 'Exported 4 block bytes'
        if ([IO.File]::ReadAllText($output) -cne 'HEADABCDTAIL') {
            throw 'Write block did not preserve the bytes outside the selected output range.'
        }
        Assert-Unchanged
    }

    if ([PromptConsole]::GetOEMCP() -eq 437) {
        $oemFixture = [byte[]](0xff,0x41,0,0xe9,0,0x93,3,0x42,0)
        $oemExpected = '41-82-E2-42'
    } else {
        $oemFixture = [byte[]](0xff,0x41,0,0x42,0)
        $oemExpected = '41-42'
    }
    Exercise 'oem-blk.bin' $oemFixture {
        $output = Join-Path $root 'oem-output.bin'
        Send-Key RightArrow
        Send-Key Multiply 42
        for ($offset = 2; $offset -lt $oemFixture.Length; $offset++) { Send-Key RightArrow }
        Send-Key Multiply 42
        Send-Key F2
        Expect-Screen 'Write block'
        [PromptConsole]::Clipboard('oem-output.bin')
        Send-Key V 22 $control
        Send-Key Enter 13; Send-Key Enter 13
        Expect-Screen 'Unicode OEM/Even'
        Send-Key DownArrow; Send-Key Enter 13
        Expect-Screen "Exported $($oemExpected.Split('-').Length) block bytes"
        if ([BitConverter]::ToString([IO.File]::ReadAllBytes($output)) -cne $oemExpected) {
            throw 'The OEM block export did not pair from the selected offset.'
        }
        Assert-Unchanged
    }

    Exercise 'asm-mem.bin' ([byte[]](0x0f,0x1f,0,0xcc,0xc3)) {
        Send-Key Enter 13; Send-Key F3; Send-Key Tab 9
        Expect-Screen "$fieldEdge nop          [eax]"
        Send-Key Enter 13
        Expect-Screen "$fieldEdge int          3" 'Illegal instruction'
        Expect-Screen 'CommandSelect: Off' "$fieldEdge nop"
        Send-Key Escape 27
        Expect-Screen 'EDITMODE' 'CommandSelect:'
        Send-Key Escape 27
        Expect-Screen '0F1F00' 'EDITMODE'
    } -HexOptions '--arch x86-32 --raw'

    Exercise 'asm-rip.bin' ([byte[]](0x8b,5,0xfc,0xff,0xff,0xff,0x90,0xcc)) {
        Send-Key Enter 13; Send-Key F3; Send-Key Tab 9
        Expect-Screen "$fieldEdge mov          eax,[000000002]"
        Send-Key U 21 $control
        [PromptConsole]::Clipboard('mov eax,[rip][+4]')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen '8B0504000000' 'Illegal instruction'
        Assert-Unchanged
        Send-Key Escape 27
        Expect-Screen 'EDITMODE' 'CommandSelect:'
        Send-Key F9
        Expect-Screen '8B0504000000' 'EDITMODE'
    } ([byte[]](0x8b,5,4,0,0,0,0x90,0xcc)) -HexOptions '--arch x86-64 --base 0x140001000'

    Exercise 'asm-nop.bin' ([byte[]](0xcc,0x89,0xc3,0xcc,0xcc,0xcc,0x66,0x90,0x5a,0xc3)) {
        Send-Key Enter 13; Send-Key F3
        Expect-Screen 'EDITMODE'
        Send-Key Enter 13
        Expect-Screen 'CommandSelect: Off'
        Send-Key U 21 $control
        [PromptConsole]::Clipboard('jmp 9')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen 'Overwrite the next 4 bytes ?'
        Assert-Unchanged
        Send-Key N 110
        Expect-Screen "$fieldEdge jmp 9" 'Overwrite the next'
        Send-Key P 16 $control
        Expect-Screen 'After   E9 04 00 00 00'
        Assert-Unchanged
        Send-Key OemPlus 43 $shift
        Expect-Screen 'After   E9 04 00 00 00 CC'
        Send-Key P 112
        Expect-Screen 'After   E9 04 00 00 00 90'
        Send-Key Enter 13
        Expect-Screen 'CommandSelect: Off' 'Patch preview'
        Send-Key Escape 27
        Expect-Screen 'E904000000' 'CommandSelect:'
        Send-Key Z 26 $control
        Expect-Screen '89C3' 'E904000000'
        Send-Key Y 25 $control
        Expect-Screen 'E904000000' '89C3'
        Send-Key F2 0 $alt
        Expect-Screen '00000008' '6690'
        Assert-Unchanged
        Send-Key Z 26 $control
        Expect-Screen '6690'
        Send-Key Y 25 $control
        Expect-Screen 'E904000000' '6690'
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](0xe9,4,0,0,0,0x90,0x90,0x90,0x5a,0xc3)) -HexOptions '--arch x86-32 --raw'

    $armAssemblyBytes = [byte[]](0xc0,3,0x5f,0xd6,0xc0,3,0x5f,0xd6,0xc0,3,0x5f,0xd6,0x5a)
    Exercise 'asm-arm.bin' $armAssemblyBytes {
        Send-Key Enter 13; Send-Key F3; Send-Key Enter 13
        Expect-Screen 'CommandSelect: Off'
        Send-Key U 21 $control
        [PromptConsole]::Clipboard('b C')
        Send-Key V 22 $control
        Send-Key P 16 $control
        Expect-Screen 'After   03 00 00 14'
        Send-Key OemPlus 43 $shift
        Send-Key P 112
        Expect-Screen 'After   03 00 00 14 1F 20 03 D5'
        Send-Key Enter 13
        Expect-Screen 'CommandSelect: Off' 'Patch preview'
        Send-Key Escape 27
        Expect-Screen '03000014' 'CommandSelect:'
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](3,0,0,0x14,0x1f,0x20,3,0xd5,0xc0,3,0x5f,0xd6,0x5a)) -HexOptions '--arch aarch64 --raw'

    Exercise 'asm-drop.bin' $assemblyBytes {
        Send-Key Enter 13
        Expect-Screen 'B801020304'
        Send-Key F1; Send-Key OemPeriod 46
        Expect-Screen 'Recording commands'
        Send-Key F3; Send-Key Enter 13
        Expect-Screen 'CommandSelect: Off'
        Send-Key U 21 $control
        [PromptConsole]::Clipboard('nop')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen 'CommandSelect: Off'
        Send-Key Escape 27
        # The title marks recording with R before the direction arrow (FK-49).
        Expect-Screen ('R' + [char]0x2193) 'B801020304'
        Send-Key F1; Send-Key OemPeriod 46
        Expect-Screen 'Recorded 2 commands'
        Send-Key F1; Send-Key OemMinus 45
        Expect-Screen '*0 .S    2'
        Send-Key F9
        Expect-Screen 'Store macro to file'
        [PromptConsole]::Clipboard('asm-record.json')
        Send-Key V 22 $control
        Expect-Screen 'asm-record.json'
        Send-Key Enter 13
        Expect-Screen ' 0 .S    2        400 asm-record.json' 'Store macro to file'
        Send-Key Escape 27
        Send-Key Escape 27
        Expect-Screen 'B801020304' 'EDITMODE'
        Assert-Unchanged
    } -HexOptions '--arch x86-32 --raw'

    $assemblyMacro = Join-Path $root 'asm-record.json'
    $macroSource = Join-Path $root 'asm-drop.bin'
    $assemblyScript = [IO.File]::ReadAllText($assemblyMacro) | ConvertFrom-Json
    if (($assemblyScript.commands.id -join ' ') -ne 'edit.begin edit.replay-assembly') {
        throw 'Windows assembly recording did not contain exactly the accepted patch.'
    }
    $assemblyScript | Add-Member -NotePropertyName inspect -NotePropertyValue @{
        offset = 0
        length = $assemblyBytes.Length
    }
    [IO.File]::WriteAllText($assemblyMacro, ($assemblyScript | ConvertTo-Json -Depth 10))
    $assemblyReport = & $Binary --replay-commands $assemblyMacro $macroSource
    if ($LASTEXITCODE -ne 0) { throw 'Windows headless assembly replay failed.' }
    $replayedBytes = [byte[]]((($assemblyReport -join $newline) | ConvertFrom-Json).bytes)
    $shortPatch = [byte[]](0x90,1,2,3,4,0xcc,0xc3,0x5a)
    if (($replayedBytes -join ',') -ne ($shortPatch -join ',') -or
            (([IO.File]::ReadAllBytes($macroSource)) -join ',') -ne ($assemblyBytes -join ',')) {
        throw 'Windows headless assembly replay returned unexpected bytes or changed the source.'
    }

    Exercise 'asm-ro.bin' $assemblyBytes {
        Send-Key Enter 13
        Expect-Screen 'B801020304'
        Send-Key F3
        Expect-Screen 'open read-only' 'EDITMODE'
        Send-Key F2
        Expect-Screen 'before exporting' 'CommandSelect:'
        Assert-Unchanged
    } -HexOptions '--arch x86-32 --raw --read-only'

    # H19. An instruction address also appears in the body, so check the
    # separator that follows the selected physical offset in the title.
    $maskBytes = [byte[]](0x90,0xC3,0x90,0xC2,3,0,0x90,0xCB,0x90,0xCA,4,0,0x90,0xCF,0x90,0xC3)
    Exercise 'asm-mask.bin' $maskBytes {
        Send-Key Enter 13
        Expect-Screen 'retn'
        Send-Key F7; Send-Key F7
        Expect-Screen 'CodeSize'
        Send-Key Multiply 42; Send-Key R 114; Send-Key E 101; Send-Key T 116; Send-Key Multiply 42
        Expect-Screen '*ret*'
        foreach ($offset in @(1,3,7,9,13,15)) {
            if ($offset -eq 1) { Send-Key Enter 13 } else { Send-Key F7 0 $shift }
            Expect-Screen ($offset.ToString('X8') + [char]0x2502) 'Illegal instruction'
        }
        Send-Key F7 0 $shift
        Expect-Screen ('0000000F' + [char]0x2502) 'Target not found'
        Send-Key F7; Send-Key F7
        Expect-Screen '*ret*'
        Send-Key N 110
        Expect-Screen 'CodeSize' '*ret*'
        Send-Key Escape 27; Send-Key Escape 27
        Expect-Screen ('0000000F' + [char]0x2502) 'CodeSize'
        # H19-01. A backward mask keeps the direction displayed in Search.
        Send-Key F5; Send-Key D8 56; Send-Key Enter 13
        Expect-Screen ('00000008' + [char]0x2502)
        Send-Key F7; Send-Key F2
        Expect-Screen 'Backward'
        Send-Key F7
        Expect-Screen 'CodeSize'
        Send-Key Multiply 42; Send-Key R 114; Send-Key E 101; Send-Key T 116; Send-Key Multiply 42
        Expect-Screen '*ret*'
        Send-Key Enter 13
        Expect-Screen ('00000007' + [char]0x2502) 'Target not found'
        Send-Key F7 0 $shift
        Expect-Screen ('00000003' + [char]0x2502) 'Target not found'
        Assert-Unchanged
    } -HexOptions '--arch x86-16 --raw --kbd-flush off'

    # All three branches reach 80h with different stored displacements.
    $semanticBytes = [byte[]](0..62 | ForEach-Object { 0x90 })
    ([byte[]](0xe9,0x6a,0,0,0,0xc3)).CopyTo($semanticBytes, 0x11)
    ([byte[]](0xe9,0x56,0,0,0,0xc3)).CopyTo($semanticBytes, 0x25)
    ([byte[]](0xe9,0x42,0,0,0,0xc3)).CopyTo($semanticBytes, 0x39)
    Exercise 'asm-search.bin' $semanticBytes {
        Send-Key F7; Send-Key F7
        Expect-Screen 'ByCmd'
        [PromptConsole]::Clipboard('jmp 80 / ret')
        Send-Key V 22 $control
        Expect-Screen 'jmp 80 / ret'
        Send-Key Enter 13
        Expect-Screen 'Hex: E9 7B 00 00 00 C3'
        Send-Key Escape 27
        Expect-Screen 'Hex: E9 7B 00 00 00 C3' 'CommandSelect:'
        Send-Key Enter 13
        Expect-Screen '00000011' 'Text:'
        Send-Key F7 0 $shift
        Expect-Screen '00000025' 'Text:'

        Send-Key F7; Send-Key U 21 $control; Send-Key F7
        Expect-Screen 'ByCmd'
        [PromptConsole]::Clipboard('int3')
        Send-Key V 22 $control
        Expect-Screen 'int3'
        Send-Key Enter 13
        Expect-Screen 'Hex: CC'
        Send-Key Escape 27
        Expect-Screen 'Hex: CC' 'CommandSelect:'
        Send-Key Enter 13
        Expect-Screen 'Processing...'
        Send-Key Escape 27
        Expect-Screen 'Aborted by hacker'
        Send-Key Escape 27
        Expect-Screen '00000025' 'Aborted by hacker'
        Send-Key F7 0 $shift
        Expect-Screen '00000039' 'Text:'

        Send-Key F7; Send-Key D9 57; Send-Key D0 48; Send-Key PageDown
        Expect-Screen 'ByCmd] jmp 80' 'int3'
        Send-Key Enter 13
        Expect-Screen 'Hex: E9 42 00 00 00 C3' 'History'
        Send-Key Escape 27
        Expect-Screen '00000039' 'Text:'
        Send-Key F7 0 $alt
        Expect-Screen ([string][char]0x2191 + 'FRO')
        Send-Key F7 0 $shift
        Expect-Screen '00000025' 'Text:'
    } -HexOptions '--arch x86-32 --raw --read-only' -LogicalLength 128MB

    # The farthest hit is outside short JZ range. The short form at 20h
    # reaches the same target but must not replace the selected near form.
    $branchBytes = [byte[]](0..0x10a | ForEach-Object { 0xcc })
    ([byte[]](0x0f,0x84,2,0,0,0,0xc3)).CopyTo($branchBytes, 8)
    ([byte[]](0x74,0xee,0xc3)).CopyTo($branchBytes, 0x20)
    ([byte[]](0x0f,0x84,7,0xff,0xff,0xff,0xc3)).CopyTo($branchBytes, 0x103)
    Exercise 'asm-near.bin' $branchBytes {
        Send-Key F7; Send-Key F7; Send-Key F4
        Expect-Screen 'CommandSelect: On'
        [PromptConsole]::Clipboard('jz 10')
        Send-Key V 22 $control
        Expect-Screen 'jz 10'
        Send-Key Enter 13
        Expect-Screen 'Select command'
        Send-Key DownArrow; Send-Key Enter 13
        Expect-Screen 'Hex: 0F 84 0A 00 00 00'
        [PromptConsole]::Clipboard('ret')
        Send-Key V 22 $control
        Expect-Screen 'ret'
        Send-Key Enter 13
        Expect-Screen 'Hex: 0F 84 0A 00 00 00 C3'
        Send-Key Escape 27
        Expect-Screen 'Hex: 0F 84 0A 00 00 00 C3' 'CommandSelect:'
        Send-Key Enter 13
        Expect-Screen '00000008' 'Text:'
        Send-Key F7 0 $shift
        Expect-Screen '00000103' 'Text:'
        Send-Key F7
        Expect-Screen 'Hex: 0F 84 07 FF FF FF C3'
        Send-Key D9 57; Send-Key D0 48; Send-Key PageDown
        Expect-Screen 'ByCmd] jz 10'
        Send-Key Enter 13
        Expect-Screen 'Hex: 0F 84 07 FF FF FF C3' 'History'
        Send-Key Escape 27
        Expect-Screen '00000103' 'Text:'
        Send-Key F7 0 $alt
        Expect-Screen ([string][char]0x2191 + 'FRO')
        Send-Key F7 0 $shift
        Expect-Screen '00000008' 'Text:'
    } -HexOptions '--arch x86-32 --raw --read-only'

    Exercise 'opcode.bin' ([byte[]](0x8d,0x80,0x78,0x56,0x34,0x12,0x74,0x01,0xcc,0xc3)) {
        # An 80-column row shows 11 of at most 15 bytes.
        $column = { param([int] $Bytes) '8D8078563412' + (' ' * (2 * $Bytes - 11)) + 'lea' }
        $enhancedControl = $control -bor 0x100
        Send-Key Enter 13
        Expect-Screen (& $column 11)
        Send-Key LeftArrow 0 $enhancedControl
        Expect-Screen (& $column 10)
        foreach ($bytes in 11..15) {
            Send-Key RightArrow 0 $enhancedControl
            Expect-Screen (& $column $bytes)
        }
        Send-Key RightArrow 0 $enhancedControl
        Expect-Screen '00000000:  lea'
        Send-Key RightArrow 0 $enhancedControl
        Expect-Screen '00000000: 8D lea'
        Send-Key F3
        Expect-Screen (& $column 15)
        Send-Key LeftArrow 0 $enhancedControl
        Send-Key Escape 27
        Expect-Screen '00000000: 8D lea'
    } -HexOptions '--arch x86-32 --raw'

    Exercise 'catalog.bin' ([byte[]](65,66,67,68)) {
        # Include the border so the catalog's PgDn History hint cannot match.
        $historyCaption = ' History ' + [char]0x2550
        Send-Key F4; Send-Key F2
        Send-Key F1; Send-Key Oem2 47
        Expect-Screen 'Commands'
        [PromptConsole]::Clipboard('navigate.goto')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen 'offset (required)'
        Send-Key U 21 $control
        [PromptConsole]::Clipboard('{"offset":"0x2"}')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen '00000002' 'Commands'

        Send-Key LeftArrow
        Expect-Screen '00000001'
        Send-Key F1; Send-Key Oem2 47
        Send-Key PageDown
        Expect-Screen $historyCaption
        Send-Key Enter 13
        Expect-Screen 'navigate.goto' 'offset (required)'
        Send-Key Enter 13
        Expect-Screen 'offset (required)'
        Send-Key F1
        Expect-Screen '[Command arguments]'
        [PromptConsole]::Clipboard('unexpected clipboard text')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen 'offset (required)' '[Command arguments]'
        Send-Key PageDown
        Expect-Screen $historyCaption
        Send-Key Enter 13
        Expect-Screen '{"offset":"0x2"}' $historyCaption
        Expect-Screen '00000001'
        Assert-Unchanged
        Send-Key Enter 13
        Expect-Screen '00000002' 'Commands'
    }

    Exercise 'display-base.bin' ([byte[]](0..127)) {
        Send-Key F4; Send-Key F2
        Send-Key F5; Send-Key D1 49; Send-Key D0 48; Send-Key Enter 13
        Send-Key F5 0 $control
        Expect-Screen ' Base '
        Send-Key Multiply 42; Send-Key D9 57; Send-Key D5 53; Send-Key Enter 13
        Expect-Screen '+00000095'

        Send-Key F5; Send-Key D8 56; Send-Key D5 53; Send-Key Enter 13
        Expect-Screen '+00000085'
        Send-Key F5; Send-Key D9 57; Send-Key D5 53; Send-Key Enter 13
        Expect-Screen '+00000095'
        Send-Key F5; Send-Key Add 43; Send-Key D5 53; Send-Key Enter 13
        Expect-Screen '+0000009A'
        Send-Key F5; Send-Key OemMinus 45; Send-Key D5 53; Send-Key Enter 13
        Expect-Screen '+00000095'
    }
    Exercise 'hex-high.bin' ([byte[]](147,144,144)) {
        Send-Key F4; Send-Key F2; Send-Key F3
        Send-Key D5 53; Send-Key Backspace 8
        Expect-Screen '53 90 90'
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](83,144,144))
    Exercise 'code-low.bin' ([byte[]](147,144,144)) {
        Send-Key F4; Send-Key F3; Send-Key F3
        Send-Key RightArrow
        Send-Key D2 50
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](146,144,144))
    Exercise 'code-tab.bin' ([byte[]](144,144,144)) {
        Send-Key F4; Send-Key F3; Send-Key F3; Send-Key Tab 9
        Expect-Screen 'CommandSelect: Off'
        Send-Key U 21 $control
        Send-Key I 105; Send-Key N 110; Send-Key T 116; Send-Key D3 51
        Send-Key Enter 13; Send-Key Escape 27
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
    } ([byte[]](204,144,144))
    Exercise 'macro-help.bin' ([byte[]](65,66,67,68)) {
        Send-Key F1; Send-Key OemMinus 45
        Expect-Screen 'Delay(ms)'
        Send-Key G 7 $control
        Expect-Screen '[Macro list]'
        Expect-Screen 'Slot 0 is the source'
        Send-Key Enter 13
        Expect-Screen 'Delay(ms)' '[Macro list]'
        Send-Key Escape 27
        Send-Key F1; Send-Key OemPeriod 46
        Expect-Screen 'Recording commands'
        Send-Key RightArrow
        Send-Key F5; Send-Key D2 50; Send-Key Enter 13
        Send-Key F1; Send-Key OemPeriod 46
        Expect-Screen 'Recorded 2 commands'
        Send-Key F1; Send-Key OemMinus 45
        Expect-Screen '*0 .S    2'
        Send-Key I 105
        Expect-Screen 'navigate.file-target'
        Send-Key G 7 $control
        Expect-Screen 'This is the first step'
        Send-Key Spacebar 32
        Expect-Screen '[Macro steps]'
        Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen 'navigate.file-target' '[Macro steps]'
        Send-Key G 7 $control
        Expect-Screen 'This is the last step'
        Send-Key DownArrow; Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen 'navigate.file-target' '[Macro steps]'
        Send-Key G 7 $control
        Expect-Screen 'Keep at least one step'
        Send-Key DownArrow; Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen '[Macro steps]'
        Send-Key Escape 27
        Send-Key Escape 27
        Expect-Screen '*0 .S    1'
        Send-Key F9
        Expect-Screen 'Store macro to file'
        [PromptConsole]::Clipboard('macro-help.json')
        Send-Key V 22 $control
        Expect-Screen 'macro-help.json'
        Send-Key Enter 13
        Expect-Screen ' 0 .S    1        400 macro-help.json' 'Store macro to file'
        $script = Get-Content -LiteralPath (Join-Path $root 'macro-help.json') -Raw | ConvertFrom-Json
        if ($script.commands.Count -ne 1 -or $script.commands[0].id -ne 'navigate.file-target' -or
                $script.commands[0].arguments.offset -ne 2) {
            throw 'Macro Help did not store exactly the second recorded step.'
        }
        if ($script.playback.delay_ms -ne 400 -or !$script.playback.stop_on_search_miss) {
            throw 'Store did not keep the columns of slot 0.'
        }
        Send-Key Escape 27
        Assert-Unchanged
    }
    Exercise 'decoder-base.bin' ([byte[]](144,144,144,144)) {
        Send-Key A 1 $control
        Expect-Screen 'ARM revision'
        Send-Key D3 51
        Send-Key V 118
        [PromptConsole]::Clipboard('3000')
        Send-Key V 22 $control
        Expect-Screen '3000'
        Check-FieldHelp '[StringEdit]' '3000'
        Send-Key Escape 27
        Expect-Screen 'ARM revision' 'Raw base              3000'
        Send-Key V 118
        [PromptConsole]::Clipboard('4000')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen 'Raw base              4000'
        Send-Key Enter 13
        Expect-Screen 'nop' 'ARM revision'
        Assert-Unchanged
    }

    Exercise 'text-insert.txt' ([byte[]](0x41,0x58,0x0a)) {
        Expect-Screen 'LnFeed'
        foreach ($discard in @($true, $false)) {
            Send-Key Home 0 $control
            Send-Key E 5 $control
            Expect-Screen 'TEXT ENTRY'
            Send-Key C 67
            if ($discard) { Send-Key Insert } else { Send-Key B 2 $control }
            Expect-Screen 'TEXT INSERT'
            Send-Key B 66
            Expect-Screen 'CBX.'
            Assert-Unchanged
            if ($discard) {
                Send-Key Escape 27
                Expect-Screen 'LnFeed' 'EDITMODE'
                Assert-Unchanged
            } else {
                Send-Key S 19 $control
                Expect-Screen 'LnFeed' 'EDITMODE'
            }
        }
    } ([byte[]](0x43,0x42,0x58,0x0a)) -DefaultStartup

    $text = 'First' + $newline + [char]0x416 + [char]0xe9 + [char]0x20ac + [char]0x2591 + $newline + 'Last'
    Exercise 'code-page.txt' ([byte[]](@(33) + [Text.Encoding]::Unicode.GetBytes($text))) {
        Send-Key F4; Send-Key F1 # F4, F1 selects Text
        Expect-Screen 'LnFeed'
        Send-Key F8; Send-Key DownArrow # F8, Down
        Expect-Screen 'CodePg'
        Send-Key F1; Expect-Screen '[XlatTable]'
        # HIEW's Help order: F4 CodePg, F6 Even/Odd, F8, F9, then Native and Detect.
        Send-Key DownArrow; Send-Key Spacebar 32 # Stage odd alignment.
        Expect-Screen 'Unicode OEM/Odd' '[XlatTable]'
        Send-Key F1; Expect-Screen '[XlatTable]'
        Send-Key Spacebar 32 # Open CodePg from Help.
        Expect-Screen 'Unicode codepage:'
        [PromptConsole]::Clipboard('1251')
        Send-Key Insert 0 $shift
        Expect-Screen 'codepage:1251'
        [PromptConsole]::Clipboard('1' + [char]13)
        Send-Key V 22 $control
        Expect-Screen 'Paste contains control characters'
        Send-Key Escape 27
        Expect-Screen 'codepage:1251' 'Paste contains control characters'
        Send-Key Enter 13
        Expect-Screen '1251/Odd' 'Unicode codepage:'
        Send-Key Enter 13
        Expect-Screen 'Last' '1251/Odd'
        Send-Key F8; Send-Key F4; Send-Key PageDown # F8, F4, PgDn
        Expect-Screen 'No history exists'
        Send-Key Enter 13
        Expect-Screen 'codepage:1251' 'No history exists'
        Check-FieldHelp '[StringEdit]' 'codepage:1251' -Legacy
        Send-Key Escape 27; Send-Key Escape 27
        Assert-Unchanged
    }
    $strings = 'alpha-entry' + [char]0 + 'needle-target' + [char]0
    Exercise 'filter.bin' ([Text.Encoding]::ASCII.GetBytes($strings)) {
        Send-Key W 23 $control # Ctrl+W
        Expect-Screen ' Strings '
        Send-Key G 7 $control
        Expect-Screen '[Strings]'
        for ($row = 0; $row -lt 5; $row++) { Send-Key DownArrow }
        Send-Key Spacebar 32
        Expect-Screen ' Filter ' '[Strings]'
        Expect-Screen '1Help'
        [PromptConsole]::Clipboard('needle-*')
        Send-Key V 118 $alt # Alt+V
        Expect-Screen 'needle-*'
        Reject-ControlPaste
        Check-FieldHelp '[StringEdit]' 'needle-*'
        Send-Key G 7 $control
        Expect-Screen '[StringEdit]'
        [PromptConsole]::Clipboard('wrong-filter')
        Send-Key V 22 $control
        Send-Key Escape 27
        Expect-Screen 'needle-*' 'wrong-filter'
        Send-Key Enter 13
        Expect-Screen '1 string'
        Send-Key F9; Send-Key PageDown
        Expect-Screen 'History' '1Help'
        Send-Key G 7 $control; Send-Key F1
        Expect-Screen 'History' '[StringEdit]'
        Send-Key Enter 13
        Expect-Screen 'needle-*' 'History'
        Send-Key Escape 27; Send-Key Escape 27
        Assert-Unchanged
    }
    $manifest = 'caf' + [char]0xe9 + '.hxe'
    $metadata = [Text.Encoding]::UTF8.GetBytes("hiewbie-extension 4`nkind=operation`nid=prompt-test`nname=Local complement`noperation=invert-block`n")
    $sectionName = [Text.Encoding]::UTF8.GetBytes('hiewbie.manifest')
    $payload = [byte[]](@($sectionName.Length) + $sectionName + $metadata)
    $sectionLength = [Collections.Generic.List[byte]]::new()
    $remainingLength = $payload.Length
    do {
        $low = $remainingLength -band 0x7f
        $remainingLength = $remainingLength -shr 7
        if ($remainingLength) { $low = $low -bor 0x80 }
        $sectionLength.Add([byte]$low)
    } while ($remainingLength)
    [IO.File]::WriteAllBytes((Join-Path $root $manifest),
        [byte[]](@(0,97,115,109,1,0,0,0,0) + $sectionLength.ToArray() + $payload))
    Exercise 'manifest.bin' ([byte[]](16,32,48,64)) {
        Send-Key F11
        Send-Key F1
        Expect-Screen '[Extensions]'
        Send-Key Spacebar 32
        Expect-Screen 'Path:'
        [PromptConsole]::Clipboard($manifest)
        Send-Key V 22 $control
        Expect-Screen $manifest 'Local complement'
        Reject-ControlPaste
        Check-FieldHelp '[StringEdit]' $manifest
        Send-Key Enter 13
        Expect-Screen 'Local complement'
        Send-Key F2; Send-Key PageDown
        Expect-Screen 'History'
        Send-Key Enter 13
        Expect-Screen $manifest 'History'
        Send-Key Escape 27; Send-Key Escape 27
        Assert-Unchanged
    }
    $savedBits = [byte[]](130,3,4)
    Exercise 'integer-bits.bin' ([byte[]](2,3,4)) {
        # HIEW's untitled bit panel shows the bits, then the value in hex.
        Send-Key F4; Send-Key F2; Send-Key F3; Send-Key F4
        Expect-Screen '00000010'
        Send-Key F1; Expect-Screen '[BitsEdit]'
        Send-Key DownArrow; Send-Key DownArrow; Send-Key Spacebar 32
        Expect-Screen '10000010' '[BitsEdit]'
        Assert-Unchanged
        Send-Key F1; Expect-Screen '[BitsEdit]'
        Send-Key DownArrow; Send-Key DownArrow; Send-Key DownArrow; Send-Key DownArrow
        Send-Key Spacebar 32
        Expect-Screen '82 03 04' '10000010'
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
        Assert-Bytes $savedBits
    } $savedBits
    $savedInteger = [byte[]](26,0,0,0,5,6,7,8)
    Exercise 'integer.bin' ([byte[]](165,2,3,4,5,6,7,8)) {
        Send-Key F3; Send-Key F 70 # F3, pending Hex nibble F
        # HIEW's untitled value field holds the dword with the pending digit
        # and has no function keys; Enter applies it.
        Send-Key F3 0 $alt # Alt+F3
        Expect-Screen '040302F5'
        [PromptConsole]::Clipboard('1A')
        Send-Key Insert 0 $shift # Shift+Insert
        Expect-Screen '1A' '040302F5'
        Reject-ControlPaste
        Send-Key F1; Send-Key F9
        Assert-Unchanged
        Send-Key Enter 13
        Expect-Screen '1A 00 00 00-05 06 07 08'
        Send-Key F3 0 $alt; Send-Key PageDown
        Expect-Screen 'History'
        Send-Key Enter 13
        Expect-Screen '1A' 'History'
        Send-Key Escape 27
        Assert-Unchanged
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
        Assert-Bytes $savedInteger
    } $savedInteger

    Exercise 'base-footer.bin' ([byte[]](65,66,67,68,69,70,71,72)) {
        Send-Key RightArrow; Send-Key RightArrow
        Expect-Screen '00000002'
        Send-Key X 24 $control
        Expect-Screen ' Base '
        Expect-Screen '1Help'
        Expect-Screen '5This'
        [PromptConsole]::Clipboard('*95')
        Send-Key V 22 $control
        Expect-Screen '*95'
        Expect-Screen '1Help' '5This'
        $end = [PromptConsole]::Caret().Split(',')
        $interior = '{0},{1}' -f ([int]$end[0] - 1), $end[1]
        Send-Key LeftArrow
        Expect-Caret $interior
        [PromptConsole]::Modifier(17, $true, $control)
        try { Expect-Screen '5This' '1Help' }
        finally { [PromptConsole]::Modifier(17, $false, 0) }
        Send-Key G 7 $control
        Expect-Screen '[Base]'
        [PromptConsole]::Clipboard('wrong')
        Send-Key V 22 $control
        Expect-Screen '[Base]' 'wrong'
        Send-Key Escape 27
        Expect-Screen '*95' '[Base]'
        Expect-Caret $interior
        Send-Key F1
        Expect-Screen '[Base]'
        Send-Key Spacebar 32
        Expect-Screen '-00000002:' ' Base '
        Send-Key X 24 $control
        Expect-Screen ' Base '
        Expect-Screen '-00000002'
        Send-Key UpArrow; Send-Key Enter 13
        Expect-Screen '-00000002:' ' Base '
        Assert-Unchanged
    }
    Exercise 'strings-store.bin' ([byte[]](0,65,66,67,0,68,69,70,0)) {
        $output = Join-Path $root 'strings-store-output.txt'
        $expected = [Text.Encoding]::ASCII.GetBytes(" 00000001: ABC`a`r`n 00000005: DEF`a`r`n")
        Send-Key W 23 $control
        Expect-Screen 'A01  File'
        Send-Key F10
        Expect-Screen ' Store '
        $start = [PromptConsole]::Caret().Split(',')
        [PromptConsole]::Clipboard('strings-store.bin')
        Send-Key V 22 $control
        $end = [int]$start[0] + 'strings-store.bin'.Length
        Expect-Caret ('{0},{1}' -f $end, $start[1])
        $interior = '{0},{1}' -f ($end - 1), $start[1]
        Send-Key LeftArrow
        Expect-Caret $interior
        # Other consoles report Shift+Enter as Enter while VT input is on.
        if ($TerminalBackend -eq 'WindowsTerminal') {
            Send-Key Enter 13 $shift
            Start-Sleep -Milliseconds 500
            Expect-Screen ' Store ' 'distinct from the open'
            Expect-Caret $interior
        }
        Send-Key Enter 13
        Expect-Screen 'distinct from the open'
        Expect-Caret $interior
        Assert-Unchanged
        Send-Key G 7 $control
        Expect-Screen '[Strings Store]'
        [PromptConsole]::Clipboard('discarded-store.txt')
        Send-Key V 22 $control
        Send-Key Escape 27
        Expect-Screen ' Store ' 'discarded-store.txt'
        Expect-Caret $interior
        Send-Key U 21 $control
        [PromptConsole]::Clipboard('strings-store-output.txt')
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen 'Stored 2 string rows'
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($output)) -cne
            [Convert]::ToBase64String($expected)) { throw 'Strings Store retry wrote unexpected bytes.' }
        $outputStamp = [IO.File]::GetLastWriteTimeUtc($output)
        Send-Key F10
        Expect-Screen 'strings-store-output.txt' 'Replace the existing file'
        Send-Key PageDown
        Expect-Screen 'History'
        Expect-Screen 'strings-store-output.txt'
        Send-Key Enter 13
        Expect-Screen 'strings-store-output.txt' 'History'
        Expect-Screen ' Store ' 'Replace the existing file'
        if ([IO.File]::GetLastWriteTimeUtc($output) -ne $outputStamp) {
            throw 'Recalling a Strings Store path rewrote the output.'
        }
        Send-Key Escape 27
        Expect-Screen 'A01  File'
        Send-Key Escape 27
        Expect-Screen 'strings-store.' 'A01  File'
    }
    $savedScreenBytes = [byte[]](68,165,67)
    Exercise 'screen.bin' ([byte[]](65,66,67)) {
        Send-Key F4; Send-Key F2
        Send-Key F3; Send-Key D4 52; Send-Key D4 52; Send-Key A 65
        Send-Key P 112 $alt
        Expect-Screen 'Save screen (HIEW)'
        [PromptConsole]::Clipboard('capture.txt')
        Send-Key V 22 $control; Send-Key Enter 13
        $capture = Join-Path $root 'capture.txt'
        $deadline = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 40
        } until ([IO.File]::Exists($capture) -or $deadline.Elapsed.TotalSeconds -ge 15)
        $expected = [IO.File]::ReadAllBytes($capture)
        if ($expected.Length -ne 1863 -or
                ![Text.Encoding]::ASCII.GetString($expected).Contains('44 A2 43')) {
            throw 'The disk snapshot did not capture the pending nibble.'
        }

        Send-Key P 112 $alt
        Expect-Screen 'Save screen (HIEW)'
        [PromptConsole]::Clipboard('*')
        Send-Key V 22 $control
        $format = [PromptConsole]::WaitForClipboardFormat(13)
        if ($format -ne 13) {
            throw ("The clipboard has format $format before Enter accepts the reserved destination: " +
                [PromptConsole]::ClipboardState())
        }
        Send-Key Enter 13
        Expect-Screen 'Screen copied to the clipboard' 'Save screen (HIEW)'
        if ([PromptConsole]::WaitForClipboardFormat(7) -ne 7) {
            throw 'The default export must publish CF_OEMTEXT first.'
        }
        $clipboard = [PromptConsole]::ClipboardBytes(7)
        if ($clipboard.Length -le $expected.Length -or $clipboard[$expected.Length] -ne 0 -or
            [Convert]::ToBase64String([byte[]]$clipboard[0..($expected.Length - 1)]) -ne
            [Convert]::ToBase64String($expected)) {
            throw 'The OEM clipboard text differs from the HIEW file export.'
        }
        Assert-Unchanged

        Send-Key G 103 # Clear the clipboard notice while retaining the pending Hex digit.
        Expect-Screen 'EDITMODE' 'Screen copied to the clipboard'
        $inputPage = [PromptConsole]::GetConsoleCP()
        $outputPage = [PromptConsole]::GetConsoleOutputCP()
        # ConPTY on build 17763 reports page 0 until a program sets one.
        $oemPage = [Globalization.CultureInfo]::CurrentCulture.TextInfo.OEMCodePage
        if (!$inputPage) { $inputPage = $oemPage }
        if (!$outputPage) { $outputPage = $oemPage }
        try {
            if (![PromptConsole]::SetConsoleCP(866) -or ![PromptConsole]::SetConsoleOutputCP(866)) {
                throw 'Could not set the alternate console code page.'
            }
            $sentinel = 'previous screen'
            [IO.File]::WriteAllText($capture, $sentinel, [Text.Encoding]::ASCII)
            $captureStamp = [IO.File]::GetLastWriteTimeUtc($capture)
            Send-Key P 112 $alt
            Expect-Screen 'Save screen (HIEW)'
            [PromptConsole]::Clipboard('capture.txt')
            Send-Key V 22 $control; Send-Key Enter 13
            Expect-Screen 'Replace the existing file'
            if ([IO.File]::ReadAllText($capture) -cne $sentinel -or
                [IO.File]::GetLastWriteTimeUtc($capture) -ne $captureStamp) {
                throw 'The output changed before accepting overwrite.'
            }
            Send-Key Y 121
            Expect-Screen 'EDITMODE' 'Save screen (HIEW)'
            # A reader that has the file open makes its replacement fail, so look only at its length first.
            $deadline = [Diagnostics.Stopwatch]::StartNew()
            do { Start-Sleep -Milliseconds 40 } until (
                [IO.FileInfo]::new($capture).Length -eq $expected.Length -or $deadline.Elapsed.TotalSeconds -ge 15)
            $alternate = [IO.File]::ReadAllBytes($capture)
            if ([Convert]::ToBase64String($alternate) -cne [Convert]::ToBase64String($expected)) {
                $difference = 0
                while ($difference -lt [Math]::Min($alternate.Length, $expected.Length) -and
                    $alternate[$difference] -eq $expected[$difference]) { $difference++ }
                throw "The alternate export has $($alternate.Length) bytes (expected $($expected.Length)); first difference at byte $difference."
            }
            Send-Key P 112 $alt
            Expect-Screen 'Save screen (HIEW)'
            Send-Key D8 42 $shift; Send-Key Enter 13
            Expect-Screen 'Screen copied to the clipboard' 'Save screen (HIEW)'
            $alternateClipboard = [PromptConsole]::ClipboardBytes(7)
            if ([PromptConsole]::WaitForClipboardFormat(7) -ne 7 -or
                $alternateClipboard.Length -le $expected.Length -or $alternateClipboard[$expected.Length] -ne 0 -or
                [Convert]::ToBase64String([byte[]]$alternateClipboard[0..($expected.Length - 1)]) -cne
                [Convert]::ToBase64String($expected)) {
                throw 'The alternate console code page changed the OEM clipboard payload.'
            }
            Assert-Unchanged
        } finally {
            $inputRestored = [PromptConsole]::SetConsoleCP($inputPage)
            $outputRestored = [PromptConsole]::SetConsoleOutputCP($outputPage)
            if (!$inputRestored -or !$outputRestored) { throw 'Failed to restore the console code pages.' }
        }

        Send-Key P 112 $alt
        Expect-Screen 'Save screen (HIEW)'
        Send-Key F2
        Expect-Screen 'Save full screen (UTF-8)'
        Send-Key D8 42 $shift; Send-Key Enter 13
        Expect-Screen 'Screen copied to the clipboard' 'Save full screen (UTF-8)'
        if ([PromptConsole]::WaitForClipboardFormat(13) -ne 13) {
            throw 'The full-frame clipboard must publish CF_UNICODETEXT.'
        }
        $unicode = [Text.Encoding]::Unicode.GetString([PromptConsole]::ClipboardBytes(13))
        $rows = $unicode.Split([char]0)[0] -split "\r\n"
        if ($rows.Length -ne 26 -or !$rows[0].Contains('screen.bin') -or
            !$rows[1].Contains('44 A2 43') -or $rows[25] -ne '') {
            throw 'The Unicode clipboard text did not retain the complete frame.'
        }
        Assert-Unchanged
        Send-Key D5 53
        Send-Key F9
        Expect-Screen 'FUO' 'EDITMODE'
        Assert-Bytes $savedScreenBytes
    } $savedScreenBytes
    if ($VtInputDirectory) {
        Invoke-Check 'vt-key-report-redaction' { Check-KeyReport }
        Exercise 'vt-raw-base.bin' ([byte[]](144,144,144,144)) {
            Send-Key A 1 $control
            Expect-Screen 'ARM revision'
            Send-Key D3 51
            Send-Key V 118
            [PromptConsole]::Clipboard('3000')
            Send-Key Insert 0 $shift
            Expect-Screen '3000'
            $endX, $y = [PromptConsole]::Caret().Split(',')
            $caret = "$([int]$endX - 1),$y"
            Send-Key LeftArrow
            Expect-Caret $caret
            [PromptConsole]::Clipboard([string][char]0xe9)
            Send-Key V 22 $control
            Expect-Screen 'Paste requires ASCII' 'Raw base              3000'
            Expect-Screen '3000'
            Expect-Caret $caret

            $esc = [string][char]27
            $begin = $esc + '[200~'
            $end = $esc + '[201~'
            Send-VtFixture 7 ($begin + '5000' + [char]13 + $esc + '[20~' + $end)
            Expect-Screen 'Paste contains control characters' '5000'
            Expect-Screen '3000' 'Raw base              3000'
            Expect-Caret $caret
            Send-VtFixture 8 ($begin + [char]0xe9 + $end)
            Expect-Screen 'Paste requires ASCII' 'Raw base              3000'
            Expect-Screen '3000'
            Expect-Caret $caret
            Send-VtFixture 9 ($begin + ('1' * 65) + $end)
            Expect-Screen 'Paste exceeds the field limit' '11111111'
            Expect-Screen '3000' 'Raw base              3000'
            Expect-Caret $caret

            Send-Key U 21 $control
            Send-VtFixture 10 ($begin + '4000' + $end)
            Expect-Screen '4000' 'Raw base              4000'
            Assert-Unchanged
            Send-Key Enter 13
            Expect-Screen 'Raw base              4000'
            Send-Key Enter 13
            Expect-Screen 'nop' 'ARM revision'
            Assert-Unchanged
        }
        Exercise 'vt-crypt.bin' ([byte[]](0,85,170,255)) {
            Send-Key F3; Send-Key F7
            Expect-Screen '[ Byte/Forward ]'
            [PromptConsole]::Clipboard("XOR AL,55`r`nLOOP 1")
            Send-Key Insert 0 $shift
            Expect-Screen 'LOOP 1'
            $esc = [string][char]27
            $begin = $esc + '[200~'
            $end = $esc + '[201~'
            Send-VtFixture 11 ($begin + 'MOV AL,0' + [char]13 + $esc + '[20~' + $end)
            Expect-Screen 'Crypt program input contains a control character' 'MOV AL,0'
            Expect-Screen 'LOOP 1'
            # Enter on the empty line opens the one-line instruction field.
            Send-Key Enter 13
            Expect-Screen (([string][char]0x2591) * 30)
            [PromptConsole]::Clipboard("MOV AL,1`r`nLOOP 2")
            Send-Key V 22 $control
            Expect-Screen 'Paste one Crypt instruction at a time' 'LOOP 2'
            Send-VtFixture 12 ($begin + '; note' + $end)
            Expect-Screen '; note'
            Send-Key Enter 13
            # Comment lines have no instruction number (CRY-01).
            Expect-Screen (([string][char]0x2551) + '    ; note')
            Send-Key Escape 27
            # F11 Trace runs XOR AL,55 on the registers only, and gray Minus
            # returns the start line to the first instruction.
            Send-Key F11
            Expect-Screen ('  2' + [char]0x2192 + 'LOOP 1')
            Expect-Screen 'rax=00000000`00000055'
            Send-Key Subtract 45
            Expect-Screen ('  1' + [char]0x2192 + 'XOR AL,55')
            Assert-Unchanged
            Send-Key F2
            Expect-Screen '[ Word/Forward ]'
            Assert-Unchanged
            Send-Key F7
            Expect-Screen '7Crypt'
            Assert-Unchanged
            Send-Key F7
            Expect-Screen '+0000  55 55'
            Assert-Unchanged
            Send-Key Enter 13
            Expect-Screen '55 55 AA FF'
            Assert-Unchanged
            Send-Key F9
            Expect-Screen 'FUO' 'EDITMODE'
        } ([byte[]](85,85,170,255))
    }
    if ($TerminalBackend -eq 'WindowsTerminal') { Check-WindowsTerminalHostInput }
    if ($DeviceFixtures) {
        . (Join-Path $PSScriptRoot 'windows_device_fixture.ps1')
        Invoke-Check 'disposable-windows-device-fixtures' { Exercise-WindowsDevices }
    }
    $minimumScenarios = if ($TerminalBackend -eq 'WindowsTerminal') {
        36 + [int][bool] $SessionTests
    } elseif ($ScenarioProfile -eq 'Windows1809Minimum') {
        44
    } elseif ($TerminalBackend -eq 'RawConPTY') {
        34
    } else {
        31
    }
    if ($script:scenarioResults.Count -lt $minimumScenarios) {
        throw "Only $($script:scenarioResults.Count) of $minimumScenarios required scenarios ran."
    }
    if ($TerminalBackend -eq 'RawConPTY' -and $script:resizeRequestNumber -ne 3) {
        throw 'Raw ConPTY evidence did not apply all three required resizes.'
    }
    if ($null -eq $script:architectureProof) { throw 'No editor process architecture was attested.' }
    if ($SharedP0Directory) {
        . (Join-Path $PSScriptRoot 'windows_p0_replay.ps1')
        Invoke-P0Replay $SharedP0Directory
    }
    $suiteStatus = 'passed'
} catch {
    $suiteError = $_.Exception.GetBaseException().Message
    throw
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
    if ($nesRoot) { Remove-Item -LiteralPath $nesRoot -Recurse -Force -ErrorAction SilentlyContinue }
    $suiteTimer.Stop()
    $reportDirectory = Split-Path -Parent $Report
    if ($reportDirectory) { [IO.Directory]::CreateDirectory($reportDirectory) | Out-Null }
    $record = [ordered]@{
        schema_version = 2
        commit = $Commit
        target = $ExpectedTarget
        scenario_profile = $ScenarioProfile
        host_inspection = $hostInspection
        result = $suiteStatus
        started_utc = $suiteStarted.ToString('o')
        duration_ms = [long] $suiteTimer.Elapsed.TotalMilliseconds
        candidate = [ordered]@{
            sha256 = $binaryHash
            size = [IO.FileInfo]::new($Binary).Length
            machine = $inspectionRecord.metadata.machine
            pe_subsystem_version = $inspectionRecord.metadata.pe_subsystem_version
            linked_runtime_requirements = @($inspectionRecord.metadata.libraries)
        }
        os = [ordered]@{
            version = [Environment]::OSVersion.Version.ToString()
            build = [Environment]::OSVersion.Version.Build
        }
        cpu = $script:architectureProof
        terminal = [ordered]@{
            backend = $TerminalBackend
            transport = if ($TerminalBackend -eq 'NativeConsole') { 'WindowsConsole' } else { 'ConPTY' }
            windows_terminal_host = ($TerminalBackend -eq 'WindowsTerminal')
            input_transport = if ($TerminalBackend -eq 'WindowsTerminal') {
                'SendInput and Win32 console records'
            } else {
                'Win32 console records and optional ConPTY VT fixtures'
            }
            columns = 80
            rows = 25
            resize_requests = $script:resizeRequestNumber
            received_keys = $script:receivedKeys.ToArray()
        }
        scenario_count = $script:scenarioResults.Count
        scenarios = $script:scenarioResults.ToArray()
    }
    if ($suiteError) { $record.error = $suiteError }
    [IO.File]::WriteAllText($Report, ($record | ConvertTo-Json -Depth 10),
        (New-Object Text.UTF8Encoding($false)))
}
Write-Output 'WINDOWS PROMPT SMOKE PASSED'
