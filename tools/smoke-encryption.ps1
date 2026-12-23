# Drives the real exe through encryption: turning it on and off, passwords,
# the recovery key and locking. It pastes into its own small test window.
# Leave the mouse and keyboard alone while it runs. With -Idle it only checks
# locking after a minute without use, which takes that long.
param([switch]$Idle)
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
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
    $text = [Shelf]::GetText([Shelf]::GetDlgItem([Shelf]::Box(), 0xFFFF))
    Send-Shelf ([Shelf]::Box()) $WM_COMMAND $Button; [void](Wait-Until { [Shelf]::Box() -eq $zero })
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

$entries = @(
    @{ id = 1; hotkey = 'Ctrl+Alt+F8'; data = @{ title = 'Zebra title'; text = "zebra text $([char]0x6F22)"; group = 'zebra group'; pinned = $false; has_blanks = $true } },
    @{ id = 2; hotkey = 'Ctrl+Alt+F6'; data = @{ title = 'Zebra letter'; text = 'Dear {name} zebra'; group = 'zebra group'; pinned = $true; has_blanks = $true } })
[IO.File]::WriteAllText("$folder\snippets.json", (@{ format = 4; settings = @{ lock_minutes = $(if ($Idle) { 1 } else { 10 }); keys = @{ open = 'Ctrl+Alt+F7' } }; snippets = $entries } | ConvertTo-Json -Depth 6))
[IO.File]::WriteAllText("$folder\snippets.damaged-20260101-000000.json", 'zebra from a damaged file')
try {
    if ($Idle) {
        Start-Shelf '--tray'; Open-Settings; [void](Turn-On); Answer-Prompt $OK; [void](Box-Says '*damaged*' $YES)
        Settings-Press $CANCEL; Start-Sleep 25; Search 'zebra'
        # Real use halfway must start the minute again.
        [void][Shelf]::SetForegroundWindow([Shelf]::Panel()); Start-Sleep -Milliseconds 200; Press @() 0x28; $start = Get-Date
        $cpu = $script:p.TotalProcessorTime
        Start-Sleep 45; $still = Test-PanelOpen
        $locked = Wait-Until { Test-PanelGone } 25000; $seconds = ((Get-Date) - $start).TotalSeconds; $script:p.Refresh()
        Check "Locks after one minute without use, not sooner ($([Math]::Round($seconds)) s, CPU $(($script:p.TotalProcessorTime - $cpu).TotalMilliseconds) ms)" ($still -and $locked -and $seconds -ge 59 -and $seconds -lt 66)
        Host-Command $CMD_OPEN; Start-Sleep -Milliseconds 500
        if ((Test-PanelOpen) -and -not (Test-Prompt)) { 'INFO  It was not locked. A key press or click closed the panel. Run this again.' }
        Check 'After that it asks for the password' (Wait-Prompt)
        Answer-Prompt $CANCEL; [void](Wait-NoPrompt)
        return
    }
    $exe2 = "$folder\ShelfPasteTarget.exe"
    Add-Type -OutputType WindowsApplication -OutputAssembly $exe2 -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System; using System.IO; using System.Windows.Forms;
static class P { [STAThread] static void Main(string[] a) {
  var f = new Form { Text = "Shelf paste target", Width = 500, Height = 300, StartPosition = FormStartPosition.CenterScreen };
  var t = new TextBox { Multiline = true, Dock = DockStyle.Fill, AcceptsReturn = true }; f.Controls.Add(t);
  f.Shown += (s, e) => { f.Activate(); t.Focus(); File.WriteAllText(a[0], f.Handle + " " + t.Handle); };
  Application.Run(f); } }
'@
    $target = Start-Process $exe2 "`"$folder\handles.txt`"" -PassThru
    [void](Wait-Until { (Test-Path "$folder\handles.txt") -and (Get-Item "$folder\handles.txt").Length -gt 0 })
    Start-Sleep -Milliseconds 300
    $form, $box = [IO.File]::ReadAllText("$folder\handles.txt").Split(' ') | ForEach-Object { [IntPtr][int64]$_ }

    # Turning it on.
    Start-Shelf '--tray'; To-Target; Press @($CTRL, $ALT) 0x77
    Check 'Encryption is off at first: a paste asks nothing' ((Pasted $entries[0].data.text) -and -not (Test-Prompt))
    Open-Settings
    Check 'Settings says so' ((Setting-Text 90) -like 'Encryption is off*' -and -not [Shelf]::IsWindowEnabled([Shelf]::GetDlgItem([Enc]::Settings(), $PASSWORD)))
    Settings-Press $ENCRYPT; [void](Wait-Prompt); Type-In 0 'short'; Type-In 1 'short'; Answer-Prompt $OK
    $short = Box-Says '*at least 8*'
    Type-In 0 $first; Type-In 1 'another password'; Answer-Prompt $OK
    Check 'A short password and two different ones are refused' ($short -and (Box-Says '*not the same*') -and (Test-Prompt))
    Answer-Prompt $CANCEL; [void](Wait-NoPrompt)
    [void](Turn-On); Answer-Prompt $CANCEL; [void](Wait-NoPrompt)
    Check 'Cancel at the recovery key changes nothing' ($null -eq (File-Json).vault -and (Setting-Text 90) -like 'Encryption is off*')
    $recovery = Turn-On
    # A key with half of its letters the widest there are. Real ones are narrower.
    $keyBox = [Shelf]::GetDlgItem([Enc]::Prompt(), $B1)
    [Shelf]::SetText($keyBox, ('W0M8-' * 7) + 'W0M8')
    $end = [Shelf]::SendMessageW($keyBox, 0xD6, [IntPtr]38, $zero).ToInt64() -band 0xFFFF
    Check "The whole recovery key is visible (last letter at $end of $([Enc]::Width($keyBox)))" ($end -gt 0 -and $end + 16 -lt [Enc]::Width($keyBox))
    Answer-Prompt $OK
    Check 'A recovery key is shown, and kept damaged files are offered for deletion' ($recovery -cmatch '^([0-9A-Z]{4}-){7}[0-9A-Z]{4}$' -and (Box-Says '*snippets.damaged-20260101-000000.json*' $YES))
    [void](Wait-Until { (Setting-Text 90) -like 'Encryption is on*' })
    Check 'No file in the folder has readable text' ((Everything) -notmatch '(?i)zebra' -and (Everything) -notlike "*$recovery*")
    $j = File-Json
    Check 'Hotkeys stay readable, everything else is sealed' ($j.snippets[0].hotkey -eq 'Ctrl+Alt+F8' -and $null -eq $j.snippets[0].data -and $j.snippets[0].sealed)
    Settings-Press $CANCEL; [void](Wait-Until { [Enc]::Settings() -eq $zero }); Search 'zebra letter'
    Check 'Search still works' ((Rows) -eq 1)
    Search ''; Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $DUPLICATE; Start-Sleep -Milliseconds 200; Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $DELETE; Start-Sleep -Milliseconds 200
    Check 'Changes stay encrypted in the file and the backup' ((Everything) -notmatch '(?i)zebra' -and @((File-Json).snippets).Count -eq 2)
    Close-Panel; To-Target; Press @($CTRL, $ALT) 0x77
    Check 'While unlocked, a hotkey pastes without asking' ((Pasted $entries[0].data.text) -and -not (Test-Prompt))
    Check 'Pasted text is kept out of clipboard history' (Wait-Until { [Windows.Forms.Clipboard]::ContainsData('ExcludeClipboardContentFromMonitorProcessing') })

    # Locking.
    Open-Panel; Lock-Now; Start-Sleep -Milliseconds 300
    $left = [Enc]::Count($script:p.Handle, 'zebra', $false), [Enc]::Count($script:p.Handle, 'ebra', $true), [Enc]::Count($script:p.Handle, $first, $false), [Enc]::Count($script:p.Handle, $first, $true)
    # Text that Windows' own boxes and the plain file left behind is counted, not judged.
    "INFO  Readable copies of text in memory after a lock: $($left[0]) and $($left[1])"
    Check 'No copy of the password is left in memory after a lock' (($left[2] + $left[3]) -eq 0)
    Check 'Lock closes the panel, and opening asks for the password' ($(Host-Command $CMD_OPEN; Wait-Prompt) -and (Test-PanelGone))
    Type-In 0 'wrong password'; Answer-Prompt $OK
    Check 'A wrong password is refused' ((Box-Says '*password is wrong*') -and (Test-Prompt) -and (Test-PanelGone))
    Check 'The right one opens the panel' ((Unlock $first) -and (Wait-Until { Test-PanelOpen }) -and (Rows) -eq 2)
    Close-Panel; Lock-Now; To-Target; Press @($CTRL, $ALT) 0x77
    $asked = Wait-Prompt; $front = [Shelf]::GetForegroundWindow() -eq [Enc]::Prompt(); Type-In 0 $first; Press @() $ENTER
    Check 'A snippet hotkey asks first, then pastes where the keys were pressed' ($asked -and $front -and (Pasted $entries[0].data.text) -and (Test-PanelGone))
    Lock-Now; To-Target; Press @($CTRL, $ALT) 0x75; [void](Unlock $first); Start-Sleep -Milliseconds 400; [Shelf]::keybd_event(0x41, 0, 0, [UIntPtr]::Zero); [Shelf]::keybd_event(0x41, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 100; Press @() $ENTER
    Check 'With blanks, the password comes first and the blanks next' (Pasted 'Dear a zebra')
    Lock-Now; Copy-Text 'zebra at the key press'; To-Target; Press @($CTRL, $ALT) 0x41; $asked = Wait-Prompt; Copy-Text 'copied later'
    [void](Unlock $first); [void](Wait-Until { @((File-Json).snippets).Count -eq 3 })
    Open-Panel; Search 'key press'; $found = Rows; Search 'copied later'
    Check 'Add from clipboard saves the text from the moment of the key press' ($asked -and $found -eq 1 -and (Rows) -eq 0)
    Search ''; Close-Panel; Lock-Now; Press @($CTRL, $ALT) 0x4E; [void](Unlock $first)
    Check 'New snippet asks first too' (Wait-Until { Test-Shown ([Shelf]::Editor()) })

    # Locking in the middle of work.
    [Shelf]::SetText((Editor-Item $TITLE), 'Half zebra'); [Shelf]::SetText((Editor-Item $TEXT), "not saved`r`nyet")
    Send-Shelf ([Shelf]::Host()) 0x2B1 7   # what Windows sends when it locks
    $closed = Wait-Until { (Test-PanelGone) -and [Shelf]::Editor() -eq $zero }
    Host-Command $CMD_OPEN; [void](Unlock $first); [void](Wait-Until { Test-Shown ([Shelf]::Editor()) })
    Check 'When Windows locks, unsaved typing is kept and comes back after unlocking' ($closed -and [Shelf]::GetText((Editor-Item $TITLE)) -ceq 'Half zebra' -and [Shelf]::GetText((Editor-Item $TEXT)) -ceq "not saved`r`nyet")
    Send-Shelf ([Shelf]::Editor()) $WM_COMMAND $CANCEL; [void](Wait-Until { [Shelf]::Box() -ne $zero }); Start-Sleep -Milliseconds 100
    Send-Shelf ([Shelf]::Host()) 0x218 4   # what Windows sends before sleep
    $closed = Wait-Until { (Test-PanelGone) -and [Shelf]::Box() -eq $zero }
    Host-Command $CMD_OPEN; [void](Unlock $first); [void](Wait-Until { Test-Shown ([Shelf]::Editor()) })
    Check 'Sleep locks even while a question is open' ($closed -and [Shelf]::GetText((Editor-Item $TITLE)) -ceq 'Half zebra')
    Send-Shelf ([Shelf]::Editor()) $WM_COMMAND $OK; [void](Wait-Until { [Shelf]::Editor() -eq $zero })
    Check 'The kept text can be saved' (@((File-Json).snippets).Count -eq 4 -and (Everything) -notmatch '(?i)zebra')

    # Passwords.
    Open-Settings; Settings-Press $PASSWORD; [void](Wait-Prompt); Type-In 0 'wrong password'; Type-In 1 $second; Type-In 2 $second; Answer-Prompt $OK
    Check 'Changing the password needs the old one' (Box-Says '*password is wrong*')
    Type-In 0 $first; Type-In 1 $second; Type-In 2 $second; Answer-Prompt $OK; [void](Wait-NoPrompt); Settings-Press $CANCEL; Start-Sleep -Milliseconds 200
    $same = [IO.File]::ReadAllText("$folder\snippets.json") -ceq [IO.File]::ReadAllText("$folder\snippets.json.bak")
    Close-Panel; Lock-Now; Host-Command $CMD_OPEN; [void](Wait-Prompt); Type-In 0 $first; Answer-Prompt $OK
    Check 'Then only the new one works, and no backup keeps the old one' ((Box-Says '*wrong*') -and (Unlock $second) -and (Wait-Until { Test-PanelOpen }) -and $same)
    Close-Panel; Lock-Now; Host-Command $CMD_OPEN; [void](Wait-Prompt); Answer-Prompt $OTHER; Start-Sleep -Milliseconds 300; Type-In 0 'ABCD-1234'; Answer-Prompt $OK
    $refused = Box-Says '*recovery key is wrong*'
    Type-In 0 $recovery.ToLower().Replace('-', ' '); Answer-Prompt $OK
    [void](Wait-Until { (Test-Prompt) -and [Shelf]::GetDlgItem([Enc]::Prompt(), $B1 + 1) -ne $zero } 5000); Start-Sleep -Milliseconds 100
    Type-In 0 $first; Type-In 1 $first; Answer-Prompt $OK; [void](Wait-NoPrompt)
    Check 'The recovery key opens it and lets you choose a new password' ($refused -and (Wait-Until { Test-PanelOpen }) -and (Rows) -eq 4)
    Host-Command $CMD_EXIT; [void]$script:p.WaitForExit(3000)

    # Open as needed.
    Start-Shelf; $asked = Wait-Prompt; Answer-Prompt $CANCEL
    Check 'Without the tray: asks at launch, and Cancel exits' ($asked -and $script:p.WaitForExit(3000) -and $script:p.ExitCode -eq 0)
    Start-Shelf; [void](Unlock $first); [void](Wait-Until { Test-PanelOpen })
    Send-Shelf ([Shelf]::Host()) 0x2B1 7
    Check 'Without the tray: a lock asks again at once' ((Wait-Until { Test-PanelGone }) -and (Wait-Prompt) -and -not $script:p.HasExited)
    Answer-Prompt $CANCEL; [void]$script:p.WaitForExit(3000)

    # A changed file.
    $good = [IO.File]::ReadAllText("$folder\snippets.json"); $at = $good.IndexOf('"sealed": "') + 60
    $flip = if ($good[$at] -eq '0') { '1' } else { '0' }; $bad = $good.Remove($at, 1).Insert($at, $flip)
    [IO.File]::WriteAllText("$folder\snippets.json", $bad); Start-Shelf; [void](Wait-Prompt); Type-In 0 $first; Answer-Prompt $OK
    Check 'A changed entry is noticed, the backup is used and the bad file kept' ((Box-Says '*changed or damaged*' $YES) -and (Wait-Until { Test-PanelOpen }) -and [IO.File]::ReadAllText((Get-ChildItem $folder 'snippets.damaged-*.json')[0].FullName) -ceq $bad)

    # Turning it off.
    $count = Rows
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $SETTINGS; [void](Wait-Until { Test-Shown ([Enc]::Settings()) }); Start-Sleep -Milliseconds 150
    Settings-Press $ENCRYPT; [void](Wait-Prompt); Type-In 0 $second; Answer-Prompt $OK; $refused = Box-Says '*wrong*'
    Type-In 0 $first; Answer-Prompt $OK; [void](Wait-NoPrompt); Start-Sleep -Milliseconds 200
    $j = File-Json
    Check 'Turning it off needs the password and brings back every snippet' ($refused -and $null -eq $j.vault -and @($j.snippets).Count -eq $count -and $j.snippets[0].data.text -ceq $entries[0].data.text -and $j.snippets[0].hotkey -eq 'Ctrl+Alt+F8')
    Settings-Press $CANCEL; Start-Sleep -Milliseconds 200; Send-Shelf ([Shelf]::Panel()) $WM_CLOSE; [void]$script:p.WaitForExit(3000)
    Start-Shelf
    Check 'After that, nothing asks for a password' ((Wait-Until { Test-PanelOpen }) -and -not (Test-Prompt))
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE; [void]$script:p.WaitForExit(3000)
} finally {
    foreach ($k in $CTRL, $ALT, $ENTER) { [Shelf]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
    if ([Shelf]::Host() -ne $zero) { Host-Command $CMD_EXIT }
    $script:p, $target | Where-Object { $_ -and -not $_.WaitForExit(1000) } | Stop-Process -Force
    "INFO  Clipboard put back: $([SavedClipboard]::Restore())"
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $folder
    if ($script:failed) { "$($script:failed) failed" } else { 'All passed' }
}
if ($script:failed) { exit 1 }
