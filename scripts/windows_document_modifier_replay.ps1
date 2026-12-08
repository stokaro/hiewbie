# Check the document modifier layers with a locally supplied Windows editor.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][ValidateSet('Reference','Candidate')][string] $Editor,
    [Parameter(Mandatory = $true)][string] $Executable,
    [Parameter(Mandatory = $true)][string] $Report,
    [ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'A dedicated Windows ConPTY is required.' }
if ($Editor -eq 'Candidate' -and !$CandidateCommit) { throw 'Supply the hiewbie build commit.' }
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')
$binary = (Resolve-Path -LiteralPath $Executable).Path
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$size = [PromptConsole]::Dimensions()
if (($size -join 'x') -notin @('80x25','100x35')) { throw 'Select 80x25 or 100x35.' }
$directory = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-doc-modifier-' + [Guid]::NewGuid().ToString('N'))
$ini = Join-Path $directory 'local.ini'
$config = Join-Path $directory 'settings.json'
$file = 'fixture.bin'
$path = Join-Path $directory $file
$fixture = "0000Beta---Beta--`r`nSecond row`r`nThird row`r`n"
[byte[]] $source = [Text.Encoding]::ASCII.GetBytes($fixture)
$banner = if ($Editor -eq 'Reference') { 'Hiew 8.63' } else { 'hiewbie' }
$license = if ($Editor -eq 'Reference') { 'License' } else { 'License: MIT' }

function Tap([int]$key,[int]$text=0,[int]$state=0) {
    [PromptConsole]::Key($key,$text,$state)
    Start-Sleep -Milliseconds 135
}

function Modifier([int]$key,[bool]$pressed,[int]$state) {
    [PromptConsole]::Modifier($key,$pressed,$state)
    Start-Sleep -Milliseconds 220
}

function Stable-Screen {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $previous = ''
    do {
        $frame = [PromptConsole]::Screen()
        if ($frame -ceq $previous) { return $frame }
        $previous = $frame
        Start-Sleep -Milliseconds 100
    } until ($clock.ElapsedMilliseconds -gt 5500)
    throw 'Console did not settle.'
}

function Body([string]$frame) {
    ($frame -split '\r?\n')[0..($size[1] - 2)] -join "`n"
}

function Footer([string]$frame) {
    $text = ($frame -split '\r?\n')[$size[1] - 1]
    $attributes = [PromptConsole]::AttributeRow($size[1] - 1) -join ','
    return "$text`n$attributes"
}

function View-State([string]$frame,[string]$phase,[string]$mode,[int]$expectedOffset) {
    $rows = $frame -split '\r?\n'
    $title = [regex]::Match($rows[0], '(?i)([0-9a-f]{8})[\u2502|]')
    if (!$title.Success -or [Convert]::ToInt32($title.Groups[1].Value,16) -ne $expectedOffset) {
        throw "$mode failed to reach the expected offset in $phase."
    }
    $top = [regex]::Match($rows[1], '(?i)^.{0,3}([0-9a-f]{8}):')
    if ($mode -eq 'text') {
        if (!$rows[1].Contains('0000Beta---Beta--')) { throw "Text lost its first line in $phase." }
    } elseif (!$top.Success -or $top.Groups[1].Value -ne '00000000') {
        throw "$mode lost its first row in $phase."
    }
    [Console]::Title = "HIEWBIE-MOD-$Editor-$mode-$phase"
    return [ordered]@{
        offset = $expectedOffset
        first_row_offset = 0
        win32_caret_coordinates = [PromptConsole]::Caret()
    }
}

function Assert-Restored([string]$origin,[string]$plainFooter,[string]$description) {
    $restored = Stable-Screen
    if ($restored -cne $origin -or (Footer $restored) -cne $plainFooter) {
        throw "$description did not restore the document and plain footer."
    }
}

