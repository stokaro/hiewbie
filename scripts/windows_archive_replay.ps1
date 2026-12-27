# Run inside the target Windows VM, after packaging. The generated test DLL
# stays outside the ZIP. Keep the two executables together in the extracted tree.
param(
    [Parameter(Mandatory = $true)][string] $Archive,
    [Parameter(Mandatory = $true)][string] $Evidence,
    [Parameter(Mandatory = $true)][string] $Commit,
    [Parameter(Mandatory = $true)][string] $Fixture,
    [Parameter(Mandatory = $true)][string] $HostInspectionDirectory,
    [Parameter(Mandatory = $true)][string] $SharedP0Directory,
    [Parameter(Mandatory = $true)][string] $Report
)
$ErrorActionPreference = 'Stop'
function Digest([string] $File) {
    (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
}

$record = Get-Content -LiteralPath $Evidence -Raw | ConvertFrom-Json
$target = $record.identity.target
$environment = $record.runtime.environment
$machine = $environment.machine
$build = [Environment]::OSVersion.Version.Build
if ($record.state -ne 'runtime-verified' -or $record.identity.source_commit -cne $Commit -or
        $machine -notin 'x86_64', 'aarch64' -or $target -ne "$machine-pc-windows-msvc" -or
        $build -ne [int] $environment.versions.build) {
    throw 'Expected the promoted Windows evidence for this commit and OS build.'
}

$archiveHash = Digest $Archive
$temporary = Join-Path ([IO.Path]::GetTempPath()) ('hb-' + [Guid]::NewGuid())
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
[void] [IO.Directory]::CreateDirectory($temporary)
try {
    Expand-Archive -LiteralPath $Archive -DestinationPath $temporary
    $root = Join-Path $temporary ([IO.Path]::GetFileNameWithoutExtension($Archive))
    $package = Get-Content -LiteralPath (Join-Path $root 'package.json') -Raw | ConvertFrom-Json
    $editor = Join-Path $root 'hiewbie.exe'
    $helper = Join-Path $root 'hiewbie-hem-host.exe'
    $editorHash = Digest $editor
    $helperHash = Digest $helper
    if ($editorHash -cne $record.identity.sha256 -or $editorHash -cne $package.identity.sha256 -or
            $package.identity.source_commit -cne $Commit -or $package.identity.target -cne $target -or
            $helperHash -cne $package.files.'hiewbie-hem-host.exe'.sha256) {
        throw 'Extracted Windows files do not match the candidate.'
    }
    $version = & $editor --version
    if ($LASTEXITCODE -ne 0 -or $version -cne "hiewbie $($package.version) ($($Commit.Substring(0, 10)))") {
        throw 'Unexpected extracted version.'
    }
    & $editor --help | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Extracted help failed.' }

    # Exercise sibling discovery and compare both the source and the whole copy.
    Remove-Item Env:HIEWBIE_HEM_HOST -ErrorAction SilentlyContinue
    $data = Join-Path $temporary 'source.bin'
    $copy = Join-Path $temporary 'copy.bin'
    $source = [byte[]](0..255)
    [IO.File]::WriteAllBytes($data, $source)
    $reply = & $editor --run-hem $Fixture --json --mode hex --extension-block 10:20 `
        --hem-answer 1 --hem-answer hex:FF --extension-copy $copy $data
    if ($LASTEXITCODE -ne 0) { throw "Extracted HEM helper failed: $reply" }
    $reply = $reply | ConvertFrom-Json
    $expected = $source.Clone()
    foreach ($index in 0x10..0x1F) { $expected[$index] = $index -bxor 0xFF }
    if ($reply.result -ne 0 -or $reply.proposed_edit.changed_bytes -ne '16' -or
            [BitConverter]::ToString([IO.File]::ReadAllBytes($data)) -cne [BitConverter]::ToString($source) -or
            [BitConverter]::ToString([IO.File]::ReadAllBytes($copy)) -cne [BitConverter]::ToString($expected)) {
        throw 'Unexpected packaged helper edit.'
    }

    $inspection = Join-Path $temporary 'inspection.json'
    $record.inspection | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath $inspection -Encoding UTF8
    $prompt = Join-Path $temporary 'prompt.json'
    $resize = New-Item -ItemType Directory -Path (Join-Path $temporary 'resize')
    $requests = @(0..2 | ForEach-Object { Join-Path $resize.FullName "resize-$_.txt" })
    $scenario = if ($machine -eq 'x86_64') { 'Windows1809Minimum' } else { 'Full' }
    $arguments = @(
        '-NoLogo', '-NoProfile', '-File', (Join-Path $PSScriptRoot 'windows_prompt_smoke.ps1'),
        '-Binary', $editor, '-IsolatedConsole', '-ExpectedTarget', $target, '-ExpectedMachine', $machine,
        '-Commit', $Commit, '-Inspection', $inspection, '-Report', $prompt, '-TerminalBackend', 'RawConPTY',
        '-ScenarioProfile', $scenario, '-ResizeRequestDirectory', $resize.FullName,
        '-HostInspectionDirectory', (Resolve-Path -LiteralPath $HostInspectionDirectory).Path,
        '-SharedP0Directory', (Resolve-Path -LiteralPath $SharedP0Directory).Path
    )
    $inputs = @()
    if ($machine -eq 'aarch64') {
        $vt = New-Item -ItemType Directory -Path (Join-Path $temporary 'input')
        $inputs = @(0..12 | ForEach-Object { Join-Path $vt.FullName "input-${_}.bin" })
        $arguments += @('-VtInputDirectory', $vt.FullName)
    }
    & (Join-Path $PSScriptRoot 'run_conpty.ps1') -Executable (Join-Path $PSHOME 'powershell.exe') `
        -Arguments $arguments -InputFiles $inputs -ResizeRequests $requests -Trace (Join-Path $temporary 'prompt.vt') `
        -TimeoutSeconds 300 -RequireText 'WINDOWS PROMPT SMOKE PASSED' -RejectTerminalQueries
    if ($LASTEXITCODE -ne 0) {
        if (Test-Path -LiteralPath $prompt) {
            $failed = Get-Content -LiteralPath $prompt -Raw | ConvertFrom-Json
            Write-Output "Last scenario $($failed.scenarios[-1].name) after $($failed.scenario_count) launches."
        }
        throw 'Extracted Windows console replay failed.'
    }
    $run = Get-Content -LiteralPath $prompt -Raw | ConvertFrom-Json
    if ($run.result -ne 'passed' -or $run.host_inspection -ne 'passed' -or !$run.cpu.native_process -or
            $run.terminal.resize_requests -ne 3 -or $run.candidate.sha256 -cne $editorHash -or
            $run.scenario_count -ne $run.scenarios.Count -or
            @($run.scenarios | Where-Object { $_.status -ne 'passed' }).Count -ne 0) {
        throw 'Incomplete extracted Windows prompt results.'
    }
    if ((Digest $Archive) -cne $archiveHash -or (Digest $editor) -cne $editorHash -or
            (Digest $helper) -cne $helperHash) { throw 'The packaged bytes changed during the replay.' }
    $summary = [ordered]@{
        source_commit = $Commit
        target = $target
        archive_sha256 = $archiveHash
        sha256 = $editorHash
        helper_sha256 = $helperHash
        version = $package.version
        os_build = $run.os.build
        machine = $run.cpu.expected
        scenario_profile = $run.scenario_profile
        scenarios = @($run.scenarios | ForEach-Object { $_.name })
        host_inspection = $run.host_inspection
        helper_edit = 'passed'
        passed = $true
    }
} finally {
    Remove-Item -LiteralPath $temporary -Recurse -Force
}
[IO.File]::WriteAllText($reportPath, ($summary | ConvertTo-Json -Depth 8), (New-Object Text.UTF8Encoding($false)))
Write-Output "Extracted $target passed $($run.scenario_count) console scenarios and the helper edit."
