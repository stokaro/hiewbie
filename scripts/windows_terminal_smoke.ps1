# Run the Windows console workflow inside an interactive Windows Terminal pane.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][string] $Inspection,
    [Parameter(Mandatory = $true)][string] $Commit,
    [Parameter(Mandatory = $true)][string] $Target,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64', 'aarch64')][string] $Machine,
    [Parameter(Mandatory = $true)][string] $Report,
    [string] $SessionTests = ''
)
$ErrorActionPreference = 'Stop'
if (!$env:WT_SESSION) {
    throw 'Open this script in Windows Terminal; WT_SESSION is not present.'
}
$terminalPackage = @(Get-AppxPackage |
    Where-Object { $_.Name -in @('Microsoft.WindowsTerminal', 'Microsoft.WindowsTerminalPreview') } |
    Sort-Object Version -Descending | Select-Object -First 1)
if ($terminalPackage.Count -ne 1) {
    throw 'The Windows Terminal package version is unavailable.'
}

$suite = Join-Path $PSScriptRoot 'windows_prompt_smoke.ps1'
& $suite -Binary $Binary -Inspection $Inspection -Commit $Commit -ExpectedTarget $Target `
    -ExpectedMachine $Machine -Report $Report -TerminalBackend WindowsTerminal -IsolatedConsole `
    -SessionTests $SessionTests
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$record = Get-Content -LiteralPath $Report -Raw | ConvertFrom-Json
if ($record.result -ne 'passed' -or !$record.terminal.windows_terminal_host) {
    throw 'The Windows Terminal prompt report did not pass as host evidence.'
}
$record.terminal | Add-Member -NotePropertyName host_package `
    -NotePropertyValue $terminalPackage[0].Name -Force
$record.terminal | Add-Member -NotePropertyName host_version `
    -NotePropertyValue $terminalPackage[0].Version.ToString() -Force
[IO.File]::WriteAllText($Report, ($record | ConvertTo-Json -Depth 10),
    (New-Object Text.UTF8Encoding($false)))
Write-Output "Windows Terminal evidence written to $Report"
