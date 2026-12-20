# TEST-006 also runs on build 17763 in a container without Python or a Unix shell.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Binary,
    [Parameter(Mandatory = $true)][string]$Fixtures
)
$ErrorActionPreference = 'Stop'
$report = foreach ($name in 'pe32', 'macho', 'elf64') {
    $image = Join-Path $Fixtures "$name.bin"
    $before = (Get-FileHash -LiteralPath $image).Hash
    & $Binary --headers $image
    if ($LASTEXITCODE -ne 0) { throw "Cannot inspect $name headers." }
    & $Binary --structures $image
    if ($LASTEXITCODE -ne 0) { throw "Cannot inspect $name structures." }
    & $Binary --entry --dump $image
    if ($LASTEXITCODE -ne 0) { throw "Cannot open the $name entry point." }
    if ((Get-FileHash -LiteralPath $image).Hash -cne $before) { throw "Inspection modified $name." }
}
$expected = [IO.File]::ReadAllLines((Join-Path $Fixtures 'host-inspection.txt'))
if ($report.Count -ne $expected.Count) { throw 'Unexpected TEST-006 report length.' }
for ($i = 0; $i -lt $expected.Count; $i++) {
    if ($report[$i] -cne $expected[$i]) {
        throw "TEST-006 mismatch at line $($i + 1). Got '$($report[$i])', expected '$($expected[$i])'."
    }
}
Write-Output 'TEST-006 passed for PE32 x86, Mach-O arm64 and ELF64 x86-64'
