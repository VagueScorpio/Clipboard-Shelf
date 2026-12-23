# Opens and closes one window many times and compares the heap before and after,
# by block size. A leak shows as a size whose count rises with every round.
param([ValidateSet('panel', 'blanks', 'editor', 'settings')][string]$Window = 'blanks', [int]$Rounds = 300, [int]$Warm = 100)
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
Add-Type @'
using System; using System.Collections.Generic; using System.Linq; using System.Runtime.InteropServices; using System.Text;
public static class Heap {
    [StructLayout(LayoutKind.Sequential)] struct List { public UIntPtr size; public uint pid; public UIntPtr id; public uint flags; }
    [StructLayout(LayoutKind.Sequential)] struct Entry { public UIntPtr size; public IntPtr handle; public UIntPtr address; public UIntPtr block; public uint flags, locks, reserved, pid; public UIntPtr heap; }
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr CreateToolhelp32Snapshot(uint f, uint pid);
    [DllImport("kernel32")] static extern bool Heap32ListFirst(IntPtr s, ref List l);
    [DllImport("kernel32")] static extern bool Heap32ListNext(IntPtr s, ref List l);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
    [DllImport("ntdll")] static extern IntPtr RtlCreateQueryDebugBuffer(uint size, bool e);
    [DllImport("ntdll")] static extern int RtlQueryProcessDebugInformation(IntPtr pid, uint flags, IntPtr buffer);
    [DllImport("ntdll")] static extern int RtlDestroyQueryDebugBuffer(IntPtr b);
    [DllImport("kernel32")] static extern bool ReadProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, out IntPtr read);
    [DllImport("kernel32")] static extern bool Heap32First(ref Entry e, uint pid, UIntPtr id);
    [DllImport("kernel32")] static extern bool Heap32Next(ref Entry e);
    [DllImport("kernel32")] static extern uint GetLastError();
    [StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr b, ab; public uint ap, part; public IntPtr size; public uint state, protect, type; }
    [DllImport("kernel32")] static extern IntPtr VirtualQueryEx(IntPtr p, IntPtr a, out Info i, IntPtr n);
    // Private memory by region: where committed pages were added.
    public static Dictionary<long, long> Regions(IntPtr p) {
        var found = new Dictionary<long, long>(); long at = 0; Info i;
        while (VirtualQueryEx(p, (IntPtr)at, out i, (IntPtr)Marshal.SizeOf(typeof(Info))) != IntPtr.Zero) {
            if (i.state == 0x1000 && i.type == 0x20000) { long k = (long)i.ab, o; found.TryGetValue(k, out o); found[k] = o + (long)i.size; }
            at = (long)i.b + (long)i.size;
        }
        return found;
    }
    // Every used block: address and size. One query, which copies all heaps at once.
    public static Dictionary<long, long> Blocks(int pid) {
        var found = new Dictionary<long, long>();
        IntPtr buffer = RtlCreateQueryDebugBuffer(64u << 20, false);
        int status = RtlQueryProcessDebugInformation((IntPtr)pid, 0x04 | 0x10, buffer);
        if (status != 0) throw new Exception("Heap query failed: 0x" + status.ToString("x"));
        IntPtr heaps = Marshal.ReadIntPtr(buffer, 0x70); int count = Marshal.ReadInt32(heaps); int stride = Stride;
        for (int h = 0; h < count; h++) {
            IntPtr heap = heaps + 8 + h * stride;
            uint head = (ushort)Marshal.ReadInt16(heap, 12); int entries = Marshal.ReadInt32(heap, 36); IntPtr list = Marshal.ReadIntPtr(heap, 80);
            long address = 0;
            for (int e = 0; e < entries; e++) {
                IntPtr x = list + e * 32; long size = Marshal.ReadIntPtr(x).ToInt64(); int flags = (ushort)Marshal.ReadInt16(x, 8);
                if ((flags & 2) != 0) { address = Marshal.ReadIntPtr(x, 24).ToInt64() + head; continue; }
                if ((flags & 0xF1) != 0) found[address] = size;
                address += size;
            }
        }
        RtlDestroyQueryDebugBuffer(buffer);
        return found;
    }
    public static int Stride = 96;
    public static string Peek(IntPtr p, long at, int n) {
        var b = new byte[n]; IntPtr read; ReadProcessMemory(p, (IntPtr)at, b, (IntPtr)n, out read);
        return BitConverter.ToString(b).Replace("-", "").ToLower() + " " + new string(b.Select(x => x >= 32 && x < 127 ? (char)x : '.').ToArray());
    }
}
'@
$folder = New-TestFolder
[IO.File]::WriteAllText("$folder\snippets.json", '{"format":4,"settings":{},"snippets":[{"id":1,"data":{"title":"Sample","text":"Dear {name}, bye {date}","group":"Group","pinned":true,"has_blanks":true}}]}')
$p = Start-Process "$folder\ClipboardShelf.exe" '--tray' -PassThru; $h = $p.Handle
$zero = [IntPtr]::Zero
function Wait-For($Class, $There) { if (-not (Wait-Until { ([Shelf]::Find($Class) -ne $zero) -eq $There })) { throw "$Class did not change" } }
function One-Round {
    if ($Window -eq 'panel') {
        Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_OPEN; if (-not (Wait-Until { Test-PanelOpen })) { throw 'no panel' }
        Send-Shelf ([Shelf]::Panel()) $WM_CLOSE; if (-not (Wait-Until { Test-PanelGone })) { throw 'panel stays' }
        return
    }
    $class, $command = @{ blanks = 'ClipboardShelf.Fill', 16; editor = 'ClipboardShelf.Editor', 12; settings = 'ClipboardShelf.Settings', 19 }[$Window]
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $command; Wait-For $class $true
    Send-Shelf ([Shelf]::Find($class)) $WM_COMMAND $CANCEL; Wait-For $class $false
}
function Read-Now($Label) {
    $m = [Shelf]::Memory($h); $p.Refresh()
    "{0,-12} private WS {1,8:n0} KB, commit {2,8:n0} KB, handles {3}, GDI {4}, USER {5}" -f $Label, ($m.privateWs.ToUInt64() / 1KB), ($m.privateCommit.ToUInt64() / 1KB), $p.HandleCount, [Shelf]::Gdi($h), [Shelf]::User($h) | Out-Host
}
try {
    [void](Wait-Until { [Shelf]::Host() -ne $zero })
    if ($Window -ne 'panel') { Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_OPEN; [void](Wait-Until { Test-PanelOpen }) }
    foreach ($i in 1..$Warm) { One-Round }; Start-Sleep 1; Read-Now "After $Warm"
    $before = [Heap]::Blocks($p.Id); $rb = [Heap]::Regions($h); Read-Now 'Heap read'
    foreach ($i in 1..$Rounds) { One-Round }; Start-Sleep 1; Read-Now "After $($Warm + $Rounds)"
    $after = [Heap]::Blocks($p.Id); $ra = [Heap]::Regions($h)
    "Used blocks: $($before.Count) then $($after.Count), bytes $(($before.Values | Measure-Object -Sum).Sum) then $(($after.Values | Measure-Object -Sum).Sum)"
    $a = $before.Values | Group-Object -AsHashTable; $b = $after.Values | Group-Object -AsHashTable
    $b.Keys | ForEach-Object { [pscustomobject]@{ Size = $_; Before = @($a[$_]).Where({ $null -ne $_ }).Count; After = @($b[$_]).Count } } |
        Where-Object { $_.After - $_.Before -ge $Rounds / 10 } | Sort-Object { ($_.After - $_.Before) * $_.Size } -Descending | Select-Object -First 8 | ForEach-Object {
            "size $($_.Size): $($_.Before) then $($_.After)"; $size = $_.Size
            $new = $after.Keys.Where({ $after[$_] -eq $size -and -not $before.ContainsKey($_) })
            $new | Select-Object -Last 2 | ForEach-Object { "    $([Heap]::Peek($h, $_, [Math]::Min(96, $size)))" }
        }
    'Regions that grew:'
    $ra.Keys | Where-Object { $ra[$_] - $(if ($rb.ContainsKey($_)) { $rb[$_] } else { 0 }) -ge 8KB } | ForEach-Object { "  $($_.ToString('x')) $($rb[$_] / 1KB) KB then $($ra[$_] / 1KB) KB" }
} finally {
    if ([Shelf]::Host() -ne $zero) { if ([Shelf]::Panel() -ne $zero) { Send-Shelf ([Shelf]::Panel()) $WM_CLOSE; Start-Sleep -Milliseconds 200 }; Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_EXIT }
    if (-not $p.WaitForExit(3000)) { $p | Stop-Process -Force }
    Start-Sleep -Milliseconds 200; Remove-Item -Recurse -Force $folder
}
