# Run the Windows console workflow inside an interactive Windows Terminal pane.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][string] $Inspection,
    [Parameter(Mandatory = $true)][string] $Commit,
    [Parameter(Mandatory = $true)][string] $Target,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64', 'aarch64')][string] $Machine,
    [Parameter(Mandatory = $true)][string] $Report,
    [string] $SessionTests = '',
    [string] $HemHost = '',
    [string] $FirstKeyFixture = '',
    [string] $SharedP0Directory = ''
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
    -SessionTests $SessionTests -SharedP0Directory $SharedP0Directory
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$record = Get-Content -LiteralPath $Report -Raw | ConvertFrom-Json
if ($record.result -ne 'passed' -or !$record.terminal.windows_terminal_host) {
    throw 'The Windows Terminal prompt report did not pass as host evidence.'
}
if ($SharedP0Directory) {
    $cases = Get-Content -LiteralPath (Join-Path $SharedP0Directory 'cases.json') -Raw | ConvertFrom-Json
    $last = @($record.scenarios | Select-Object -Last 21)
    $expected = @(foreach ($case in $cases) {
        if ($case.check_read_only) { "$($case.name).bin" }
        "$($case.name).bin"
        if ($case.reopen) { "$($case.name).bin" }
    })
    if ($expected.Count -ne 21 -or ($last.name -join ',') -cne ($expected -join ',') -or
            @($last | Where-Object { $_.status -ne 'passed' }).Count -ne 0) {
        throw 'Missing shared P0 launches in Windows Terminal.'
    }
    $ids = @($cases | ForEach-Object { $_.scenarios } | Sort-Object -Unique)
    if ($ids.Count -ne 13) { throw 'Incomplete P0 matrix in Windows Terminal.' }
    $record | Add-Member -NotePropertyName shared_p0 -NotePropertyValue @{
        launches = $last.Count
        scenarios = $ids
    }
}
if ($HemHost -or $FirstKeyFixture) {
    if (!$SessionTests -or !$HemHost -or !$FirstKeyFixture) {
        throw 'The HEM loan test needs SessionTests, HemHost and FirstKeyFixture.'
    }
    $keys = [IO.Path]::ChangeExtension($Report, '.hem-key.txt')
    $env:HIEWBIE_HEM_HOST = (Resolve-Path -LiteralPath $HemHost).Path
    $env:HIEWBIE_HEM_FIRST_KEY_FIXTURE = (Resolve-Path -LiteralPath $FirstKeyFixture).Path
    $env:HIEWBIE_TEST_HEM_KEY_REPORT = $keys
    try {
        & $SessionTests --ignored --exact `
            terminal::windows_session_tests::windows_terminal_lends_a_native_key_to_the_hem_module `
            --color never
        if ($LASTEXITCODE -ne 0) { throw "The HEM loan test exited with $LASTEXITCODE." }
        if ([IO.File]::ReadAllText($keys) -cne "0058 78`n") {
            throw 'The module did not read the native x key after F5.'
        }
        $record.terminal | Add-Member -NotePropertyName hem_first_key `
            -NotePropertyValue @{start='F5'; virtual_key=88; byte=120} -Force
        $record.terminal | Add-Member -NotePropertyName hem_resumed_key `
            -NotePropertyValue @{start='Enter'; virtual_key=89; byte=121} -Force
    } finally {
        Remove-Item Env:HIEWBIE_HEM_HOST, Env:HIEWBIE_HEM_FIRST_KEY_FIXTURE, Env:HIEWBIE_TEST_HEM_KEY_REPORT -ErrorAction SilentlyContinue
    }
}
$record.terminal | Add-Member -NotePropertyName host_package `
    -NotePropertyValue $terminalPackage[0].Name -Force
$record.terminal | Add-Member -NotePropertyName host_version `
    -NotePropertyValue $terminalPackage[0].Version.ToString() -Force
[IO.File]::WriteAllText($Report, ($record | ConvertTo-Json -Depth 10),
    (New-Object Text.UTF8Encoding($false)))
Write-Output "Windows Terminal evidence written to $Report"
