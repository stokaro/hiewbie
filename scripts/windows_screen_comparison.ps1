# Paired HIEW 8.63 and hiewbie screen captures for the issue #667 areas:
# the Search footer and shadow, Decode rows under Search and at a truncated
# instruction at EOF, the PE summary and object table, the title's file name
# field, and the console caret before, during and after Help. The #889 runs
# add the held-Shift footers and the PE summary for other COFF machines.
#
# Each run starts one program in its own ConPTY at 80x25 and 100x35 with a
# generated input, a private INI or profile and a private state file. Raw
# frames stay in -Output on the operator side. Publish only the sanitized
# measurements that scripts/compare_probe_reports.py prints.
[CmdletBinding()]
param(
    # A local HIEW 8.63 installation with its own hiew8.ini.
    [Parameter(Mandatory = $true)][string] $Reference,
    [Parameter(Mandatory = $true)][string] $Candidate,
    # The output directory of tests/fixtures/pe_workflows.rs.
    [Parameter(Mandatory = $true)][string] $PeFixtures,
    [Parameter(Mandatory = $true)][string] $Output,
    [string[]] $Scenarios = @(),
    [ValidateSet('reference', 'candidate')][string[]] $Sides = @('reference', 'candidate'),
    [string[]] $Sizes = @('80x25', '100x35')
)
$ErrorActionPreference = 'Stop'

$Reference = (Resolve-Path -LiteralPath $Reference).Path
$Candidate = (Resolve-Path -LiteralPath $Candidate).Path
$PeFixtures = (Resolve-Path -LiteralPath $PeFixtures).Path
$conpty = Join-Path $PSScriptRoot 'run_conpty.ps1'
$probe = Join-Path $PSScriptRoot 'hiew_reference_probe.ps1'
$shell = (Get-Command powershell.exe).Source
New-Item -ItemType Directory -Force -Path $Output | Out-Null
$Output = (Resolve-Path -LiteralPath $Output).Path
$fixtures = Join-Path $Output 'fixtures'
New-Item -ItemType Directory -Force -Path $fixtures | Out-Null

function Write-Fixture([string] $Name, [byte[]] $Bytes) {
    [IO.File]::WriteAllBytes((Join-Path $fixtures $Name), $Bytes)
}

function Repeat([byte[]] $Pattern, [int] $Length) {
    $bytes = [byte[]]::new($Length)
    for ($index = 0; $index -lt $Length; $index++) { $bytes[$index] = $Pattern[$index % $Pattern.Length] }
    , $bytes
}

function Set-Dword([byte[]] $Bytes, [int] $Offset, [uint32] $Value) {
    [BitConverter]::GetBytes($Value).CopyTo($Bytes, $Offset)
}

# Raw x86 inputs. A NOP run, the same run with 41h at 2BCh, repeated
# `CD 21`, a 1,799-byte mixture of one-, two- and three-byte instructions,
# and 64 NOPs followed by a tail that ends inside an instruction.
Write-Fixture 'nop-1800.bin' (Repeat @(0x90) 1800)
$nop41 = Repeat @(0x90) 1800
$nop41[0x2BC] = 0x41
Write-Fixture 'nop41-1800.bin' $nop41
Write-Fixture 'cd21-1800.bin' (Repeat @(0xCD, 0x21) 1800)
Write-Fixture 'mixed-1799.bin' (Repeat @(0x90, 0xCD, 0x21, 0x83, 0xC0, 0x01) 1799)
$tails = [ordered]@{
    '2190' = @(0x21, 0x90); '219090' = @(0x21, 0x90, 0x90); 'cd' = @(0xCD)
    'e80100' = @(0xE8, 0x01, 0x00); '0f' = @(0x0F); '66' = @(0x66)
}
foreach ($tail in $tails.GetEnumerator()) {
    Write-Fixture "tail-$($tail.Key).bin" ([byte[]]((Repeat @(0x90) 64) + [byte[]]$tail.Value))
}
# NOP files whose names fill the title's name field at 80 and 100 columns
# up to, at and past the cut.
$titleLengths = 15, 16, 17, 22, 35, 36, 45
foreach ($length in $titleLengths) {
    Write-Fixture (('n' * ($length - 4)) + '.bin') (Repeat @(0x90) 64)
}

