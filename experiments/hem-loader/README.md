# Windows DLL machine compatibility probe

This is a generated MIT-licensed fixture for [the HEM adapter decision](../../docs/adr/0007-extension-boundary.md).
It exercises Windows loader architecture matching with one exported arithmetic
function, independent of HIEW and its SDK. The two programs load only
the two fixtures named in the source from the program directory. Run them from
a directory containing only the artifacts generated here.

Build with llvm-mingw or equivalent Windows target compilers. Run the two
executables on x64 Windows where WOW64 is available.

```sh
i686-w64-mingw32-clang -O2 -shared module.c -o probe-x86.dll
x86_64-w64-mingw32-clang -O2 -shared module.c -o probe-x64.dll
i686-w64-mingw32-clang -O2 probe.c -o host-x86.exe
x86_64-w64-mingw32-clang -O2 probe.c -o host-x64.exe
```

Observed with llvm-mingw 20261117 UCRT cross-builds on macOS and the x64
Windows Server Core container reporting NT 10.0.20348.0. The x64 process ran
natively and the x86 process ran under WOW64. Both programs exited 0.

```text
host=64-bit dll=probe-x86.dll loader-error=193
host=64-bit dll=probe-x64.dll result=42
host=32-bit dll=probe-x86.dll result=42
host=32-bit dll=probe-x64.dll loader-error=193
```

An ARM64 DLL also cross-built with `aarch64-w64-mingw32-clang` and identified
as PE32+ AArch64. ARM64 runtime and an actual HEM gateway are outside the
observed results. No licensed HIEW files are needed by or shipped with the probe.
