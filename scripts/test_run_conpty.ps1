# Verify the ConPTY host independently of hiewbie and its clipboard regression.
$ErrorActionPreference = 'Stop'
$runner = Join-Path $PSScriptRoot 'run_conpty.ps1'
$windowsPowerShell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
$root = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-conpty-check-' + [Guid]::NewGuid())
[IO.Directory]::CreateDirectory($root) | Out-Null

function Test-ConPty([string] $Command, [string] $Log, [int] $Status, [string] $Marker = '',
        [int] $Seconds = 30, [string[]] $InputFiles = @()) {
    $trace = Join-Path $root $Log
    $child = @('-NoLogo', '-NoProfile', '-NonInteractive', '-Command', $Command)
    # Expected failures print a diagnostic. Preserve and check the exit status.
    & $runner -Executable $windowsPowerShell -Arguments $child -Trace $trace -RequireText $Marker `
        -TimeoutSeconds $Seconds -InputFiles $InputFiles
    if ($LASTEXITCODE -ne $Status) { throw "$Log expected status $Status, saw $LASTEXITCODE." }
}

function Test-MinimumReplayArguments {
    # Windows PowerShell -File binds defaults before it sets PSScriptRoot.
    # Launch the unmodified wrapper from a different directory on every host.
    # Only the console boundary is a stand-in. It records the forwarded path.
    $scripts = New-Item -ItemType Directory -Path (Join-Path $root 'probe scripts')
    $default = New-Item -ItemType Directory -Path (Join-Path $root 'host-inspection')
    $override = New-Item -ItemType Directory -Path (Join-Path $root 'explicit fixtures')
    $replayScript = Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'windows_minimum_replay.ps1') `
        -Destination $scripts.FullName -PassThru
    @'
param([string[]] $Arguments, [string] $Trace)
$index = [Array]::IndexOf($Arguments, '-HostInspectionDirectory')
if ($index -lt 0) { throw 'Missing TEST-006 fixture directory.' }
[IO.File]::WriteAllText($Trace, $Arguments[$index + 1])
exit 0
'@ | Set-Content -LiteralPath (Join-Path $scripts.FullName 'run_conpty.ps1') -Encoding Ascii
    foreach ($directory in $default, $override) {
        $report = Join-Path $root ($directory.Name + '.json')
        $options = @()
        if ($directory -eq $override) { $options = @('-HostInspectionDirectory', $directory.FullName) }
        & $windowsPowerShell -NoLogo -NoProfile -File $replayScript.FullName -Binary $windowsPowerShell `
            -Inspection $replayScript.FullName -Report $report -Commit ('a' * 40) @options
        if ($LASTEXITCODE -ne 0) { throw 'Minimum replay failed before launching ConPTY.' }
        if ([IO.File]::ReadAllText([IO.Path]::ChangeExtension($report, '.vt')) -ne $directory.FullName) {
            throw 'The minimum replay used the wrong TEST-006 directory.'
        }
    }
}

# The host tells that it could not send the input, not only that the child failed.
function Test-RefusedInput {
    $large = Join-Path $root 'large.input'
    [IO.File]::WriteAllBytes($large, (New-Object byte[] (128 * 1024 + 1)))
    # Windows PowerShell makes an error record of each line on standard error.
    $ErrorActionPreference = 'Continue'
    $output = & $windowsPowerShell -NoLogo -NoProfile -File $runner -Executable $windowsPowerShell `
        -Arguments '-NoProfile' -Trace (Join-Path $root 'large.vt') -TimeoutSeconds 5 -InputFiles $large 2>&1
    if ($LASTEXITCODE -ne 1 -or "$output" -notmatch 'ConPTY input failed') {
        throw "The host did not report the refused input: $output"
    }
}

try {
    Test-MinimumReplayArguments
    $child = @('-NoLogo', '-NoProfile', '-NonInteractive', '-Command', 'Write-Output "MEMORY OK"')
    & $runner -Executable $windowsPowerShell -Arguments $child -DiscardTrace -RequireText 'MEMORY OK'
    if ($LASTEXITCODE -ne 0) { throw 'The in-memory trace lost its marker.' }
    & $runner -Executable $windowsPowerShell -Arguments $child -DiscardTrace -RequireText 'NOT PRESENT'
    if ($LASTEXITCODE -ne 1) { throw 'The in-memory trace accepted a missing marker.' }
    Test-ConPty 'Write-Output "CHILD EXIT"; exit 37' 'exit.vt' 37
    Test-ConPty 'Write-Output "INTERRUPTED"; exit -1073741510' 'interrupt.vt' -1073741510
    Test-ConPty 'Write-Output "OTHER OUTPUT"' 'missing.vt' 1 'EXPECTED MARKER'
    Test-ConPty 'for ($i=0;$i -lt 3000;$i++) { Write-Output ("z"*70) }; Write-Output "DRAIN OK"' 'flood.vt' 0 'DRAIN OK'
    Test-ConPty 'Write-Output "INPUT NOT CONSUMED"' 'input.vt' 1 '' 30 `
        -InputFiles @((Join-Path $root 'never-published.input'))
    # A rename holds the file that it publishes for a moment, with the right to
    # delete it. The host must read the file all the same.
    $published = Join-Path $root 'published.input'
    $holder = [IO.FileStream]::new($published, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write,
        [IO.FileShare]'ReadWrite, Delete', 4096, [IO.FileOptions]::DeleteOnClose)
    try {
        $line = [Text.Encoding]::ASCII.GetBytes("held`r")
        $holder.Write($line, 0, $line.Length)
        $holder.Flush()
        Test-ConPty 'Write-Output ("GOT " + [Console]::ReadLine())' 'published.vt' 0 'GOT held' 30 `
            -InputFiles @($published)
    } finally {
        $holder.Dispose()
    }
    Test-RefusedInput
    $queryTrace = Join-Path $root 'query.vt'
    [IO.File]::WriteAllBytes($queryTrace, [byte[]](65,27,91,54,110,66))
    & $runner -InspectTrace $queryTrace -RejectTerminalQueries
    if ($LASTEXITCODE -ne 1) { throw 'Terminal query detector accepted a device-status query.' }

    $nested = '$child = Start-Process powershell.exe -NoNewWindow -PassThru -ArgumentList "-NoProfile", "-Command", "Start-Sleep -Seconds 60"; Write-Output ("DESCENDANT PID " + $child.Id); Start-Sleep -Seconds 60'
    Test-ConPty $nested 'timeout.vt' 1 '' 12
    $trace = [IO.File]::ReadAllText((Join-Path $root 'timeout.vt'))
    $match = [regex]::Match($trace, 'DESCENDANT PID ([0-9]+)')
    if (!$match.Success) { throw 'Descendant test never launched.' }
    $childId = [int] $match.Groups[1].Value
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    while (Get-Process -Id $childId -ErrorAction SilentlyContinue) {
        if ($deadline.Elapsed.TotalSeconds -ge 2) { throw 'ConPTY test descendant survived cancellation.' }
        Start-Sleep -Milliseconds 40
    }
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
Write-Output 'WINDOWS CONPTY HOST PASSED'
exit 0
