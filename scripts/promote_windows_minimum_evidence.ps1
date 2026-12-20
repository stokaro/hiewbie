# Promote an inspected Windows CI candidate with matching minimum-runtime evidence.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][string] $BaseEvidence,
    [Parameter(Mandatory = $true)][string] $PromptReport,
    [Parameter(Mandatory = $true)][string] $Output,
    [Parameter(Mandatory = $true)][string] $LogRef
)
$ErrorActionPreference = 'Stop'

$Binary = (Resolve-Path -LiteralPath $Binary).Path
$BaseEvidence = (Resolve-Path -LiteralPath $BaseEvidence).Path
$PromptReport = (Resolve-Path -LiteralPath $PromptReport).Path
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
$manifestPath = Join-Path (Split-Path -Parent $PSScriptRoot) 'build\targets.json'
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
$evidence = Get-Content -LiteralPath $BaseEvidence -Raw | ConvertFrom-Json
$prompt = Get-Content -LiteralPath $PromptReport -Raw | ConvertFrom-Json
$target = @($manifest.targets | Where-Object { $_.triple -eq $evidence.identity.target })
if ($target.Count -ne 1) { throw 'Evidence must identify exactly one manifest target.' }
$target = $target[0]
$profile = $manifest.capability_profiles.PSObject.Properties[$target.capability_profile].Value
if (!$profile) { throw "Missing capability profile $($target.capability_profile)." }

function Assert-Identity([object] $Actual, [object] $Expected, [string] $Label) {
    foreach ($field in @('target', 'source_commit', 'sha256', 'size')) {
        if ($Actual.$field -ne $Expected.$field) {
            throw "$Label identity differs at $field."
        }
    }
}

if ($evidence.schema_version -ne 1 -or !$evidence.build -or !$evidence.inspection -or
        !$evidence.runtime -or !$evidence.build.passed) {
    throw 'Base evidence must contain successful build, inspection, and runtime records.'
}
Assert-Identity $evidence.build.identity $evidence.identity 'Build'
Assert-Identity $evidence.inspection.identity $evidence.identity 'Inspection'
Assert-Identity $evidence.runtime.identity $evidence.identity 'Runtime'
if ($prompt.host_inspection -ne 'passed') {
    throw 'Minimum-runtime evidence lacks a passing TEST-006 host inspection.'
}
if ($prompt.result -ne 'passed' -or $prompt.commit -ne $evidence.identity.source_commit -or
        $prompt.target -ne $evidence.identity.target -or !$prompt.cpu.native_process -or
        $prompt.cpu.expected -ne $target.runtime.machine -or
        $prompt.terminal.backend -ne 'RawConPTY' -or
        @($prompt.scenarios | Where-Object { $_.status -ne 'passed' }).Count -ne 0) {
    throw 'Prompt evidence is not a successful native raw-ConPTY run for this candidate.'
}
if ($prompt.candidate.sha256 -ne $evidence.identity.sha256 -or
        [long]$prompt.candidate.size -ne [long]$evidence.identity.size) {
    throw 'Prompt evidence identifies different candidate bytes.'
}
$binaryHash = (Get-FileHash -LiteralPath $Binary).Hash.ToLowerInvariant()
if ($binaryHash -ne $evidence.identity.sha256 -or
        [IO.FileInfo]::new($Binary).Length -ne [long]$evidence.identity.size) {
    throw 'The supplied binary does not match the evidence identity.'
}

$minimumProfile = if ($target.runtime.machine -eq 'x86_64') {
    if ($prompt.scenario_profile -ne 'Windows1809Minimum' -or
            $prompt.scenario_count -lt 44) {
        throw 'The x64 minimum requires the complete Windows 1809 scenario profile.'
    }
    'Windows1809Minimum'
} else {
    if ($prompt.scenario_profile -ne 'Full' -or $prompt.scenario_count -lt 55) {
        throw 'The ARM64 minimum requires the complete full scenario profile.'
    }
    'Full'
}
if ($prompt.terminal.resize_requests -ne 3) {
    throw 'Minimum-runtime evidence requires all three ConPTY resizes.'
}
$osVersion = [version]$prompt.os.version
$versions = [ordered]@{
    os = "$($osVersion.Major).$($osVersion.Minor)"
    build = "$($prompt.os.build)"
}
foreach ($component in @('os', 'build')) {
    if ($versions[$component] -ne $target.runtime.minimum_versions.$component) {
        throw "Runtime $component=$($versions[$component]) does not match the selected minimum."
    }
}

$compiled = @($evidence.build.compiled_capabilities |
    Where-Object { $profile.required -contains $_ })
$verified = @($evidence.runtime.verified_capabilities |
    Where-Object { $compiled -contains $_ })
if ($compiled.Count -eq 0 -or $verified.Count -eq 0) {
    throw 'Minimum-runtime evidence cannot discard all compiled or verified capabilities.'
}
$evidence.build.compiled_capabilities = $compiled
$evidence.runtime.verified_capabilities = $verified
$evidence.state = 'runtime-verified'
$evidence.runtime.baseline_id = $target.runtime.id
$evidence.runtime.environment = [ordered]@{
    class = 'virtual-machine'
    system = 'windows'
    machine = $target.runtime.machine
    versions = $versions
    features = @($target.runtime.required_features)
    description = "$($prompt.os.version), $($prompt.terminal.backend), $minimumProfile, native $($target.runtime.machine) process"
}
$evidence.runtime.checks = @($target.runtime.runtime_checks)
$evidence.runtime.minimum_runtime_tested = $true
$evidence.runtime.log_ref = $LogRef
$evidence.runtime.passed = $true

# Keep durable evidence reproducible without publishing transient runner paths.
$linkerMatch = [regex]::Match(
    [string]$evidence.build.inputs.linker,
    'MSVC [^;]+; link\.exe selected by rustc MSVC$'
)
$sdkMatch = [regex]::Match(
    [string]$evidence.build.inputs.sysroot,
    'Windows SDK (\d+(?:\.\d+){3})'
)
if (!$linkerMatch.Success -or !$sdkMatch.Success) {
    throw 'Build evidence lacks numeric MSVC or Windows SDK provenance.'
}
$evidence.build.inputs.linker = $linkerMatch.Value
$evidence.build.inputs.sysroot =
    "rustc $($evidence.build.compiler) sysroot; Windows SDK $($sdkMatch.Groups[1].Value)"

$toolOutput = [string]$evidence.inspection.tool.output
$sanitizedToolOutput = [regex]::Replace(
    $toolOutput,
    '(?m)^File: .+$',
    'File: hiewbie.exe',
    1
)
if ($sanitizedToolOutput -eq $toolOutput) {
    throw 'Inspection output lacks the expected artifact path.'
}
$evidence.inspection.tool.output = $sanitizedToolOutput
$digest = [Security.Cryptography.SHA256]::Create()
try {
    $evidence.inspection.tool.output_sha256 = [BitConverter]::ToString(
        $digest.ComputeHash([Text.Encoding]::UTF8.GetBytes($sanitizedToolOutput))
    ).Replace('-', '').ToLowerInvariant()
} finally {
    $digest.Dispose()
}

$outputDirectory = Split-Path -Parent $Output
if ($outputDirectory) { [IO.Directory]::CreateDirectory($outputDirectory) | Out-Null }
[IO.File]::WriteAllText($Output, ($evidence | ConvertTo-Json -Depth 20),
    (New-Object Text.UTF8Encoding($false)))
Write-Output "Windows minimum-runtime evidence written to $Output"
