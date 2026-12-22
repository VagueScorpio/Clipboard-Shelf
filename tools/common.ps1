# Shared helpers for smoke.ps1 and measure.ps1.
$ErrorActionPreference = 'Stop'
$Exe = Join-Path $PSScriptRoot '..\target\release\ClipboardShelf.exe'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Shelf {
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, IntPtr title);
    [DllImport("user32")] public static extern bool PostMessageW(IntPtr w, uint m, IntPtr wp, IntPtr lp);
    [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32")] public static extern IntPtr GetWindow(IntPtr w, uint cmd);
    [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32")] static extern uint GetGuiResources(IntPtr p, uint kind);
    [DllImport("kernel32")] static extern bool QueryProcessCycleTime(IntPtr p, out ulong cycles);
    [DllImport("kernel32")] static extern bool K32GetProcessMemoryInfo(IntPtr p, ref Counters c, uint size);
    [StructLayout(LayoutKind.Sequential)] public struct Counters {
        public uint cb, faults;
        public UIntPtr peakWs, ws, peakPaged, paged, peakNonPaged, nonPaged, pagefile, peakPagefile, privateCommit, privateWs;
        public ulong shared;
    }
    public static IntPtr Host() { return FindWindowW("ClipboardShelf.Host", IntPtr.Zero); }
    public static IntPtr Panel() { return FindWindowW("ClipboardShelf.Panel", IntPtr.Zero); }
    [StructLayout(LayoutKind.Sequential)] struct GuiInfo { public uint cb, flags; public IntPtr active, focus, capture, menu, moveSize, caret; public Rect caretRect; }
    [DllImport("user32")] static extern bool GetGUIThreadInfo(uint thread, ref GuiInfo info);
    [DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr w, int id);
    [DllImport("user32")] public static extern IntPtr SendMessageW(IntPtr w, uint m, IntPtr wp, IntPtr lp);
    public static IntPtr Focus(IntPtr window) {
        uint pid; var i = new GuiInfo(); i.cb = (uint)Marshal.SizeOf(i);
        return GetGUIThreadInfo(GetWindowThreadProcessId(window, out pid), ref i) ? i.focus : IntPtr.Zero;
    }
    [StructLayout(LayoutKind.Sequential)] struct IconId { public uint cb; public IntPtr hwnd; public uint id; public Guid guid; }
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int l, t, r, b; }
    [DllImport("shell32")] static extern int Shell_NotifyIconGetRect(ref IconId id, out Rect r);
    [DllImport("user32", CharSet = CharSet.Unicode)] public static extern uint RegisterWindowMessageW(string s);
    public static bool HasIcon(IntPtr host) {
        var i = new IconId(); i.cb = (uint)Marshal.SizeOf(i); i.hwnd = host; i.id = 1;
        Rect r; return Shell_NotifyIconGetRect(ref i, out r) == 0;
    }
    public static Counters Memory(IntPtr p) {
        var c = new Counters(); c.cb = (uint)Marshal.SizeOf(c);
        if (!K32GetProcessMemoryInfo(p, ref c, c.cb)) throw new Exception("Memory reading needs Windows 10 22H2 or later");
        return c;
    }
    public static ulong Cycles(IntPtr p) { ulong c; if (!QueryProcessCycleTime(p, out c)) throw new Exception("cycle time"); return c; }
    public static uint Gdi(IntPtr p) { return GetGuiResources(p, 0); }
    public static uint User(IntPtr p) { return GetGuiResources(p, 1); }
}
'@
$WM_CLOSE = 0x10; $WM_COMMAND = 0x111; $CMD_OPEN = 100; $CMD_EXIT = 104

function Wait-Until([scriptblock]$Test, [int]$Ms = 5000) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.ElapsedMilliseconds -lt $Ms) {
        if (& $Test) { return $true }
        Start-Sleep -Milliseconds 10
    }
    return $false
}
function Test-PanelOpen { $p = [Shelf]::Panel(); $p -ne [IntPtr]::Zero -and [Shelf]::IsWindowVisible($p) }
function Test-PanelGone { [Shelf]::Panel() -eq [IntPtr]::Zero }
function Send-Shelf($Window, $Message, $W = 0) {
    [void][Shelf]::PostMessageW($Window, $Message, [IntPtr]$W, [IntPtr]::Zero)
}
function Assert-NotRunning {
    if ([Shelf]::Host() -ne [IntPtr]::Zero) { throw 'Clipboard Shelf is already running. Exit it first.' }
}
