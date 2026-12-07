param(
    [Parameter(Mandatory)] [string] $ApplicationRoot,
    [Parameter(Mandatory)] [string] $Fixture,
    [Parameter(Mandatory)] [string] $Report,
    [switch] $AcceptLicense
)

$ErrorActionPreference = 'Stop'
if (-not [Environment]::UserInteractive) { throw 'DeDe needs an interactive Windows desktop' }

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class DeDeControls
{
    private delegate bool Visitor(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor callback, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr window, Visitor callback, IntPtr data);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder name, int capacity);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder title, int capacity);
    [DllImport("user32.dll")] private static extern bool IsWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsHungAppWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] private static extern IntPtr GetMenu(IntPtr window);
    [DllImport("user32.dll")] private static extern IntPtr GetSubMenu(IntPtr menu, int index);
    [DllImport("user32.dll")] private static extern uint GetMenuItemID(IntPtr menu, int index);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetMenuString(IntPtr menu, uint index, StringBuilder text, int length, uint flags);
    [DllImport("user32.dll")] private static extern IntPtr GetParent(IntPtr window);
    [DllImport("user32.dll")] private static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, UIntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW")] private static extern IntPtr Message(IntPtr window, uint message, UIntPtr wparam, IntPtr lparam, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")] private static extern IntPtr ReadText(IntPtr window, uint message, UIntPtr wparam, StringBuilder lparam, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")] private static extern IntPtr SendText(IntPtr window, uint message, UIntPtr wparam, string lparam, uint flags, uint timeout, out UIntPtr result);

    private enum WaitType { CriticalSection = 1, SendMessage, Mutex, Alpc, Com, ThreadWait, ProcessWait, Thread, ComActivation, Unknown, SocketIo, SmbIo }
    private enum WaitStatus { NoAccess = 1, Running, Blocked, PidOnly, PidOnlyRpcss, Owned, NotOwned, Abandoned, Unknown, Error }

    // WAITCHAIN_NODE_INFO also holds a 128-character lock name, which is not read.
    [StructLayout(LayoutKind.Explicit, Size = 280)]
    private struct WaitNode
    {
        [FieldOffset(0)] public WaitType Type;
        [FieldOffset(4)] public WaitStatus Status;
        [FieldOffset(8)] public uint ThreadProcessId;
    }

    [DllImport("advapi32.dll", SetLastError = true)] private static extern IntPtr OpenThreadWaitChainSession(uint flags, IntPtr callback);
    [DllImport("advapi32.dll")] private static extern void CloseThreadWaitChainSession(IntPtr session);
    [DllImport("advapi32.dll", SetLastError = true)] private static extern bool GetThreadWaitChain(IntPtr session, UIntPtr context, uint flags, uint threadId, ref uint count, [Out] WaitNode[] nodes, out bool cycle);

    private static string ClassName(IntPtr window)
    {
        var buffer = new StringBuilder(80);
        GetClassName(window, buffer, buffer.Capacity);
        return buffer.ToString();
    }

    public static string Caption(IntPtr window)
    {
        var buffer = new StringBuilder(200);
        UIntPtr result;
        ReadText(window, 0x000D, (UIntPtr)buffer.Capacity, buffer, 2, 800, out result);
        return buffer.ToString();
    }

    public static IntPtr[] Windows(uint pid, string className, bool includeHidden = false)
    {
        var matches = new List<IntPtr>();
        EnumWindows((window, ignored) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            // Windows PowerShell can coerce a null argument to an empty string.
            if (owner == pid && (includeHidden || IsWindowVisible(window)) &&
                (String.IsNullOrEmpty(className) || ClassName(window) == className)) matches.Add(window);
            return true;
        }, IntPtr.Zero);
        return matches.ToArray();
    }

    public static string DescribeWindow(IntPtr window)
    {
        return ClassName(window) + " valid=" + IsWindow(window) + " visible=" + IsWindowVisible(window) + " enabled=" + IsWindowEnabled(window) + " hung=" + IsHungAppWindow(window) + " " + Title(window);
    }

    public static string Title(IntPtr window)
    {
        var buffer = new StringBuilder(200);
        GetWindowText(window, buffer, buffer.Capacity);
        return buffer.ToString();
    }

    public static uint OwnerThread(IntPtr window)
    {
        uint pid;
        return GetWindowThreadProcessId(window, out pid);
    }

    public static string WaitChain(uint thread, uint appId)
    {
        IntPtr session = OpenThreadWaitChainSession(0, IntPtr.Zero);
        if (session == IntPtr.Zero) return "session error=" + Marshal.GetLastWin32Error();
        try {
            var nodes = new WaitNode[16];
            uint count = (uint)nodes.Length;
            bool cycle;
            if (!GetThreadWaitChain(session, UIntPtr.Zero, 0, thread, ref count, nodes, out cycle)) {
                return "query error=" + Marshal.GetLastWin32Error();
            }
            var chain = new List<string>();
            for (int i = 0; i < count; ++i) {
                WaitNode node = nodes[i];
                string owner = node.Type == WaitType.Thread ? (node.ThreadProcessId == appId ? "(DeDe)" : "(external)") : "";
                chain.Add(node.Type + "/" + node.Status + owner);
            }
            return "cycle=" + cycle + " " + String.Join(" -> ", chain.ToArray());
        } finally {
            CloseThreadWaitChainSession(session);
        }
    }

    public static IntPtr Child(IntPtr root, string className, string caption)
    {
        IntPtr found = IntPtr.Zero;
        EnumChildWindows(root, (window, ignored) => {
            if (ClassName(window) != className || (caption != null && Caption(window) != caption)) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    public static string[] DialogText(IntPtr dialog)
    {
        var lines = new List<string>();
        EnumChildWindows(dialog, (window, ignored) => {
            if (ClassName(window) == "Static") {
                string text = Caption(window);
                if (text.Length != 0) lines.Add(text);
            }
            return true;
        }, IntPtr.Zero);
        return lines.ToArray();
    }

    public static void ProcessFile(IntPtr root)
    {
        IntPtr file = GetSubMenu(GetMenu(root), 0);
        var label = new StringBuilder(80);
        GetMenuString(file, 0, label, label.Capacity, 0x400);
        uint id = GetMenuItemID(file, 0);
        if (label.ToString() != "&Process" || id == uint.MaxValue || !PostMessage(root, 0x0111, (UIntPtr)id, IntPtr.Zero))
            throw new InvalidOperationException("File / Process was not available");
    }

    public static void Click(IntPtr button)
    {
        if (button == IntPtr.Zero || !PostMessage(GetParent(button), 0x0111, (UIntPtr)(ushort)GetDlgCtrlID(button), button))
            throw new InvalidOperationException("The selected control could not be activated");
    }

    public static IntPtr OpenExports(IntPtr root)
    {
        IntPtr tabs = Child(root, "TPageControl", null);
        IntPtr page = Child(root, "TTabSheet", "Exports");
        if (tabs == IntPtr.Zero || page == IntPtr.Zero) throw new InvalidOperationException("Exports was not available");
        for (int x = 25; x <= 560; x += 10) {
            IntPtr point = (IntPtr)(x | (13 << 16));
            PostMessage(tabs, 0x0201, (UIntPtr)1, point);
            PostMessage(tabs, 0x0202, UIntPtr.Zero, point);
            Thread.Sleep(100);
            IntPtr button = Child(page, "TButton", "Create Export File");
            if (button != IntPtr.Zero && IsWindowVisible(button)) return page;
        }
        throw new InvalidOperationException("The Exports controls did not become visible");
    }

    public static void SelectIda(IntPtr page)
    {
        IntPtr radio = Child(page, "TRadioButton", "MAP/SYM File for IDA/SoftIce");
        if (radio == IntPtr.Zero) throw new InvalidOperationException("IDA MAP/SYM was not available");
        UIntPtr result;
        Message(radio, 0x00F1, (UIntPtr)1, IntPtr.Zero, 2, 1500, out result);
        Click(radio);
        Message(radio, 0x00F0, UIntPtr.Zero, IntPtr.Zero, 2, 1500, out result);
        if (result.ToUInt64() != 1) throw new InvalidOperationException("IDA MAP/SYM was not selected");
        foreach (string caption in new[] { "Include control references", "Include event handlers" }) {
            IntPtr option = Child(page, "TCheckBox", caption);
            if (option == IntPtr.Zero || !IsWindowEnabled(option)) throw new InvalidOperationException(caption + " was not available");
            Message(option, 0x00F0, UIntPtr.Zero, IntPtr.Zero, 2, 1500, out result);
            if (result.ToUInt64() == 0) {
                Click(option);
                Thread.Sleep(150);
            }
            Message(option, 0x00F0, UIntPtr.Zero, IntPtr.Zero, 2, 1500, out result);
            if (result.ToUInt64() != 1) throw new InvalidOperationException(caption + " was not selected");
        }
    }

    public static void EnterFilename(IntPtr page, string path)
    {
        IntPtr edit = Child(page, "TFilenameEdit", null);
        UIntPtr result;
        if (edit == IntPtr.Zero || SendText(edit, 0x000C, UIntPtr.Zero, path, 2, 1500, out result) == IntPtr.Zero || Caption(edit) != path)
            throw new InvalidOperationException("The MAP destination was not accepted");
    }

    public static void EnterInput(IntPtr root, string path)
    {
        IntPtr edit = Child(root, "TFilenameEdit", null);
        if (edit == IntPtr.Zero || !IsWindowVisible(edit)) throw new InvalidOperationException("The input filename field was not visible");
        UIntPtr result;
        if (SendText(edit, 0x000C, UIntPtr.Zero, path, 2, 1500, out result) == IntPtr.Zero || Caption(edit) != path)
            throw new InvalidOperationException("The input filename was not accepted");
    }
}
'@

function Test-WindowReady([Diagnostics.Process] $Process) {
    if ($null -eq $Process -or $Process.HasExited) { return $false }
    foreach ($window in [DeDeControls]::Windows([uint32]$Process.Id, $null)) {
        if ([DeDeControls]::IsWindowEnabled($window) -and [DeDeControls]::Caption($window)) {
            try { if ($Process.WaitForInputIdle(500)) { return $true } }
            catch [InvalidOperationException] { return $false }
        }
    }
    return $false
}

function Test-TargetReady([uint32] $AppId) {
    $targetName = [IO.Path]::GetFileName($Fixture)
    foreach ($child in (Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId = $AppId")) {
        if ($child.Name -ne $targetName) { continue }
        $target = Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue
        if (Test-WindowReady $target) { return $true }
    }
    return $false
}

function Acknowledge-Dialogs([uint32] $AppId) {
    foreach ($window in [DeDeControls]::Windows($AppId, $null, $true)) {
        if ([DeDeControls]::Title($window) -notmatch '^DeDe Extended Anal[yi]s[iy]s') { continue }
        if (-not [DeDeControls]::IsWindowEnabled($window)) { continue }
        foreach ($class in @('TButton', 'TBitBtn', 'Button')) {
            foreach ($caption in @('No', '&No')) {
                $no = [DeDeControls]::Child($window, $class, $caption)
                if ($no -eq [IntPtr]::Zero) { continue }
                [DeDeControls]::Click($no)
                Write-Output 'Declined the optional DeDe extended analysis and kept the initial analysis'
                return
            }
        }
    }
    $dialogs = @([DeDeControls]::Windows($AppId, '#32770')) + @([DeDeControls]::Windows($AppId, 'TMessageForm'))
    foreach ($dialog in $dialogs) {
        $button = [DeDeControls]::Child($dialog, 'TButton', 'OK')
        if ($button -eq [IntPtr]::Zero) { $button = [DeDeControls]::Child($dialog, 'Button', 'OK') }
        if ($button -ne [IntPtr]::Zero) {
            $messages = [DeDeControls]::DialogText($dialog)
            if ($messages -match 'Press OK when target is fully loaded') {
                if (-not (Test-TargetReady $AppId)) { continue }
                Write-Output 'The DeDe target is visible and ready for input'
            }
            foreach ($message in $messages) {
                Write-Output ('DeDe dialog ' + $message.Replace($ApplicationRoot, '[work directory]'))
            }
            [DeDeControls]::Click($button)
        }
    }
}

function Acknowledge-License([uint32] $AppId) {
    foreach ($dialog in [DeDeControls]::Windows($AppId, 'TLSForm')) {
        $agree = [DeDeControls]::Child($dialog, 'TButton', 'I Agree')
        $disagree = [DeDeControls]::Child($dialog, 'TButton', 'I Disagree')
        if ($agree -eq [IntPtr]::Zero -or $disagree -eq [IntPtr]::Zero) { continue }
        if (-not $AcceptLicense) {
            throw 'DeDe presented its license agreement; rerun only after explicit acceptance'
        }
        [DeDeControls]::Click($agree)
        Write-Output 'Accepted the DeDe 3.50.02 license agreement for this evidence run'
        return
    }
}

function Write-LoaderState([Diagnostics.Process] $App, [IntPtr] $MainWindow, [uint32] $MainThread) {
    $App.Refresh()
    $appId = [uint32]$App.Id
    foreach ($child in (Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId = $AppId")) {
        Write-Output ('DeDe child process ' + $child.Name)
        foreach ($window in [DeDeControls]::Windows([uint32]$child.ProcessId, $null, $true)) {
            Write-Output ('DeDe child window ' + [DeDeControls]::DescribeWindow($window).Replace($ApplicationRoot, '[work directory]'))
        }
    }
    foreach ($window in [DeDeControls]::Windows($AppId, $null, $true)) {
        Write-Output ('DeDe top-level window ' + [DeDeControls]::DescribeWindow($window).Replace($ApplicationRoot, '[work directory]'))
    }
    Write-Output ('DeDe original window ' + [DeDeControls]::DescribeWindow($MainWindow).Replace($ApplicationRoot, '[work directory]'))
    Write-Output ('DeDe main window thread wait chain ' + [DeDeControls]::WaitChain($MainThread, $AppId))
    foreach ($thread in $App.Threads) {
        try {
            $role = if ($thread.Id -eq $MainThread) { 'window owner' } else { 'other' }
            $state = $thread.ThreadState
            $reason = if ($state -eq [Diagnostics.ThreadState]::Wait) { $thread.WaitReason } else { 'none' }
            Write-Output "DeDe process thread $role state=$state reason=$reason"
        } catch [InvalidOperationException] {
            Write-Output 'DeDe process thread changed state during observation'
        }
    }
}

$sourceHash = (Get-FileHash -LiteralPath $Fixture).Hash
$startup = [Diagnostics.ProcessStartInfo]::new((Join-Path $ApplicationRoot 'DeDe.exe'))
$startup.WorkingDirectory = $ApplicationRoot
$startup.UseShellExecute = $false
$startup.WindowStyle = [Diagnostics.ProcessWindowStyle]::Normal
$startup.EnvironmentVariables.Clear()
$startup.EnvironmentVariables['SystemRoot'] = $env:SystemRoot
$startup.EnvironmentVariables['WINDIR'] = $env:WINDIR
$startup.EnvironmentVariables['PATH'] = (Join-Path $env:SystemRoot 'System32')
$startup.EnvironmentVariables['TEMP'] = $ApplicationRoot
$startup.EnvironmentVariables['TMP'] = $ApplicationRoot
if ([IO.Path]::GetFileName($Fixture) -eq 'JVCLDemo.exe') {
    $startup.FileName = $Fixture
    $control = [Diagnostics.Process]::Start($startup)
    try {
        $deadline = (Get-Date).AddSeconds(20)
        do {
            $ready = Test-WindowReady $control
            if ($ready -or $control.HasExited) { break }
            Start-Sleep -Milliseconds 250
        } while ((Get-Date) -lt $deadline)
        Write-Output "Direct JEDI VCL launch ready=$ready exited=$($control.HasExited)"
        if (-not $control.HasExited) {
            foreach ($window in [DeDeControls]::Windows([uint32]$control.Id, $null, $true)) {
                Write-Output ('Direct target window ' + [DeDeControls]::DescribeWindow($window).Replace($ApplicationRoot, '[work directory]'))
            }
        }
    } finally {
        if (-not $control.HasExited) {
            $control.Kill()
            if (-not $control.WaitForExit(5000)) { throw 'The direct JEDI VCL control did not stop' }
        }
        $control.Dispose()
    }
    $startup.FileName = Join-Path $ApplicationRoot 'DeDe.exe'
}
$app = [Diagnostics.Process]::Start($startup)
try {
    $main = @()
    $until = (Get-Date).AddSeconds(20)
    do {
        if ($app.HasExited) { throw 'DeDe exited before opening its main window' }
        $main = @([DeDeControls]::Windows([uint32]$app.Id, 'TDeDeMainForm'))
        if ($main.Count) { break }
        Start-Sleep -Milliseconds 250
    } while ((Get-Date) -lt $until)
    if ($main.Count -ne 1) { throw 'DeDe did not create exactly one visible main window' }
    $root = $main[0]
    $mainThread = [DeDeControls]::OwnerThread($root)
    if ($root -notin [DeDeControls]::Windows([uint32]$app.Id, $null, $true)) {
        throw 'Unfiltered DeDe window enumeration omitted the known main window'
    }
    Write-Output ('DeDe window ' + [DeDeControls]::Caption($root))
    $process = [DeDeControls]::Child($root, 'TButton', 'Process')
    if ($process -eq [IntPtr]::Zero) { throw 'DeDe did not expose the Process control' }
    if (@(Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId = $($app.Id)").Count -ne 0) {
        throw 'DeDe already had a child before an input was selected'
    }
    [DeDeControls]::EnterInput($root, $Fixture)
    Start-Sleep -Milliseconds 400
    if ([DeDeControls]::IsWindowEnabled($root) -and [DeDeControls]::IsWindowEnabled($process)) {
        [DeDeControls]::ProcessFile($root)
        Write-Output 'Activated File / Process once after entering the input filename'
    } else {
        Write-Output 'DeDe started processing when the input filename was entered'
    }
    Start-Sleep -Seconds 1
    $until = (Get-Date).AddSeconds(90)
    $nextObservation = (Get-Date).AddSeconds(15)
    $loaderStateRecorded = $false
    while ((Get-Date) -lt $until) {
        if ($app.HasExited) { throw 'DeDe exited during processing' }
        Acknowledge-License ([uint32]$app.Id)
        Acknowledge-Dialogs ([uint32]$app.Id)
        $process = [DeDeControls]::Child($root, 'TButton', 'Process')
        if ([DeDeControls]::IsWindowEnabled($root) -and [DeDeControls]::IsWindowEnabled($process)) { break }
        if ((Get-Date) -ge $nextObservation) {
            $app.Refresh()
            Write-Output ('DeDe processing CPU seconds ' + [Math]::Round($app.TotalProcessorTime.TotalSeconds, 2))
            foreach ($window in [DeDeControls]::Windows([uint32]$app.Id, $null)) {
                $caption = [DeDeControls]::Title($window)
                if ($window -ne $root -and $caption) { Write-Output ('DeDe visible window ' + $caption.Replace($ApplicationRoot, '[work directory]')) }
            }
            if (-not $loaderStateRecorded) {
                Write-LoaderState $app $root $mainThread
                $loaderStateRecorded = $true
            }
            $nextObservation = (Get-Date).AddSeconds(15)
        }
        Start-Sleep -Milliseconds 400
    }
    if (-not [DeDeControls]::IsWindowEnabled($process)) {
        Write-LoaderState $app $root $mainThread
        throw 'DeDe processing did not finish'
    }

    $page = [DeDeControls]::OpenExports($root)
    [DeDeControls]::SelectIda($page)
    [DeDeControls]::EnterFilename($page, $Report)
    [DeDeControls]::Click([DeDeControls]::Child($page, 'TButton', 'Create Export File'))
    Write-Output 'Activated File / Process and Exports / MAP/SYM File for IDA/SoftIce'
    $until = (Get-Date).AddSeconds(60)
    while (-not (Test-Path -LiteralPath $Report) -and (Get-Date) -lt $until) {
        Acknowledge-Dialogs ([uint32]$app.Id)
        Start-Sleep -Milliseconds 400
    }
    if (-not (Test-Path -LiteralPath $Report)) { throw 'DeDe did not write the requested MAP' }
    Start-Sleep -Seconds 2
    if ((Get-FileHash -LiteralPath $Fixture).Hash -ne $sourceHash) { throw 'DeDe changed the input binary' }
    $lines = [IO.File]::ReadAllLines($Report)
    if (-not ($lines -match 'Program entry point at')) { throw 'The DeDe MAP did not contain its entry footer' }
    Write-Output ('DeDe wrote a MAP with ' + $lines.Count + ' lines and preserved fixture bytes')
} finally {
    if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force }
    $app.Dispose()
}
