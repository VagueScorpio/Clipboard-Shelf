# Drives the real exe through hotkeys and Settings with real key presses. It
# pastes into its own small test window. Leave the mouse and keyboard alone.
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Startup-Entry { (Get-ItemProperty $RunKey -Name ClipboardShelf -ErrorAction SilentlyContinue).ClipboardShelf }
if (Startup-Entry) { throw 'Start with Windows is on for Clipboard Shelf. Turn it off first, so this test does not remove it.' }
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Keys2 {
    [DllImport("user32")] public static extern bool RegisterHotKey(IntPtr w, int id, uint mods, uint key);
    [DllImport("user32")] public static extern bool UnregisterHotKey(IntPtr w, int id);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, IntPtr title);
    [DllImport("user32")] public static extern uint IsDlgButtonChecked(IntPtr w, int id);
    public static IntPtr Settings() { return FindWindowW("ClipboardShelf.Settings", IntPtr.Zero); }
}
'@
[SavedClipboard]::Save()
$script:failed = 0
$folder = New-TestFolder
$script:p = $null; $target = $null
$CTRL = 0x11; $ALT = 0x12; $SHIFT = 0x10
$HOTKEY = 28; $SETTINGS = 19
$S_TRAY = 30; $S_STARTUP = 31; $S_PASTE = 33; $S_COPY = 34; $S_RESTORE = 35; $S_DEFAULTS = 38; $S_KEYS = 50
$zero = [IntPtr]::Zero
function Check($Name, $Ok) { if ($Ok) { "PASS  $Name" } else { "FAIL  $Name"; $script:failed++ } }
function Start-Shelf($Arguments) {
    $script:p = if ($Arguments) { Start-Process "$folder\ClipboardShelf.exe" $Arguments -PassThru } else { Start-Process "$folder\ClipboardShelf.exe" -PassThru }
    [void]$script:p.Handle
    [void](Wait-Until { [Shelf]::Host() -ne $zero })
    Start-Sleep -Milliseconds 250
}
function Press($Modifiers, $Key) {
    foreach ($m in $Modifiers) { [Shelf]::keybd_event($m, 0, 0, [UIntPtr]::Zero) }
    [Shelf]::keybd_event($Key, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30
    [Shelf]::keybd_event($Key, 0, 2, [UIntPtr]::Zero)
    foreach ($m in $Modifiers) { [Shelf]::keybd_event($m, 0, 2, [UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 150
}
function Click-Box($Window, $Id) {
    $c = [Shelf]::GetDlgItem($Window, $Id)
    Send-Shelf $c 0x201 1; Send-Shelf $c 0x202; Start-Sleep -Milliseconds 100
}
function Click($Window, $Id) { [void][Shelf]::SendMessageW([Shelf]::GetDlgItem($Window, $Id), 0xF5, $zero, $zero) }
function Box-Text($Window, $Id) { [Shelf]::GetText([Shelf]::GetDlgItem($Window, $Id)) }
function Host-Command($Id) { Send-Shelf ([Shelf]::Host()) $WM_COMMAND $Id }
function Open-Settings { Host-Command 102; [void](Wait-Until { [Keys2]::Settings() -ne $zero -and [Shelf]::IsWindowVisible([Keys2]::Settings()) }); Start-Sleep -Milliseconds 150 }
function Save-Settings { Send-Shelf ([Keys2]::Settings()) $WM_COMMAND $OK; [void](Wait-Until { [Keys2]::Settings() -eq $zero }) }
function Close-Panel { Send-Shelf ([Shelf]::Panel()) $WM_CLOSE; [void](Wait-Until { Test-PanelGone }) }
function Test-Box { [Shelf]::Box() -ne $zero }
function Dismiss { $seen = Wait-Until { Test-Box } 2000; Send-Shelf ([Shelf]::Box()) $WM_COMMAND $DISMISS; [void](Wait-Until { -not (Test-Box) }); $seen }
function File-Json { [IO.File]::ReadAllText("$folder\snippets.json") | ConvertFrom-Json }
function To-Target { [Shelf]::SetText($box, ''); [void][Shelf]::SetForegroundWindow($form); Start-Sleep -Milliseconds 150 }
function Select-Only($Text) { [Shelf]::SetText([Shelf]::GetDlgItem([Shelf]::Panel(), $SEARCH), $Text); Start-Sleep -Milliseconds 50 }

Write-Snippets $folder @(
    @{ title = 'Alpha'; text = 'first text'; group = ''; pinned = $false },
    @{ title = 'Beta'; text = "two`r`nlines"; group = ''; pinned = $false })
# Other programs may own the default Ctrl+Alt+Space, so the test uses F7.
$json = [IO.File]::ReadAllText("$folder\snippets.json") | ConvertFrom-Json
$json.format = 2
$json | Add-Member settings @{ keys = @{ open = "Ctrl+Alt+F7" } }
[IO.File]::WriteAllText("$folder\snippets.json", ($json | ConvertTo-Json -Depth 6))
[void][Keys2]::UnregisterHotKey($zero, 1)
$spaceIsFree = [Keys2]::RegisterHotKey($zero, 2, 3, 0x20); [void][Keys2]::UnregisterHotKey($zero, 2)
"INFO  Ctrl+Alt+Space is free on this PC: $spaceIsFree"
try {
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

    # Hotkeys for the panel.
    Start-Shelf '--tray'; To-Target
    Press @($CTRL, $ALT) 0x76
    Check 'The open hotkey opens the panel from another program' ((Wait-Until { Test-PanelOpen }) -and [Shelf]::GetForegroundWindow() -eq [Shelf]::Panel())
    Press @() 0x1B
    Check 'Esc closes it' (Wait-Until { Test-PanelGone })
    To-Target; Press @($CTRL, $ALT) 0x4E
    Check 'Ctrl+Alt+N opens a blank snippet' ((Wait-Until { [Shelf]::Editor() -ne $zero }) -and (Box-Text ([Shelf]::Editor()) $TEXT) -eq '')
    Press @() 0x1B; [void](Wait-Until { [Shelf]::Editor() -eq $zero })

    # Keys inside the panel.
    Select-Only 'alpha'
    Press @($CTRL) 0x50
    Check 'Ctrl+P pins the snippet' ((File-Json).snippets[0].data.pinned)
    Check 'Saving writes the new format and keeps every snippet' ((File-Json).format -eq 4 -and @((File-Json).snippets).Count -eq 2)
    Press @($CTRL) 0x50
    Press @($CTRL) 0x44
    Check 'Ctrl+D deletes it' (@((File-Json).snippets).Count -eq 1)
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $UNDO; Start-Sleep -Milliseconds 200
    Select-Only 'alpha'; Press @($CTRL) 0x45
    Check 'Ctrl+E edits it' (Wait-Until { [Shelf]::Editor() -ne $zero })

    # A hotkey for one snippet.
    $editor = [Shelf]::Editor()
    Click-Box $editor $HOTKEY
    Press @() 0x51
    Check 'A plain letter is refused with a reason' ((Dismiss) -and (Box-Text $editor $HOTKEY) -eq 'None')
    Press @($CTRL) 0x56
    Check 'Ctrl+V is refused' ((Dismiss) -and (Box-Text $editor $HOTKEY) -eq 'None')
    Press @($CTRL, $ALT) 0x76
    Check 'Keys of another action are refused and do not run it' ((Dismiss) -and (Box-Text $editor $HOTKEY) -eq 'None')
    [void][Keys2]::RegisterHotKey($zero, 1, 3, 0x78)   # another program owns Ctrl+Alt+F9
    Press @($CTRL, $ALT) 0x78
    Check "Keys of another program go to that program and the box stays empty" (-not (Test-Box) -and (Box-Text $editor $HOTKEY) -eq "None")
    Press @($CTRL, $ALT) 0x77
    Check 'Free keys are accepted' ((Box-Text $editor $HOTKEY) -eq 'Ctrl+Alt+F8')
    Press @($CTRL, $ALT) 0x78
    Press @($CTRL) 0x56
    Check "A refused change keeps the old keys" ((Dismiss) -and (Box-Text $editor $HOTKEY) -eq 'Ctrl+Alt+F8')
    Send-Shelf $editor $WM_COMMAND $OK; [void](Wait-Until { [Shelf]::Editor() -eq $zero })
    Check 'The hotkey is saved' ((File-Json).snippets[0].hotkey -eq 'Ctrl+Alt+F8')
    $back = Wait-Until { [Shelf]::GetForegroundWindow() -eq [Shelf]::Panel() }
    Check "After saving, the panel is active with the search box ready" ($back -and [Shelf]::Focus([Shelf]::Panel()) -eq [Shelf]::GetDlgItem([Shelf]::Panel(), $SEARCH))
    Select-Only "beta"; Press @($CTRL) 0x45; [void](Wait-Until { [Shelf]::Editor() -ne $zero } 2000); $editor = [Shelf]::Editor(); Click-Box $editor $HOTKEY
    Press @($CTRL, $ALT) 0x77
    Check 'Keys of another snippet are refused' ((Dismiss) -and (Box-Text $editor $HOTKEY) -eq 'None')
    Send-Shelf $editor $WM_CLOSE; [void](Wait-Until { [Shelf]::Editor() -eq $zero })
    Close-Panel

    To-Target
    foreach ($i in 1..10) { Press @($CTRL, $ALT) 0x77; [void](Wait-Until { [Shelf]::GetText($box).Length -ge 10 * $i } 2500) }
    Check 'The snippet hotkey pastes ten times, once each, without the panel' ([Shelf]::GetText($box) -ceq ('first text' * 10) -and (Test-PanelGone))
    To-Target
    [Shelf]::keybd_event($CTRL, 0, 0, [UIntPtr]::Zero); [Shelf]::keybd_event($ALT, 0, 0, [UIntPtr]::Zero)
    [Shelf]::keybd_event(0x77, 0, 0, [UIntPtr]::Zero); [Shelf]::keybd_event(0x77, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 500; $early = [Shelf]::GetText($box)
    [Shelf]::keybd_event($ALT, 0, 2, [UIntPtr]::Zero); [Shelf]::keybd_event($CTRL, 0, 2, [UIntPtr]::Zero)
    Check 'It waits until Ctrl and Alt are released' ($early -eq '' -and (Wait-Until { [Shelf]::GetText($box) -ceq 'first text' }))
    To-Target; Host-Command 103; Start-Sleep -Milliseconds 100; Press @($CTRL, $ALT) 0x77; Start-Sleep -Milliseconds 400
    $quiet = [Shelf]::GetText($box) -eq ''
    Host-Command 103; Start-Sleep -Milliseconds 100; Press @($CTRL, $ALT) 0x77
    Check 'Pause stops the hotkeys and resume brings them back' ($quiet -and (Wait-Until { [Shelf]::GetText($box) -ceq 'first text' }))

    # Settings.
    Open-Settings; $s = [Keys2]::Settings()
    Check 'Settings shows that the app is in the tray, with Start with Windows off' ([Keys2]::IsDlgButtonChecked($s, $S_TRAY) -eq 1 -and [Keys2]::IsDlgButtonChecked($s, $S_STARTUP) -eq 0)
    $first = Box-Text $s $S_KEYS
    Click-Box $s ($S_KEYS + 3); Press @($CTRL, $SHIFT) 0x45
    Click-Box $s $S_KEYS; Press @() 0x08
    Check 'Boxes show, change and clear keys' ($first -eq "Ctrl+Alt+F7" -and (Box-Text $s ($S_KEYS + 3)) -eq 'Ctrl+Shift+E' -and (Box-Text $s $S_KEYS) -eq 'None')
    Click $s $S_RESTORE; Click $s $S_STARTUP; Save-Settings
    $j = File-Json
    Check 'Settings are saved' ($j.settings.stay_in_tray -and $j.settings.restore_clipboard -and $null -eq $j.settings.keys.open -and $j.settings.keys.edit -eq 'Ctrl+Shift+E')
    Check 'Start with Windows writes its entry' ((Startup-Entry) -eq "`"$folder\ClipboardShelf.exe`" --tray")
    Close-Panel; To-Target; Press @($CTRL, $ALT) 0x76; Start-Sleep -Milliseconds 300
    Check 'The cleared hotkey no longer works' (Test-PanelGone)
    Open-Settings; $s = [Keys2]::Settings(); Send-Shelf $s $WM_COMMAND $S_DEFAULTS
    $told = if ($spaceIsFree) { Start-Sleep -Milliseconds 200; -not (Test-Box) } else { Dismiss }
    Click $s $S_STARTUP
    $expected = if ($spaceIsFree) { "Ctrl+Alt+Space" } else { "None" }
    Check "Default keys come back, and a taken one is reported" ($told -and (Box-Text $s $S_KEYS) -eq $expected -and (Box-Text $s ($S_KEYS + 3)) -eq 'Ctrl+E')
    Save-Settings; Close-Panel
    Check 'Turning Start with Windows off removes the entry' ($null -eq (Startup-Entry))

    # Putting the earlier clipboard text back.
    [Windows.Forms.Clipboard]::SetText('earlier text'); To-Target; Press @($CTRL, $ALT) 0x77
    $pasted = Wait-Until { [Shelf]::GetText($box) -ceq 'first text' }
    Check 'The earlier clipboard text comes back after a paste' ($pasted -and (Wait-Until { [Windows.Forms.Clipboard]::GetText() -ceq 'earlier text' } 3000))
    $d = New-Object Windows.Forms.DataObject; $d.SetText('made-up secret'); $d.SetData('ExcludeClipboardContentFromMonitorProcessing', (New-Object IO.MemoryStream (,[byte[]](1, 0, 0, 0))))
    [Windows.Forms.Clipboard]::SetDataObject($d, $true); To-Target; Press @($CTRL, $ALT) 0x77
    [void](Wait-Until { [Shelf]::GetText($box) -ceq 'first text' })
    # Reads look empty while another program has the clipboard, so try again.
    Check 'Text kept out of clipboard history stays out when it comes back' (Wait-Until { [Windows.Forms.Clipboard]::GetText() -ceq 'made-up secret' -and [Windows.Forms.Clipboard]::ContainsData('ExcludeClipboardContentFromMonitorProcessing') } 3000)
    To-Target; Press @($CTRL, $ALT) 0x77; [void](Wait-Until { [Shelf]::GetText($box) -ceq 'first text' })
    [Windows.Forms.Clipboard]::SetText('copied since'); Start-Sleep -Milliseconds 1500
    Check 'Anything you copy meanwhile is left alone' (Wait-Until { [Windows.Forms.Clipboard]::GetText() -ceq 'copied since' })

    # Copy only.
    Open-Settings; Click ([Keys2]::Settings()) $S_COPY; Save-Settings
    Check 'With copy only, the panel button says Copy' ((Box-Text ([Shelf]::Panel()) $PASTE) -eq '&Copy')
    Close-Panel; To-Target; Press @($CTRL, $ALT) 0x77; Start-Sleep -Milliseconds 700
    Check 'With copy only, the hotkey copies and does not paste' (Wait-Until { [Windows.Forms.Clipboard]::GetText() -ceq 'first text' -and [Shelf]::GetText($box) -eq '' })

    # Leaving and entering tray mode.
    Open-Settings; Click ([Keys2]::Settings()) $S_TRAY; Save-Settings
    Check 'Turning the tray off removes the icon and keeps the panel' ((Wait-Until { -not [Shelf]::HasIcon([Shelf]::Host()) }) -and (Test-PanelOpen))
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
    Check 'Closing the panel now exits' ($script:p.WaitForExit(3000))
    Start-Shelf; [void](Wait-Until { Test-PanelOpen })
    Check 'A normal start without the setting has no icon' (-not [Shelf]::HasIcon([Shelf]::Host()))
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $SETTINGS; [void](Wait-Until { [Keys2]::Settings() -ne $zero }); Start-Sleep -Milliseconds 150
    Click ([Keys2]::Settings()) $S_TRAY; Save-Settings
    Check 'Turning the tray on adds the icon at once' (Wait-Until { [Shelf]::HasIcon([Shelf]::Host()) })
    Close-Panel
    Host-Command $CMD_EXIT; [void]$script:p.WaitForExit(3000)
    Start-Shelf; [void](Wait-Until { Test-PanelOpen })
    Check 'After that, a normal start opens the panel and stays in the tray' ((Wait-Until { [Shelf]::HasIcon([Shelf]::Host()) }) -and (Test-PanelOpen))
    Close-Panel; Host-Command $CMD_EXIT; [void]$script:p.WaitForExit(3000)
    [IO.File]::WriteAllText("$folder\snippets.json", 'damaged'); [void](Remove-Item "$folder\snippets.json.bak" -ErrorAction SilentlyContinue)
    Start-Shelf '--tray'
    Check 'A damaged file at Windows start: no question, no change' (-not (Test-Box) -and [IO.File]::ReadAllText("$folder\snippets.json") -eq 'damaged')
} finally {
    foreach ($k in $CTRL, $ALT, $SHIFT) { [Shelf]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
    [void][Keys2]::UnregisterHotKey($zero, 1)
    if ([Shelf]::Host() -ne $zero) { Host-Command $CMD_EXIT }
    $script:p, $target | Where-Object { $_ -and -not $_.WaitForExit(1000) } | Stop-Process -Force
    if (Startup-Entry) { Remove-ItemProperty $RunKey -Name ClipboardShelf }
    "INFO  Clipboard put back: $([SavedClipboard]::Restore())"
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $folder
}
if ($script:failed) { "$($script:failed) failed"; exit 1 } else { 'All passed' }
