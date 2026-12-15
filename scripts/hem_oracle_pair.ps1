# Run a named HEM plan in licensed HIEW 8.63 and hiewbie with independent
# fixtures, module folders, settings and application state. This driver writes
# raw screens only below -Out; hem_oracle_pair.py keeps -Out in a temporary
# directory and reduces the screens to non-proprietary semantic tokens.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Hiew,
    [Parameter(Mandatory = $true)][string] $HiewConfig,
    [Parameter(Mandatory = $true)][string] $Hiewbie,
    [Parameter(Mandatory = $true)][string] $Plan,
    [Parameter(Mandatory = $true)][string] $Out,
    [string] $CandidateHost
)
$ErrorActionPreference = 'Stop'

$Hiew = (Resolve-Path -LiteralPath $Hiew).Path
$HiewConfig = (Resolve-Path -LiteralPath $HiewConfig).Path
$Hiewbie = (Resolve-Path -LiteralPath $Hiewbie).Path
$Plan = (Resolve-Path -LiteralPath $Plan).Path
if ($CandidateHost) { $CandidateHost = (Resolve-Path -LiteralPath $CandidateHost).Path }
$root = Split-Path -Parent $Plan
$shell = (Get-Command powershell.exe).Source
$probe = Join-Path $PSScriptRoot 'hiew_reference_probe.ps1'
$conpty = Join-Path $PSScriptRoot 'run_conpty.ps1'
$latin1 = [Text.Encoding]::GetEncoding(28591)

if (Test-Path -LiteralPath $Out) { Remove-Item -LiteralPath $Out -Recurse -Force }
New-Item -ItemType Directory -Force $Out | Out-Null
$document = Get-Content -Raw -LiteralPath $Plan | ConvertFrom-Json

