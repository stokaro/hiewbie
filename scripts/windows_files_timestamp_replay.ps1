# Compare the native Files timestamp columns with Windows time-zone conversion.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Candidate,
    [Parameter(Mandatory = $true)][ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')][string] $CandidateTarget,
    [Parameter(Mandatory = $true)][string] $Report,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'A dedicated Windows ConPTY is required.' }
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')
$binary = (Resolve-Path -LiteralPath $Candidate).Path
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$geometry = [PromptConsole]::Dimensions()
if ($geometry[0] -lt 80 -or $geometry[1] -lt 25) { throw 'Use a console of at least 80 by 25.' }
$zone = [TimeZoneInfo]::Local
$culture = [Globalization.CultureInfo]::InvariantCulture
$instants = @('2025-07-09T12:34:39Z', '2026-01-10T13:45:59Z', '2026-02-01T22:59:59Z')
$transitions = switch ($zone.Id) {
    'Central Europe Standard Time' { '2026-03-29T01:00:00Z'; '2026-10-25T01:00:00Z' }
    'Eastern Standard Time' { '2026-03-08T07:00:00Z'; '2026-11-01T06:00:00Z' }
    'Lord Howe Standard Time' { '2026-04-04T15:00:00Z'; '2026-10-03T15:30:00Z' }
}
$utcDates = @(
    foreach ($instant in $instants) { [DateTimeOffset]::Parse($instant, $culture).UtcDateTime }
    foreach ($transition in $transitions) {
        $utc = [DateTimeOffset]::Parse($transition, $culture).UtcDateTime
        foreach ($delta in -2,-1,0,1) { $utc.AddSeconds($delta) }
    }
)

function Wait-Frame([scriptblock] $Condition, [string] $Phase) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $previous = ''
    do {
        $screen = [PromptConsole]::Screen()
        if ($screen -ceq $previous -and (& $Condition $screen)) { return $screen }
        $previous = $screen
        Start-Sleep -Milliseconds 50
    } while ($timer.ElapsedMilliseconds -lt 5000)
    throw "Console did not reach phase $Phase."
}

$directory = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-files-clock-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($directory) | Out-Null
$app = $null
try {
    for ($index = 0; $index -lt $utcDates.Length; $index++) {
        $file = Join-Path $directory ('stamp-{0:D2}.bin' -f $index)
        [IO.File]::WriteAllBytes($file, [byte[]](0x41 + $index))
        [IO.File]::SetLastWriteTimeUtc($file, $utcDates[$index])
    }
    [PromptConsole]::MarkPrimary('Files timestamp replay start')
    $app = Start-Process -FilePath $binary -ArgumentList @('--mode', 'hex', '--kbd-flush', 'off', '--', 'stamp-00.bin') -WorkingDirectory $directory -NoNewWindow -PassThru
    $machines = [PromptConsole]::ProcessMachines($app.Handle)
    $machine = if ($machines[0] -eq 0) { $machines[1] } else { $machines[0] }
    $expectedMachine = if ($CandidateTarget -eq 'x86_64-pc-windows-msvc') { 0x8664 } else { 0xaa64 }
    if ($machine -ne $expectedMachine) { throw 'The candidate process architecture disagrees with CandidateTarget.' }
    $null = Wait-Frame { param($screen) $screen.Contains('hiewbie') -and $screen.Contains('stamp-00.bin') } 'Hex startup'
    [PromptConsole]::Key(120, 0, 0)
    $lastName = 'stamp-{0:D2}.bin' -f ($utcDates.Length - 1)
    $screen = Wait-Frame {
        param($frame)
        $frame.Contains($lastName) -and $frame -match '\d{2}-\d{2}-\d{4}\u2502\d{2}:\d{2}:\d{2}'
    } 'Files with generated timestamps'
    $results = for ($index = 0; $index -lt $utcDates.Length; $index++) {
        $name = 'stamp-{0:D2}.bin' -f $index
        $line = ($screen -split '\r?\n') | Where-Object {
            $_.Contains($name) -and $_ -match '\d{2}-\d{2}-\d{4}\u2502\d{2}:\d{2}:\d{2}'
        } | Select-Object -First 1
        $record = [regex]::Match($line, '(\d{2}-\d{2}-\d{4})\u2502(\d{2}:\d{2}:\d{2})')
        if (!$record.Success) { throw 'A generated Files row has no timestamp.' }
        $utc = $utcDates[$index]
        $rounded = $utc.AddSeconds($utc.Second % 2)
        $local = [TimeZoneInfo]::ConvertTimeFromUtc($rounded, $zone)
        $ticks = [int][Math]::Floor($local.Second / 2)
        $expected = $local.ToString('dd-MM-yyyy HH:mm', $culture) + (':{0:00}' -f $ticks)
        [ordered]@{
            source_utc = $utc.ToString('yyyy-MM-ddTHH:mm:ssZ', $culture)
            expected_dos_display = $expected
            actual_dos_display = $record.Groups[1].Value + ' ' + $record.Groups[2].Value
        }
    }
    [PromptConsole]::Key(27, 27, 0)
    $null = Wait-Frame { param($frame) !$frame.Contains($lastName) } 'return to Hex'
    [PromptConsole]::Key(121, 0, 0)
    if (!$app.WaitForExit(5000) -or $app.ExitCode -ne 0) { throw 'The Files test did not exit normally.' }
    for ($index = 0; $index -lt $utcDates.Length; $index++) {
        $path = Join-Path $directory ('stamp-{0:D2}.bin' -f $index)
        if ([IO.File]::GetLastWriteTimeUtc($path) -ne $utcDates[$index] -or
                [BitConverter]::ToString([IO.File]::ReadAllBytes($path)) -cne ('{0:X2}' -f (0x41 + $index))) {
            throw 'The generated source bytes or modification time changed.'
        }
    }
    $matchingRows = @($results | Where-Object { $_.actual_dos_display -ceq $_.expected_dos_display }).Count
    [ordered]@{
        candidate_source_commit = $CandidateCommit
        candidate_target = $CandidateTarget
        windows_build = [Environment]::OSVersion.Version.Build
        console = $geometry
        time_zone = $zone.Id
        native_process = ($machines[0] -eq 0)
        source_bytes_and_mtime_unchanged = $true
        matching_rows = $matchingRows
        rows = @($results)
    } | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    if ($matchingRows -ne $utcDates.Length) { throw "Files displayed $matchingRows of $($utcDates.Length) timestamps correctly." }
    Write-Output 'FILES TIMESTAMP REPLAY PASSED'
} finally {
    if ($null -ne $app) {
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        $app.Dispose()
    }
    if ([IO.Directory]::Exists($directory)) { Remove-Item -LiteralPath $directory -Recurse -Force }
}
