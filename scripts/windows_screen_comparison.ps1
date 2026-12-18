# Paired HIEW 8.63 and hiewbie screen captures for the issue #667 areas:
# the Search footer and shadow, Decode rows under Search and at a truncated
# instruction at EOF, the PE summary and object table, the title's file name
# field, and the console caret before, during and after Help. The #889 runs
# add the held-Shift footers and the PE summary for other COFF machines. The
# #920 runs add Search history and cancellation, the integer bit and value
# panels, the table chooser and byte chart, the license panel, the macro slot
# list, Tab in History and 72h in 16-bit Decode.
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
# The function-key sweep's 32 CRLF text lines and 256-byte file, a short
# carry branch forward and back among NOPs, and three translation tables. The
# reference reads hiew.xlt from its own directory: copy fixtures\hiew.xlt
# there before a table run. The candidate reads it from its working directory.
$lines = New-Object Text.StringBuilder
for ($line = 0; $line -lt 32; $line++) {
    [void]$lines.Append(('Line {0:D2} abcdefghijklmnopqrstuvwxyz 0123456789' -f $line)).Append("`r`n")
}
Write-Fixture 'lines-32.txt' ([Text.Encoding]::ASCII.GetBytes($lines.ToString()))
Write-Fixture 'bytes-256.bin' ([byte[]](0..255))
Write-Fixture 'jc16.bin' ([byte[]]((@(0x72, 0x02, 0x90, 0x90, 0x72, 0xFA)) + (Repeat @(0x90) 58)))
$xlt = New-Object Collections.Generic.List[byte]
$xlt.AddRange([Text.Encoding]::ASCII.GetBytes("HiewXlat`0"))
$xlt.AddRange([byte[]](0, 0, 0, 0, 0, 5, 0x40))
foreach ($name in 'Generated one', 'Generated two', 'Generated three') {
    $xlt.AddRange([Text.Encoding]::ASCII.GetBytes($name.PadRight(16, [char]0)))
    for ($map = 0; $map -lt 3; $map++) { $xlt.AddRange([byte[]](0..255)) }
}
Write-Fixture 'hiew.xlt' $xlt.ToArray()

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
# Issue #920. Each panel opens, moves or takes one key, and closes. Escape
# in a view quits HIEW, so a run ends inside the panel or the view.
$plan += @(
    @{ name = 'search-typed-hex'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Text=Line 05,Enter' }
    @{ name = 'search-hex-letter'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Text=41 4,Text=Z,Text=q,Tab,Escape' }
    @{ name = 'search-history'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Tab,Text=Line 05,Enter,F7,PageDown,Down,Enter,Escape' }
    @{ name = 'search-history-empty'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,PageDown,Enter,Escape' }
    @{ name = 'search-esc-hex'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,F2,F4,Escape' }
    @{ name = 'search-esc-text'; fixture = 'lines-32.txt'; start = '/Ot=0'; actions = 'F7,F2,F4,Escape' }
    @{ name = 'search-esc-query'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Tab,Text=Line 05,Enter,F7,F2,F4,Escape' }
    @{ name = 'bits-byte'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,F4,Right,1,F3,F2,End,Home,F9' }
    @{ name = 'bits-f3'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,F4,F3,F3' }
    @{ name = 'bits-word'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,F5,Right,0,F9' }
    @{ name = 'bits-dword'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,F6,End,Escape' }
    @{ name = 'value-dword'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,Alt+F3,1,2,F9' }
    @{ name = 'value-qword'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,Alt+F4,1,Escape' }
    @{ name = 'tables'; fixture = 'lines-32.txt'; start = '/Ot=0'; xlt = $true; actions = 'F8,Down,F9,Right,Down,PageDown,Escape,Escape' }
    @{ name = 'license'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Press=Alt,F2,I,Enter,Release=Alt,Release=Ctrl' }
    @{ name = 'macros'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Ctrl+Minus,Down' }
    @{ name = 'macros-held'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Minus,Release=Ctrl,Down' }
    @{ name = 'macros-recorded'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Press=Ctrl,Minus,Release=Ctrl,Down' }
    @{ name = 'history-tab'; fixture = 'bytes-256.bin'; before = @('lines-32.txt'); start = '/Oh=0'; actions = 'Ctrl+F12,Ctrl+Backspace/127,Tab,Tab,Escape' }
    @{ name = 'jc16'; fixture = 'jc16.bin'; start = '/Oh=0'; actions = 'Enter,Down,Down' }
    # Owner review: the Search title reopened after Esc, held Ctrl in the
    # chooser, chart and bit editor, and the macro list Alt layer and Delay.
    @{ name = 'search-esc-reopen'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,F2,F4,Escape,F7' }
    @{ name = 'held-chooser'; fixture = 'lines-32.txt'; start = '/Ot=0'; xlt = $true; actions = 'F8,Press=Ctrl,Release=Ctrl' }
    @{ name = 'held-chart'; fixture = 'lines-32.txt'; start = '/Ot=0'; xlt = $true; actions = 'F8,F9,Press=Ctrl,Release=Ctrl' }
    @{ name = 'held-bits'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,F4,Press=Ctrl,Release=Ctrl' }
    @{ name = 'macros-alt'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Ctrl+Minus,Down,Up,Press=Alt,Release=Alt,F4' }
    # Held Ctrl+Shift and Alt+Shift in Hex and Decode edit, then the chords.
    @{ name = 'held-pair-hexedit'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F3,Press=Ctrl,Press=Shift,Release=Shift,Release=Ctrl,Press=Alt,Press=Shift,Release=Shift,Release=Alt,Ctrl+Shift+F8,Escape,Alt+Shift+F8,Escape' }
    @{ name = 'held-pair-decodeedit'; fixture = 'lines-32.txt'; start = '/Oc=0'; actions = 'F3,Press=Ctrl,Press=Shift,Release=Shift,Release=Ctrl,Ctrl+Shift+F7,Escape,Alt+Shift+F2' }
    # FK-44: Search history with a Hex entry and a text entry, and with twelve.
    @{ name = 'search-history-two'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,C,Space,6,9,Enter,F7,PageDown,Escape,Tab,PageDown,Escape,Escape,F7,Tab,Text=ne 0,Enter,F7,PageDown,Escape,Tab,PageDown,Down,Escape,Escape,Escape' }
    @{ name = 'search-history-many'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Tab,Text=a,Enter,F7,Tab,Text=b,Enter,F7,Tab,Text=c,Enter,F7,Tab,Text=d,Enter,F7,Tab,Text=e,Enter,F7,Tab,Text=f,Enter,F7,Tab,Text=g,Enter,F7,Tab,Text=h,Enter,F7,Tab,Text=i,Enter,F7,Tab,Text=j,Enter,F7,Tab,Text=k,Enter,F7,Tab,Text=l,Enter,F7,PageDown,End,Escape,Escape' }
    # FK-47/FK-48: what each macro list command does in HIEW.
    @{ name = 'mac-enter'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+Minus,Enter' }
    @{ name = 'mac-from0'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+Minus,Down,F2,Escape' }
    @{ name = 'mac-unload'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+Minus,F8,Escape' }
    @{ name = 'mac-store'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+Minus,F9,Escape,Escape' }
    @{ name = 'mac-delay'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+Minus,F4,Backspace,Backspace,Backspace,1,5,0,Enter,Escape' }
    @{ name = 'mac-rename'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+Minus,F5,a,b,c,Enter,Escape' }
    @{ name = 'mac-load'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Ctrl+Minus,F10,Escape,Escape' }
    @{ name = 'mac-flags'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+Minus,Alt+F1,Alt+F2,Alt+F1,Escape' }
    @{ name = 'mac-play'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Press=Ctrl,Period,Release=Ctrl,Right,Down,Press=Ctrl,Period,Release=Ctrl,Ctrl+0' }
    @{ name = 'mac-enter-empty'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'Ctrl+Minus,Down,Enter,Escape' }
    # FK-43: characters typed into the Search Hex field, one frame each.
    @{ name = 'hexfield-abc'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,a,b,c,A,F' }
    @{ name = 'hexfield-first-g'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,h,1' }
    @{ name = 'hexfield-first-upper'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,G,Text=H' }
    @{ name = 'hexfield-nibble-g'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,g,h' }
    @{ name = 'hexfield-byte-g'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,g' }
    @{ name = 'hexfield-space-g'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,Space,g' }
    @{ name = 'hexfield-4z-q'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,1,Space,4,Z,q' }
    @{ name = 'hexfield-nibble-z'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,z,1' }
    @{ name = 'hexfield-back'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,Backspace,Backspace,1' }
    @{ name = 'hexfield-back2'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,g,Backspace,Backspace,Backspace' }
    @{ name = 'hexfield-punct'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Period,Minus' }
    @{ name = 'hexfield-after-ascii'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Tab,Text=ab,Tab,g' }
    @{ name = 'hexfield-enter'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,i,n,e,Space,0,5,Enter' }
    @{ name = 'hexfield-text'; fixture = 'lines-32.txt'; start = '/Ot=0'; actions = 'F7,Tab,g,h' }
    @{ name = 'hexfield-decode'; fixture = 'lines-32.txt'; start = '/Oc=0'; actions = 'F7,g,h' }
    @{ name = 'hx-ghijk'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,h,i,j,k' }
    @{ name = 'hx-g-space'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,Space' }
    @{ name = 'hx-gh-space'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,h,Space' }
    @{ name = 'hx-in-space'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,i,n,Space' }
    @{ name = 'hx-exy'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,e,x,y' }
    @{ name = 'hx-1ghij'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,g,h,i,j' }
    @{ name = 'hx-41-4zq'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,1,Space,4,z,q' }
    @{ name = 'hx-4-upper-z-q'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,Z,q' }
    @{ name = 'hx-4zq'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,z,q' }
    @{ name = 'hx-41-upper-z-q'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,1,Z,q' }
    @{ name = 'hx-41zq'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,1,z,q' }
    @{ name = 'hx-ab-cd-xy'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,a,b,Space,c,d,Space,x,y' }
    @{ name = 'hx-12-gh'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,Space,g,h' }
    @{ name = 'hx-Line'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,L,i,n,e,Space' }
    @{ name = 'hx-e-space'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,e,Space,e,e,e' }
    @{ name = 'hx-4Z-back-q'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,4,Z,Backspace,q' }
    @{ name = 'hx-gh-back-1'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,h,Backspace,1' }
    @{ name = 'hx-moved-back'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,i,n,e,Space,Backspace,Backspace,Backspace,Backspace,Backspace,1' }
    @{ name = 'hx-text-ine'; fixture = 'lines-32.txt'; start = '/Ot=0'; actions = 'F7,Tab,i,n,e,Space' }
    @{ name = 'hx-decode-ine'; fixture = 'lines-32.txt'; start = '/Oc=0'; actions = 'F7,i,n,e,Space' }
    @{ name = 'hx-ine-enter'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,i,n,e,Space,Enter' }
    @{ name = 'hx-qz'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,q,z,Space,1' }
    @{ name = 'hx-bs-12'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,Backspace,1,Backspace,Backspace' }
    @{ name = 'hx-bs-gh-i'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,h,Backspace,i' }
    @{ name = 'hx-bs-12gh-i'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,g,h,Backspace,i' }
    @{ name = 'hx-spaces'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Space,Space,Space,Space' }
    @{ name = 'hx-12-34-56'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,Space,3,4,Space,5,6,Space,7,8' }
    @{ name = 'hx-1-sp-sp-g'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,Space,Space,g' }
    @{ name = 'hx-abcdx'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,a,b,c,d,x,y' }
    @{ name = 'hx-g1h2i'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,g,1,h,2,i' }
    @{ name = 'hx-upper-ghi'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,G,H,I' }
    @{ name = 'hx-punct3'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,Period,Minus,Period' }
    @{ name = 'hx-bs-123'; fixture = 'lines-32.txt'; start = '/Oh=0'; actions = 'F7,1,2,3,Backspace,Backspace' }
)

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
            $earlier = @(foreach ($extra in @($entry.before | Where-Object { $_ })) {
                Copy-Item -LiteralPath (Join-Path $fixtures $extra) -Destination (Join-Path $folder $extra)
                Join-Path $folder $extra
            })
            if ($entry.xlt) {
                Copy-Item -LiteralPath (Join-Path $fixtures 'hiew.xlt') -Destination (Join-Path $folder 'hiew.xlt')
            }
            $state = Join-Path $folder 'run.sav'
            if ($side -eq 'reference') {
                $ini = Join-Path $folder 'run.ini'
                [IO.File]::WriteAllText($ini, $iniText, [Text.Encoding]::ASCII)
                $binary, $ready = $Reference, 'Hiew 8.63'
                $programArguments = @($entry.start, "/INI=$ini", "/SAV=$state") + $earlier
            } else {
                $binary, $ready = $Candidate, 'hiewbie'
                $programArguments = @('--profile', 'hiew-8.63', '--kbd-flush', 'off', $entry.start, "/SAV=$state") + $earlier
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
