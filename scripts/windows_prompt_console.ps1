# Shared Win32 console access for local Windows replay scripts.
if ('PromptConsole' -as [type]) { return }

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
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
    [StructLayout(LayoutKind.Sequential)]
    struct CursorInfo { public uint size; public int visible; }
    [StructLayout(LayoutKind.Explicit, Size = 20)]
    struct KeyRecord {
        [FieldOffset(0)] public ushort type;
        [FieldOffset(4)] public int down;
        [FieldOffset(4)] public short mouseX;
        [FieldOffset(6)] public short mouseY;
        [FieldOffset(8)] public ushort repeat;
        [FieldOffset(8)] public uint buttons;
        [FieldOffset(10)] public ushort key;
        [FieldOffset(12)] public ushort scan;
        [FieldOffset(12)] public uint mouseState;
        [FieldOffset(14)] public ushort text;
        [FieldOffset(16)] public uint state;
        [FieldOffset(16)] public uint mouseFlags;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct KeyboardInput {
        public ushort virtualKey;
        public ushort scanCode;
        public uint flags;
        public uint time;
        public IntPtr extraInfo;
    }
    // The largest member. SendInput refuses a record of any other size.
    [StructLayout(LayoutKind.Sequential)]
    struct MouseInput {
        public int x;
        public int y;
        public uint data;
        public uint flags;
        public uint time;
        public IntPtr extraInfo;
    }
    [StructLayout(LayoutKind.Explicit)]
    struct InputUnion {
        [FieldOffset(0)] public KeyboardInput keyboard;
        [FieldOffset(0)] public MouseInput mouse;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct NativeInput {
        public uint type;
        public InputUnion data;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern SafeFileHandle CreateFile(string name, uint access, uint share,
        IntPtr security, uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetConsoleMode(SafeFileHandle handle, out uint mode);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetConsoleMode(SafeFileHandle handle, uint mode);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetConsoleCursorInfo(SafeFileHandle output, out CursorInfo info);
    [DllImport("kernel32.dll")] public static extern uint GetConsoleCP();
    [DllImport("kernel32.dll")] public static extern uint GetConsoleOutputCP();
    [DllImport("kernel32.dll")] public static extern uint GetOEMCP();
    [DllImport("kernel32.dll")] public static extern bool SetConsoleCP(uint codePage);
    [DllImport("kernel32.dll")] public static extern bool SetConsoleOutputCP(uint codePage);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetConsoleScreenBufferInfo(SafeFileHandle output, out BufferInfo info);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool IsWow64Process2(IntPtr process, out ushort processMachine, out ushort nativeMachine);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool ReadConsoleOutputAttribute(SafeFileHandle output, [Out] ushort[] attributes,
        uint length, Point start, out uint read);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool ReadConsoleOutputCharacter(SafeFileHandle output, [Out] ushort[] text,
        uint length, Point start, out uint read);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool WriteConsoleOutputCharacter(SafeFileHandle output, string text,
        uint length, Point start, out uint written);
    [DllImport("kernel32.dll", EntryPoint = "WriteConsoleInputW", SetLastError = true)]
    static extern bool WriteConsoleInput(SafeFileHandle input, KeyRecord[] records,
        uint length, out uint written);
    [DllImport("kernel32.dll", EntryPoint = "PeekConsoleInputW", SetLastError = true)]
    static extern bool PeekConsoleInput(SafeFileHandle input, [Out] KeyRecord[] records,
        uint length, out uint read);

    [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint key, uint kind);
    [DllImport("user32.dll", SetLastError = true)]
    static extern uint SendInput(uint count, NativeInput[] inputs, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string type, string name);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateWindowEx(int ex, string type, string name, int style, int x, int y,
        int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr parameters);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32.dll", SetLastError = true)] static extern bool OpenClipboard(IntPtr owner);
    [DllImport("user32.dll", SetLastError = true)] static extern bool EmptyClipboard();
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("user32.dll")] static extern IntPtr GetClipboardOwner();
    [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll", SetLastError = true)] static extern uint EnumClipboardFormats(uint previous);
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr GetClipboardData(uint format);
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr SetClipboardData(uint format, IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr GlobalAlloc(uint flags, UIntPtr size);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalFree(IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)] static extern UIntPtr GlobalSize(IntPtr memory);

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

    // What a shell would read from the console input now: the characters of the
    // waiting key presses, and the virtual key and character code of the others.
    public static string PendingInput() {
        using (var input = Open("CONIN$", 0x80000000)) {
            var records = new KeyRecord[256];
            uint read;
            if (!PeekConsoleInput(input, records, (uint)records.Length, out read)) throw LastError();
            var text = new StringBuilder();
            for (int i = 0; i < read; i++) {
                if (records[i].type != 1 || records[i].down == 0) continue;
                ushort unit = records[i].text;
                // A modifier press alone gives a shell nothing to read.
                if (unit == 0 && IsModifier(records[i].key)) continue;
                if (unit >= 0x20 && unit != 0x7f) text.Append((char)unit);
                else text.AppendFormat("<{0:X2}:{1:X2}>", records[i].key, unit);
            }
            return text.ToString();
        }
    }

    static bool IsModifier(ushort key) {
        return key == 0x10 || key == 0x11 || key == 0x12 || key == 0x14 || key == 0x5B ||
            key == 0x5C || key == 0x90 || key == 0x91 || (key >= 0xA0 && key <= 0xA5);
    }

    public static uint InputMode() {
        using (var input = Open("CONIN$", 0x80000000)) {
            uint mode;
            if (!GetConsoleMode(input, out mode)) throw LastError();
            return mode;
        }
    }

    public static void SetInputMode(uint mode) {
        using (var input = Open("CONIN$", 0xC0000000)) {
            if (!SetConsoleMode(input, mode)) throw LastError();
        }
    }

    public static uint OutputMode() {
        using (var output = Open("CONOUT$", 0x80000000)) {
            uint mode;
            if (!GetConsoleMode(output, out mode)) throw LastError();
            return mode;
        }
    }

    public static string Cursor() {
        using (var output = Open("CONOUT$", 0xC0000000)) {
            CursorInfo info;
            if (!GetConsoleCursorInfo(output, out info)) throw LastError();
            return Caret() + "," + info.size + "," + info.visible;
        }
    }

    public static ushort[] ProcessMachines(IntPtr process) {
        ushort processMachine, nativeMachine;
        if (!IsWow64Process2(process, out processMachine, out nativeMachine)) throw LastError();
        return new ushort[] { processMachine, nativeMachine };
    }

    public static int[] Dimensions() {
        using (var output = Open("CONOUT$", 0x80000000)) {
            BufferInfo info;
            if (!GetConsoleScreenBufferInfo(output, out info)) throw LastError();
            return new int[] { info.window.right - info.window.left + 1,
                info.window.bottom - info.window.top + 1 };
        }
    }

    public static string Caret() {
        using (var output = Open("CONOUT$", 0x80000000)) {
            BufferInfo info;
            if (!GetConsoleScreenBufferInfo(output, out info)) throw LastError();
            return (info.cursor.x - info.window.left) + "," + (info.cursor.y - info.window.top);
        }
    }

    public static ushort[] AttributeRow(int row) {
        using (var output = Open("CONOUT$", 0x80000000)) {
            BufferInfo info;
            if (!GetConsoleScreenBufferInfo(output, out info)) throw LastError();
            Rect box = info.window;
            if (row < 0 || row > box.bottom - box.top)
                throw new ArgumentOutOfRangeException("row");
            var attributes = new ushort[box.right - box.left + 1];
            uint read;
            if (!ReadConsoleOutputAttribute(output, attributes, (uint)attributes.Length,
                    new Point { x = box.left, y = (short)(box.top + row) }, out read))
                throw LastError();
            if (read != attributes.Length) throw new InvalidOperationException("Incomplete console row.");
            return attributes;
        }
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
        MarkPrimary(marker, 0);
    }

    public static void MarkPrimary(string marker, int row) {
        using (var output = Open("CONOUT$", 0xC0000000)) {
            BufferInfo info;
            if (!GetConsoleScreenBufferInfo(output, out info)) throw LastError();
            if (row < 0 || row > info.window.bottom - info.window.top)
                throw new ArgumentOutOfRangeException("row");
            var start = new Point { x = info.window.left, y = (short)(info.window.top + row) };
            uint written;
            if (!WriteConsoleOutputCharacter(output, marker, (uint)marker.Length, start, out written))
                throw LastError();
            if (written != marker.Length) throw new InvalidOperationException("Incomplete console marker.");
        }
    }

    public static void Key(ushort key, ushort text, uint state) {
        KeyBurst(key, text, state, 1);
    }

    public static void Modifier(ushort key, bool pressed, uint state) {
        var record = new KeyRecord { type = 1, down = pressed ? 1 : 0, repeat = 1,
            key = key, scan = (ushort)MapVirtualKeyW(key, 0), state = state };
        using (var input = Open("CONIN$", 0x40000000)) {
            uint written;
            if (!WriteConsoleInput(input, new KeyRecord[] { record }, 1, out written) || written != 1)
                throw LastError();
        }
    }

    public static void KeyBurst(ushort key, ushort text, uint state, int count) {
        if (count < 1 || count > 16) throw new ArgumentOutOfRangeException("count");
        var down = new KeyRecord { type = 1, down = 1, repeat = 1, key = key,
            scan = (ushort)MapVirtualKeyW(key, 0), text = text, state = state };
        var up = down;
        up.down = 0;
        var records = new KeyRecord[count * 2];
        for (int i = 0; i < records.Length; i += 2) {
            records[i] = down;
            records[i + 1] = up;
        }
        using (var input = Open("CONIN$", 0x40000000)) {
            uint written;
            if (!WriteConsoleInput(input, records, (uint)records.Length, out written))
                throw LastError();
            if (written != records.Length) throw new InvalidOperationException("Incomplete console input.");
        }
    }

    static NativeInput PhysicalKeyRecord(ushort key, bool keyUp) {
        return new NativeInput { type = 1, data = new InputUnion {
            keyboard = new KeyboardInput { virtualKey = key,
                scanCode = (ushort)MapVirtualKeyW(key, 0), flags = keyUp ? 2u : 0u }
        } };
    }

    // A physical key goes to the window in front, whatever that is. Windows lets
    // a process change it after a key press, so press Alt first.
    // Windows Terminal shows the title of the console for its window. Other
    // windows of it can be open, for example one that Windows opens itself.
    public const string TerminalTitle = "hiewbie replay";

    static IntPtr TerminalWindow() {
        for (int attempt = 0; attempt < 50; attempt++) {
            var window = IntPtr.Zero;
            while ((window = FindWindowEx(IntPtr.Zero, window, "CASCADIA_HOSTING_WINDOW_CLASS", null)) != IntPtr.Zero) {
                var title = new StringBuilder(256);
                GetWindowText(window, title, title.Capacity);
                if (title.ToString().Contains(TerminalTitle)) return window;
            }
            Thread.Sleep(100);
        }
        throw new InvalidOperationException("Windows Terminal has no window for this replay.");
    }

    static void BringTerminalToFront() {
        var terminal = TerminalWindow();
        for (int attempt = 0; GetForegroundWindow() != terminal; attempt++) {
            var front = GetForegroundWindow();
            if (attempt == 50) {
                var title = new StringBuilder(256);
                GetWindowText(front, title, title.Capacity);
                uint process;
                GetWindowThreadProcessId(front, out process);
                throw new InvalidOperationException("In front of Windows Terminal: " + title +
                    " of " + System.Diagnostics.Process.GetProcessById((int)process).ProcessName);
            }
            SendKeys(new NativeInput[] { PhysicalKeyRecord(0x12, false), PhysicalKeyRecord(0x12, true) });
            SetForegroundWindow(terminal);
            Thread.Sleep(100);
        }
    }

    static void SendKeys(NativeInput[] input) {
        uint sent = SendInput((uint)input.Length, input, Marshal.SizeOf(typeof(NativeInput)));
        if (sent != input.Length) throw LastError();
    }

    public static void PhysicalKey(ushort key, uint state) {
        BringTerminalToFront();
        var records = new List<NativeInput>();
        bool shift = (state & 0x10) != 0;
        bool control = (state & 0x0C) != 0;
        bool alt = (state & 0x03) != 0;
        if (shift) records.Add(PhysicalKeyRecord(0x10, false));
        if (control) records.Add(PhysicalKeyRecord(0x11, false));
        if (alt) records.Add(PhysicalKeyRecord(0x12, false));
        records.Add(PhysicalKeyRecord(key, false));
        records.Add(PhysicalKeyRecord(key, true));
        if (alt) records.Add(PhysicalKeyRecord(0x12, true));
        if (control) records.Add(PhysicalKeyRecord(0x11, true));
        if (shift) records.Add(PhysicalKeyRecord(0x10, true));
        SendKeys(records.ToArray());
    }

    public static void PressAlt() {
        BringTerminalToFront();
        SendKeys(new NativeInput[] { PhysicalKeyRecord(0x12, false) });
    }

    // Alt+Tab gives the release of Alt to the other window. A window of this
    // process stands for it, because the task switcher takes no test keys.
    public static void ReleaseAltInAnotherWindow() {
        const int visibleWindow = 0x10CF0000;
        var other = CreateWindowEx(0, "STATIC", "Another window", visibleWindow, 40, 40, 320, 120,
            IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        if (other == IntPtr.Zero) throw LastError();
        try {
            for (int attempt = 0; GetForegroundWindow() != other; attempt++) {
                if (attempt == 50) throw new InvalidOperationException("The other window is not in front.");
                SetForegroundWindow(other);
                Thread.Sleep(100);
            }
        } finally {
            SendKeys(new NativeInput[] { PhysicalKeyRecord(0x12, true) });
            Thread.Sleep(100);
            DestroyWindow(other);
        }
        BringTerminalToFront();
    }

    // Presses and releases each key in turn with one call, as SendKeys does.
    public static void PhysicalKeys(ushort[] keys) {
        BringTerminalToFront();
        var records = new List<NativeInput>();
        foreach (ushort key in keys) {
            records.Add(PhysicalKeyRecord(key, false));
            records.Add(PhysicalKeyRecord(key, true));
        }
        SendKeys(records.ToArray());
    }

    public static void Mouse(short x, short y, uint buttons, uint state, uint flags) {
        var records = new KeyRecord[] { new KeyRecord { type = 2, mouseX = x, mouseY = y,
            buttons = buttons, mouseState = state, mouseFlags = flags } };
        using (var input = Open("CONIN$", 0x40000000)) {
            uint written;
            if (!WriteConsoleInput(input, records, 1, out written)) throw LastError();
            if (written != 1) throw new InvalidOperationException("Incomplete console mouse input.");
        }
    }

    public static void MouseWheel(short x, short y, short delta) {
        Mouse(x, y, (uint)(ushort)delta << 16, 0, 4);
    }

    // Another process, such as the clipboard service, can hold the clipboard
    // for a moment. Opening it then fails with ERROR_ACCESS_DENIED.
    static void WaitForClipboard(IntPtr owner) {
        for (int attempt = 0; !OpenClipboard(owner); attempt++) {
            var error = new Win32Exception(Marshal.GetLastWin32Error());
            if (error.NativeErrorCode != 5 || attempt == 200) throw error;
            Thread.Sleep(10);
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
            WaitForClipboard(owner);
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
    public static uint FirstClipboardFormat() {
        WaitForClipboard(IntPtr.Zero);
        try { return EnumClipboardFormats(0); }
        finally { CloseClipboard(); }
    }

    // The clipboard can look empty for a moment, because other programs of the
    // desktop read it too. Returns the last format seen.
    public static uint WaitForClipboardFormat(uint expected) {
        var waited = System.Diagnostics.Stopwatch.StartNew();
        while (true) {
            var format = FirstClipboardFormat();
            if (format == expected || waited.ElapsedMilliseconds >= 5000) return format;
            System.Threading.Thread.Sleep(50);
        }
    }

    // For a failure: who changed the clipboard, and what is in it now.
    public static string ClipboardState() {
        uint process;
        GetWindowThreadProcessId(GetClipboardOwner(), out process);
        return String.Format("format {0} now, change {1}, owner {2}", FirstClipboardFormat(),
            GetClipboardSequenceNumber(),
            process == 0 ? "none" : System.Diagnostics.Process.GetProcessById((int)process).ProcessName);
    }

    public static byte[] ClipboardBytes(uint format) {
        WaitForClipboard(IntPtr.Zero);
        try {
            var memory = GetClipboardData(format);
            if (memory == IntPtr.Zero) throw LastError();
            ulong size = GlobalSize(memory).ToUInt64();
            if (size < 1 || size > 65536)
                throw new InvalidOperationException("Unexpected clipboard size.");
            var data = GlobalLock(memory);
            if (data == IntPtr.Zero) throw LastError();
            try {
                var bytes = new byte[(int)size];
                Marshal.Copy(data, bytes, 0, bytes.Length);
                return bytes;
            } finally { GlobalUnlock(memory); }
        } finally { CloseClipboard(); }
    }

}
'@
