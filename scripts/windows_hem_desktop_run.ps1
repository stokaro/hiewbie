# Runs the scenarios of a desktop qualification kit that
# scripts/hem_desktop_qualification.py wrote, on an interactive Windows
# desktop. Each scenario starts hiewbie in a console window of its own, with
# a configuration folder of its own, and the console driver works it.
#
#     powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1 [-Only name,name]
#
# SPDX-License-Identifier: MIT

param([string[]]$Only)
$ErrorActionPreference = 'Stop'
$kit = $PSScriptRoot
$out = Join-Path $kit 'out'
New-Item -ItemType Directory -Force $out | Out-Null

$driver = Join-Path $kit 'drive.exe'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework\v4.0.30319\csc.exe'
& $compiler /nologo /optimize /target:exe "/out:$driver" /r:System.Drawing.dll /r:Microsoft.CSharp.dll `
    (Join-Path $kit 'hem_console_driver.cs') | Out-Null
if ($LASTEXITCODE) { throw "the C# compiler failed with $LASTEXITCODE" }

function Hash([string]$path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() }
function Hex([byte[]]$bytes) { ($bytes | ForEach-Object { $_.ToString('x2') }) -join '' }
function BytesHash([byte[]]$bytes) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { Hex $sha.ComputeHash($bytes) } finally { $sha.Dispose() }
}

# What the report says about the desktop.
$version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$framework = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full' -ErrorAction SilentlyContinue
$policy = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' -ErrorAction SilentlyContinue
$identity = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
Add-Type -AssemblyName System.Windows.Forms
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
[ordered]@{
    edition = $version.ProductName
    display_version = $version.DisplayVersion
    build = "$($version.CurrentBuild).$($version.UBR)"
    architecture = $env:PROCESSOR_ARCHITECTURE
    dotnet_framework_release = $framework.Release
    elevated = $identity.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    uac_enabled = $policy.EnableLUA
    uac_admin_prompt = $policy.ConsentPromptBehaviorAdmin
    uac_secure_desktop = $policy.PromptOnSecureDesktop
    uac_user_prompt = $policy.ConsentPromptBehaviorUser
    administrators_member = [bool](whoami /groups | Select-String -SimpleMatch 'S-1-5-32-544')
    # Side-by-side runtimes that python27.dll needs and Windows may carry.
    vc90_crt_x86 = @(Get-ChildItem (Join-Path $env:WINDIR 'WinSxS') -Directory -Filter 'x86_microsoft.vc90.crt_*' |
        ForEach-Object { ($_.Name -split '_')[3] })
    screen = "$($screen.Width)x$($screen.Height)"
    session = 'interactive desktop of a logged-on user'
} | ConvertTo-Json | Set-Content -Encoding UTF8 (Join-Path $out 'system.json')

$plan = Get-Content -Raw (Join-Path $kit 'plan.json') | ConvertFrom-Json
foreach ($scenario in $plan) {
    $name = $scenario.name
    if ($Only -and $Only -notcontains $name) { continue }
    $folder = Join-Path $kit "run\$name"
    $result = Join-Path $out $name
    foreach ($path in $folder, $result) { if (Test-Path $path) { Remove-Item -Recurse -Force $path } }
    New-Item -ItemType Directory -Force $folder, $result | Out-Null
    Copy-Item -Recurse (Join-Path $kit "scenarios\$name\*") $folder
    Copy-Item (Join-Path $kit 'bin\*') $folder
    if ($scenario.compile) {
        # A managed input that the C# compiler of .NET Framework 4 builds here.
        $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework\v4.0.30319\csc.exe'
        & $compiler /nologo /platform:x86 /target:exe "/out:$(Join-Path $folder $scenario.input)" `
            (Join-Path $kit "inputs\$($scenario.compile)") | Out-File -Encoding UTF8 (Join-Path $result 'compile.txt')
        if ($LASTEXITCODE -ne 0) { throw "$name`: the C# compiler failed" }
    } else {
        Copy-Item (Join-Path $kit "inputs\$($scenario.input)") $folder
    }
    foreach ($extra in $scenario.extra) {
        Copy-Item (Join-Path $kit "inputs\$($extra.input)") (Join-Path $folder $extra.name)
    }
    $pythonHome = $null
    if ($scenario.python) {
        # A Python runtime next to the editor, unpacked without installing it.
        $runtime = Join-Path $kit "rt\$($scenario.python)"
        if ($scenario.python -like '*.msi') {
            $image = Join-Path $folder 'python'
            $msi = Start-Process msiexec.exe -Wait -PassThru -ArgumentList '/a', $runtime, '/qn', "TARGETDIR=$image"
            if ($msi.ExitCode -ne 0) { throw "$name`: msiexec /a ended with $($msi.ExitCode)" }
            Copy-Item (Join-Path $image '*.dll') $folder
            $pythonHome = $image
        } else {
            Expand-Archive $runtime $folder
        }
    }
    $before = @(Get-ChildItem -Recurse -File $folder | ForEach-Object { $_.FullName })
    $inputBefore = Hash (Join-Path $folder $scenario.input)

    $settings = Join-Path $folder 'cfg'
    New-Item -ItemType Directory -Force "$settings\roaming", "$settings\local" | Out-Null
    $saved = $env:APPDATA, $env:LOCALAPPDATA, $env:PYTHONHOME, $env:PYTHONDONTWRITEBYTECODE
    $env:APPDATA = "$settings\roaming"; $env:LOCALAPPDATA = "$settings\local"
    if ($pythonHome) { $env:PYTHONHOME = $pythonHome }
    # Python's bytecode cache is not the module's output.
    if ($scenario.python) { $env:PYTHONDONTWRITEBYTECODE = '1' }
    $line = ($scenario.arguments + $scenario.input | ForEach-Object { '"' + $_ + '"' }) -join ' '
    try {
        $shell = Start-Process cmd.exe -WorkingDirectory $folder -PassThru `
            -ArgumentList '/c', "mode con cols=80 lines=25 & title hiewbie & hiewbie.exe $line"
    } finally { $env:APPDATA, $env:LOCALAPPDATA, $env:PYTHONHOME, $env:PYTHONDONTWRITEBYTECODE = $saved }
    $editor = $null
    for ($i = 0; $i -lt 100 -and -not $editor; $i++) {
        Start-Sleep -Milliseconds 100
        $editor = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($shell.Id) and Name='hiewbie.exe'"
    }
    if (-not $editor) { throw "$name`: hiewbie did not start" }
    $run = Start-Process $driver -ArgumentList $editor.ProcessId, (Join-Path $folder 'drive.txt'), $result `
        -PassThru -Wait -WindowStyle Hidden

    # The editor ends with F10 at the end of the steps; whatever is left of
    # this scenario's processes stops here.
    Start-Sleep -Seconds 1
    $left = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($editor.ProcessId)")
    foreach ($process in $left + $editor) { Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue }
    Stop-Process -Id $shell.Id -Force -ErrorAction SilentlyContinue

    $written = @(Get-ChildItem -Recurse -File $folder | Where-Object {
            $before -notcontains $_.FullName -and $_.FullName -notlike "$settings\*" } | ForEach-Object {
            $entry = [ordered]@{ file = $_.FullName.Substring($folder.Length + 1); size = $_.Length; sha256 = Hash $_.FullName }
            if ($_.Length -gt 0 -and $_.Length -le 1MB) {
                $bytes = [IO.File]::ReadAllBytes($_.FullName)
                $entry.head = Hex $bytes[0..([Math]::Min(15, $bytes.Length - 1))]
                $entry.tail = Hex $bytes[([Math]::Max(0, $bytes.Length - 2))..($bytes.Length - 1)]
            }
            $entry
        })
    # A module that reads a device gets an independent read of the same
    # device after the run, for the report to compare with.
    $raw = $null
    if ($scenario.raw_read) {
        try {
            $stream = New-Object IO.FileStream($scenario.raw_read, [IO.FileMode]::Open, [IO.FileAccess]::Read,
                [IO.FileShare]::ReadWrite)
            try {
                $buffer = New-Object byte[] 4096
                $count = $stream.Read($buffer, 0, 4096)
            } finally { $stream.Dispose() }
            $raw = [ordered]@{ device = $scenario.raw_read; read = $count
                sha256_512 = BytesHash $buffer[0..511]; sha256_4096 = BytesHash $buffer[0..($count - 1)] }
        } catch { $raw = [ordered]@{ device = $scenario.raw_read; error = $_.Exception.Message } }
    }
    [ordered]@{
        driver_exit = $run.ExitCode
        input_sha256_before = $inputBefore
        input_sha256 = Hash (Join-Path $folder $scenario.input)
        processes_left = $left.Count
        elevated = $identity.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        raw_reference = $raw
        written = $written
    } | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $result 'after.json')
    "$name`: driver $($run.ExitCode)"
}
"done" | Set-Content (Join-Path $out 'done.txt')
