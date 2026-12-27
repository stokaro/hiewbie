# Launch one test process in ConPTY from an attached console or redirected CI.
[CmdletBinding(DefaultParameterSetName = 'Host')]
param(
    [Parameter(ParameterSetName = 'Host', Mandatory = $true)][string] $Executable,
    [Parameter(ParameterSetName = 'Host')][string[]] $Arguments = @(),
    [Parameter(ParameterSetName = 'Host')][string] $Trace,
    # Check the success marker in memory for comparisons with a private editor.
    [Parameter(ParameterSetName = 'Host')][switch] $DiscardTrace,
    [Parameter(ParameterSetName = 'Host')][ValidateRange(1, 300)][int] $TimeoutSeconds = 30,
    [Parameter(ParameterSetName = 'Host')][string] $RequireText = '',
    [Parameter(ParameterSetName = 'Host')][ValidateRange(20, 300)][int] $Columns = 80,
    [Parameter(ParameterSetName = 'Host')][ValidateRange(10, 200)][int] $Rows = 25,
    [Parameter(ParameterSetName = 'Host')]
    [Parameter(ParameterSetName = 'Trace', Mandatory = $true)][switch] $RejectTerminalQueries,
    # A test publishes each generated input file atomically when its console is ready.
    [Parameter(ParameterSetName = 'Host')][string[]] $InputFiles = @(),
    # A test publishes COLSxROWS in each file when that resize should be applied.
    [Parameter(ParameterSetName = 'Host')][string[]] $ResizeRequests = @(),
    [Parameter(ParameterSetName = 'Client', Mandatory = $true)][string] $ClientConfig,
    [Parameter(ParameterSetName = 'Trace', Mandatory = $true)][string] $InspectTrace
)
$ErrorActionPreference = 'Stop'