# PE inputs from the generator, plus private variants of coverage-32.exe:
# distinct stack and heap sizes, and a 0E10h-byte section with 100h file
# alignment to show how the overlay start is rounded.
foreach ($name in 'coverage-32.exe', 'coverage-64.exe', 'resource-store-32.exe', 'resource-store-64.exe',
    'sections-32.exe', 'sections-64.exe', 'machine-1c4.exe', 'machine-aa64.exe', 'machine-200.exe') {
    Copy-Item -LiteralPath (Join-Path $PeFixtures $name) -Destination (Join-Path $fixtures $name) -Force
}
$coverage = [IO.File]::ReadAllBytes((Join-Path $PeFixtures 'coverage-32.exe'))
$stack = [byte[]]$coverage.Clone()
Set-Dword $stack (0x98 + 72) 0x00100000
Set-Dword $stack (0x98 + 76) 0x00001000
Set-Dword $stack (0x98 + 80) 0x00200000
Set-Dword $stack (0x98 + 84) 0x00002000
Write-Fixture 'stack-distinct-32.exe' $stack
$overlay = [byte[]]$coverage.Clone()
Set-Dword $overlay (0x178 + 16) 0xE10
Set-Dword $overlay (0x98 + 36) 0x100
Write-Fixture 'overlay-e10-fa100.exe' $overlay
# sections-32.exe with machine 1C0h (ARM), which HIEW decodes without an alert.
$arm = [IO.File]::ReadAllBytes((Join-Path $PeFixtures 'sections-32.exe'))
$arm[0x84] = 0xC0
$arm[0x85] = 0x01
Write-Fixture 'machine-1c0.exe' $arm

