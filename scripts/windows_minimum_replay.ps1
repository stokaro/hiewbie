# Replay one Windows x64 candidate on build 17763, the selected minimum.
# Run it on Windows Server 2019 or in a Hyper-V isolated ltsc2019 container.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][string] $Inspection,
    [Parameter(Mandatory = $true)][string] $Report,
    [Parameter(Mandatory = $true)][string] $Commit,
    [string] $HostInspectionDirectory
)
$ErrorActionPreference = 'Stop'

# With Windows PowerShell -File, PSScriptRoot can be empty during parameter binding.
if (!$PSBoundParameters.ContainsKey('HostInspectionDirectory')) {
    $HostInspectionDirectory = Join-Path $PSScriptRoot '..\host-inspection'
}
$Binary = (Resolve-Path -LiteralPath $Binary).Path
$HostInspectionDirectory = (Resolve-Path -LiteralPath $HostInspectionDirectory).Path
$Inspection = (Resolve-Path -LiteralPath $Inspection).Path
$Report = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$resize = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid()))
try {
    $arguments = @(
        '-NoLogo', '-NoProfile', '-File', (Join-Path $PSScriptRoot 'windows_prompt_smoke.ps1'),
        '-Binary', $Binary, '-IsolatedConsole',
        '-ExpectedTarget', 'x86_64-pc-windows-msvc', '-ExpectedMachine', 'x86_64',
        '-Commit', $Commit, '-Inspection', $Inspection, '-Report', $Report,
        '-HostInspectionDirectory', $HostInspectionDirectory,
        '-TerminalBackend', 'RawConPTY', '-ScenarioProfile', 'Windows1809Minimum',
        '-ResizeRequestDirectory', $resize.FullName
    )
    $requests = @(0..2 | ForEach-Object { Join-Path $resize.FullName "resize-${_}.txt" })
    & (Join-Path $PSScriptRoot 'run_conpty.ps1') -Executable (Join-Path $PSHOME 'powershell.exe') `
        -Arguments $arguments -ResizeRequests $requests -TimeoutSeconds 300 `
        -Trace ([IO.Path]::ChangeExtension($Report, '.vt')) `
        -RequireText 'WINDOWS PROMPT SMOKE PASSED' -RejectTerminalQueries
    if ($LASTEXITCODE -ne 0) { throw 'The minimum Windows replay failed.' }
} finally {
    Remove-Item -LiteralPath $resize.FullName -Recurse -Force
}
