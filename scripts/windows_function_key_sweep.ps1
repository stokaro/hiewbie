# Press every function key in each modifier layer of one document state with a
# locally supplied Windows editor, and record what each key changed.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][ValidateSet('Reference','Candidate')][string] $Editor,
    [Parameter(Mandatory = $true)][string] $Executable,
    [Parameter(Mandatory = $true)][string] $Report,
    [ValidatePattern('^[0-9a-f]{40}$')][string] $CandidateCommit,
    [Parameter(Mandatory = $true)]
    [ValidateSet('text','hex','decode','hexedit','decodeedit','hexblock','decodeblock',
        'search','goto','files','history','texttabs','decodealign')][string] $State,
    # Private directory for the settled frames. Keep it outside the repository.
    [Parameter(Mandatory = $true)][string] $Frames,
    [string[]] $Keys = @(),
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'A dedicated Windows ConPTY is required.' }
if ($Editor -eq 'Candidate' -and !$CandidateCommit) { throw 'Supply the hiewbie build commit.' }
. (Join-Path $PSScriptRoot 'windows_prompt_console.ps1')
$binary = (Resolve-Path -LiteralPath $Executable).Path
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
$framePath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Frames)
[IO.Directory]::CreateDirectory($framePath) | Out-Null
$size = [PromptConsole]::Dimensions()
if (($size -join 'x') -notin @('80x25','100x35')) { throw 'Select 80x25 or 100x35.' }
$banner = if ($Editor -eq 'Reference') { 'Hiew 8.63' } else { 'hiewbie' }
$file = 'fixture.txt'
$second = 'second.bin'

# Thirty-two CRLF lines of printable ASCII give each view a full page.
$builder = New-Object Text.StringBuilder
for ($line = 0; $line -lt 32; $line++) {
    [void]$builder.Append(('Line {0:D2} abcdefghijklmnopqrstuvwxyz 0123456789' -f $line)).Append("`r`n")
}
[byte[]] $source = [Text.Encoding]::ASCII.GetBytes($builder.ToString())

$modifiers = [ordered]@{
    plain=@{keys=@(); mask=0}
    shift=@{keys=@(16); mask=16}
    ctrl=@{keys=@(17); mask=8}
    alt=@{keys=@(18); mask=2}
}
$Keys = @($Keys | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
$chords = foreach ($layer in $modifiers.Keys) {
    for ($n = 1; $n -le 12; $n++) {
        $name = if ($layer -eq 'plain') { "F$n" } else {
            (Get-Culture).TextInfo.ToTitleCase($layer) + "+F$n"
        }
        if ($Keys.Count -eq 0 -or $Keys -contains $name) {
            [ordered]@{name=$name; layer=$layer; key=111 + $n}
        }
    }
}

function Tap([int]$key,[int]$text=0,[int]$state=0) {
    [PromptConsole]::Key($key,$text,$state)
    Start-Sleep -Milliseconds 135
}

function Modifier([int]$key,[bool]$pressed,[int]$state) {
    [PromptConsole]::Modifier($key,$pressed,$state)
    Start-Sleep -Milliseconds 220
}

function Stable-Screen([int]$limit = 5500) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $previous = ''
    do {
        $frame = [PromptConsole]::Screen()
        if ($frame -ceq $previous) { return $frame }
        $previous = $frame
        Start-Sleep -Milliseconds 120
    } until ($clock.ElapsedMilliseconds -gt $limit)
    return $null
}

function Rows([string]$frame) { ,@($frame -split '\r?\n' | Select-Object -First $size[1]) }

function Footer-Attributes {
    ([PromptConsole]::AttributeRow($size[1] - 1) | ForEach-Object { '{0:X2}' -f $_ }) -join ''
}

