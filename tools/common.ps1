# Shared helpers for smoke.ps1 and measure.ps1.
$ErrorActionPreference = 'Stop'
$Exe = Join-Path $PSScriptRoot '..\target\release\ClipboardShelf.exe'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Shelf {
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, IntPtr title);
    [DllImport("user32")] public static extern bool PostMessageW(IntPtr w, uint m, IntPtr wp, IntPtr lp);
    [DllImport("user32", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr SendText(IntPtr w, uint m, IntPtr wp, string text);
    [DllImport("user32", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr ReadText(IntPtr w, uint m, IntPtr wp, System.Text.StringBuilder text);
    [DllImport("user32")] public static extern bool IsWindowEnabled(IntPtr w);
    public static void SetText(IntPtr w, string text) { SendText(w, 0xC, IntPtr.Zero, text); }
    public static string GetText(IntPtr w) { var b = new System.Text.StringBuilder(100000); ReadText(w, 0xD, (IntPtr)b.Capacity, b); return b.ToString(); }
    public static IntPtr Editor() { return FindWindowW("ClipboardShelf.Editor", IntPtr.Zero); }
    public static IntPtr Find(string cls) { return FindWindowW(cls, IntPtr.Zero); }
    [DllImport("user32", CharSet = CharSet.Unicode, EntryPoint = "FindWindowW")] static extern IntPtr FindTitled(string cls, string title);
    public static IntPtr Picker() { return FindTitled("#32770", "Browse For Folder"); }
    public static IntPtr Box() { return FindTitled("#32770", "Clipboard Shelf"); }
    [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32")] public static extern bool IsIconic(IntPtr w);
    [DllImport("user32")] public static extern int GetWindowLongW(IntPtr w, int index);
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
    [DllImport("user32")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32")] public static extern bool OpenClipboard(IntPtr w);
    [DllImport("user32")] public static extern bool CloseClipboard();
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr w);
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
    [StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr b, ab; public uint ap, part; public IntPtr size; public uint state, protect, type; }
    [DllImport("kernel32")] static extern IntPtr VirtualQueryEx(IntPtr p, IntPtr a, out Info i, IntPtr n);
    [DllImport("kernel32")] static extern bool ReadProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, out IntPtr read);
    // Counts how often a text is in the private memory of a process.
    public static int Count(IntPtr p, string text, bool wide) {
        byte[] want = wide ? System.Text.Encoding.Unicode.GetBytes(text) : System.Text.Encoding.UTF8.GetBytes(text); int found = 0; long at = 0; Info i;
        while (VirtualQueryEx(p, (IntPtr)at, out i, (IntPtr)Marshal.SizeOf(typeof(Info))) != IntPtr.Zero) {
            long size = (long)i.size;
            if (i.state == 0x1000 && i.type == 0x20000 && (i.protect & 0x101) == 0 && size < 200000000) {
                var b = new byte[size]; IntPtr read;
                if (ReadProcessMemory(p, i.b, b, i.size, out read)) {
                    for (int k = Array.IndexOf(b, want[0]); k >= 0 && k <= b.Length - want.Length; k = Array.IndexOf(b, want[0], k + 1)) {
                        int m = 1; while (m < want.Length && b[k + m] == want[m]) m++; if (m == want.Length) found++;
                    }
                }
            }
            at = (long)i.b + size;
        }
        return found;
    }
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
function Test-Minimized { [Shelf]::IsIconic([Shelf]::Panel()) }
# What the minimize button and the taskbar button send.
function Minimize-Panel { Send-Shelf ([Shelf]::Panel()) 0x112 0xF020; Wait-Until { Test-Minimized } }
function Restore-Panel { Send-Shelf ([Shelf]::Panel()) 0x112 0xF120; Wait-Until { -not (Test-Minimized) } }
function Test-PanelGone { [Shelf]::Panel() -eq [IntPtr]::Zero }
function Send-Shelf($Window, $Message, $W = 0) {
    [void][Shelf]::PostMessageW($Window, $Message, [IntPtr]$W, [IntPtr]::Zero)
}
function Assert-NotRunning {
    if ([Shelf]::Host() -ne [IntPtr]::Zero) { throw 'Clipboard Shelf is already running. Exit it first.' }
}

# Tests run a copy in a temporary folder, so they never touch real snippets.
$WM_SETTEXT = 0xC
$LIST = 10; $ADD = 11; $EDIT = 12; $DUPLICATE = 13; $DELETE = 14; $UNDO = 15
$TITLE = 21; $GROUP = 23; $TEXT = 25; $PINNED = 26
$PASTE = 16; $SEARCH = 17
$OK = 1; $CANCEL = 2; $YES = 6; $NO = 7
$DISMISS = 2   # Windows gives a lone OK button the number of Cancel
function New-TestFolder {
    $folder = Join-Path ([IO.Path]::GetTempPath()) "shelf-smoke-$([Guid]::NewGuid().ToString('N'))"
    [void](New-Item -ItemType Directory $folder)
    Copy-Item $Exe $folder
    $folder
}
function Write-Snippets($Folder, $Snippets) {
    $id = 0
    $entries = @($Snippets | ForEach-Object { $id++; @{ id = $id; data = $_ } })
    $json = @{ format = 1; snippets = $entries } | ConvertTo-Json -Depth 5
    [IO.File]::WriteAllText("$Folder\snippets.json", $json)
}
function Read-Snippets($Folder, $File = 'snippets.json') {
    $json = [IO.File]::ReadAllText("$Folder\$File") | ConvertFrom-Json
    ,@($json.snippets | ForEach-Object { $_.data })   # the comma keeps short lists as lists
}

# Copying tests replace the clipboard, so they save its raw contents first and
# put them back at the end. Nothing is shown or written to disk.
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class SavedClipboard {
    [DllImport("user32")] static extern bool OpenClipboard(IntPtr w);
    [DllImport("user32")] static extern bool CloseClipboard();
    [DllImport("user32")] static extern bool EmptyClipboard();
    [DllImport("user32")] static extern uint EnumClipboardFormats(uint f);
    [DllImport("user32")] static extern IntPtr GetClipboardData(uint f);
    [DllImport("user32")] static extern IntPtr SetClipboardData(uint f, IntPtr h);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClipboardFormatNameW(uint f, StringBuilder s, int n);
    [DllImport("kernel32")] static extern UIntPtr GlobalSize(IntPtr h);
    [DllImport("kernel32")] static extern IntPtr GlobalLock(IntPtr h);
    [DllImport("kernel32")] static extern bool GlobalUnlock(IntPtr h);
    [DllImport("kernel32")] static extern IntPtr GlobalAlloc(uint f, UIntPtr n);
    static List<KeyValuePair<uint, byte[]>> saved;
    static void Open() {
        for (int i = 0; i < 50; i++) { if (OpenClipboard(IntPtr.Zero)) return; System.Threading.Thread.Sleep(40); }
        throw new Exception("The clipboard is busy.");
    }
    public static void Save() {
        var found = new List<KeyValuePair<uint, byte[]>>();
        Open();
        try {
            for (uint f = EnumClipboardFormats(0); f != 0; f = EnumClipboardFormats(f)) {
                // Windows recreates these from the picture data that is saved.
                if (f == 2 || f == 3 || f == 9 || f == 14) continue;
                var name = new StringBuilder(200); GetClipboardFormatNameW(f, name, 200);
                // Links to the program that copied; meaningless as bytes.
                if (name.ToString() == "DataObject" || name.ToString() == "Ole Private Data") continue;
                IntPtr h = GetClipboardData(f), p = h == IntPtr.Zero ? h : GlobalLock(h);
                if (p == IntPtr.Zero) throw new Exception("The clipboard holds something this test cannot put back (" + f + " " + name + "). Copy some text first.");
                var bytes = new byte[(int)GlobalSize(h)]; Marshal.Copy(p, bytes, 0, bytes.Length); GlobalUnlock(h);
                found.Add(new KeyValuePair<uint, byte[]>(f, bytes));
            }
        } finally { CloseClipboard(); }
        saved = found;
    }
    public static bool Restore() {
        Open();
        try {
            EmptyClipboard(); bool ok = true;
            foreach (var item in saved) {
                IntPtr h = GlobalAlloc(2, (UIntPtr)(uint)item.Value.Length), p = GlobalLock(h);
                Marshal.Copy(item.Value, 0, p, item.Value.Length); GlobalUnlock(h);
                ok &= SetClipboardData(item.Key, h) != IntPtr.Zero;
            }
            return ok;
        } finally { CloseClipboard(); }
    }
}
'@
