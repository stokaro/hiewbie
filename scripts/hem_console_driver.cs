// Drives a console editor for the HEM desktop runs of
// hem_desktop_qualification.py.
//
// It attaches to the console of a running editor, sends keys to it as console
// input records, reads its screen, and acts on the windows that the modules
// open: it waits for them, photographs them, presses dialog buttons, posts
// mouse and key messages and reads the text of controls and of a web view. It
// records frames of the console window and of the module windows for a short
// screencast. It never moves the mouse or takes the focus, so it works on a
// desktop that someone uses.
//
// The run compiles it on the Windows machine with the C# compiler of .NET
// Framework 4, so the code stays within C# 5.
//
//     drive.exe <editor process id or name> <script> <output folder>
//
// Each script line is a command; `#` starts a comment. A failed command ends
// the steps, unless `?` precedes it, and the lines after `finally` run in any
// case. The log goes to
// <output folder>\<script name>.log, screens to <name>.screen.txt.
//
// SPDX-License-Identifier: MIT

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

static class Native
{
    public delegate bool WindowCallback(IntPtr window, IntPtr data);

    [StructLayout(LayoutKind.Sequential)]
    public struct BufferInfo
    {
        public short SizeX, SizeY, CursorX, CursorY;
        public ushort Attributes;
        public short Left, Top, Right, Bottom;
        public short MaxX, MaxY;
    }