$endKeys = 'Enter,Ctrl+End,Ctrl+F1,Ctrl+Home,Ctrl+End,Up,Up'
$plan = @(
    @{ name = 'search-hex'; fixture = 'nop41-1800.bin'; start = '/Oh=0'; actions = 'F7,Tab,Tab,4,1,Enter,F7,Escape' }
    @{ name = 'search-decode'; fixture = 'nop41-1800.bin'; start = '/Oh=0'; actions = 'Enter,Ctrl+F1,F7,Tab,Tab,4,1,Enter,F7,Escape' }
    @{ name = 'search-text'; fixture = 'nop41-1800.bin'; start = '/Ot=0'; actions = 'F7,Tab,Escape' }
    @{ name = 'search-pe64-decode'; fixture = 'coverage-64.exe'; start = '/Oh=0'; actions = 'Enter,F7,Tab,Escape' }
    @{ name = 'eof-nop-1800'; fixture = 'nop-1800.bin'; start = '/Oh=0'; actions = $endKeys }
    @{ name = 'eof-cd21-1800'; fixture = 'cd21-1800.bin'; start = '/Oh=0'; actions = $endKeys }
    @{ name = 'eof-mixed-1799'; fixture = 'mixed-1799.bin'; start = '/Oh=0'; actions = $endKeys }
    @{ name = 'pe-coverage-32'; fixture = 'coverage-32.exe'; start = '/Oh=0'; actions = 'F8,F6,Escape,Escape' }
    @{ name = 'pe-coverage-64'; fixture = 'coverage-64.exe'; start = '/Oh=0'; actions = 'F8,F6,Escape,Escape' }
    @{ name = 'pe-resource-store-32'; fixture = 'resource-store-32.exe'; start = '/Oh=0'; actions = 'F8,F6,Escape,Escape' }
    @{ name = 'pe-resource-store-64'; fixture = 'resource-store-64.exe'; start = '/Oh=0'; actions = 'F8,F6,Escape,Escape' }
    @{ name = 'pe-stack-distinct-32'; fixture = 'stack-distinct-32.exe'; start = '/Oh=0'; actions = 'F8,Escape' }
    @{ name = 'pe-overlay-e10-fa100'; fixture = 'overlay-e10-fa100.exe'; start = '/Oh=0'; actions = 'F8,Escape' }
    @{ name = 'caret-hex'; fixture = 'nop41-1800.bin'; start = '/Oh=0'; actions = 'F1,Escape' }
    @{ name = 'caret-hexedit'; fixture = 'nop41-1800.bin'; start = '/Oh=0'; actions = 'F3,F1,Escape,Escape' }
    @{ name = 'caret-decodeedit'; fixture = 'nop41-1800.bin'; start = '/Oh=0'; actions = 'Enter,F3,F1,Escape,Escape' }
    @{ name = 'caret-search'; fixture = 'nop41-1800.bin'; start = '/Oh=0'; actions = 'F7,F1,Escape,Escape' }
    @{ name = 'caret-goto'; fixture = 'nop41-1800.bin'; start = '/Oh=0'; actions = 'F5,F1,Escape,Escape' }
    # Shift goes down and up as separate key records, so each frame between
    # them shows the held layer. F3 enters edit with Shift released.
    @{ name = 'shift-hex'; fixture = 'sections-32.exe'; start = '/Oh=0'; actions = 'Press=Shift,Release=Shift,F3,Press=Shift,Release=Shift,Escape' }
    @{ name = 'shift-decode'; fixture = 'sections-32.exe'; start = '/Oh=0'; actions = 'Enter,Press=Shift,Release=Shift,F3,Press=Shift,Release=Shift,Escape' }
    @{ name = 'shift-text'; fixture = 'sections-32.exe'; start = '/Oh=0'; actions = 'Enter,Enter,Press=Shift,Release=Shift' }
    # Shift+F1 in Decode switches between x86 and ARM at the same width.
    @{ name = 'shift-f1-32'; fixture = 'sections-32.exe'; start = '/Oh=0'; actions = 'Enter,Shift+F1,Shift+F1' }
    @{ name = 'shift-f1-64'; fixture = 'sections-64.exe'; start = '/Oh=0'; actions = 'Enter,Shift+F1,Shift+F1' }
    @{ name = 'shift-f1-raw'; fixture = 'nop-1800.bin'; start = '/Oh=0'; actions = 'Enter,Shift+F1,Shift+F1' }
    @{ name = 'shift-f1-1c0'; fixture = 'machine-1c0.exe'; start = '/Oh=0'; actions = 'Enter,Shift+F1,Shift+F1' }
    # Ctrl+F1 in Decode visits each width of the instruction set once and
    # then returns to the automatic width; Shift+F1 restarts the count.
    @{ name = 'ctrl-f1-1c0'; fixture = 'machine-1c0.exe'; start = '/Oh=0'; actions = 'Enter,Ctrl+F1,Ctrl+F1,Ctrl+F1,Shift+F1,Ctrl+F1' }
    @{ name = 'ctrl-f1-32'; fixture = 'sections-32.exe'; start = '/Oh=0'; actions = 'Enter,Ctrl+F1,Ctrl+F1,Ctrl+F1,Ctrl+F1,Ctrl+F1' }
    @{ name = 'ctrl-f1-switch'; fixture = 'machine-1c0.exe'; start = '/Oh=0'; actions = 'Enter,Ctrl+F1,Shift+F1,Ctrl+F1,Ctrl+F1,Ctrl+F1,Ctrl+F1' }
    @{ name = 'ctrl-f1-64-arm'; fixture = 'sections-32.exe'; start = '/Oh=0'; actions = 'Enter,Ctrl+F1,Shift+F1,Ctrl+F1,Ctrl+F1,Ctrl+F1,Shift+F1' }
    @{ name = 'ctrl-f1-a64'; fixture = 'sections-64.exe'; start = '/Oh=0'; actions = 'Enter,Shift+F1,Ctrl+F1,Ctrl+F1,Ctrl+F1,Shift+F1' }
    @{ name = 'ctrl-f1-raw'; fixture = 'nop-1800.bin'; start = '/Oh=0'; actions = 'Enter,Shift+F1,Ctrl+F1,Ctrl+F1,Ctrl+F1,Shift+F1' }
)
# HIEW opens these machines with an alert that Escape dismisses. The
# candidate shows none, so it presses Home at the file start instead and
# the frames stay paired.
foreach ($machine in '1c4', 'aa64', '200') {
    $plan += @{ name = "machine-$machine"; fixture = "machine-$machine.exe"; start = '/Oh=0'
        actions = 'F8,F6,Escape,Escape,Enter'; alert = 'is not support' }
}
foreach ($machine in '1c4', 'aa64') {
    $plan += @{ name = "shift-f1-$machine"; fixture = "machine-$machine.exe"; start = '/Oh=0'
        actions = 'Enter,Shift+F1,Shift+F1'; alert = 'is not support' }
}
foreach ($tail in $tails.Keys) {
    $plan += @{ name = "eof-tail-$tail"; fixture = "tail-$tail.bin"; start = '/Oh=0'; actions = $endKeys }
}
foreach ($length in $titleLengths) {
    $plan += @{ name = "title-$length"; fixture = (('n' * ($length - 4)) + '.bin'); start = '/Oh=0'; actions = 'Home' }
}

