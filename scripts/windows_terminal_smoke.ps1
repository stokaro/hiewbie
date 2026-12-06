# Run the Windows console workflow inside an interactive Windows Terminal pane.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][string] $Inspection,
    [Parameter(Mandatory = $true)][string] $Commit,
    [Parameter(Mandatory = $true)][string] $Target,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64', 'aarch64')][string] $Machine,
    [Parameter(Mandatory = $true)][string] $Report
)
$ErrorActionPreference = 'Stop'
if (!$env:WT_SESSION) {
    throw 'Open this script in Windows Terminal; WT_SESSION is not present.'
}

$suite = Join-Path $PSScriptRoot 'windows_prompt_smoke.ps1'
& $suite -Binary $Binary -Inspection $Inspection -Commit $Commit -ExpectedTarget $Target `
    -ExpectedMachine $Machine -Report $Report -TerminalBackend WindowsTerminal -IsolatedConsole
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Output "Windows Terminal evidence written to $Report"
