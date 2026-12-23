# Shared by the scripts that press buttons, type passwords and read message boxes.
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Enc {
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, IntPtr title);
    public static IntPtr Prompt() { return FindWindowW("ClipboardShelf.Prompt", IntPtr.Zero); }
    public static IntPtr Settings() { return FindWindowW("ClipboardShelf.Settings", IntPtr.Zero); }
    [StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr b, ab; public uint ap, part; public IntPtr size; public uint state, protect, type; }
    [DllImport("kernel32")] static extern IntPtr VirtualQueryEx(IntPtr p, IntPtr a, out Info i, IntPtr n);
    [DllImport("kernel32")] static extern bool ReadProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, out IntPtr read);
    [StructLayout(LayoutKind.Sequential)] struct Area { public int l, t, r, b; }
    [DllImport("user32")] static extern bool GetClientRect(IntPtr w, out Area a);
    public static int Width(IntPtr w) { Area a; GetClientRect(w, out a); return a.r; }
    // Counts how often a text is in the private memory of a process.
    public static int Count(IntPtr p, string text, bool wide) {
        byte[] want = wide ? Encoding.Unicode.GetBytes(text) : Encoding.UTF8.GetBytes(text); int found = 0; long at = 0; Info i;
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
}
'@
[SavedClipboard]::Save()
$script:failed = 0
$folder = New-TestFolder
$script:p = $null; $target = $null
$CTRL = 0x11; $ALT = 0x12; $ENTER = 0x0D
$LOCK = 105; $SETTINGS = 19; $OTHER = 81; $B1 = 86; $ENCRYPT = 91; $PASSWORD = 92; $MINUTES = 94
$zero = [IntPtr]::Zero
$first = 'made-up password'; $second = "sm$([char]0xF6)rre 2nd one"
function Check($Name, $Ok) { if ($Ok) { "PASS  $Name" } else { "FAIL  $Name"; $script:failed++ } }
function Start-Shelf($Arguments) {
    $script:p = if ($Arguments) { Start-Process "$folder\ClipboardShelf.exe" $Arguments -PassThru } else { Start-Process "$folder\ClipboardShelf.exe" -PassThru }
    [void]$script:p.Handle
    [void](Wait-Until { [Shelf]::Host() -ne $zero }); Start-Sleep -Milliseconds 250
}
function Press($Modifiers, $Key) {
    foreach ($m in $Modifiers) { [Shelf]::keybd_event($m, 0, 0, [UIntPtr]::Zero) }
    [Shelf]::keybd_event($Key, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30
    [Shelf]::keybd_event($Key, 0, 2, [UIntPtr]::Zero)
    foreach ($m in $Modifiers) { [Shelf]::keybd_event($m, 0, 2, [UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 150
}
function Test-Shown($Window) { $Window -ne $zero -and [Shelf]::IsWindowVisible($Window) }
function Host-Command($Id) { Send-Shelf ([Shelf]::Host()) $WM_COMMAND $Id; Start-Sleep -Milliseconds 200 }
function Test-Prompt { Test-Shown ([Enc]::Prompt()) }
function Wait-Prompt { $seen = Wait-Until { Test-Prompt } 3000; Start-Sleep -Milliseconds 100; $seen }
function Wait-NoPrompt { Wait-Until { -not (Test-Prompt) } 5000 }
function Type-In($At, $Text) { [Shelf]::SetText([Shelf]::GetDlgItem([Enc]::Prompt(), $B1 + $At), $Text) }
function Answer-Prompt($Button) { Send-Shelf ([Enc]::Prompt()) $WM_COMMAND $Button }
function Unlock($Password) { [void](Wait-Prompt); Type-In 0 $Password; Answer-Prompt $OK; Wait-NoPrompt }
function Box-Says($Pattern, $Button = $DISMISS) {
    if (-not (Wait-Until { [Shelf]::Box() -ne $zero } 5000)) { return $false }
    Start-Sleep -Milliseconds 100
    $shown = [Shelf]::Box(); $text = [Shelf]::GetText([Shelf]::GetDlgItem($shown, 0xFFFF))
    # The next box may follow at once, so wait for this one only.
    Send-Shelf $shown $WM_COMMAND $Button; [void](Wait-Until { [Shelf]::Box() -ne $shown })
    $text -like $Pattern
}
function Open-Panel { Host-Command $CMD_OPEN; [void](Wait-Until { Test-PanelOpen }); Start-Sleep -Milliseconds 100 }
function Close-Panel { Send-Shelf ([Shelf]::Panel()) $WM_CLOSE; [void](Wait-Until { Test-PanelGone }) }
function Open-Settings { Host-Command 102; [void](Wait-Until { Test-Shown ([Enc]::Settings()) }); Start-Sleep -Milliseconds 150 }
function Setting-Text($Id) { [Shelf]::GetText([Shelf]::GetDlgItem([Enc]::Settings(), $Id)) }
function Settings-Press($Id) { Send-Shelf ([Enc]::Settings()) $WM_COMMAND $Id }
function Lock-Now { Host-Command $LOCK; [void](Wait-Until { Test-PanelGone }) }
function Everything { (Get-ChildItem $folder -File | Where-Object { $_.Extension -ne '.exe' -and $_.Name -ne 'handles.txt' } | ForEach-Object { [IO.File]::ReadAllText($_.FullName) }) -join "`n" }
function File-Json { [IO.File]::ReadAllText("$folder\snippets.json") | ConvertFrom-Json }
function Copy-Text($Text) { [Windows.Forms.Clipboard]::SetDataObject($Text, $true, 20, 50); Start-Sleep -Milliseconds 150 }
function To-Target { [Shelf]::SetText($box, ''); [void][Shelf]::SetForegroundWindow($form); Start-Sleep -Milliseconds 150 }
function Pasted($Text) { Wait-Until { [Shelf]::GetText($box) -ceq $Text } 4000 }
function Rows { [Shelf]::SendMessageW([Shelf]::GetDlgItem([Shelf]::Panel(), $LIST), 0x1004, $zero, $zero).ToInt64() }
function Search($Text) { [Shelf]::SetText([Shelf]::GetDlgItem([Shelf]::Panel(), $SEARCH), $Text); Start-Sleep -Milliseconds 50 }
function Editor-Item($Id) { [Shelf]::GetDlgItem([Shelf]::Editor(), $Id) }
function Turn-On {
    Settings-Press $ENCRYPT; [void](Wait-Prompt); Type-In 0 $first; Type-In 1 $first; Answer-Prompt $OK
    [void](Wait-Until { (Test-Prompt) -and [Shelf]::GetText([Shelf]::GetDlgItem([Enc]::Prompt(), $B1)) -like '????-*' } 5000)
    [Shelf]::GetText([Shelf]::GetDlgItem([Enc]::Prompt(), $B1))
}