function Start-Editor([string]$directory) {
    $mode = switch -regex ($State) {
        '^(search|goto|files|history)$' { 'hex' }
        '^texttabs$' { 'text' }
        '^decodealign$' { 'decode' }
        default { $State -replace 'edit$|block$','' }
    }
    $names = if ($State -eq 'history') { @($file, $second) } else { @($file) }
    $arguments = if ($Editor -eq 'Reference') {
        $flag = @{text='/Ot=0'; hex='/Oh=0'; decode='/Oc=0'}[$mode]
        @($flag, ('/INI="' + (Join-Path $directory 'local.ini') + '"'),
            ('/SAV="' + (Join-Path $directory 'state.sav') + '"')) + $names
    } else {
        @('--config',('"' + (Join-Path $directory 'settings.json') + '"'),'--mode',$mode,
            '--kbd-flush','off','--') + $names
    }
    $app = Start-Process -FilePath $binary -ArgumentList $arguments -WorkingDirectory $directory -NoNewWindow -PassThru
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $frame = [PromptConsole]::Screen()
        if ($frame -match '(?i)demonstration version|personal keyfile|demo version') {
            $app.Kill(); throw 'The reference reported a demo or missing-key prompt.'
        }
        if ($frame.Contains($banner) -and $frame.Contains($file)) { break }
        Start-Sleep -Milliseconds 80
    } until ($clock.ElapsedMilliseconds -gt 8000 -or $app.HasExited)
    if ($app.HasExited) { throw "The editor exited at startup in $State." }
    if ($State -match 'edit$') {
        Stable-Screen | Out-Null
        Tap 114
    } elseif ($State -match 'block$') {
        Stable-Screen | Out-Null
        Tap 106 42; Tap 39; Tap 39; Tap 106 42
    } elseif ($State -eq 'search') {
        Stable-Screen | Out-Null
        Tap 118
    } elseif ($State -eq 'goto') {
        Stable-Screen | Out-Null
        Tap 116
    } elseif ($State -eq 'files') {
        Stable-Screen | Out-Null
        Tap 120
    } elseif ($State -eq 'history') {
        Stable-Screen | Out-Null
        Modifier 17 $true 8; Tap 123 0 8; Modifier 17 $false 0
        if ($null -eq (Stable-Screen) -or !([PromptConsole]::Screen()).Contains($second)) {
            throw 'The next argument did not open.'
        }
        Modifier 17 $true 8; Tap 8 127 8; Modifier 17 $false 0
    } elseif ($State -eq 'texttabs') {
        # Ctrl+F6 switches tab expansion; the held layer then shows the other label.
        Stable-Screen | Out-Null
        Modifier 17 $true 8; Tap 117 0 8; Modifier 17 $false 0
    } elseif ($State -eq 'decodealign') {
        # Alt+F9 switches the reference scan between instructions and single bytes.
        Stable-Screen | Out-Null
        Modifier 18 $true 2; Tap 120 0 2; Modifier 18 $false 0
    }
    $ready = Stable-Screen
    if ($null -eq $ready) { throw "The editor did not settle in $State." }
    return @($app, $ready)
}

function New-Workspace {
    $directory = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-key-sweep-' + [Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($directory) | Out-Null
    [IO.File]::WriteAllText((Join-Path $directory 'local.ini'), "[HiewIni 5.03]`r`nKbdFlush=Off`r`n", [Text.Encoding]::ASCII)
    [IO.File]::WriteAllText((Join-Path $directory 'settings.json'), '{"version":1,"active":"classic","profiles":{}}', [Text.Encoding]::ASCII)
    [IO.File]::WriteAllBytes((Join-Path $directory $file), $source)
    [IO.File]::WriteAllBytes((Join-Path $directory $second), [byte[]](0..255))
    return $directory
}

function Compare-Frames([string[]]$before,[string[]]$after) {
    $changed = @()
    $left = [int]::MaxValue; $right = -1
    for ($y = 0; $y -lt $size[1]; $y++) {
        if ($before[$y] -cne $after[$y]) {
            $changed += $y
            for ($x = 0; $x -lt $size[0]; $x++) {
                if ($x -ge $before[$y].Length -or $x -ge $after[$y].Length -or $before[$y][$x] -cne $after[$y][$x]) {
                    if ($x -lt $left) { $left = $x }
                    if ($x -gt $right) { $right = $x }
                }
            }
        }
    }
    return [ordered]@{rows=$changed; left=$left; right=$right}
}