# The distribution settings with keyboard flushing off for injected input.
$settings = Join-Path (Split-Path -Parent $Reference) 'hiew8.ini'
$iniText = (Get-Content -LiteralPath $settings -Raw) -replace '(?m)^(\s*KbdFlush\s*=\s*)On', '${1}Off'
$work = Join-Path $Output 'runs'
New-Item -ItemType Directory -Force -Path $work | Out-Null
$summary = [Collections.Generic.List[object]]::new()
foreach ($size in $Sizes) {
    $columns, $rows = $size -split 'x' | ForEach-Object { [int]$_ }
    foreach ($entry in $plan) {
        if ($Scenarios.Count -and $Scenarios -notcontains $entry.name) { continue }
        foreach ($side in $Sides) {
            $name = '{0}-{1}-{2}' -f $side, $entry.name, $size
            $folder = Join-Path $work $name
            if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
            New-Item -ItemType Directory -Path $folder | Out-Null
            $fixture = Join-Path $folder $entry.fixture
            Copy-Item -LiteralPath (Join-Path $fixtures $entry.fixture) -Destination $fixture
            $state = Join-Path $folder 'run.sav'
            if ($side -eq 'reference') {
                $ini = Join-Path $folder 'run.ini'
                [IO.File]::WriteAllText($ini, $iniText, [Text.Encoding]::ASCII)
                $binary, $ready = $Reference, 'Hiew 8.63'
                $programArguments = @($entry.start, "/INI=$ini", "/SAV=$state")
            } else {
                $binary, $ready = $Candidate, 'hiewbie'
                $programArguments = @('--profile', 'hiew-8.63', '--kbd-flush', 'off', $entry.start, "/SAV=$state")
            }
            $actions = $entry.actions
            if ($entry.alert) {
                if ($side -eq 'reference') {
                    $ready = $entry.alert
                    $actions = "Escape,$actions"
                } else {
                    $actions = "Home,$actions"
                }
            }
            $report = Join-Path $Output "$name.json"
            $trace = Join-Path $Output "$name.trace"
            $arguments = @('-NoLogo', '-NoProfile', '-File', $probe,
                '-Binary', $binary, '-Fixture', $fixture,
                '-Arguments', ($programArguments -join '|'),
                '-Actions', $actions, '-ReadyText', $ready, '-Output', $report)
            $before = [IO.File]::ReadAllBytes($fixture)
            $modified = (Get-Item -LiteralPath $fixture).LastWriteTimeUtc
            $status = 'ok'
            [Environment]::CurrentDirectory = $folder
            Push-Location -LiteralPath $folder
            try {
                & $conpty -Executable $shell -Arguments $arguments -Trace $trace `
                    -Columns $columns -Rows $rows -TimeoutSeconds 120 | Out-Null
            } catch {
                $status = $_.Exception.Message
            } finally {
                Pop-Location
                [Environment]::CurrentDirectory = $Output
            }
            if (-not (Test-Path -LiteralPath $report)) { $status = "no capture ($status)" }
            $after = [IO.File]::ReadAllBytes($fixture)
            $unchanged = [Convert]::ToBase64String($before) -ceq [Convert]::ToBase64String($after) -and
                (Get-Item -LiteralPath $fixture).LastWriteTimeUtc -eq $modified
            $summary.Add([ordered]@{ run = $name; status = $status; bytes_and_mtime_unchanged = $unchanged })
            Write-Host "$name $status unchanged=$unchanged"
        }
    }
}
$summary | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $Output 'summary.json') -Encoding UTF8
if ($summary | Where-Object { $_.status -ne 'ok' -or -not $_.bytes_and_mtime_unchanged }) {
    throw 'At least one paired run failed or changed its fixture.'
}
Write-Host 'SCREEN COMPARISON CAPTURES COMPLETE'