function Write-DerivedIni(
    [string] $Destination,
    [string] $Mode,
    [string] $HemPath
) {
    # ISO-8859-1 is used only as a byte-preserving transport. It leaves every
    # private byte unchanged while the three scenario controls are replaced.
    $text = $latin1.GetString([IO.File]::ReadAllBytes($HiewConfig))
    $lines = @($text -split "`r?`n" | Where-Object {
        $_ -notmatch '(?i)^\s*(StartMode|KbdFlush|HemPath)\s*='
    })
    $derived = (($lines -join "`r`n").TrimEnd("`r", "`n") +
        "`r`nKbdFlush=Off`r`nStartMode=$Mode`r`nHemPath=`"$HemPath`"`r`n")
    [IO.File]::WriteAllBytes($Destination, $latin1.GetBytes($derived))
}

function Hash([string] $Path) {
    return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}

function Changes([byte[]] $Before, [byte[]] $After) {
    $changed = @()
    $common = [Math]::Min($Before.Length, $After.Length)
    for ($index = 0; $index -lt $common; ++$index) {
        if ($Before[$index] -ne $After[$index]) {
            $changed += [ordered]@{
                offset = ('{0:X}' -f $index)
                before = ('{0:X2}' -f $Before[$index])
                after = ('{0:X2}' -f $After[$index])
            }
        }
    }
    return @($changed)
}

function Write-Grant([string] $AppData, [string] $Module) {
    $folder = Join-Path $AppData 'hiewbie'
    New-Item -ItemType Directory -Force $folder | Out-Null
    $grant = [ordered]@{
        version = 1
        modules = @([ordered]@{ sha256 = (Hash $Module); file = (Split-Path -Leaf $Module) })
    } | ConvertTo-Json -Depth 4
    [IO.File]::WriteAllText((Join-Path $folder 'hem-grants.json'), $grant,
        (New-Object Text.UTF8Encoding($false)))
}

function Restore-Environment([string] $Name, [object] $Value) {
    if ($null -eq $Value) { Remove-Item "Env:$Name" -ErrorAction SilentlyContinue }
    else { Set-Item "Env:$Name" $Value }
}

function Start-InputLock([string] $Path) {
    $job = Start-Job -ScriptBlock {
        param([string] $InputPath)
        $stream = [IO.File]::Open($InputPath, [IO.FileMode]::Open,
            [IO.FileAccess]::Read, [IO.FileShare]::Read)
        try {
            Write-Output 'ready'
            while ($true) { Start-Sleep -Seconds 1 }
        } finally {
            $stream.Dispose()
        }
    } -ArgumentList $Path
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 25
        $ready = @(Receive-Job -Job $job -Keep) -contains 'ready'
        if ($job.State -in @('Failed', 'Stopped', 'Completed')) {
            throw "The input lock holder stopped before the editor started."
        }
    } until ($ready -or $deadline.Elapsed.TotalSeconds -ge 5)
    if (!$ready) {
        Stop-Job -Job $job -ErrorAction SilentlyContinue
        Remove-Job -Job $job -Force -ErrorAction SilentlyContinue
        throw "The input lock holder did not become ready."
    }
    return $job
}

foreach ($scenario in $document.scenarios) {
    foreach ($side in @('hiew', 'hiewbie')) {
        $work = Join-Path $root ("work\{0}\{1}" -f $scenario.name, $side)
        if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
        New-Item -ItemType Directory -Force $work | Out-Null
        $fixture = Join-Path $work $scenario.input
        Copy-Item -LiteralPath (Join-Path $root ("inputs\" + $scenario.input)) -Destination $fixture
        [byte[]] $before = [IO.File]::ReadAllBytes($fixture)
        $beforeHash = Hash $fixture

        $hem = Join-Path $work 'Hem'
        New-Item -ItemType Directory -Force $hem | Out-Null
        $module = $null
        if ($null -ne $scenario.module) {
            Copy-Item -Path (Join-Path $root ("modules\" + $scenario.name + "\*")) -Destination $hem
            $module = Join-Path $hem $scenario.module
            if ((Hash $module) -cne $scenario.module_sha256) {
                throw "The prepared public module changed."
            }
        }
        $ini = Join-Path $work 'hiew.ini'
        Write-DerivedIni -Destination $ini -Mode $scenario.mode -HemPath $hem

        $frames = Join-Path $Out ("{0}.{1}.frames.json" -f $scenario.name, $side)
        $trace = Join-Path $Out ("{0}.{1}.trace" -f $scenario.name, $side)
        $actions = @($scenario.actions)
        if ($side -eq 'hiew' -and $scenario.hiew_tail) {
            $actions += @($scenario.hiew_tail)
        }
        if ($side -eq 'hiewbie') {
            if ($null -ne $scenario.module) {
                $f11 = [Array]::IndexOf($actions, 'F11')
                if ($f11 -lt 0) { throw "The HEM scenario has no F11 action." }
                $actions = @($actions | Select-Object -First ($f11 + 1)) +
                    @($scenario.candidate_navigation) +
                    @($actions | Select-Object -Skip ($f11 + 1))
            }
            $actions += @($scenario.candidate_tail)
        }
        # hiewbie discovers Hem next to its executable. Each candidate gets
        # an executable in its isolated work folder, next to that folder's
        # public module, rather than sharing a mutable global Hem directory.
        $binary = if ($side -eq 'hiew') { $Hiew } else {
            $candidate = Join-Path $work (Split-Path -Leaf $Hiewbie)
            Copy-Item -LiteralPath $Hiewbie -Destination $candidate
            $candidate
        }
        $ready = if ($side -eq 'hiew') { 'Hiew 8.63' } else { 'hiewbie 0.' }

        $oldAppData = $env:APPDATA
        $oldLocalAppData = $env:LOCALAPPDATA
        $oldHost = $env:HIEWBIE_HEM_HOST
        $status = 'ok'
        $lockJob = $null
        try {
            if ($side -eq 'hiewbie') {
                $env:APPDATA = Join-Path $work 'appdata'
                $env:LOCALAPPDATA = Join-Path $work 'localappdata'
                New-Item -ItemType Directory -Force $env:LOCALAPPDATA | Out-Null
                if ($null -ne $module) { Write-Grant -AppData $env:APPDATA -Module $module }
                if ($CandidateHost) { $env:HIEWBIE_HEM_HOST = $CandidateHost }
                else { Remove-Item Env:HIEWBIE_HEM_HOST -ErrorAction SilentlyContinue }
            } else {
                Remove-Item Env:HIEWBIE_HEM_HOST -ErrorAction SilentlyContinue
            }
            if ($scenario.input_lock) { $lockJob = Start-InputLock $fixture }
            Push-Location $work
            [Environment]::CurrentDirectory = $work
            try {
                & $conpty -Executable $shell -Arguments @(
                    '-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $probe,
                    '-Binary', $binary, '-Fixture', $fixture,
                    '-Actions', ($actions -join ','), '-Arguments', ('/INI=' + $ini),
                    '-ReadyText', $ready, '-Output', $frames
                ) -Trace $trace -Columns 80 -Rows 25 -TimeoutSeconds 240 | Out-Null
            } finally {
                Pop-Location
                [Environment]::CurrentDirectory = $root
            }
        } catch {
            $status = $_.Exception.Message
        } finally {
            if ($null -ne $lockJob) {
                Stop-Job -Job $lockJob -ErrorAction SilentlyContinue
                Remove-Job -Job $lockJob -Force -ErrorAction SilentlyContinue
            }
            Restore-Environment 'APPDATA' $oldAppData
            Restore-Environment 'LOCALAPPDATA' $oldLocalAppData
            Restore-Environment 'HIEWBIE_HEM_HOST' $oldHost
        }

        [byte[]] $after = [IO.File]::ReadAllBytes($fixture)
        $extras = @(Get-ChildItem -LiteralPath $work -File | Where-Object {
            $_.FullName -cne $fixture -and $_.FullName -cne $ini -and
            $_.FullName -cne $binary
        } | ForEach-Object { $_.Name } | Sort-Object -Unique)
        [ordered]@{
            schema_version = 1
            name = $scenario.name
            side = $side
            status = $status
            input_before = $beforeHash
            input_after = (Hash $fixture)
            size_after = $after.Length
            changed = @(Changes $before $after)
            recovery_artifacts = $extras
            input_lock = [bool]$scenario.input_lock
        } | ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 (
            Join-Path $Out ("{0}.{1}.json" -f $scenario.name, $side))
        Write-Host ("{0} {1} complete" -f $scenario.name, $side)
    }
}