    [StructLayout(LayoutKind.Explicit, Size = 20, CharSet = CharSet.Unicode)]
    public struct InputRecord
    {
        [FieldOffset(0)] public ushort EventType;
        [FieldOffset(4)] public int KeyDown;
        [FieldOffset(8)] public ushort RepeatCount;
        [FieldOffset(10)] public ushort VirtualKey;
        [FieldOffset(12)] public ushort ScanCode;
        [FieldOffset(14)] public char Character;
        [FieldOffset(16)] public uint ControlKeys;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }

    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool FreeConsole();
    [DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y,
        int width, int height, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr w, StringBuilder l,
        uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool AttachConsole(uint process);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr CreateFileW(string name, uint access, uint share, IntPtr security, uint disposition,
        uint flags, IntPtr template);
    [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool GetConsoleScreenBufferInfo(IntPtr output, out BufferInfo info);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern bool ReadConsoleOutputCharacterW(IntPtr output, StringBuilder text, uint length, uint at,
        out uint read);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool WriteConsoleInputW(IntPtr input, InputRecord[] records, uint count, out uint written);
    [DllImport("kernel32.dll")] public static extern bool GetConsoleMode(IntPtr handle, out uint mode);

    [DllImport("user32.dll")] public static extern bool EnumWindows(WindowCallback callback, IntPtr data);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, WindowCallback callback, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr w,
        IntPtr l, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern uint RegisterWindowMessageW(string name);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern short VkKeyScanW(char character);
    [DllImport("user32.dll")] public static extern uint MapVirtualKeyW(uint code, uint type);

    [DllImport("oleacc.dll", PreserveSig = false)]
    [return: MarshalAs(UnmanagedType.Interface)]
    public static extern object ObjectFromLresult(UIntPtr result, [MarshalAs(UnmanagedType.LPStruct)] Guid iid,
        IntPtr w);
}

class StepFailed : Exception
{
    public StepFailed(string message) : base(message) { }
}

static class Driver
{
    const uint GenericRead = 0x80000000, GenericWrite = 0x40000000, ShareBoth = 3, OpenExisting = 3;
    const uint Shift = 0x10, Control = 0x08, Alt = 0x02, Enhanced = 0x100;

    static string processName;
    static Process editor;
    static string output;
    static StreamWriter log;
    static readonly Stopwatch clock = Stopwatch.StartNew();
    static readonly Dictionary<string, IntPtr> windows = new Dictionary<string, IntPtr>();
    static readonly object drawing = new object();
    static Thread recorder;
    static volatile bool recording;
    static int frames;

    static void Log(string text)
    {
        log.WriteLine(String.Format("[{0,7:F1}s] {1}", clock.Elapsed.TotalSeconds, text));
        log.Flush();
    }

    [STAThread]
    static int Main(string[] args)
    {
        if (args.Length != 3) return 64;
        processName = args[0];
        string script = args[1];
        output = args[2];
        Directory.CreateDirectory(output);
        log = new StreamWriter(Path.Combine(output, Path.GetFileNameWithoutExtension(script) + ".log"), false,
            new UTF8Encoding(false));
        int status = 0;
        // A run that hangs ends after ten minutes.
        var watchdog = new Timer(unused => { Log("FAILED: the run took ten minutes"); log.Close(); Environment.Exit(5); },
            null, 600000, Timeout.Infinite);
        try
        {
            Attach(30);
            var lines = File.ReadAllLines(script);
            int finallyAt = Array.FindIndex(lines, line => line.Trim() == "finally");
            int end = finallyAt < 0 ? lines.Length : finallyAt;
            try
            {
                for (int i = 0; i < end; i++) Run(lines[i]);
            }
            catch (StepFailed failure)
            {
                status = 2;
                Log("FAILED: " + failure.Message);
                Snap("failed");
            }
            if (finallyAt >= 0)
            {
                for (int i = finallyAt + 1; i < lines.Length; i++)
                {
                    try { Run(lines[i]); }
                    catch (StepFailed failure) { status = 2; Log("FAILED: " + failure.Message); }
                }
            }
        }
        catch (StepFailed failure)
        {
            status = 3;
            Log("FAILED: " + failure.Message);
        }
        catch (Exception error)
        {
            status = 4;
            Log("ERROR: " + error);
        }
        StopRecording();
        Log("status " + status);
        watchdog.Dispose();
        log.Close();
        return status;
    }

    static void Attach(int seconds)
    {
        var deadline = clock.Elapsed.TotalSeconds + seconds;
        while (clock.Elapsed.TotalSeconds < deadline)
        {
            int id;
            Process[] found;
            if (Int32.TryParse(processName, out id))
            {
                try { found = new[] { Process.GetProcessById(id) }; }
                catch (ArgumentException) { found = new Process[0]; }
            }
            else found = Process.GetProcessesByName(processName);
            if (found.Length > 0)
            {
                editor = found[0];
                // A handle kept open lets the exit code be read after the end.
                var unused = editor.Handle;
                Native.FreeConsole();
                if (Native.AttachConsole((uint)editor.Id))
                {
                    windows["console"] = Native.GetConsoleWindow();
                    Log(String.Format("attached to the console of {0} ({1})", editor.ProcessName, editor.Id));
                    return;
                }
            }
            Thread.Sleep(200);
        }
        throw new StepFailed("no console of " + processName + " to attach to");
    }

    static void Run(string line)
    {
        var text = line.Trim();
        if (text.Length == 0 || text.StartsWith("#")) return;
        // A command after `?` may fail without ending the steps.
        if (text.StartsWith("?"))
        {
            try { Run(text.Substring(1)); }
            catch (StepFailed failure) { Log("optional step failed: " + failure.Message); }
            return;
        }
        var parts = text.Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
        var rest = parts.Length > 1 ? text.Substring(text.IndexOf(' ') + 1).Trim() : "";
        switch (parts[0])
        {
            case "sleep": Thread.Sleep(Int32.Parse(parts[1])); break;
            case "wait": Wait(Double.Parse(parts[1]), After(rest, 1), true); break;
            case "gone": Wait(Double.Parse(parts[1]), After(rest, 1), false); break;
            case "keys": Keys(parts, 1); break;
            case "ifsee":
                if (String.Join("\n", Screen().ToArray()).Contains(parts[1])) Keys(parts, 2);
                else Log("did not see " + parts[1]);
                break;
            case "snap": Snap(parts[1]); break;
            case "modes": Modes(rest); break;
            case "focus": Focus(rest); break;
            case "helpers": Log(String.Format("helpers {0}: {1}", rest, Process.GetProcessesByName("hiewbie-hem-host").Length)); break;
            case "window": FindWindow(Double.Parse(parts[1]), parts[2], After(rest, 2)); break;
            case "photo": Photo(Named(parts[1]), parts[2]); break;
            case "press": Press(Named(parts[1]), Int32.Parse(parts[2])); break;
            case "dblclick": DoubleClick(Named(parts[1]), parts[2], Double.Parse(parts[3]), Double.Parse(parts[4])); break;
            case "key": PostKey(Named(parts[1]), Convert.ToUInt32(parts[2], 16)); break;
            case "close": Native.PostMessageW(Named(parts[1]), 0x0010, IntPtr.Zero, IntPtr.Zero); Log("closed " + parts[1]); break;
            case "closed": Closed(Double.Parse(parts[1]), parts[2]); break;
            case "text": WebText(Named(parts[1]), parts[2]); break;
            case "answer": Answer(Double.Parse(parts[1])); break;
            case "exit": Exit(Double.Parse(parts[1])); break;
            case "type": Type(rest); break;
            case "place": Place(Int32.Parse(parts[1]), Int32.Parse(parts[2])); break;
            case "shot": Shot(parts[1]); break;
            case "record": StartRecording(Int32.Parse(parts[1])); break;
            case "stop": StopRecording(); break;
            case "controls": Controls(Named(parts[1]), parts[2]); break;
            case "click": Click(Named(parts[1]), parts[2], Double.Parse(parts[3]), Double.Parse(parts[4])); break;
            case "chars": Chars(Named(parts[1]), parts[2], After(rest, 2)); break;
            case "pressname": PressName(Named(parts[1]), After(rest, 1)); break;
            case "mark": Log("mark " + rest); break;
            // How many processes of a name run, such as consent for a UAC prompt.
            case "count": Log(String.Format("count {0}: {1}", rest, Process.GetProcessesByName(rest).Length)); break;
            case "list": List(parts[1]); break;
            case "tree": Tree(Named(parts[1]), Int32.Parse(parts[2]), Int32.Parse(parts[3])); break;
            case "keyid": KeysTo(DialogItem(Named(parts[1]), Int32.Parse(parts[2])), parts[3]); break;
            case "keyto": KeysTo(Child(Named(parts[1]), parts[2]), parts[3]); break;
            default: throw new StepFailed("unknown command " + parts[0]);
        }
    }

    // The text after the first `count` words of `rest`.
    static string After(string rest, int count)
    {
        var text = rest;
        for (int i = 0; i < count; i++)
        {
            int space = text.IndexOf(' ');
            text = space < 0 ? "" : text.Substring(space + 1).TrimStart();
        }
        return text;
    }

    static IntPtr Named(string name)
    {
        IntPtr window;
        if (!windows.TryGetValue(name, out window)) throw new StepFailed("no window named " + name);
        return window;
    }

    static IntPtr Open(string name)
    {
        var handle = Native.CreateFileW(name, GenericRead | GenericWrite, ShareBoth, IntPtr.Zero, OpenExisting, 0,
            IntPtr.Zero);
        if (handle == new IntPtr(-1)) throw new StepFailed("cannot open " + name + ": " + Marshal.GetLastWin32Error());
        return handle;
    }

    // The visible rows of the active screen buffer.
    static List<string> Screen()
    {
        var output = Open("CONOUT$");
        try
        {
            Native.BufferInfo info;
            if (!Native.GetConsoleScreenBufferInfo(output, out info))
                throw new StepFailed("cannot read the screen: " + Marshal.GetLastWin32Error());
            var rows = new List<string>();
            int width = info.Right - info.Left + 1;
            for (int row = info.Top; row <= info.Bottom; row++)
            {
                var text = new StringBuilder(width + 1);
                uint read;
                Native.ReadConsoleOutputCharacterW(output, text, (uint)width, (uint)(info.Left & 0xFFFF) | ((uint)row << 16),
                    out read);
                rows.Add(text.ToString(0, Math.Min((int)read, text.Length)).TrimEnd());
            }
            return rows;
        }
        finally { Native.CloseHandle(output); }
    }

    static void Snap(string name)
    {
        try
        {
            var rows = Screen();
            File.WriteAllLines(Path.Combine(output, name + ".screen.txt"), rows.ToArray(), new UTF8Encoding(false));
            Log("snap " + name);
        }
        catch (StepFailed failure) { Log("snap " + name + " failed: " + failure.Message); }
    }

    static void Wait(double seconds, string text, bool present)
    {
        var deadline = clock.Elapsed.TotalSeconds + seconds;
        var started = clock.Elapsed.TotalSeconds;
        while (true)
        {
            bool found = String.Join("\n", Screen().ToArray()).Contains(text);
            if (found == present)
            {
                Log(String.Format("{0} \"{1}\" after {2:F1}s", present ? "saw" : "no longer saw", text,
                    clock.Elapsed.TotalSeconds - started));
                return;
            }
            if (editor.HasExited) throw new StepFailed("the editor ended while waiting for \"" + text + "\"");
            if (clock.Elapsed.TotalSeconds > deadline)
                throw new StepFailed(String.Format("{0} \"{1}\" within {2}s", present ? "did not see" : "still saw",
                    text, seconds));
            Thread.Sleep(100);
        }
    }

    static readonly Dictionary<string, ushort> keyNames = new Dictionary<string, ushort>
    {
        { "Enter", 0x0D }, { "Esc", 0x1B }, { "Tab", 0x09 }, { "Space", 0x20 }, { "Backspace", 0x08 },
        { "PgUp", 0x21 }, { "PgDn", 0x22 }, { "End", 0x23 }, { "Home", 0x24 },
        { "Left", 0x25 }, { "Up", 0x26 }, { "Right", 0x27 }, { "Down", 0x28 }, { "Insert", 0x2D }, { "Delete", 0x2E },
    };

    static void Keys(string[] parts, int from)
    {
        var input = Open("CONIN$");
        try
        {
            for (int i = from; i < parts.Length; i++)
            {
                var token = parts[i];
                int times = 1;
                int star = token.LastIndexOf('*');
                if (star > 0) { times = Int32.Parse(token.Substring(star + 1)); token = token.Substring(0, star); }
                for (int n = 0; n < times; n++) SendKey(input, token);
            }
            Log("keys " + String.Join(" ", parts, from, parts.Length - from));
        }
        finally { Native.CloseHandle(input); }
    }

    static void SendKey(IntPtr input, string token)
    {
        uint state = 0;
        while (true)
        {
            if (token.StartsWith("Shift+")) { state |= Shift; token = token.Substring(6); }
            else if (token.StartsWith("Ctrl+")) { state |= Control; token = token.Substring(5); }
            else if (token.StartsWith("Alt+")) { state |= Alt; token = token.Substring(4); }
            else break;
        }
        ushort key;
        char character = '\0';
        if (keyNames.TryGetValue(token, out key))
        {
            if (key == 0x0D) character = '\r';
            else if (key == 0x1B) character = '\x1b';
            else if (key == 0x09) character = '\t';
            else if (key == 0x20) character = ' ';
            else if (key == 0x08) character = '\b';
            else if (key >= 0x21 && key <= 0x2E) state |= Enhanced;
        }
        else if (token.Length > 1 && token[0] == 'F')
        {
            key = (ushort)(0x6F + Int32.Parse(token.Substring(1)));
        }
        else if (token.Length == 1)
        {
            character = token[0];
            short scan = Native.VkKeyScanW(character);
            key = (ushort)(scan & 0xFF);
            if ((scan & 0x100) != 0) state |= Shift;
        }
        else throw new StepFailed("unknown key " + token);
        var record = new Native.InputRecord
        {
            EventType = 1,
            KeyDown = 1,
            RepeatCount = 1,
            VirtualKey = key,
            ScanCode = (ushort)Native.MapVirtualKeyW(key, 0),
            Character = character,
            ControlKeys = state,
        };
        var release = record;
        release.KeyDown = 0;
        uint written;
        if (!Native.WriteConsoleInputW(input, new[] { record, release }, 2, out written) || written != 2)
            throw new StepFailed("cannot write key " + token + ": " + Marshal.GetLastWin32Error());
        Thread.Sleep(40);
    }

    static void Modes(string label)
    {
        uint input = 0, screen = 0;
        var inputHandle = Open("CONIN$");
        var outputHandle = Open("CONOUT$");
        Native.GetConsoleMode(inputHandle, out input);
        Native.GetConsoleMode(outputHandle, out screen);
        Native.CloseHandle(inputHandle);
        Native.CloseHandle(outputHandle);
        Log(String.Format("modes {0}: input {1:X4} output {2:X4}", label, input, screen));
    }

    static string Text(IntPtr window, bool className)
    {
        var text = new StringBuilder(1024);
        if (className) Native.GetClassNameW(window, text, 1024); else Native.GetWindowTextW(window, text, 1024);
        // Sandboxie marks the titles of the windows it contains with [#].
        return text.ToString().Replace("[#]", "").Replace("\r", " ").Replace("\n", " ").Trim();
    }

    static uint OwnerOf(IntPtr window)
    {
        uint process;
        Native.GetWindowThreadProcessId(window, out process);
        return process;
    }

    static string ProcessOf(uint id)
    {
        try { return Process.GetProcessById((int)id).ProcessName; } catch (ArgumentException) { return "?"; }
    }

    static List<IntPtr> Children(IntPtr window)
    {
        var found = new List<IntPtr>();
        Native.EnumChildWindows(window, (child, data) => { found.Add(child); return true; }, IntPtr.Zero);
        return found;
    }

    static string Describe(IntPtr window)
    {
        var controls = new List<string>();
        foreach (var child in Children(window))
        {
            var text = Text(child, false);
            controls.Add(Text(child, true) + (text.Length > 0 ? "=" + text : ""));
        }
        Native.Rect rect;
        Native.GetWindowRect(window, out rect);
        var owner = Native.GetWindow(window, 4);
        return String.Format("{0}\t{1}\t{2}x{3}\towner {4}\t{5}", Text(window, true), Text(window, false),
            rect.Right - rect.Left, rect.Bottom - rect.Top,
            owner == IntPtr.Zero ? "none" : Text(owner, true) + " of " + ProcessOf(OwnerOf(owner)),
            String.Join(" | ", controls.ToArray()));
    }

    // The processes whose windows count: the editor and its helpers.
    static HashSet<uint> Watched()
    {
        var ids = new HashSet<uint> { (uint)editor.Id };
        foreach (var helper in Process.GetProcessesByName("hiewbie-hem-host")) ids.Add((uint)helper.Id);
        return ids;
    }

    static void FindWindow(double seconds, string name, string title)
    {
        var deadline = clock.Elapsed.TotalSeconds + seconds;
        var started = clock.Elapsed.TotalSeconds;
        while (true)
        {
            var ids = Watched();
            IntPtr match = IntPtr.Zero;
            Native.EnumWindows((window, data) =>
            {
                if (ids.Contains(OwnerOf(window)) && Text(window, false).StartsWith(title) &&
                    (Native.IsWindowVisible(window) || Text(window, true) == "#32770"))
                {
                    match = window;
                    return false;
                }
                return true;
            }, IntPtr.Zero);
            if (match != IntPtr.Zero)
            {
                windows[name] = match;
                Log(String.Format("window {0} after {1:F1}s: {2}", name, clock.Elapsed.TotalSeconds - started,
                    Describe(match)));
                return;
            }
            if (editor.HasExited) throw new StepFailed("the editor ended while waiting for the window " + title);
            if (clock.Elapsed.TotalSeconds > deadline)
                throw new StepFailed(String.Format("no window \"{0}\" within {1}s", title, seconds));
            Thread.Sleep(100);
        }
    }

    static void Closed(double seconds, string name)
    {
        var window = Named(name);
        var deadline = clock.Elapsed.TotalSeconds + seconds;
        var started = clock.Elapsed.TotalSeconds;
        while (Native.IsWindow(window))
        {
            if (clock.Elapsed.TotalSeconds > deadline)
                throw new StepFailed(String.Format("the window {0} stayed open for {1}s", name, seconds));
            Thread.Sleep(100);
        }
        Log(String.Format("window {0} closed after {1:F1}s", name, clock.Elapsed.TotalSeconds - started));
    }

    // Draws the window into a picture of its own, without what covers it.
    static void Photo(IntPtr window, string file)
    {
        Native.Rect rect;
        Native.GetWindowRect(window, out rect);
        int width = rect.Right - rect.Left, height = rect.Bottom - rect.Top;
        if (width <= 0 || height <= 0) { Log("photo " + file + ": the window has no size"); return; }
        using (var picture = new Bitmap(width, height, PixelFormat.Format32bppArgb))
        {
            using (var graphics = Graphics.FromImage(picture))
            {
                var dc = graphics.GetHdc();
                bool drawn = Native.PrintWindow(window, dc, 2);
                graphics.ReleaseHdc(dc);
                Log(String.Format("photo {0}: {1}x{2}, drawn {3}", file, width, height, drawn));
            }
            picture.Save(Path.Combine(output, file), ImageFormat.Png);
        }
    }

    // Presses a dialog button by its id, whatever the language of its caption.
    static void Press(IntPtr dialog, int id)
    {
        var button = Native.GetDlgItem(dialog, id);
        if (button == IntPtr.Zero) throw new StepFailed("the dialog has no button " + id);
        Log("press " + id + ": " + Text(button, false));
        Native.PostMessageW(dialog, 0x0111, new IntPtr(id), button);
    }

    static IntPtr Child(IntPtr window, string classPrefix)
    {
        if (classPrefix == "-") return window;
        IntPtr best = IntPtr.Zero;
        long area = -1;
        foreach (var child in Children(window))
        {
            if (!Text(child, true).StartsWith(classPrefix) || !Native.IsWindowVisible(child)) continue;
            Native.Rect rect;
            Native.GetClientRect(child, out rect);
            long size = (long)rect.Right * rect.Bottom;
            if (size > area) { area = size; best = child; }
        }
        if (best == IntPtr.Zero) throw new StepFailed("no child window of class " + classPrefix);
        return best;
    }

    // Posts a double click at a point given as a fraction of the client area.
    static void DoubleClick(IntPtr window, string classPrefix, double x, double y)
    {
        var target = Child(window, classPrefix);
        Native.Rect rect;
        Native.GetClientRect(target, out rect);
        int px = (int)(rect.Right * x), py = (int)(rect.Bottom * y);
        var point = new IntPtr((py << 16) | (px & 0xFFFF));
        Native.PostMessageW(target, 0x0200, IntPtr.Zero, point);
        Native.PostMessageW(target, 0x0201, new IntPtr(1), point);
        Native.PostMessageW(target, 0x0202, IntPtr.Zero, point);
        Native.PostMessageW(target, 0x0203, new IntPtr(1), point);
        Native.PostMessageW(target, 0x0202, IntPtr.Zero, point);
        Log(String.Format("double click at {0},{1} of {2}x{3} in {4}", px, py, rect.Right, rect.Bottom, Text(target, true)));
    }

    static void PostKey(IntPtr window, uint key)
    {
        uint scan = Native.MapVirtualKeyW(key, 0);
        Native.PostMessageW(window, 0x0100, new IntPtr(key), new IntPtr(1 | (int)(scan << 16)));
        Native.PostMessageW(window, 0x0101, new IntPtr(key), new IntPtr(unchecked((int)(1 | (scan << 16) | 0xC0000000))));
        Log(String.Format("key {0:X2} to {1}", key, Text(window, false)));
    }

    static void Focus(string label)
    {
        var window = Native.GetForegroundWindow();
        Log(String.Format("focus {0}: {1}", label, window == IntPtr.Zero ? "none" :
            Text(window, true) + " of " + ProcessOf(OwnerOf(window))));
    }

    // Reads the text of the web view in a window through its document.
    static void WebText(IntPtr window, string file)
    {
        var view = Child(window, "Internet Explorer_Server");
        uint message = Native.RegisterWindowMessageW("WM_HTML_GETOBJECT");
        UIntPtr result;
        Native.SendMessageTimeoutW(view, message, IntPtr.Zero, IntPtr.Zero, 2, 5000, out result);
        if (result == UIntPtr.Zero) throw new StepFailed("the web view gave no document");
        var document = Native.ObjectFromLresult(result, new Guid("332C4425-26CB-11D0-B483-00C04FD90119"), IntPtr.Zero);
        dynamic html = document;
        string text = html.body.innerText;
        File.WriteAllText(Path.Combine(output, file), text, new UTF8Encoding(false));
        Log(String.Format("text {0}: {1} characters", file, text.Length));
    }

    static readonly HashSet<IntPtr> answered = new HashSet<IntPtr>();

    // For a while, notes each new window of the editor and its helpers and
    // answers each dialog with OK, else No, else Cancel, else closes it.
    static void Answer(double seconds)
    {
        var deadline = clock.Elapsed.TotalSeconds + seconds;
        while (clock.Elapsed.TotalSeconds < deadline && !editor.HasExited)
        {
            var ids = Watched();
            var found = new List<IntPtr>();
            Native.EnumWindows((window, data) =>
            {
                if (ids.Contains(OwnerOf(window)) && !answered.Contains(window) &&
                    (Native.IsWindowVisible(window) || Text(window, true) == "#32770"))
                    found.Add(window);
                return true;
            }, IntPtr.Zero);
            foreach (var window in found)
            {
                answered.Add(window);
                Log("new window: " + Describe(window));
                if (Text(window, true) != "#32770") continue;
                bool pressed = false;
                foreach (var id in new[] { 1, 7, 2 })
                {
                    if (Native.GetDlgItem(window, id) == IntPtr.Zero) continue;
                    Press(window, id);
                    pressed = true;
                    break;
                }
                if (!pressed) Native.PostMessageW(window, 0x0010, IntPtr.Zero, IntPtr.Zero);
            }
            Thread.Sleep(100);
        }
        Log("answered for " + seconds + "s");
    }

    static void Exit(double seconds)
    {
        if (!editor.WaitForExit((int)(seconds * 1000)))
            throw new StepFailed(String.Format("the editor did not end within {0}s", seconds));
        Log("the editor ended with " + editor.ExitCode);
        Thread.Sleep(2000);
        Log("helpers after the end: " + Process.GetProcessesByName("hiewbie-hem-host").Length);
    }

    // Types text into the console as key records, one per character.
    static void Type(string text)
    {
        var input = Open("CONIN$");
        try
        {
            foreach (var character in text) SendKey(input, character.ToString());
            Log("type " + text);
        }
        finally { Native.CloseHandle(input); }
    }

    // Moves the console window so that it and the module windows stay on the screen.
    static void Place(int x, int y)
    {
        Native.SetWindowPos(Named("console"), IntPtr.Zero, x, y, 0, 0, 0x0001 | 0x0004 | 0x0010);
        Log(String.Format("placed the console window at {0},{1}", x, y));
    }

    // The visible top-level windows of the editor, its helpers and their
    // console, bottom first, so that later ones cover earlier ones.
    static List<IntPtr> Shown()
    {
        var ids = Watched();
        var found = new List<IntPtr>();
        var console = Named("console");
        Native.EnumWindows((window, data) =>
        {
            if (window != console && ids.Contains(OwnerOf(window)) && Native.IsWindowVisible(window))
            {
                Native.Rect rect;
                Native.GetWindowRect(window, out rect);
                if (rect.Right - rect.Left > 1 && rect.Bottom - rect.Top > 1) found.Add(window);
            }
            return true;
        }, IntPtr.Zero);
        found.Add(console);
        found.Reverse();
        return found;
    }

    // Draws the console window and the module windows at their places on the
    // screen, each by PrintWindow, so that other windows of the desktop do not
    // show. The area outside them is dark gray.
    static Bitmap Compose()
    {
        lock (drawing)
        {
            var shown = Shown();
            var rects = new List<Native.Rect>();
            int left = Int32.MaxValue, top = Int32.MaxValue, right = Int32.MinValue, bottom = Int32.MinValue;
            foreach (var window in shown)
            {
                Native.Rect rect;
                Native.GetWindowRect(window, out rect);
                rects.Add(rect);
                left = Math.Min(left, rect.Left); top = Math.Min(top, rect.Top);
                right = Math.Max(right, rect.Right); bottom = Math.Max(bottom, rect.Bottom);
            }
            int width = Math.Max(1, right - left), height = Math.Max(1, bottom - top);
            var canvas = new Bitmap(width, height, PixelFormat.Format24bppRgb);
            using (var graphics = Graphics.FromImage(canvas))
            {
                graphics.Clear(Color.FromArgb(32, 32, 32));
                for (int i = 0; i < shown.Count; i++)
                {
                    var rect = rects[i];
                    int w = rect.Right - rect.Left, h = rect.Bottom - rect.Top;
                    using (var picture = new Bitmap(w, h, PixelFormat.Format32bppArgb))
                    {
                        using (var inner = Graphics.FromImage(picture))
                        {
                            var dc = inner.GetHdc();
                            Native.PrintWindow(shown[i], dc, 2);
                            inner.ReleaseHdc(dc);
                        }
                        graphics.DrawImageUnscaled(picture, rect.Left - left, rect.Top - top);
                    }
                }
            }
            return canvas;
        }
    }

    static void Shot(string file)
    {
        using (var picture = Compose()) picture.Save(Path.Combine(output, file), ImageFormat.Png);
        Log("shot " + file);
    }

    // Saves a frame whenever the picture changes, with the time it appeared,
    // until `stop` or the end of the steps.
    static void StartRecording(int interval)
    {
        StopRecording();
        var folder = Path.Combine(output, "frames");
        Directory.CreateDirectory(folder);
        var index = new StreamWriter(Path.Combine(folder, "frames.txt"), true, new UTF8Encoding(false));
        recording = true;
        recorder = new Thread(() =>
        {
            byte[] last = null;
            while (recording)
            {
                try
                {
                    using (var picture = Compose())
                    using (var buffer = new MemoryStream())
                    {
                        picture.Save(buffer, ImageFormat.Png);
                        var bytes = buffer.ToArray();
                        if (last == null || !Same(last, bytes))
                        {
                            var name = String.Format("{0:D5}.png", frames++);
                            File.WriteAllBytes(Path.Combine(folder, name), bytes);
                            index.WriteLine(String.Format("{0} {1}", (long)clock.Elapsed.TotalMilliseconds, name));
                            index.Flush();
                            last = bytes;
                        }
                    }
                }
                catch (Exception error) { Log("frame failed: " + error.Message); }
                Thread.Sleep(interval);
            }
            index.WriteLine(String.Format("{0} end", (long)clock.Elapsed.TotalMilliseconds));
            index.Close();
        });
        recorder.IsBackground = true;
        recorder.Start();
        Log("recording every " + interval + " ms");
    }

    static bool Same(byte[] a, byte[] b)
    {
        if (a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++) if (a[i] != b[i]) return false;
        return true;
    }

    static void StopRecording()
    {
        if (recorder == null) return;
        recording = false;
        recorder.Join(10000);
        recorder = null;
        Log("recorded " + frames + " frames");
    }

    // WM_GETTEXT reaches controls of other processes, which GetWindowText does not.
    static string ControlText(IntPtr window)
    {
        var text = new StringBuilder(65536);
        UIntPtr result;
        Native.SendMessageTimeoutW(window, 0x000D, new IntPtr(text.Capacity), text, 2, 5000, out result);
        return text.ToString();
    }

    // Writes the class, id and text of a window and of each of its controls.
    static void Controls(IntPtr window, string file)
    {
        var lines = new List<string> { String.Format("window\t{0}\t{1}", Text(window, true), ControlText(window)) };
        foreach (var child in Children(window))
        {
            lines.Add(String.Format("{0}\t{1}\t{2}\t{3}", Text(child, true), Native.GetDlgCtrlID(child),
                Native.IsWindowVisible(child) ? "shown" : "hidden", ControlText(child).Replace("\r\n", "\\n")));
        }
        File.WriteAllLines(Path.Combine(output, file), lines.ToArray(), new UTF8Encoding(false));
        Log(String.Format("controls {0}: {1} lines", file, lines.Count));
    }

    // Posts a click at a point given as a fraction of the client area.
    static void Click(IntPtr window, string classPrefix, double x, double y)
    {
        var target = Child(window, classPrefix);
        Native.Rect rect;
        Native.GetClientRect(target, out rect);
        int px = (int)(rect.Right * x), py = (int)(rect.Bottom * y);
        var point = new IntPtr((py << 16) | (px & 0xFFFF));
        Native.PostMessageW(target, 0x0200, IntPtr.Zero, point);
        Native.PostMessageW(target, 0x0201, new IntPtr(1), point);
        Native.PostMessageW(target, 0x0202, IntPtr.Zero, point);
        Log(String.Format("click at {0},{1} of {2}x{3} in {4}", px, py, rect.Right, rect.Bottom, Text(target, true)));
    }

    // Posts characters to a control, as typing into it.
    static void Chars(IntPtr window, string classPrefix, string text)
    {
        var target = Child(window, classPrefix);
        foreach (var character in text)
        {
            Native.PostMessageW(target, 0x0102, new IntPtr(character), new IntPtr(1));
            Thread.Sleep(15);
        }
        Log(String.Format("chars to {0}: {1}", Text(target, true), text));
    }

    static IntPtr DialogItem(IntPtr dialog, int id)
    {
        var item = Native.GetDlgItem(dialog, id);
        if (item == IntPtr.Zero) throw new StepFailed("the dialog has no control " + id);
        return item;
    }

    // Selects the n-th top item of a tree view, as a click on it would.
    static void Tree(IntPtr dialog, int id, int index)
    {
        var tree = DialogItem(dialog, id);
        var item = Native.SendMessageW(tree, 0x110A, IntPtr.Zero, IntPtr.Zero);
        for (int n = 0; n < index; n++) item = Native.SendMessageW(tree, 0x110A, new IntPtr(1), item);
        if (item == IntPtr.Zero) throw new StepFailed("the tree has no item " + index);
        Native.SendMessageW(tree, 0x110B, new IntPtr(9), item);
        Log(String.Format("tree {0}: selected item {1}", id, index));
    }

    // Posts keys, given as hexadecimal virtual-key codes separated by commas,
    // to a control.
    static void KeysTo(IntPtr target, string keys)
    {
        foreach (var key in keys.Split(','))
        {
            PostKey(target, Convert.ToUInt32(key, 16));
            Thread.Sleep(300);
        }
    }

    // Writes each window of the editor and its helpers with its controls.
    static void List(string file)
    {
        var ids = Watched();
        var lines = new List<string>();
        Native.EnumWindows((window, data) =>
        {
            if (ids.Contains(OwnerOf(window)) && (Native.IsWindowVisible(window) || Text(window, true) == "#32770"))
            {
                lines.Add("window\t" + Describe(window) + "\t" + ControlText(window));
                foreach (var child in Children(window))
                    lines.Add(String.Format("  {0}\t{1}\t{2}\t{3}", Text(child, true), Native.GetDlgCtrlID(child),
                        Native.IsWindowVisible(child) ? "shown" : "hidden", ControlText(child).Replace("\r\n", "\\n")));
            }
            return true;
        }, IntPtr.Zero);
        File.WriteAllLines(Path.Combine(output, file), lines.ToArray(), new UTF8Encoding(false));
        Log(String.Format("list {0}: {1} lines", file, lines.Count));
    }

    // Presses the button whose caption starts with the text.
    static void PressName(IntPtr dialog, string caption)
    {
        foreach (var child in Children(dialog))
        {
            if (Text(child, true) != "Button" || !Text(child, false).Replace("&", "").StartsWith(caption)) continue;
            int id = Native.GetDlgCtrlID(child);
            Log("press " + id + ": " + Text(child, false));
            Native.PostMessageW(dialog, 0x0111, new IntPtr(id), child);
            return;
        }
        throw new StepFailed("no button " + caption);
    }
}
