# Verify cancellation and real Windows replacement failure during screen export.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Candidate,
    [Parameter(Mandatory = $true)][ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)][string] $Report,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'A dedicated Windows ConPTY is required.' }
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')
$binary = (Resolve-Path -LiteralPath $Candidate).Path
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$geometry = [PromptConsole]::Dimensions()
if ($geometry[0] -lt 80 -or $geometry[1] -lt 25) { throw 'Use a console of at least 80 by 25.' }
$directory = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-screen-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($directory) | Out-Null
$source = Join-Path $directory 'source.bin'
$prior = Join-Path $directory 'prior.txt'
$target = Join-Path $directory 'occupied.txt'
$alias = Join-Path $directory 'source-alias.bin'
$original = [byte[]](0x41, 0x42, 0x43)
$targetBytes = [Text.Encoding]::ASCII.GetBytes('original export destination')
[IO.File]::WriteAllBytes($source, $original)
[IO.File]::WriteAllBytes($target, $targetBytes)
$sourceTime = [IO.File]::GetLastWriteTimeUtc($source)
$targetTime = [IO.File]::GetLastWriteTimeUtc($target)
$originalInput = [PromptConsole]::InputMode()
$primaryMarker = 'H24 export replay primary'
$app = $null

function Wait-Frame([scriptblock] $Condition, [string] $Phase) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $previous = ''
    do {
        $frame = [PromptConsole]::Screen()
        if ($frame -ceq $previous -and (& $Condition $frame)) { return $frame }
        $previous = $frame
        Start-Sleep -Milliseconds 45
    } until ($clock.ElapsedMilliseconds -gt 5500)
    throw "Console did not reach phase $Phase."
}

function Tap([int]$virtualKey, [int]$character = 0, [int]$state = 0) {
    [PromptConsole]::Key($virtualKey, $character, $state)
}

function Assert-AltEscapePreserves([string]$before, [string]$phase) {
    $caret = [PromptConsole]::Caret()
    [PromptConsole]::Modifier(18, $true, 2)
    Start-Sleep -Milliseconds 220
    Tap 27 27 2
    Start-Sleep -Milliseconds 135
    [PromptConsole]::Modifier(18, $false, 0)
    $null = Wait-Frame { param($frame) $frame -ceq $before } $phase
    if ([PromptConsole]::Caret() -ne $caret) { throw "Alt+Escape changed the caret during $phase." }
}

function Type-Text([string]$text) {
    foreach ($character in $text.ToCharArray()) {
        $virtualKey = switch ($character) {
            '.' { 190 }
            '-' { 189 }
            default { [int][char]::ToUpperInvariant($character) }
        }
        Tap $virtualKey ([int]$character)
    }
}

function Open-Export {
    Tap 80 112 2
    $null = Wait-Frame { param($frame) $frame.Contains('Save screen (HIEW)') } 'screen export prompt'
}

function File-Is([string]$path, [byte[]]$bytes, [DateTime]$time) {
    [IO.File]::Exists($path) -and [IO.File]::GetLastWriteTimeUtc($path) -eq $time -and
        [Convert]::ToBase64String([IO.File]::ReadAllBytes($path)) -ceq [Convert]::ToBase64String($bytes)
}

function Body([string]$frame) {
    ($frame -split '\r?\n')[0..($geometry[1] - 3)] -join "`n"
}

function Edit-Attributes {
    $attrs = [PromptConsole]::AttributeRow(1)
    [string]::Join(',', [uint16[]]$attrs)
}