$heldLayers = [ordered]@{}
$results = New-Object Collections.Generic.List[object]
$baseline = $null
foreach ($chord in $chords) {
    $directory = New-Workspace
    $app = $null
    try {
        $started = Start-Editor $directory
        $app = $started[0]
        $ready = $started[1]
        $before = Rows $ready
        if ($null -eq $baseline) {
            $baseline = [ordered]@{
                title=$before[0].TrimEnd(); footer=$before[$size[1] - 1].TrimEnd()
                footer_attributes=Footer-Attributes; caret=[PromptConsole]::Caret()
            }
            [IO.File]::WriteAllText((Join-Path $framePath "$State-baseline.txt"), $ready, [Text.Encoding]::UTF8)
            foreach ($layer in @('shift','ctrl','alt')) {
                $spec = $modifiers[$layer]
                Modifier $spec.keys[0] $true $spec.mask
                $held = Stable-Screen
                $heldLayers[$layer] = [ordered]@{
                    footer=(Rows $held)[$size[1] - 1].TrimEnd(); footer_attributes=Footer-Attributes
                    body_unchanged=((Rows $held)[0..($size[1] - 2)] -join "`n") -ceq ($before[0..($size[1] - 2)] -join "`n")
                }
                Modifier $spec.keys[0] $false 0
                if ((Stable-Screen) -cne $ready) { throw "Releasing $layer did not restore $State." }
            }
        }
        $spec = $modifiers[$chord.layer]
        foreach ($key in $spec.keys) { Modifier $key $true $spec.mask }
        [PromptConsole]::Key($chord.key, 0, $spec.mask)
        Start-Sleep -Milliseconds 150
        foreach ($key in $spec.keys) { Modifier $key $false 0 }
        Start-Sleep -Milliseconds 450
        $exited = $app.HasExited
        $settled = if ($exited) { $null } else { Stable-Screen 4000 }
        $exited = $exited -or $app.HasExited
        $entry = [ordered]@{key=$chord.name; layer=$chord.layer; exited=$exited}
        if ($exited) {
            $entry.exit_code = $app.ExitCode
        } elseif ($null -eq $settled) {
            $entry.settled = $false
        } else {
            $after = Rows $settled
            $delta = Compare-Frames $before $after
            $entry.unchanged = $delta.rows.Count -eq 0
            $entry.changed_rows = @($delta.rows)
            if ($delta.rows.Count -gt 0) {
                $entry.changed_columns = @($delta.left, $delta.right)
                $entry.changed_text = @($delta.rows | Where-Object { $_ -lt $size[1] - 1 } | ForEach-Object {
                    [string]$after[$_].Substring($delta.left, $delta.right - $delta.left + 1).Trim()
                })
            }
            $entry.title = $after[0].TrimEnd()
            $entry.footer = $after[$size[1] - 1].TrimEnd()
            $entry.footer_attributes = Footer-Attributes
            $entry.caret = [PromptConsole]::Caret()
            [IO.File]::WriteAllText((Join-Path $framePath ("$State-" + ($chord.name -replace '\+','-') + '.txt')),
                $settled, [Text.Encoding]::UTF8)
        }
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        Start-Sleep -Milliseconds 150
        $bytes = [IO.File]::ReadAllBytes((Join-Path $directory $file))
        $entry.source_bytes_unchanged = [Convert]::ToBase64String($bytes) -ceq [Convert]::ToBase64String($source)
        $entry.files_in_workspace = @([IO.Directory]::GetFiles($directory) |
            ForEach-Object { [string][IO.Path]::GetFileName($_) } | Sort-Object)
        $results.Add($entry)
        Write-Output ("{0,-10} {1}" -f $chord.name, ($(if ($entry.exited) { 'exit' } elseif ($entry.unchanged) { 'none' } elseif ($entry.Contains('changed_text')) { ($entry.changed_text | Where-Object { $_ -match '\w{3}' } | Select-Object -First 1) } else { 'unsettled' })))
    } finally {
        if ($null -ne $app) {
            if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
            $app.Dispose()
        }
        for ($attempt = 0; $attempt -lt 10; $attempt++) {
            try { [IO.Directory]::Delete($directory, $true); break } catch { Start-Sleep -Milliseconds 200 }
        }
    }
}
[ordered]@{
    editor=$Editor; candidate_source_commit=$CandidateCommit
    host_build=[Environment]::OSVersion.Version.Build; state=$State
    console_dimensions=$size; baseline=$baseline; held_layers=$heldLayers; cases=$results.ToArray()
} | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $reportPath -Encoding UTF8
Write-Output 'FUNCTION KEY SWEEP PASSED'
