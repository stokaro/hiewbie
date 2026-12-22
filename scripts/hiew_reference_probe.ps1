# Capture HIEW reference or hiewbie candidate screens with real Win32 console
# key records.
#
# This helper never copies, hashes, or packages the reference executable. Its
# JSON output is an operator-side diagnostic: publish only a manually sanitized
# summary that contains no binary identity, license data, or local path.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][string] $Fixture,
    [Parameter(Mandatory = $true)][string[]] $Actions,
    # Arguments placed before the fixture, such as a separate HIEW INI.
    [string[]] $Arguments = @(),
    [string] $Output,
    [switch] $CaptureClipboard,
    # Test pre-save recovery of the child launched here. Normal replays
    # always send the usual exit keys below.
    [switch] $KillAfterActions,
    # The title text that shows the program has drawn its first screen.
    [string] $ReadyText = 'Hiew 8.63',
    [ValidateRange(50, 2000)][int] $SettleMilliseconds = 180,
    [ValidateRange(1, 30)][int] $StartupTimeoutSeconds = 10,
    # Optional console typeahead before a candidate can draw its first prompt.
    [string[]] $StartupKeys = @()
)
$ErrorActionPreference = 'Stop'

$Binary = (Resolve-Path -LiteralPath $Binary).Path
$Fixture = (Resolve-Path -LiteralPath $Fixture).Path
$Actions = @($Actions | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
# powershell -File passes each parameter as one string, so '|', which no
# Windows path contains, separates several program arguments.
$Arguments = @($Arguments | ForEach-Object { $_ -split '\|' } | Where-Object { $_ })

if (-not ('HiewReferenceConsole' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class HiewReferenceConsole {
    [StructLayout(LayoutKind.Sequential)]
    struct Point { public short x, y; }
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public short left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)]
    struct BufferInfo {
        public Point size, cursor; public ushort attributes; public Rect window; public Point max;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct CursorInfo { public uint size; public int visible; }
    [StructLayout(LayoutKind.Explicit, Size = 20)]
    struct InputRecord {
        [FieldOffset(0)] public ushort type;
        [FieldOffset(4)] public int down;
        [FieldOffset(8)] public ushort repeat;
        [FieldOffset(10)] public ushort key;
        [FieldOffset(12)] public ushort scan;
        [FieldOffset(14)] public ushort text;
        [FieldOffset(16)] public uint state;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern SafeFileHandle CreateFile(string name, uint access, uint share,
        IntPtr security, uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetConsoleScreenBufferInfo(SafeFileHandle output, out BufferInfo info);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetConsoleCursorInfo(SafeFileHandle output, out CursorInfo info);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool ReadConsoleOutputCharacter(SafeFileHandle output, [Out] ushort[] text,
        uint length, Point start, out uint read);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool ReadConsoleOutputAttribute(SafeFileHandle output, [Out] ushort[] attributes,
        uint length, Point start, out uint read);
    [DllImport("kernel32.dll", EntryPoint = "WriteConsoleInputW", SetLastError = true)]
    static extern bool WriteConsoleInput(SafeFileHandle input, InputRecord[] records,
        uint length, out uint written);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetNumberOfConsoleInputEvents(SafeFileHandle input, out uint count);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool FlushConsoleInputBuffer(SafeFileHandle input);
    [DllImport("user32.dll")]
    static extern uint MapVirtualKeyW(uint key, uint kind);

    static Exception LastError() { return new Win32Exception(Marshal.GetLastWin32Error()); }

    static SafeFileHandle Open(string device, uint access) {
        SafeFileHandle handle = CreateFile(device, access, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (handle.IsInvalid) {
            var failure = LastError();
            handle.Dispose();
            throw failure;
        }
        return handle;
    }

    static BufferInfo Info(SafeFileHandle output) {
        BufferInfo info;
        if (!GetConsoleScreenBufferInfo(output, out info)) throw LastError();
        return info;
    }

    public static int[] Geometry() {
        // The console reports caret state only through a writable handle.
        using (var output = Open("CONOUT$", 0xC0000000)) {
            BufferInfo info = Info(output);
            CursorInfo cursor;
            if (!GetConsoleCursorInfo(output, out cursor)) throw LastError();
            return new int[] {
                info.window.right - info.window.left + 1,
                info.window.bottom - info.window.top + 1,
                info.cursor.x - info.window.left,
                info.cursor.y - info.window.top,
                cursor.visible != 0 ? 1 : 0,
                (int)cursor.size,
            };
        }
    }

    public static string Screen() {
        using (var output = Open("CONOUT$", 0x80000000)) {
            BufferInfo info = Info(output);
            int width = info.window.right - info.window.left + 1;
            int height = info.window.bottom - info.window.top + 1;
            if (width < 1 || height < 1 || (long)width * height > 65536)
                throw new InvalidOperationException("Unsupported reference console dimensions.");
            var result = new StringBuilder();
            var line = new ushort[width];
            for (int y = info.window.top; y <= info.window.bottom; ++y) {
                uint read;
                if (!ReadConsoleOutputCharacter(output, line, (uint)width,
                        new Point { x = info.window.left, y = (short)y }, out read))
                    throw LastError();
                if (read != width) throw new InvalidOperationException("Incomplete reference row.");
                foreach (ushort unit in line) result.Append((char)unit);
                if (y != info.window.bottom) result.Append('\n');
            }
            return result.ToString();
        }
    }

    // The attributes of the visible cells, two little-endian bytes for each.
    public static byte[] Attributes() {
        using (var output = Open("CONOUT$", 0x80000000)) {
            BufferInfo info = Info(output);
            int width = info.window.right - info.window.left + 1;
            int height = info.window.bottom - info.window.top + 1;
            if (width < 1 || height < 1 || (long)width * height > 65536)
                throw new InvalidOperationException("Unsupported reference console dimensions.");
            var result = new ushort[width * height];
            uint read;
            if (!ReadConsoleOutputAttribute(output, result, (uint)result.Length,
                    new Point { x = info.window.left, y = info.window.top }, out read))
                throw LastError();
            if (read != result.Length)
                throw new InvalidOperationException("Incomplete reference attributes.");
            var bytes = new byte[2 * result.Length];
            Buffer.BlockCopy(result, 0, bytes, 0, bytes.Length);
            return bytes;
        }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern short VkKeyScanW(char character);

    // The virtual key of a character in the low byte; 0x100 when it needs Shift.
    public static int Scan(char character) {
        int scan = VkKeyScanW(character);
        if (scan == -1) throw new InvalidOperationException("No key types the character.");
        return scan & 0x1ff;
    }

    public static void Key(ushort key, ushort text, uint state) {
        var down = new InputRecord { type = 1, down = 1, repeat = 1, key = key,
            scan = (ushort)MapVirtualKeyW(key, 0), text = text, state = state };
        var up = down;
        up.down = 0;
        Write(new InputRecord[] { down, up });
    }

    // Modifier keys alone, pressed in order and released in reverse. Each
    // record carries the state after its own change, as a keyboard reports it.
    public static void Modifiers(ushort[] keys, uint[] bits) {
        var records = new InputRecord[keys.Length * 2];
        uint state = 0;
        for (int i = 0; i < keys.Length; i++) {
            state |= bits[i];
            records[i] = new InputRecord { type = 1, down = 1, repeat = 1, key = keys[i],
                scan = (ushort)MapVirtualKeyW(keys[i], 0), text = 0, state = state };
        }
        for (int i = keys.Length - 1; i >= 0; i--) {
            state &= ~bits[i];
            var up = records[i];
            up.down = 0;
            up.state = state;
            records[keys.Length * 2 - 1 - i] = up;
        }
        Write(records);
    }

    // One modifier key changing state on its own, so that a frame can be
    // captured while it is held. The record carries the state after the change,
    // which includes any other modifier still held.
    public static void Modifier(ushort key, uint state, bool down) {
        var record = new InputRecord { type = 1, down = down ? 1 : 0, repeat = 1, key = key,
            scan = (ushort)MapVirtualKeyW(key, 0), text = 0, state = state };
        Write(new InputRecord[] { record });
    }

    // Records that the program has not read yet.
    public static uint PendingInput() {
        using (var input = Open("CONIN$", 0x80000000)) {
            uint count;
            if (!GetNumberOfConsoleInputEvents(input, out count)) throw LastError();
            return count;
        }
    }

    public static void DropInput() {
        using (var input = Open("CONIN$", 0xC0000000)) {
            if (!FlushConsoleInputBuffer(input)) throw LastError();
        }
    }

    static void Write(InputRecord[] records) {
        using (var input = Open("CONIN$", 0x40000000)) {
            uint written;
            if (!WriteConsoleInput(input, records, (uint)records.Length, out written))
                throw LastError();
            if (written != records.Length)
                throw new InvalidOperationException("Incomplete reference input.");
        }
    }
}
'@
}

$keyMap = @{
    Enter = @(0x0D, 13)
    Escape = @(0x1B, 27)
    Backspace = @(0x08, 8)
    Tab = @(0x09, 9)
    Space = @(0x20, 32)
    Left = @(0x25, 0)
    Up = @(0x26, 0)
    Right = @(0x27, 0)
    Down = @(0x28, 0)
    PageUp = @(0x21, 0)
    PageDown = @(0x22, 0)
    Home = @(0x24, 0)
    End = @(0x23, 0)
    F1 = @(0x70, 0)
    F2 = @(0x71, 0)
    F3 = @(0x72, 0)
    F4 = @(0x73, 0)
    F5 = @(0x74, 0)
    F6 = @(0x75, 0)
    F7 = @(0x76, 0)
    F8 = @(0x77, 0)
    F9 = @(0x78, 0)
    F10 = @(0x79, 0)
    F11 = @(0x7A, 0)
    F12 = @(0x7B, 0)
    Insert = @(0x2D, 0)
    Delete = @(0x2E, 0)
    Multiply = @(0x6A, 42)
    Minus = @(0xBD, 45)
    Period = @(0xBE, 46)
    LeftBracket = @(0xDB, 91)
    RightBracket = @(0xDD, 93)
}
# Digit0 to Digit9 name the digit keys, so that Ctrl+Digit1 is a chord.
for ($digit = 0; $digit -le 9; $digit++) { $keyMap["Digit$digit"] = @((0x30 + $digit), (0x30 + $digit)) }

# Left-hand modifier bits of a console key record.
$modifierState = @{ Shift = 0x10; Ctrl = 0x08; Alt = 0x02 }
# Modifiers pressed with Press= and not yet released. Keys sent meanwhile
# carry them, as a keyboard reports a chord.
$script:held = 0

function Send-ReferenceKey([string] $Action) {
    # Text=abc types each character with the key that produces it.
    if ($Action.StartsWith('Text=')) {
        foreach ($character in $Action.Substring(5).ToCharArray()) {
            $scan = [HiewReferenceConsole]::Scan($character)
            $state = if ($scan -band 0x100) { 0x10 } else { 0 }
            [HiewReferenceConsole]::Key([uint16]($scan -band 0xff), [uint16][int]$character, [uint32]$state)
        }
        return
    }
    # A single letter or digit types that character with its own virtual key.
    if ($Action -cmatch '^[0-9A-Za-z]$') {
        $text = [int][char]$Action
        [HiewReferenceConsole]::Key([uint16][int][char]$Action.ToUpperInvariant(), [uint16]$text, 0)
        return
    }
    # Ctrl+LeftShift and the like press left-hand modifiers alone, such as
    # a switch of keyboard layouts.
    if ($Action -match '^((?:(?:Ctrl|Alt|Shift)\+)*)Left(Control|Alt|Shift)$') {
        $names = @($Matches[1] -split '\+' | Where-Object { $_ }) + @($(if ($Matches[2] -eq 'Control') { 'Ctrl' } else { $Matches[2] }))
        $virtual = @{ Ctrl = 0x11; Alt = 0x12; Shift = 0x10 }
        [HiewReferenceConsole]::Modifiers([uint16[]]@($names | ForEach-Object { $virtual[$_] }),
            [uint32[]]@($names | ForEach-Object { $modifierState[$_] }))
        return
    }
    # Press=Shift and Release=Shift send the left-hand modifier's down and
    # up records as separate actions, so the frame between them shows the
    # held layer. Press=Ctrl then Press=Alt holds both.
    if ($Action -match '^(Press|Release)=(Ctrl|Alt|Shift)$') {
        $virtual = @{ Ctrl = 0x11; Alt = 0x12; Shift = 0x10 }
        $pressed = $Matches[1] -eq 'Press'
        $bit = $modifierState[$Matches[2]]
        $script:held = if ($pressed) { $script:held -bor $bit } else { $script:held -band -bnot $bit }
        [HiewReferenceConsole]::Modifier([uint16]$virtual[$Matches[2]], [uint32]$script:held, $pressed)
        return
    }
    # Ctrl+, Alt+ and Shift+ prefixes set the modifier state. A console
    # reports no character for a Ctrl chord; a trailing /N forces text N.
    $state = $script:held
    $forced = $null
    if ($Action -match '^(.*)/(\d+)$') {
        $Action = $Matches[1]
        $forced = [int]$Matches[2]
    }
    while ($Action -match '^(Ctrl|Alt|Shift)\+(.+)$') {
        $state = $state -bor $modifierState[$Matches[1]]
        $Action = $Matches[2]
    }
    if ($Action -cmatch '^[A-Z]$' -and $state) {
        # A console reports Ctrl+letter as its C0 control character.
        $letter = [int][char]$Action
        $key = @($letter, $(if ($state -band 0x08) { $letter - 0x40 } else { $letter + 0x20 }))
    } elseif ($keyMap.ContainsKey($Action)) {
        $key = $keyMap[$Action]
    } else {
        throw "Unknown reference key '$Action'."
    }
    $text = if ($null -ne $forced) { $forced } elseif ($state -band 0x08 -and $key[1] -ge 0x20) { 0 } else { $key[1] }
    [HiewReferenceConsole]::Key([uint16]$key[0], [uint16]$text, [uint32]$state)
}

function Wait-SettledScreen([string] $Previous) {
    # On a busy host the program may read a key later than one settle interval.
    # The screen before the key is not its result.
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    while ([HiewReferenceConsole]::PendingInput() -gt 0 -and $deadline.Elapsed.TotalSeconds -lt 3) {
        Start-Sleep -Milliseconds 10
    }
    $deadline.Restart()
    $last = $Previous
    $stable = 0
    do {
        Start-Sleep -Milliseconds $SettleMilliseconds
        $current = [HiewReferenceConsole]::Screen()
        if ($current -eq $last) {
            ++$stable
        } else {
            $last = $current
            $stable = 0
        }
    } until ($stable -ge 1 -or $deadline.Elapsed.TotalSeconds -ge 3)
    return $last
}

function Snapshot([string] $Action, [string] $Screen) {
    $geometry = [HiewReferenceConsole]::Geometry()
    return [ordered]@{
        action = $Action
        columns = $geometry[0]
        rows = $geometry[1]
        cursor = @($geometry[2], $geometry[3])
        # The console's caret state, not the shape a terminal draws for it.
        cursor_visible = [bool]$geometry[4]
        cursor_size_percent = $geometry[5]
        screen = $Screen
        attributes_base64 = [Convert]::ToBase64String([HiewReferenceConsole]::Attributes())
    }
}

function Quote-NativeArgument([string] $Value) {
    $result = '"'
    $slashes = 0
    foreach ($character in $Value.ToCharArray()) {
        if ($character -eq '\') {
            ++$slashes
        } elseif ($character -eq '"') {
            $result += ('\' * (2 * $slashes + 1)) + '"'
            $slashes = 0
        } else {
            $result += ('\' * $slashes) + $character
            $slashes = 0
        }
    }
    return $result + ('\' * (2 * $slashes)) + '"'
}

$process = $null
$forcedTermination = $false
$frames = [Collections.Generic.List[object]]::new()
try {
    # Windows PowerShell 5.1 returns a Process with ExitCode=$null for a
    # manually waited Start-Process -PassThru child. Process.Start retains the
    # real exit code while still allowing us to replay keys before it exits.
    $startInfo = New-Object Diagnostics.ProcessStartInfo
    $startInfo.FileName = $Binary
    $startInfo.Arguments = ((@($Arguments) + @($Fixture) | ForEach-Object {
        Quote-NativeArgument $_
    }) -join ' ')
    $startInfo.WorkingDirectory = (Get-Location).Path
    $startInfo.UseShellExecute = $false
    foreach ($key in $StartupKeys) { Send-ReferenceKey $key }
    $process = [Diagnostics.Process]::Start($startInfo)
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 50
        if ($process.HasExited) { throw "Reference exited with code $($process.ExitCode) before startup." }
        $screen = [HiewReferenceConsole]::Screen()
    } until ($screen.Contains($ReadyText) -or $deadline.Elapsed.TotalSeconds -ge $StartupTimeoutSeconds)
    if (!$screen.Contains($ReadyText)) {
        $shown = ($screen -split "`n" | ForEach-Object { $_.TrimEnd() } | Where-Object { $_ }) -join "`n"
        throw "Screen did not become ready in $StartupTimeoutSeconds seconds. It shows:`n$shown"
    }
    $screen = Wait-SettledScreen $screen
    $frames.Add((Snapshot 'Initial' $screen))
    $previous = 'Initial'

    foreach ($action in $Actions) {
        if ($process.HasExited) {
            $frames.Add([ordered]@{ action = $action; exited = $process.ExitCode })
            break
        }
        # A helper prompt may arrive after an otherwise stable frame. Only
        # explicit checkpoints wait for one, without sending an extra key.
        if ($action.StartsWith('WaitFor=')) {
            $marker = $action.Substring(8)
            $deadline.Restart()
            while (!$screen.Contains($marker) -and $deadline.Elapsed.TotalSeconds -lt $StartupTimeoutSeconds) {
                if ($process.HasExited) { break }
                Start-Sleep -Milliseconds 50
                $screen = [HiewReferenceConsole]::Screen()
            }
            if (!$marker -or !$screen.Contains($marker)) { throw "Missing console checkpoint '$marker'." }
        } elseif ($action -match '^Caret=(\d+):(\d+)$') {
            # A caret can move while the text stays, so the settled text does
            # not show that the program has handled the key.
            $column, $row = [int]$Matches[1], [int]$Matches[2]
            $deadline.Restart()
            do {
                $geometry = [HiewReferenceConsole]::Geometry()
                $reached = $geometry[4] -and $geometry[2] -eq $column -and $geometry[3] -eq $row
                if ($reached -or $process.HasExited) { break }
                Start-Sleep -Milliseconds 50
            } while ($deadline.Elapsed.TotalSeconds -lt $StartupTimeoutSeconds)
            if (!$reached) {
                throw "Expected the caret at $column,$row after $previous, found $($geometry[2]),$($geometry[3]) visible=$($geometry[4])."
            }
        } else {
            Send-ReferenceKey $action
        }
        $screen = Wait-SettledScreen $screen
        $frames.Add((Snapshot $action $screen))
        $previous = $action
    }
    if ($KillAfterActions) {
        if ($process.HasExited) { throw 'Child exited before the crash boundary.' }
        $forcedTermination = $true
        $process.Kill()
        $process.WaitForExit()
    }
    if ($CaptureClipboard -and $Output) {
        # Capture while the clipboard owner is alive. Its text may disappear
        # when the reference process exits during the cleanup below.
        Add-Type -AssemblyName System.Windows.Forms
        $liveClipboard = [ordered]@{
            process_alive = !$process.HasExited
            formats = @()
            text = $null
            error = $null
        }
        for ($attempt = 0; $attempt -lt 6; ++$attempt) {
            try {
                $data = [Windows.Forms.Clipboard]::GetDataObject()
                if ($null -ne $data) { $liveClipboard.formats = @($data.GetFormats()) }
                $liveClipboard.text = [string](Get-Clipboard -Raw -Format Text -ErrorAction Stop)
                $liveClipboard.process_alive = !$process.HasExited
                $liveClipboard.error = $null
                break
            } catch {
                $liveClipboard.error = $_.Exception.Message
                Start-Sleep -Milliseconds 500
            }
        }
        [IO.File]::WriteAllText(($Output + '.clipboard-live.json'),
            ($liveClipboard | ConvertTo-Json -Depth 3 -Compress),
            (New-Object Text.UTF8Encoding($false)))
    }
} finally {
    if ($null -ne $process -and !$process.HasExited) {
        foreach ($action in @('Escape', 'Escape', 'Escape', 'F10')) {
            Send-ReferenceKey $action
            if ($process.WaitForExit(300)) { break }
        }
        if (!$process.WaitForExit(5000)) {
            $forcedTermination = $true
            $process.Kill()
        }
        $process.WaitForExit()
        # The program may exit on the first of these keys. The next program in
        # this console would read the others and exit as well.
        [HiewReferenceConsole]::DropInput()
    }
}

$report = [ordered]@{
    schema_version = 1
    dimensions = [HiewReferenceConsole]::Geometry()[0..1]
    actions = $Actions
    exit_code = $(if ($null -ne $process) { $process.ExitCode } else { $null })
    forced_termination = $forcedTermination
    frames = $frames.ToArray()
} | ConvertTo-Json -Depth 6 -Compress
if ($Output) {
    [IO.File]::WriteAllText($Output, $report, (New-Object Text.UTF8Encoding($false)))
} else {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    Write-Output $report
}