[IO.Directory]::CreateDirectory($directory) | Out-Null
try {
    [IO.File]::WriteAllText($ini, "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    [IO.File]::WriteAllText($config, '{"version":1,"active":"classic","profiles":{}}', [Text.Encoding]::ASCII)
    [IO.File]::WriteAllBytes($path, $source)
    $stamp = [IO.File]::GetLastWriteTimeUtc($path)
    $cases = foreach ($mode in @(
        @{name='text'; ref='/Ot=0'}, @{name='hex'; ref='/Oh=0'}, @{name='decode'; ref='/Oc=0'}
    )) {
        $state = Join-Path $directory "$($mode.name).sav"
        $arguments = if ($Editor -eq 'Reference') {
            @($mode.ref, ('/INI="' + $ini + '"'), ('/SAV="' + $state + '"'), $file)
        } else {
            @('--config',('"' + $config + '"'),'--mode',$mode.name,'--kbd-flush','off','--',$file)
        }
        [PromptConsole]::MarkPrimary('Native document modifier replay')
        $app = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $directory -NoNewWindow -PassThru
        try {
            $machines = [PromptConsole]::ProcessMachines($app.Handle)
            if ($machines[1] -ne 0x8664 -or ($Editor -eq 'Candidate' -and $machines[0] -ne 0)) {
                throw 'Expected a native Windows x64 host and candidate.'
            }
            $clock = [Diagnostics.Stopwatch]::StartNew()
            do {
                $frame = [PromptConsole]::Screen()
                if ($frame -match '(?i)demonstration version|personal keyfile|demo version') {
                    throw 'The reference reported a demo or missing-key prompt.'
                }
                if ($frame.Contains($banner) -and $frame.Contains($file)) { break }
                Start-Sleep -Milliseconds 80
            } until ($clock.ElapsedMilliseconds -gt 6000 -or $app.HasExited)
            $origin = Stable-Screen
            if ($app.HasExited -or !$origin.Contains($banner) -or !$origin.Contains($file) -or
                $origin -match '(?i)Select table|License: MIT|Analyze') {
                throw "Expected a clean document at startup in $($mode.name)."
            }
            $initial = View-State $origin 'plain' $mode.name 0
            $plainFooter = Footer $origin
            $layers = @{plain=$plainFooter}
            $chords = [ordered]@{}
            foreach ($chord in @(
                @{name='ctrl'; keys=@(17); flags=@(8); layer='ctrl'},
                @{name='shift'; keys=@(16); flags=@(16); layer='shift'},
                @{name='alt'; keys=@(18); flags=@(2); layer='alt'},
                @{name='ctrl-shift'; keys=@(17,16); flags=@(8,24); layer='ctrl'},
                @{name='alt-shift'; keys=@(18,16); flags=@(2,18); layer='alt'},
                @{name='ctrl-alt'; keys=@(17,18); flags=@(8,10); layer='license'}
            )) {
                for ($i=0; $i -lt $chord.keys.Count; $i++) {
                    Modifier $chord.keys[$i] $true $chord.flags[$i]
                }
                $held = Stable-Screen
                $footer = Footer $held
                $name = $chord.name
                if ($chord.layer -eq 'license') {
                    if ((Body $held) -ceq (Body $origin) -or
                        $held.IndexOf($license, [StringComparison]::OrdinalIgnoreCase) -lt 0) {
                        throw 'Expected the license panel on Ctrl+Alt.'
                    }
                } else {
                    if ((Body $held) -cne (Body $origin)) { throw "$name changed the document body." }
                    if ($name -eq $chord.layer) {
                        if ($layers.ContainsValue($footer)) { throw "$name did not select a distinct footer." }
                        $layers[$name] = $footer
                    } elseif ($footer -cne $layers[$chord.layer]) {
                        throw "$name did not retain the $($chord.layer) footer."
                    }
                }
                for ($i=$chord.keys.Count-1; $i -ge 0; $i--) {
                    $mask = if ($i -eq 0) { 0 } else { $chord.flags[$i-1] }
                    Modifier $chord.keys[$i] $false $mask
                }
                if ($chord.layer -eq 'license' -and (Body (Stable-Screen)) -cne (Body $origin)) { Tap 27 27 }
                Assert-Restored $origin $plainFooter $name
                $chords[$name] = $chord.layer
            }

            $openedCommands = [ordered]@{}
            foreach ($step in @(
                @{name='ctrl-f5'; modifier=17; flag=8; key=116; target=' Base '; shifted=$false},
                @{name='alt-f8'; modifier=18; flag=2; key=119; target='Select table'; shifted=$false},
                @{name='ctrl-shift-f5'; modifier=17; flag=8; key=116; target=' Base '; shifted=$true},
                @{name='alt-shift-f8'; modifier=18; flag=2; key=119; target='Select table'; shifted=$true}
            )) {
                Modifier $step.modifier $true $step.flag
                $mask = $step.flag
                if ($step.shifted) { $mask = $mask -bor 16; Modifier 16 $true $mask }
                Tap $step.key 0 $mask
                if ($step.shifted) { Modifier 16 $false $step.flag }
                Modifier $step.modifier $false 0
                $frame = Stable-Screen
                $opened = $frame.Contains($step.target)
                $expected = $step.key -eq 119 -or $mode.name -ne 'text'
                if ($opened -ne $expected) { throw "$($step.name) opened the wrong dialog in $($mode.name)." }
                if ($opened) {
                    Tap 27 27
                    Assert-Restored $origin $plainFooter $step.name
                }
                $openedCommands[$step.name] = $opened
            }

            $modifiedEscape = $null
            $documentHelpFallback = $null
            if ($mode.name -eq 'hex') {
                Tap 116
                foreach ($digit in '1A2B'.ToCharArray()) { Tap ([int]$digit) ([int]$digit) }
                Tap 37 0 256
                $draft = Stable-Screen
                $draftCaret = [PromptConsole]::Caret()
                if (!$draft.Contains('1A2B')) { throw 'Expected a Goto draft.' }
                Modifier 18 $true 2
                Tap 27 27 2
                Modifier 18 $false 0
                $after = Stable-Screen
                $modifiedEscape = [ordered]@{
                    goto_draft_preserved=$after.Contains('1A2B')
                    caret_preserved=[PromptConsole]::Caret() -eq $draftCaret
                }
                if ($Editor -eq 'Candidate' -and (!$modifiedEscape.goto_draft_preserved -or !$modifiedEscape.caret_preserved)) {
                    throw 'Alt+Escape did not preserve the Goto draft and caret.'
                }
                if ($modifiedEscape.goto_draft_preserved) { Tap 27 27 }
                $closedGoto = Stable-Screen
                if ($closedGoto.Contains('1A2B')) { throw 'Plain Escape did not dismiss Goto.' }
                View-State $closedGoto 'after-goto-escape' $mode.name 0 | Out-Null

                if ($Editor -eq 'Candidate') {
                    Modifier 17 $true 8
                    Tap 191 31 8
                    Modifier 17 $false 0
                    $help = Stable-Screen
                    if (!$help.Contains('[Hex]') -or !$help.Contains('Tab lists modifier keys')) {
                        throw 'Ctrl+/ did not open the document Help menu.'
                    }
                    Tap 27 27
                    View-State (Stable-Screen) 'after-help' $mode.name 0 | Out-Null
                    $documentHelpFallback = $true
                }
            }

            Tap 118
            $search = Stable-Screen
            if ($search -notmatch 'ASCII|Hex:' -or $app.HasExited) { throw 'Expected a Search dialog.' }
            if ($mode.name -eq 'text') {
                Tap 66 66; Tap 69 101; Tap 84 116; Tap 65 97
            } else {
                foreach ($digit in '42657461'.ToCharArray()) { Tap ([int]$digit) ([int]$digit) }
            }
            Tap 13 13
            $firstHit = View-State (Stable-Screen) 'first-hit' $mode.name 4
            Modifier 16 $true 16
            Tap 118 0 16
            Modifier 16 $false 0
            $repeatHit = View-State (Stable-Screen) 'repeat-hit' $mode.name 11
            Tap 121
            if (!$app.WaitForExit(5500) -or $app.ExitCode -ne 0) { throw 'Editor did not exit normally.' }
            if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($path)) -cne [Convert]::ToBase64String($source) -or
                [IO.File]::GetLastWriteTimeUtc($path) -ne $stamp) {
                throw 'The read-only scenario changed the fixture.'
            }
            [ordered]@{
                mode=$mode.name; baseline=$initial; held_layers=$chords; opened_commands=$openedCommands
                modified_escape=$modifiedEscape; document_help_fallback=$documentHelpFallback
                search_first=$firstHit; search_repeat=$repeatHit; source_unchanged=$true
            }
        } finally {
            if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
            $app.Dispose()
        }
    }
    [ordered]@{
        editor=$Editor; candidate_source_commit=$CandidateCommit
        host_build=[Environment]::OSVersion.Version.Build
        console_dimensions=$size; fixture=$fixture; cases=@($cases)
    } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    Write-Output 'DOCUMENT MODIFIER REPLAY PASSED'
} finally { [IO.Directory]::Delete($directory, $true) }
