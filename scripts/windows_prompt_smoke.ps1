# Run in a dedicated Windows test console. This replaces its clipboard.
param(
    [Parameter(Mandatory = $true)][string] $Binary,
    [Parameter(Mandatory = $true)][switch] $IsolatedConsole
)
$ErrorActionPreference = 'Stop'
if (!$IsolatedConsole) { throw 'An isolated test console is required.' }
$Binary = (Resolve-Path -LiteralPath $Binary).Path

Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class PromptConsole {
    [StructLayout(LayoutKind.Sequential)]
    struct Point { public short x, y; }
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public short left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)]
    struct BufferInfo {
        public Point size, cursor; public ushort attributes; public Rect window; public Point max;
    }
    [StructLayout(LayoutKind.Explicit, Size = 20)]
    struct KeyRecord {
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
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool ReadConsoleOutputCharacter(SafeFileHandle output, [Out] ushort[] text,
        uint length, Point start, out uint read);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool WriteConsoleOutputCharacter(SafeFileHandle output, string text,
        uint length, Point start, out uint written);
    [DllImport("kernel32.dll", EntryPoint = "WriteConsoleInputW", SetLastError = true)]
    static extern bool WriteConsoleInput(SafeFileHandle input, KeyRecord[] records,
        uint length, out uint written);

    [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint key, uint kind);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateWindowEx(int ex, string type, string name, int style, int x, int y,
        int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr parameters);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32.dll", SetLastError = true)] static extern bool OpenClipboard(IntPtr owner);
    [DllImport("user32.dll", SetLastError = true)] static extern bool EmptyClipboard();
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr SetClipboardData(uint format, IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr GlobalAlloc(uint flags, UIntPtr size);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalFree(IntPtr memory);

    static Exception LastError() { return new Win32Exception(Marshal.GetLastWin32Error()); }

    static SafeFileHandle Open(string device, uint access) {
        SafeFileHandle handle = CreateFile(device, access, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (handle.IsInvalid) {
            var error = LastError();
            handle.Dispose();
            throw error;
        }
        return handle;
    }

    public static string Screen() {
        using (var output = Open("CONOUT$", 0x80000000)) {
            BufferInfo info;
            if (!GetConsoleScreenBufferInfo(output, out info)) throw LastError();
            Rect box = info.window;
            int width = box.right - box.left + 1;
            int height = box.bottom - box.top + 1;
            if (width < 1 || height < 1 || (long)width * height > 65536)
                throw new InvalidOperationException("Unsupported test console dimensions.");
            var result = new StringBuilder();
            var line = new ushort[width];
            for (int y = box.top; y <= box.bottom; y++) {
                uint read;
                if (!ReadConsoleOutputCharacter(output, line, (uint)width,
                        new Point { x = box.left, y = (short)y }, out read))
                    throw LastError();
                if (read != width) throw new InvalidOperationException("Incomplete console row.");
                foreach (ushort unit in line) result.Append((char)unit);
                result.AppendLine();
            }
            return result.ToString();
        }
    }

    public static void MarkPrimary(string marker) {
        using (var output = Open("CONOUT$", 0xC0000000)) {
            BufferInfo info;
            if (!GetConsoleScreenBufferInfo(output, out info)) throw LastError();
            var start = new Point { x = info.window.left, y = info.window.top };
            uint written;
            if (!WriteConsoleOutputCharacter(output, marker, (uint)marker.Length, start, out written))
                throw LastError();
            if (written != marker.Length) throw new InvalidOperationException("Incomplete console marker.");
        }
    }

    public static void Key(ushort key, ushort text, uint state) {
        var down = new KeyRecord { type = 1, down = 1, repeat = 1, key = key,
            scan = (ushort)MapVirtualKeyW(key, 0), text = text, state = state };
        var up = down;
        up.down = 0;
        using (var input = Open("CONIN$", 0x40000000)) {
            uint written;
            if (!WriteConsoleInput(input, new KeyRecord[] { down, up }, 2, out written))
                throw LastError();
            if (written != 2) throw new InvalidOperationException("Incomplete console input.");
        }
    }

    public static void Clipboard(string value) {
        var bytes = Encoding.Unicode.GetBytes(value + "\0");
        // A message-only window can own CF_UNICODETEXT without appearing on screen.
        var owner = CreateWindowEx(0, "STATIC", "Prompt test", 0, 0, 0, 0, 0,
            new IntPtr(-3), IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        if (owner == IntPtr.Zero) throw LastError();
        IntPtr memory = IntPtr.Zero;
        try {
            memory = GlobalAlloc(2, (UIntPtr)bytes.Length);
            if (memory == IntPtr.Zero) throw LastError();
            var data = GlobalLock(memory);
            if (data == IntPtr.Zero) throw LastError();
            try { Marshal.Copy(bytes, 0, data, bytes.Length); }
            finally { GlobalUnlock(memory); }
            if (!OpenClipboard(owner)) throw LastError();
            try {
                if (!EmptyClipboard()) throw LastError();
                if (SetClipboardData(13, memory) == IntPtr.Zero) throw LastError();
                memory = IntPtr.Zero; // Clipboard now owns the block.
            } finally {
                CloseClipboard();
            }
        } finally {
            if (memory != IntPtr.Zero) GlobalFree(memory);
            DestroyWindow(owner);
        }
    }
}
'@

function Send-Key([ConsoleKey] $Key, [int] $Text = 0, [int] $Flags = 0) {
    [PromptConsole]::Key([uint16] $Key, $Text, $Flags)
}
function Expect-Screen([string] $Marker, [string] $Absent = '') {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($editor.HasExited) { throw "Editor exited before showing '$Marker'." }
        $frame = [PromptConsole]::Screen()
        if ($frame.Contains($Marker) -and (!$Absent -or !$frame.Contains($Absent))) { return }
        Start-Sleep -Milliseconds 40
    } while ($deadline.Elapsed.TotalSeconds -lt 5)
    throw ("Timed out waiting for '{0}' (without '{1}').{2}{3}" -f $Marker, $Absent, $newline, $frame)
}
function Assert-Bytes([byte[]] $Expected) {
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -ne
        [Convert]::ToBase64String($Expected)) { throw 'Unexpected fixture bytes.' }
}
function Assert-Unchanged {
    Assert-Bytes $Bytes
    if ([IO.File]::GetLastWriteTimeUtc($file) -ne $stamp) { throw 'Fixture timestamp changed.' }
}
function Exercise([string] $Name, [byte[]] $Bytes, [scriptblock] $Scenario, [byte[]] $SavedBytes = $null) {
    $file = Join-Path $root $Name
    [IO.File]::WriteAllBytes($file, $Bytes)
    $stamp = [IO.File]::GetLastWriteTimeUtc($file)
    $primary = 'HIEWBIE PROMPT TEST CONSOLE'
    [PromptConsole]::MarkPrimary($primary)
    if (![PromptConsole]::Screen().Contains($primary)) { throw 'Unable to mark primary console.' }
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Binary
    $start.Arguments = $Name
    $start.WorkingDirectory = $root
    $start.UseShellExecute = $false
    $editor = [Diagnostics.Process]::Start($start)
    try {
        Expect-Screen $Name
        & $Scenario
        Send-Key F10 # F10
        if (!$editor.WaitForExit(5000)) { throw 'Editor did not exit.' }
        if ($editor.ExitCode -ne 0) { throw "Editor exited with $($editor.ExitCode)." }
        if (![PromptConsole]::Screen().Contains($primary)) { throw 'Primary console buffer was not restored.' }
        if ($null -eq $SavedBytes) { Assert-Unchanged } else { Assert-Bytes $SavedBytes }
    } finally {
        if (!$editor.HasExited) { $editor.Kill(); $editor.WaitForExit() }
        $editor.Dispose()
    }
    Write-Output "PASS $Name"
}
function Reject-ControlPaste {
    [PromptConsole]::Clipboard([string][char]13 + [char]27 + '[21~')
    Send-Key V 22 $control # Ctrl+V
    Expect-Screen 'Paste contains control characters'
}
function Check-FieldHelp([string] $Topic, [string] $Draft) {
    Send-Key F1 # F1
    Expect-Screen $Topic
    [PromptConsole]::Clipboard('unexpected clipboard text')
    Send-Key V 22 $control
    Send-Key Escape 27
    Expect-Screen $Draft $Topic
    if ([PromptConsole]::Screen().Contains('unexpected clipboard text')) {
        throw 'Nested Help accepted clipboard text.'
    }
}

$newline = [Environment]::NewLine
$control = 8
$alt = 2
$shift = 16
$root = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-prompts-' + [Guid]::NewGuid())
[IO.Directory]::CreateDirectory($root) | Out-Null
try {
    $text = 'First' + $newline + [char]0x416 + [char]0xe9 + [char]0x20ac + [char]0x2591 + $newline + 'Last'
    Exercise 'code-page.txt' ([byte[]](@(33) + [Text.Encoding]::Unicode.GetBytes($text))) {
        Send-Key F4; Send-Key F1 # F4, F1 selects Text
        Expect-Screen 'LnFeed'
        Send-Key F8; Send-Key DownArrow # F8, Down
        Expect-Screen 'CodePg'
        Send-Key F6; Send-Key F4 # F6 odd alignment, F4 CodePg
        Expect-Screen 'Unicode codepage:'
        [PromptConsole]::Clipboard('1251')
        Send-Key V 22 $control
        Expect-Screen 'codepage:1251'
        [PromptConsole]::Clipboard('1' + [char]13)
        Send-Key V 22 $control
        Expect-Screen 'Paste contains control characters'
        Send-Key Escape 27
        Expect-Screen 'codepage:1251' 'Paste contains control characters'
        Send-Key Enter 13
        Expect-Screen '1251/Odd' 'Unicode codepage:'
        Send-Key Enter 13
        Expect-Screen 'Last' '1251/Odd'
        Send-Key F8; Send-Key F4; Send-Key PageDown # F8, F4, PgDn
        Expect-Screen 'History'
        Send-Key Enter 13
        Expect-Screen 'codepage:1251' 'History'
        Send-Key Escape 27; Send-Key Escape 27
        Assert-Unchanged
    }
    $strings = 'alpha-entry' + [char]0 + 'needle-target' + [char]0
    Exercise 'filter.bin' ([Text.Encoding]::ASCII.GetBytes($strings)) {
        Send-Key W 23 $control # Ctrl+W
        Expect-Screen ' Strings '
        Send-Key F9 # F9
        Expect-Screen ' Filter '
        [PromptConsole]::Clipboard('needle-*')
        Send-Key V 118 $alt # Alt+V
        Expect-Screen 'needle-*'
        Reject-ControlPaste
        Check-FieldHelp '[StringEdit]' 'needle-*'
        Send-Key Enter 13
        Expect-Screen '1 string'
        Send-Key F9; Send-Key PageDown
        Expect-Screen 'History'
        Send-Key Enter 13
        Expect-Screen 'needle-*' 'History'
        Send-Key Escape 27; Send-Key Escape 27
        Assert-Unchanged
    }
    $manifest = 'caf' + [char]0xe9 + '.hxe'
    [IO.File]::WriteAllLines((Join-Path $root $manifest),
        [string[]]@('hiewbie-extension 1','id=prompt-test','name=Local complement','operation=invert-block'))
    Exercise 'manifest.bin' ([byte[]](16,32,48,64)) {
        Send-Key F11; Send-Key F2 # F11, F2
        Expect-Screen 'Path:'
        [PromptConsole]::Clipboard($manifest)
        Send-Key V 22 $control
        Expect-Screen $manifest 'Local complement'
        Reject-ControlPaste
        Check-FieldHelp '[StringEdit]' $manifest
        Send-Key Enter 13
        Expect-Screen 'Local complement'
        Send-Key F2; Send-Key PageDown
        Expect-Screen 'History'
        Send-Key Enter 13
        Expect-Screen $manifest 'History'
        Send-Key Escape 27; Send-Key Escape 27
        Assert-Unchanged
    }
    $savedInteger = [byte[]](26,0,0,0,5,6,7,8)
    Exercise 'integer.bin' ([byte[]](165,2,3,4,5,6,7,8)) {
        Send-Key F3; Send-Key F 70 # F3, pending Hex nibble F
        Send-Key F3 0 $alt # Alt+F3
        Expect-Screen '32 bits LE'
        [PromptConsole]::Clipboard('1A')
        Send-Key Insert 0 $shift # Shift+Insert
        Expect-Screen '1A'
        Reject-ControlPaste
        Check-FieldHelp '[IntegerEdit]' '1A'
        Assert-Unchanged
        Send-Key Enter 13
        Expect-Screen '1A 00 00 00-05 06 07 08' '32 bits LE'
        Send-Key F3 0 $alt; Send-Key PageDown
        Expect-Screen 'History'
        Send-Key Enter 13
        Expect-Screen '32 bits LE' 'History'
        Expect-Screen '1A'
        Send-Key Escape 27
        Assert-Unchanged
        Send-Key F9
        $deadline = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 40
            $saved = [IO.File]::ReadAllBytes($file)[0] -eq 26
        } until ($saved -or $deadline.Elapsed.TotalSeconds -ge 5)
        Assert-Bytes $savedInteger
    } $savedInteger
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
Write-Output 'WINDOWS PROMPT SMOKE PASSED'