if (-not ('ConPtyRunner' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32.SafeHandles;

public static class ConPtyRunner {
    const uint StartupInfoExPresent = 0x80000;
    const uint CreateSuspended = 0x4;
    const uint UseConsoleStandardHandles = 0x100;
    const uint KillOnJobClose = 0x2000;
    const uint WaitObject0 = 0;
    const uint WaitTimeout = 258;
    const int TraceLimit = 4 * 1024 * 1024;
    static readonly IntPtr PseudoConsoleAttribute = new IntPtr(0x00020016);

    [StructLayout(LayoutKind.Sequential)]
    struct Coord { public short Columns, Rows; }

    [StructLayout(LayoutKind.Sequential)]
    struct StartupInfo {
        public uint Size;
        public IntPtr Reserved, Desktop, Title;
        public uint X, Y, XSize, YSize, XCountChars, YCountChars, FillAttribute, Flags;
        public ushort ShowWindow, ReservedBytes;
        public IntPtr ReservedData, StdInput, StdOutput, StdError;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct StartupInfoEx {
        public StartupInfo Startup;
        public IntPtr Attributes;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInfo {
        public IntPtr Process, Thread;
        public uint ProcessId, ThreadId;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct JobLimits {
        public long ProcessTime, JobTime;
        public uint Flags;
        public UIntPtr MinimumWorkingSet, MaximumWorkingSet;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint Priority, SchedulingClass;
        public ulong ReadOperations, WriteOperations, OtherOperations;
        public ulong ReadBytes, WriteBytes, OtherBytes;
        public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool CreatePipe(out SafeFileHandle read, out SafeFileHandle write, IntPtr attributes, uint size);

    [DllImport("kernel32.dll")]
    static extern int CreatePseudoConsole(Coord size, SafeFileHandle input, SafeFileHandle output,
        uint flags, out IntPtr console);

    [DllImport("kernel32.dll")]
    static extern void ClosePseudoConsole(IntPtr console);

    [DllImport("kernel32.dll")]
    static extern int ResizePseudoConsole(IntPtr console, Coord size);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool InitializeProcThreadAttributeList(IntPtr list, int count, uint flags, ref IntPtr size);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UpdateProcThreadAttribute(IntPtr list, uint flags, IntPtr attribute, IntPtr value,
        IntPtr size, IntPtr previous, IntPtr returnedSize);

    [DllImport("kernel32.dll")]
    static extern void DeleteProcThreadAttributeList(IntPtr list);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    static extern bool CreateProcessW(string application, StringBuilder command, IntPtr processAttributes,
        IntPtr threadAttributes, bool inheritHandles, uint flags, IntPtr environment, string directory,
        ref StartupInfoEx startup, out ProcessInfo process);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    static extern SafeFileHandle CreateFileW(string file, uint access, uint share,
        IntPtr attributes, uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetHandleInformation(SafeFileHandle handle, uint mask, uint flags);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern uint WaitForSingleObject(SafeFileHandle handle, uint milliseconds);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetExitCodeProcess(SafeFileHandle process, out uint code);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool TerminateProcess(SafeFileHandle process, uint code);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern uint ResumeThread(SafeFileHandle thread);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    static extern SafeFileHandle CreateJobObjectW(IntPtr attributes, string name);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetInformationJobObject(SafeFileHandle job, int informationClass, ref JobLimits limits, uint size);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool AssignProcessToJobObject(SafeFileHandle job, SafeFileHandle process);

    public static int ShellExitCode(uint code) {
        return unchecked((int)code);
    }

    static Exception LastError(string operation) {
        int code = Marshal.GetLastWin32Error();
        return new Win32Exception(code, operation + ": " + new Win32Exception(code).Message);
    }

    static string Quote(string value) {
        var quoted = new StringBuilder("\"");
        int slashes = 0;
        foreach (char ch in value) {
            if (ch == '\\') {
                slashes++;
                continue;
            }
            quoted.Append('\\', ch == '"' ? slashes * 2 + 1 : slashes);
            quoted.Append(ch);
            slashes = 0;
        }
        return quoted.Append('\\', slashes * 2).Append('"').ToString();
    }

    static StringBuilder CommandLine(string executable, string[] args) {
        var command = new StringBuilder(Quote(executable));
        foreach (string arg in args) command.Append(' ').Append(Quote(arg));
        return command;
    }

    // Opening the active devices inside ConPTY is necessary when the host had
    // redirected streams. The target inherits the console, not the host pipes.
    static SafeFileHandle OpenConsoleDevice(string device) {
        const uint readWrite = 0xC0000000;
        const uint shareReadWrite = 3;
        const uint openExisting = 3;
        const uint inherit = 1;
        var handle = CreateFileW(device, readWrite, shareReadWrite, IntPtr.Zero, openExisting, 0, IntPtr.Zero);
        if (!handle.IsInvalid && SetHandleInformation(handle, inherit, inherit)) return handle;
        Exception failure = LastError("Open ConPTY client device " + device);
        handle.Dispose();
        throw failure;
    }

    public static uint RunClient(string executable, string[] args, string directory) {
        using (var input = OpenConsoleDevice("CONIN$"))
        using (var output = OpenConsoleDevice("CONOUT$")) {
            var startup = new StartupInfoEx {
                Startup = new StartupInfo {
                    Size = (uint)Marshal.SizeOf(typeof(StartupInfo)),
                    Flags = UseConsoleStandardHandles,
                    StdInput = input.DangerousGetHandle(),
                    StdOutput = output.DangerousGetHandle(),
                    StdError = output.DangerousGetHandle()
                }
            };
            ProcessInfo native;
            if (!CreateProcessW(executable, CommandLine(executable, args), IntPtr.Zero, IntPtr.Zero,
                    true, 0, IntPtr.Zero, directory, ref startup, out native))
                throw LastError("Start test with ConPTY standard handles");
            using (var process = new SafeFileHandle(native.Process, true))
            using (var thread = new SafeFileHandle(native.Thread, true))
                return WaitForExit(process, uint.MaxValue, 0);
        }
    }

    static ProcessInfo Launch(IntPtr console, string executable, string[] args) {
        IntPtr size = IntPtr.Zero;
        InitializeProcThreadAttributeList(IntPtr.Zero, 1, 0, ref size);
        if (size == IntPtr.Zero) throw LastError("Size ConPTY attribute list");
        IntPtr list = Marshal.AllocHGlobal(size);
        try {
            if (!InitializeProcThreadAttributeList(list, 1, 0, ref size)) throw LastError("Initialize ConPTY attribute list");
            try {
                if (!UpdateProcThreadAttribute(list, 0, PseudoConsoleAttribute, console,
                        new IntPtr(IntPtr.Size), IntPtr.Zero, IntPtr.Zero))
                    throw LastError("Attach ConPTY process attribute");

                var startup = new StartupInfoEx {
                    Startup = new StartupInfo { Size = (uint)Marshal.SizeOf(typeof(StartupInfoEx)) },
                    Attributes = list
                };
                ProcessInfo process;
                if (!CreateProcessW(executable, CommandLine(executable, args), IntPtr.Zero, IntPtr.Zero, false,
                        StartupInfoExPresent | CreateSuspended, IntPtr.Zero, null, ref startup, out process))
                    throw LastError("Start ConPTY test");
                return process;
            } finally {
                DeleteProcThreadAttributeList(list);
            }
        } finally {
            Marshal.FreeHGlobal(list);
        }
    }

    static uint RunChild(IntPtr console, string executable, string[] args, SafeFileHandle job, int seconds) {
        ProcessInfo native = Launch(console, executable, args);
        using (var process = new SafeFileHandle(native.Process, true))
        using (var thread = new SafeFileHandle(native.Thread, true)) {
            if (!AssignProcessToJobObject(job, process)) {
                Exception failure = LastError("Assign ConPTY test to its job");
                TerminateProcess(process, 1);
                throw failure;
            }
            if (ResumeThread(thread) == uint.MaxValue) throw LastError("Resume ConPTY test");
            return WaitForExit(process, (uint)seconds * 1000, seconds);
        }
    }

    static uint WaitForExit(SafeFileHandle process, uint milliseconds, int seconds) {
        uint status = WaitForSingleObject(process, milliseconds);
        if (status == WaitTimeout) throw new TimeoutException("ConPTY test exceeded its " + seconds + "-second deadline.");
        if (status != WaitObject0) throw LastError("Wait for ConPTY test");
        uint code;
        if (!GetExitCodeProcess(process, out code)) throw LastError("Read ConPTY test exit status");
        return code;
    }

    static long Drain(SafeFileHandle read, Stream trace) {
        using (var pipe = new FileStream(read, FileAccess.Read)) {
            var buffer = new byte[8192];
            int retained = 0;
            long total = 0;
            for (int count = pipe.Read(buffer, 0, buffer.Length); count != 0; count = pipe.Read(buffer, 0, buffer.Length)) {
                int keep = Math.Min(TraceLimit - retained, count);
                if (keep > 0) trace.Write(buffer, 0, keep);
                retained += keep;
                total += count;
            }
            return total;
        }
    }

    // A test publishes a file with a rename. The rename holds the file for a
    // moment after the name appears, and it refuses a reader that does not
    // share the deletion.
    static FileStream OpenPublished(string path) {
        return new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
    }

    static int DeliverInput(SafeFileHandle write, string[] inputs, CancellationToken stop) {
        using (var pipe = new FileStream(write, FileAccess.Write)) {
            int sent = 0;
            foreach (string path in inputs) {
                while (!File.Exists(path)) {
                    if (stop.WaitHandle.WaitOne(10)) return sent;
                }
                using (var fixture = OpenPublished(path)) {
                    if (fixture.Length > 128 * 1024)
                        throw new InvalidOperationException("ConPTY input fixture exceeded 128 KiB.");
                    fixture.CopyTo(pipe);
                    pipe.Flush();
                }
                ++sent;
            }
            stop.WaitHandle.WaitOne();
            return sent;
        }
    }

    static int DeliverResizes(IntPtr console, string[] requests, CancellationToken stop) {
        int applied = 0;
        foreach (string path in requests) {
            while (!File.Exists(path)) {
                if (stop.WaitHandle.WaitOne(10)) return applied;
            }
            string[] dimensions;
            using (var request = new StreamReader(OpenPublished(path)))
                dimensions = request.ReadToEnd().Trim().Split('x');
            short columns, rows;
            if (dimensions.Length != 2 || !Int16.TryParse(dimensions[0], out columns) ||
                    !Int16.TryParse(dimensions[1], out rows) || columns < 20 || columns > 300 ||
                    rows < 10 || rows > 200)
                throw new InvalidOperationException("Invalid ConPTY resize request.");
            Marshal.ThrowExceptionForHR(ResizePseudoConsole(console,
                new Coord { Columns = columns, Rows = rows }));
            ++applied;
        }
        stop.WaitHandle.WaitOne();
        return applied;
    }

    public static uint Run(string executable, string[] args, string tracePath, int seconds,
            short columns, short rows, string[] inputs, string[] resizeRequests, string marker) {
        using (Stream trace = String.IsNullOrEmpty(tracePath) ? (Stream)new MemoryStream() : File.Create(tracePath))
        using (var job = CreateJobObjectW(IntPtr.Zero, null)) {
            if (job.IsInvalid) throw LastError("Create ConPTY test job");
            var limits = new JobLimits { Flags = KillOnJobClose };
            if (!SetInformationJobObject(job, 9, ref limits, (uint)Marshal.SizeOf(typeof(JobLimits))))
                throw LastError("Set ConPTY job lifetime");

            SafeFileHandle inputRead, inputWrite;
            if (!CreatePipe(out inputRead, out inputWrite, IntPtr.Zero, 0)) throw LastError("Create ConPTY input pipe");
            using (inputRead)
            using (inputWrite) {
                SafeFileHandle outputRead, outputWrite;
                if (!CreatePipe(out outputRead, out outputWrite, IntPtr.Zero, 0)) throw LastError("Create ConPTY output pipe");
                using (outputRead)
                using (outputWrite)
                using (var stopInput = new CancellationTokenSource()) {
                    IntPtr console;
                    Marshal.ThrowExceptionForHR(CreatePseudoConsole(
                        new Coord { Columns = columns, Rows = rows }, inputRead, outputWrite, 0, out console));
                    // Close the host copies of the console's pipe ends. The kernel
                    // owns its copies. Keep the other input end until child exit.
                    inputRead.Dispose();
                    outputWrite.Dispose();
                    var drain = Task.Factory.StartNew(() => Drain(outputRead, trace),
                        CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                    Task<int> input = inputs.Length == 0 ? null : Task.Factory.StartNew(
                        () => DeliverInput(inputWrite, inputs, stopInput.Token),
                        CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                    Task<int> resize = resizeRequests.Length == 0 ? null : Task.Factory.StartNew(
                        () => DeliverResizes(console, resizeRequests, stopInput.Token),
                        CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                    Exception childFailure = null;
                    uint code = 1;
                    try {
                        code = RunChild(console, executable, args, job, seconds);
                    } catch (Exception failure) {
                        childFailure = failure;
                    } finally {
                        // Close the job first to reap any remaining test descendants.
                        job.Dispose();
                        stopInput.Cancel();
                        if (input == null) inputWrite.Dispose();
                    }
                    // Older Windows versions can block in ClosePseudoConsole.
                    // Keep reading the output throughout shutdown and bound the wait.
                    var close = new Thread(() => ClosePseudoConsole(console)) { IsBackground = true };
                    close.Start();
                    if (!close.Join(5000) || !drain.Wait(5000))
                        throw new TimeoutException("ConPTY shutdown did not finish.", childFailure);
                    // A child that did not get its input fails too. Tell the cause.
                    foreach (Task<int> delivery in new[] { input, resize })
                        if (delivery != null && delivery.IsFaulted)
                            throw new InvalidOperationException("ConPTY input failed: " +
                                delivery.Exception.GetBaseException().Message);
                    if (childFailure != null) throw childFailure;
                    if (code == 0 && input != null && (!input.Wait(5000) || input.Result != inputs.Length))
                        throw new InvalidOperationException("ConPTY child did not receive every input fixture.");
                    if (code == 0 && resize != null &&
                            (!resize.Wait(5000) || resize.Result != resizeRequests.Length))
                        throw new InvalidOperationException("ConPTY child did not consume every resize request.");
                    if (code == 0 && (drain.Result == 0 || drain.Result > TraceLimit))
                        throw new InvalidOperationException("ConPTY trace is missing or exceeded its 4 MiB limit.");
                    if (code == 0 && trace is MemoryStream && !String.IsNullOrEmpty(marker) &&
                            !Encoding.UTF8.GetString(((MemoryStream)trace).ToArray()).Contains(marker))
                        throw new InvalidOperationException("ConPTY output lacks the required marker.");
                    return code;
                }
            }
        }
    }
}
'@
}

function Assert-NoTerminalQueries([string] $Path) {
    $traceText = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($Path))
    $escape = [regex]::Escape([string][char]27)
    $queries = [ordered]@{
        'device attributes' = ($escape + '\[[0-9;]*c')
        'device status' = ($escape + '\[(5|6)n')
        'private mode' = ($escape + '\[\?[0-9;]+\$p')
        'terminal color' = ($escape + '\](4;[0-9]+|10|11|12);\?(\x07|' + $escape + '\\)')
    }
    foreach ($query in $queries.GetEnumerator()) {
        if ([regex]::IsMatch($traceText, $query.Value)) {
            throw "ConPTY output contains an unexpected $($query.Key) query."
        }
    }
}

if ($PSCmdlet.ParameterSetName -eq 'Trace') {
    try {
        Assert-NoTerminalQueries ((Resolve-Path -LiteralPath $InspectTrace).Path)
        Write-Output 'ConPTY trace contains no terminal queries.'
        exit 0
    } catch {
        [Console]::Error.WriteLine($_.Exception.GetBaseException().Message)
        exit 1
    }
}

if ($PSCmdlet.ParameterSetName -eq 'Client') {
    try {
        $config = Get-Content -LiteralPath $ClientConfig -Raw | ConvertFrom-Json
        $status = [ConPtyRunner]::RunClient($config.executable, [string[]] $config.arguments, $config.directory)
        exit ([ConPtyRunner]::ShellExitCode($status))
    } catch {
        [Console]::Error.WriteLine($_.Exception.GetBaseException().Message)
        exit 1
    }
}

$Executable = (Resolve-Path -LiteralPath $Executable).Path
if ($DiscardTrace) {
    if ($Trace -or $RejectTerminalQueries) { throw 'DiscardTrace cannot use a trace file or query inspection.' }
} elseif (!$Trace) {
    throw 'Supply either -Trace or -DiscardTrace.'
} else {
    $Trace = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Trace)
}
$windowsPowerShell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
$clientFile = Join-Path ([IO.Path]::GetTempPath()) ('hiewbie-conpty-' + [Guid]::NewGuid() + '.json')
try {
    @{
        executable = $Executable
        arguments = $Arguments
        directory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath('.')
    } | ConvertTo-Json -Compress | Set-Content -LiteralPath $clientFile -Encoding UTF8
    $bootstrap = @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $PSCommandPath, '-ClientConfig', $clientFile)
    $inputs = @($InputFiles | ForEach-Object {
        $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($_)
    })
    $resizes = @($ResizeRequests | ForEach-Object {
        $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($_)
    })
    $status = [ConPtyRunner]::Run($windowsPowerShell, $bootstrap, $Trace, $TimeoutSeconds,
        [int16] $Columns, [int16] $Rows, [string[]] $inputs, [string[]] $resizes, $RequireText)
} catch {
    [Console]::Error.WriteLine($_.Exception.GetBaseException().Message)
    exit 1
} finally {
    Remove-Item -LiteralPath $clientFile -ErrorAction SilentlyContinue
}
if ($status -ne 0) {
    [Console]::Error.WriteLine("ConPTY child exited with code $status.")
    exit ([ConPtyRunner]::ShellExitCode($status))
}
if (!$DiscardTrace -and $RequireText -and ![IO.File]::ReadAllText($Trace).Contains($RequireText)) {
    [Console]::Error.WriteLine("ConPTY output lacks required marker '$RequireText'.")
    exit 1
}
if ($RejectTerminalQueries) {
    try {
        Assert-NoTerminalQueries $Trace
    } catch {
        [Console]::Error.WriteLine($_.Exception.GetBaseException().Message)
        exit 1
    }
}
Write-Output 'ConPTY child exited successfully.'
exit 0