try {
    [PromptConsole]::MarkPrimary($primaryMarker)
    $app = Start-Process -FilePath $binary -ArgumentList @('--mode', 'hex', '--kbd-flush', 'off', '--', 'source.bin') -WorkingDirectory $directory -NoNewWindow -PassThru
    $machines = [PromptConsole]::ProcessMachines($app.Handle)
    if ($machines[0] -ne 0 -or $machines[1] -ne 0x8664) { throw 'Expected a native Windows x64 process.' }
    $null = Wait-Frame { param($frame) $frame.Contains('41 42 43') -and $frame.Contains('source.bin') } 'Hex startup'
    Tap 75 11 8
    $null = Wait-Frame { param($frame) $frame.Contains('Block marked') } 'mark the source block'
    Tap 114
    Type-Text '44'
    Tap 83 115 2
    $null = Wait-Frame { param($frame) $frame.Contains('Save Copy As') } 'open Save Copy As'
    Type-Text 'copy.bin'
    $null = Wait-Frame { param($frame) $frame.Contains('copy.bin') } 'copy path entry'
    Tap 37
    $copyDraft = Wait-Frame { param($frame) $frame.Contains('copy.bin') } 'copy path interior caret'
    Assert-AltEscapePreserves $copyDraft 'preserve the copy path draft'
    Tap 27 27
    $null = Wait-Frame { param($frame) !$frame.Contains('Save Copy As') -and $frame.Contains('44 42 43') } 'cancel Save Copy As'
    if ([IO.File]::Exists((Join-Path $directory 'copy.bin')) -or !(File-Is $source $original $sourceTime)) {
        throw 'Canceling Save Copy As wrote a file.'
    }
    Type-Text 'a'
    $editor = Wait-Frame { param($frame) $frame.Contains('44 A2 43') -and $frame.Contains('EDITMODE') } 'staged byte and pending nibble'
    $editorCaret = [PromptConsole]::Caret()
    $editorAttrs = Edit-Attributes
    if (!(File-Is $source $original $sourceTime)) { throw 'Editing changed the source before F9.' }

    Open-Export
    Type-Text 'prior.txt'
    Tap 13 13
    $null = Wait-Frame { param($frame) !$frame.Contains('Save screen') -and [IO.File]::Exists($prior) } 'baseline screen export'
    $priorBytes = [IO.File]::ReadAllBytes($prior)
    $priorTime = [IO.File]::GetLastWriteTimeUtc($prior)
    $expectedLength = ($geometry[0] + 1) * ($geometry[1] - 2)
    $bodyText = [Text.Encoding]::ASCII.GetString($priorBytes)
    $bodyRows = $bodyText -split "`r`n"
    if ($priorBytes.Length -ne $expectedLength -or !$bodyText.Contains('44 A2 43') -or
            $bodyRows.Count -ne ($geometry[1] - 1) -or $bodyRows[-1] -ne '' -or
            @($bodyRows[0..($bodyRows.Count - 2)] | Where-Object Length -ne ($geometry[0] - 1)).Count) {
        throw 'Baseline screen output did not include the expected padded dirty frame.'
    }

    Open-Export
    Type-Text 'occupied.txt'
    $null = Wait-Frame { param($frame) $frame.Contains('occupied.txt') } 'export path entry'
    Tap 37
    $exportDraft = Wait-Frame { param($frame) $frame.Contains('occupied.txt') } 'export path interior caret'
    Assert-AltEscapePreserves $exportDraft 'preserve the screen export path draft'
    Tap 13 13
    $overwrite = Wait-Frame { param($frame) $frame.Contains('Replace the existing file') } 'confirmation before cancellation'
    Assert-AltEscapePreserves $overwrite 'preserve the screen overwrite review'
    Tap 27 27
    $null = Wait-Frame { param($frame) $frame.Contains('Save screen') -and
        !$frame.Contains('Replace the existing file') } 'return to the export path'
    Tap 27 27
    $canceled = Wait-Frame { param($frame) !$frame.Contains('Save screen') -and
        $frame.Contains('44 A2 43') } 'cancel the overwrite and restore the pending nibble'
    if ((Body $canceled) -cne (Body $editor) -or [PromptConsole]::Caret() -ne $editorCaret -or
            (Edit-Attributes) -cne $editorAttrs -or !(File-Is $target $targetBytes $targetTime) -or
            !(File-Is $prior $priorBytes $priorTime) -or !(File-Is $source $original $sourceTime) -or
            @(Get-ChildItem -LiteralPath $directory -Filter '.hiewbie-screen-*' -Force).Count) {
        throw 'Canceling the overwrite changed a file or disturbed the editor.'
    }

    Open-Export
    Type-Text 'occupied.txt'
    $null = Wait-Frame { param($frame) $frame.Contains('occupied.txt') } 'occupied destination draft'
    Tap 37
    $null = Wait-Frame { param($frame) $frame.Contains('occupied.txt') } 'interior draft caret'
    $draftCaret = [PromptConsole]::Caret()
    Tap 13 13
    $null = Wait-Frame { param($frame) $frame.Contains('Replace the existing file') } 'overwrite confirmation'
    # Open only the generated destination and omit FileShare.Delete.
    $lock = [IO.File]::Open($target, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
    try {
        Tap 89 121
        $null = Wait-Frame {
            param($frame)
            $frame.Contains('occupied.txt') -and $frame.Contains('replacing the original file')
        } 'sharing violation after overwrite confirmation'
        if ([PromptConsole]::Caret() -ne $draftCaret) { throw 'The refused publication changed the path caret.' }
        if (!(File-Is $target $targetBytes $targetTime) -or !(File-Is $prior $priorBytes $priorTime) -or
                !(File-Is $source $original $sourceTime) -or
                @(Get-ChildItem -LiteralPath $directory -Filter '.hiewbie-screen-*' -Force).Count) {
            throw 'The refused publication changed an existing file or leaked its stage.'
        }
    } finally { $lock.Dispose() }

    Tap 34
    $null = Wait-Frame { param($frame) $frame.Contains('History') -and $frame.Contains('prior.txt') } 'successful output in history'
    Tap 13 13
    $null = Wait-Frame { param($frame) $frame -match 'File:\s*prior\.txt' } 'recall the last successful destination'
    Tap 33
    Type-Text 'occupied.txt'
    Tap 13 13
    $null = Wait-Frame { param($frame) $frame.Contains('Replace the existing file') } 'retry overwrite confirmation'
    Tap 89 121
    $null = Wait-Frame { param($frame) !$frame.Contains('Save screen') -and
        (File-Is $prior $priorBytes $priorTime) -and [IO.File]::ReadAllBytes($target).Length -eq $expectedLength } 'publish after releasing the lock'
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($target)) -cne [Convert]::ToBase64String($priorBytes)) {
        throw 'The retried export wrote different bytes from the original frozen frame.'
    }
    if (!(File-Is $source $original $sourceTime)) { throw 'Export retry changed the source.' }
    $restored = Wait-Frame { param($frame) !$frame.Contains('Save screen') -and $frame.Contains('44 A2 43') } 'restore the pending Hex edit'
    if ((Body $restored) -cne (Body $editor) -or [PromptConsole]::Caret() -ne $editorCaret -or
            (Edit-Attributes) -cne $editorAttrs) { throw 'The export changed editor cells, selection colors or caret.' }

    Tap 53 53
    $null = Wait-Frame { param($frame) $frame.Contains('44 A5 43') } 'complete the pending nibble'
    Tap 120
    $null = Wait-Frame { param($frame) !$frame.Contains('EDITMODE') -and $frame.Contains('44 A5 43') } 'explicit document save'
    $saved = [byte[]](0x44, 0xa5, 0x43)
    $savedTime = [IO.File]::GetLastWriteTimeUtc($source)
    if (!(File-Is $source $saved $savedTime)) { throw 'F9 did not save exactly the intended bytes.' }
    Tap 219 91
    $null = Wait-Frame { param($frame) ($frame -split '\r?\n')[0] -match '00000000\u2502' } 'first selected block byte'
    Tap 221 93
    $null = Wait-Frame { param($frame) ($frame -split '\r?\n')[0] -match '00000002\u2502' } 'last selected block byte'
    $null = New-Item -ItemType HardLink -Path $alias -Target $source
    Open-Export
    Type-Text 'source-alias.bin'
    Tap 13 13
    $null = Wait-Frame { param($frame) $frame.Contains('distinct from the open doc') } 'refuse a hard link to the source'
    Tap 27 27
    $null = Wait-Frame { param($frame) !$frame.Contains('Save screen') -and $frame.Contains('44 A5 43') } 'leave the source-alias refusal'
    if (!(File-Is $source $saved $savedTime) -or !(File-Is $alias $saved $savedTime) -or
            (Get-Item -LiteralPath $alias).LinkType -ne 'HardLink') { throw 'The alias refusal changed the document or hard link.' }
    Tap 121
    if (!$app.WaitForExit(5500) -or $app.ExitCode -ne 0) { throw 'The editor did not exit cleanly.' }
    $null = Wait-Frame { param($frame) $frame.Contains($primaryMarker) } 'restore the primary console'
    if ([PromptConsole]::InputMode() -ne $originalInput) { throw 'The editor changed the inherited Win32 input mode.' }
    [ordered]@{
        source_commit = $CandidateCommit; target = 'x86_64-pc-windows-msvc'
        windows_build = [Environment]::OSVersion.Version.Build; console = $geometry
        snapshot_bytes = $expectedLength; initial_source_hex = '414243'; explicitly_saved_source_hex = '44A543'
        overwrite_cancel_preserved_files_and_pending_edit = $true
        alt_escape_preserved_export_paths_and_screen_overwrite_review = $true
        publication_sharing_failure_preserved_destination_and_removed_stage = $true
        path_draft_and_caret_restored = $true; history_remembers_successful_path = $true
        editor_cells_edit_caret_and_selection_attributes_restored = $true
        same_prompt_retry_published_identical_snapshot = $true; source_alias_refused = $true
        block_endpoints_hex = @('0', '2')
        primary_buffer_and_input_mode_restored = $true
    } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    Write-Output 'SCREEN PUBLICATION REPLAY PASSED'
} finally {
    if ($null -ne $app) {
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        $app.Dispose()
    }
    [IO.Directory]::Delete($directory, $true)
}
