# Open an 80 by 25 Windows Terminal window, run windows_terminal_smoke.ps1 in it
# and pass its result on. The window must stay in front, because some scenarios
# send keys to the desktop. The replay replaces the clipboard.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][string] $Inspection,
    [Parameter(Mandatory = $true)][string] $Commit,
    [Parameter(Mandatory = $true)][string] $Target,
    [Parameter(Mandatory = $true)][ValidateSet('x86_64', 'aarch64')][string] $Machine,
    [Parameter(Mandatory = $true)][string] $Report,
    # The editor's test program, for the console session test that needs
    # Windows Terminal's console host.
    [string] $SessionTests = '',
    [string] $HemHost = '',
    [string] $FirstKeyFixture = '',
    [string] $SharedP0Directory = '',
    [int] $TimeoutSeconds = 600
)
$ErrorActionPreference = 'Stop'
$package = Get-AppxPackage -Name Microsoft.WindowsTerminal |
    Sort-Object Version -Descending | Select-Object -First 1
if (!$package) { throw 'Windows Terminal is not installed.' }
$terminal = Join-Path $package.InstallLocation 'WindowsTerminal.exe'
$powerShell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'

$values = [ordered]@{
    Smoke = Join-Path $PSScriptRoot 'windows_terminal_smoke.ps1'
    Binary = (Resolve-Path -LiteralPath $Binary).Path
    Inspection = (Resolve-Path -LiteralPath $Inspection).Path
    Commit = $Commit
    Target = $Target
    Machine = $Machine
    Report = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
    SessionTests = if ($SessionTests) { (Resolve-Path -LiteralPath $SessionTests).Path } else { '' }
    HemHost = if ($HemHost) { (Resolve-Path -LiteralPath $HemHost).Path } else { '' }
    FirstKeyFixture = if ($FirstKeyFixture) { (Resolve-Path -LiteralPath $FirstKeyFixture).Path } else { '' }
    SharedP0Directory = if ($SharedP0Directory) { (Resolve-Path -LiteralPath $SharedP0Directory).Path } else { '' }
}
$directory = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid()))
try {
    # The window has no channel back to this script, so files carry the arguments
    # and the result.
    $values | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $directory.FullName 'arguments.json') -Encoding UTF8
    $runner = Join-Path $directory.FullName 'run.ps1'
    @'
$ErrorActionPreference = 'Stop'
$result = 'failed'
try {
    $values = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'arguments.json') -Raw | ConvertFrom-Json
    & $values.Smoke -Binary $values.Binary -Inspection $values.Inspection -Commit $values.Commit `
        -Target $values.Target -Machine $values.Machine -Report $values.Report `
        -SessionTests $values.SessionTests -HemHost $values.HemHost -FirstKeyFixture $values.FirstKeyFixture `
        -SharedP0Directory $values.SharedP0Directory
    $result = 'passed'
} catch {
    $result = ($_ | Out-String) + $_.ScriptStackTrace
    try {
        # Another window can be the reason.
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $area = [Windows.Forms.SystemInformation]::VirtualScreen
        $picture = New-Object Drawing.Bitmap $area.Width, $area.Height
        [Drawing.Graphics]::FromImage($picture).CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
        $picture.Save([IO.Path]::ChangeExtension($values.Report, '.png'))
    } catch {
        $result += "`nNo picture of the screen: $_"
    }
} finally {
    $temporary = Join-Path $PSScriptRoot 'result.tmp'
    [IO.File]::WriteAllText($temporary, $result)
    Move-Item -LiteralPath $temporary -Destination (Join-Path $PSScriptRoot 'result.txt')
}
'@ | Set-Content -LiteralPath $runner -Encoding UTF8
    Start-Process -FilePath $terminal -ArgumentList @(
        '--size', '80,25', "`"$powerShell`"", '-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass',
        '-File', "`"$runner`""
    )
    $result = Join-Path $directory.FullName 'result.txt'
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while (!(Test-Path -LiteralPath $result)) {
        if ((Get-Date) -ge $deadline) { throw "The replay did not end within $TimeoutSeconds seconds." }
        Start-Sleep -Milliseconds 500
    }
    $text = [IO.File]::ReadAllText($result)
    if ($text -ne 'passed') { throw "The replay in Windows Terminal failed: $text" }
    Write-Output "PASS: Windows Terminal $($package.Version) on $Machine"
} finally {
    Remove-Item -LiteralPath $directory.FullName -Recurse -Force -ErrorAction SilentlyContinue
}
