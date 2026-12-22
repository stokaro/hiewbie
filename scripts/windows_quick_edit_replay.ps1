# Run in a disposable attached console or a fresh ConPTY. Inject Win32
# records, never desktop input. The test only changes this console's mode.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'An isolated test console is required.' }
$Binary = (Resolve-Path -LiteralPath $Binary).Path
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')

function Wait-Hex([string] $State, [string] $Offset) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($child.HasExited) { throw "$case exited early ($($child.ExitCode))." }
        $screen = [PromptConsole]::Screen()
        $header = $screen.Split([char]10)[0]
        if ($header.Contains($State) -and $header.Contains($Offset) -and $screen.Contains('00000000:')) { return }
        Start-Sleep -Milliseconds 25
    } while ($timer.Elapsed.TotalSeconds -lt 8)
    throw "$case did not reach $State at $Offset."
}

function Test-QuickEdit([bool] $Quick, [string] $Mouse) {
    $case = "Quick Edit=$Quick, Mouse=$Mouse"
    # Start with Insert on and no mouse reporting. Windows needs
    # ENABLE_EXTENDED_FLAGS to honor a change to Quick Edit.
    $flags = ($original -bor 0xa0) -band (-bnot 0x50)
    if ($Quick) { $flags = $flags -bor 0x40 }
    [PromptConsole]::SetInputMode($flags)
    $before = [PromptConsole]::InputMode()
    if (($before -band 0x70) -ne ($flags -band 0x70)) { throw "$case was not established." }
    $output = [PromptConsole]::OutputMode()
    $cursor = [PromptConsole]::Cursor()
    [PromptConsole]::MarkPrimary($case, 4)
    $primary = [PromptConsole]::Screen()
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Binary
    $start.WorkingDirectory = $directory.FullName
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['APPDATA'] = $directory.FullName
    $start.EnvironmentVariables['LOCALAPPDATA'] = $directory.FullName
    $start.Arguments = '--mode=hex --offset=0 --kbd-flush=off --ini=mode.ini view.bin'
    [IO.File]::WriteAllLines((Join-Path $directory.FullName 'mode.ini'), @('[HiewIni 5.03]', "Mouse=$Mouse"))
    $child = [Diagnostics.Process]::Start($start)
    try {
        Wait-Hex 'FRO' '00000000'
        $active = [PromptConsole]::InputMode()
        # Raw input clears processed, line and echo. VT input is optional.
        $expected = $before -band (-bnot 7)
        if ($Mouse -eq 'On') { $expected = ($expected -bor 0x98) -band (-bnot 0x40) }
        if ($active -ne $expected -and $active -ne ($expected -bor 0x200)) {
            throw ('{0} changed unrelated input flags: inherited={1:X}, active={2:X}, expected={3:X} (+ optional VT).' -f
                $case, $before, $active, $expected)
        }
        [PromptConsole]::Mouse(28, 1, 1, 0, 0)
        [PromptConsole]::Mouse(22, 1, 1, 0, 1)
        [PromptConsole]::Mouse(22, 1, 0, 0, 0)
        if ($Mouse -eq 'On') { Wait-Hex 'FRO' '00000003' }
        [PromptConsole]::Key(221, 93, 0) # ]
        if ($Mouse -eq 'On') { Wait-Hex 'FRO' '00000005' }
        [PromptConsole]::Key(219, 91, 0) # [
        $selected = if ($Mouse -eq 'On') { '00000003' } else { '00000000' }
        # The F3 transition also fences input when the drag was ignored.
        [PromptConsole]::Key(114, 0, 0)
        Wait-Hex 'EDITMODE' $selected
        [PromptConsole]::Key(27, 27, 0)
        Wait-Hex '--------' $selected
        [PromptConsole]::Key(121, 0, 0)
        if (!$child.WaitForExit(8000) -or $child.ExitCode -ne 0) { throw "$case failed to exit on F10." }
    } finally {
        if (!$child.HasExited) { $child.Kill(); $child.WaitForExit() }
        $child.Dispose()
    }

    if ([PromptConsole]::InputMode() -ne $before -or [PromptConsole]::OutputMode() -ne $output) {
        throw "$case failed to restore the parent console modes."
    }
    if ([PromptConsole]::Cursor() -cne $cursor) { throw "$case failed to restore the parent cursor." }
    if ([PromptConsole]::Screen() -cne $primary) { throw "$case failed to restore the primary screen." }
    if ([PromptConsole]::PendingInput().Length) { throw "$case leaked keys to the parent." }
}

$original = [PromptConsole]::InputMode()
$directory = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid()))
try {
    [IO.File]::WriteAllBytes((Join-Path $directory.FullName 'view.bin'), [byte[]](0..63))
    foreach ($quick in @($true, $false)) {
        Test-QuickEdit $quick 'On'
        Test-QuickEdit $quick 'Off'
    }
} finally {
    try { [PromptConsole]::SetInputMode($original) }
    finally { Remove-Item -LiteralPath $directory.FullName -Recurse -Force }
}
Write-Output 'WINDOWS QUICK EDIT PASSED'
