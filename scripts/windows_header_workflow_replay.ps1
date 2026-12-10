# Replay the H21 TE, ELF, and Mach-O header journeys on HIEW 8.63 and hiewbie.
#
# Generate the inputs with tests/fixtures/non_pe_header_workflows.rs. Each run
# starts the program in its own ConPTY and writes the raw screens to $Output.
# Raw screens stay on the operator side; publish only the sanitized summary.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Reference,
    [Parameter(Mandatory = $true)][string] $Candidate,
    [Parameter(Mandatory = $true)][string] $Fixtures,
    [Parameter(Mandatory = $true)][string] $Output,
    [string[]] $Only = @(),
    [string[]] $Journeys = @(),
    [ValidateSet('reference', 'candidate')][string[]] $Sides = @('reference', 'candidate')
)
$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$conpty = Join-Path $here 'run_conpty.ps1'
$probe = Join-Path $here 'hiew_reference_probe.ps1'
$shell = (Get-Command powershell.exe).Source
New-Item -ItemType Directory -Force -Path $Output | Out-Null

$te = @('te-x86', 'te-x86-64', 'te-arm', 'te-aarch64', 'te-unknown-machine',
    'te-truncated-header', 'te-malformed-extent')
$elf = @('elf32-object', 'elf32-linked', 'elf64-object', 'elf64-linked')
# The universal file has its own journeys because HIEW asks for a member first.
$macho = @('macho32-main', 'macho64-main', 'macho32-thread', 'macho64-thread',
    'macho64-high-vm', 'macho64-relocatable')

# Every journey starts in Text, switches to Hex, and opens the header with F8.
$plan = @(
    @{ Name = 'header'; Files = $te + $elf + $macho; Actions = 'F4,F4,F8,Escape' },
    @{ Name = 'entry'; Files = $te + $elf + $macho; Actions = 'F4,F4,F8,F5,Backspace' },
    @{ Name = 'objects'; Files = $te; Actions = 'F4,F4,F8,F6,Down,Enter,Backspace,F8,F6,Escape,Escape' },
    @{ Name = 'programs'; Files = $elf; Actions = 'F4,F4,F8,F4,Down,Enter,Backspace,F8,F4,Escape,Escape' },
    @{ Name = 'sections'; Files = $elf; Actions = 'F4,F4,F8,F6,Down,Enter,Backspace,F8,F6,Escape,Escape' },
    @{ Name = 'libraries'; Files = $elf; Actions = 'F4,F4,F8,F7,Escape,Escape' },
    @{ Name = 'symbols'; Files = $elf; Actions = 'F4,F4,F8,F8,Escape,Escape' },
    @{ Name = 'segments'; Files = $macho; Actions = 'F4,F4,F8,F6,Down,Enter,Backspace,F8,F6,Escape,Escape' },
    # Header keys that #388 maps: ELF SecTbl links and symbols, Mach-O flags,
    # header bytes, symbols, load commands, and segments.
    @{ Name = 'links'; Files = $elf; Actions = 'F4,F4,F8,F6,Down,Down,Down,F6,F7,Enter,Backspace' },
    @{ Name = 'symbolenter'; Files = $elf + $macho; Actions = 'F4,F4,F8,F8,Down,Enter,Backspace' },
    @{ Name = 'flags'; Files = $macho; Actions = 'F4,F4,F8,F2,Escape,Escape' },
    @{ Name = 'gohdr'; Files = $macho; Actions = 'F4,F4,F8,F4,Backspace' },
    @{ Name = 'machosymbols'; Files = $macho; Actions = 'F4,F4,F8,F7,Down,Enter,Backspace' },
    @{ Name = 'loadcommands'; Files = $macho; Actions = 'F4,F4,F8,F10,Down,Enter,Backspace,F8,F10,Escape,Escape' },
    @{ Name = 'segtable'; Files = $macho; Actions = 'F4,F4,F8,F11,Down,Enter,Backspace,F8,F11,Escape,Escape' },
    @{ Name = 'sectionkeys'; Files = $macho; Actions = 'F4,F4,F8,F6,F2,Escape,F11,Escape,Escape' },
    # Does reopening a table select the cursor's section or the last row?
    @{ Name = 'tecursor'; Files = @('te-x86'); Actions = 'F4,F4,F5,1,F,0,8,Enter,F8,F6,Escape,Escape' },
    @{ Name = 'elfcursor'; Files = @('elf32-linked', 'elf64-linked'); Actions = 'F4,F4,F5,2,8,0,Enter,F8,F6,Escape,Escape' },
    @{ Name = 'remember'; Files = @('te-x86', 'elf32-linked', 'elf64-linked'); Actions = 'F4,F4,F8,F6,Down,Escape,Escape,F8,F6,Escape,Escape' },
    # HIEW asks for a universal member before its first screen; hiewbie
    # selects the first inspectable member and changes it from the slice list.
    @{ Name = 'member1'; Files = @('macho-universal'); Actions = 'F4,F4,F8,F5,Backspace'
        ReferenceActions = 'Enter,F4,F4,F8,F5,Backspace'; ReferenceReady = 'Cputype' },
    @{ Name = 'member2'; Files = @('macho-universal'); Actions = 'F4,F4,F8,S,Down,Enter,F5,Backspace'
        ReferenceActions = 'Down,Enter,F4,F4,F8,F5,Backspace'; ReferenceReady = 'Cputype' },
    @{ Name = 'container'; Files = @('macho-universal'); Actions = 'F4,F4,F8,Escape'
        ReferenceActions = 'Escape,F4,F4,F8,Escape'; ReferenceReady = 'Cputype' }
)
$programs = [ordered]@{
    reference = @{ Binary = $Reference; Ready = 'Hiew 8.63' }
    candidate = @{ Binary = $Candidate; Ready = 'hiewbie' }
}

$summary = [Collections.Generic.List[object]]::new()
foreach ($size in @(@(80, 25), @(100, 35))) {
    foreach ($journey in $plan) {
        if ($Journeys.Count -and $Journeys -notcontains $journey.Name) { continue }
        foreach ($file in $journey.Files) {
            if ($Only.Count -and $Only -notcontains $file) { continue }
            $fixture = Join-Path $Fixtures "$file.bin"
            foreach ($side in $programs.Keys) {
                if ($Sides -notcontains $side) { continue }
                $name = '{0}-{1}-{2}-{3}x{4}' -f $side, $journey.Name, $file, $size[0], $size[1]
                $json = Join-Path $Output "$name.json"
                $trace = Join-Path $Output "$name.trace"
                $actions = $journey.Actions
                $ready = $programs[$side].Ready
                if ($side -eq 'reference' -and $journey.ReferenceActions) {
                    $actions = $journey.ReferenceActions
                    $ready = $journey.ReferenceReady
                }
                $arguments = @('-NoLogo', '-NoProfile', '-File', $probe,
                    '-Binary', $programs[$side].Binary, '-Fixture', $fixture,
                    '-Actions', $actions, '-ReadyText', $ready, '-Output', $json)
                $status = 'ok'
                try {
                    & $conpty -Executable $shell -Arguments $arguments -Trace $trace `
                        -Columns $size[0] -Rows $size[1] -TimeoutSeconds 90 | Out-Null
                } catch {
                    $status = $_.Exception.Message
                }
                if (!(Test-Path -LiteralPath $json)) { $status = "no capture ($status)" }
                $summary.Add([ordered]@{ run = $name; status = $status })
                Write-Host "$name $status"
            }
        }
    }
}
$summary | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $Output 'summary.json') -Encoding UTF8
