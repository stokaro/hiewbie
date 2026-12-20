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

try {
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
