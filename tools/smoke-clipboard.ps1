# Drives the real exe through adding from the clipboard, fill-in blanks and
# groups, with real key presses. It pastes into its own small test window.
# Leave the mouse and keyboard alone while it runs.
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Fill {
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, IntPtr title);
    [DllImport("user32")] public static extern uint IsDlgButtonChecked(IntPtr w, int id);
    public static IntPtr Window() { return FindWindowW("ClipboardShelf.Fill", IntPtr.Zero); }
}
'@
[SavedClipboard]::Save()
$script:failed = 0
$folder = New-TestFolder
$script:p = $null; $target = $null
$CTRL = 0x11; $ALT = 0x12; $ENTER = 0x0D; $ESC = 0x1B
$ADD_CLIPBOARD = 62; $GROUPS = 63; $BLANKS = 65; $F_LABEL = 70; $F_VALUE = 71; $F_BACK = 72
$zero = [IntPtr]::Zero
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
function Item($Id) { [Shelf]::GetDlgItem([Shelf]::Panel(), $Id) }
function Rows { [Shelf]::SendMessageW((Item $LIST), 0x1004, $zero, $zero).ToInt64() }
function Search($Text) { [Shelf]::SetText((Item $SEARCH), $Text); Start-Sleep -Milliseconds 50 }
function Command($Id) { Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $Id; Start-Sleep -Milliseconds 150 }
function Host-Command($Id) { Send-Shelf ([Shelf]::Host()) $WM_COMMAND $Id; Start-Sleep -Milliseconds 250 }
function Open-Panel { Host-Command $CMD_OPEN; [void](Wait-Until { Test-PanelOpen }); Start-Sleep -Milliseconds 100 }
function Close-Panel { Send-Shelf ([Shelf]::Panel()) $WM_CLOSE; [void](Wait-Until { Test-PanelGone }) }
function Pick-Group($Row) {
    [void][Shelf]::SendMessageW((Item $GROUPS), 0x14E, [IntPtr]$Row, $zero)
    [void][Shelf]::SendMessageW([Shelf]::Panel(), $WM_COMMAND, [IntPtr]((1 -shl 16) -bor $GROUPS), (Item $GROUPS))
}
function Group-Text { [Shelf]::GetText((Item $GROUPS)) }
function Test-Fill { $f = [Fill]::Window(); $f -ne $zero -and [Shelf]::IsWindowVisible($f) }
function Fill-Text($Id) { [Shelf]::GetText([Shelf]::GetDlgItem([Fill]::Window(), $Id)) }
function Fill-Type($Text) { [Shelf]::SetText([Shelf]::GetDlgItem([Fill]::Window(), $F_VALUE), $Text) }
function Fill-Press($Id) { Send-Shelf ([Fill]::Window()) $WM_COMMAND $Id; Start-Sleep -Milliseconds 120 }
function Editor-Field($Id) { [Shelf]::GetText([Shelf]::GetDlgItem([Shelf]::Editor(), $Id)) }
function Box-Says($Pattern) {
    if (-not (Wait-Until { [Shelf]::Box() -ne $zero } 2500)) { return $false }
    Start-Sleep -Milliseconds 100
    $text = [Shelf]::GetText([Shelf]::GetDlgItem([Shelf]::Box(), 0xFFFF))
    Send-Shelf ([Shelf]::Box()) $WM_COMMAND $DISMISS; [void](Wait-Until { [Shelf]::Box() -eq $zero })
    $text -like $Pattern
}
# Reads and writes can fail while clipboard history looks at a new copy.
function Copy-Text($Text) { [Windows.Forms.Clipboard]::SetDataObject($Text, $true, 20, 50); Start-Sleep -Milliseconds 150 }
function Copy-Marked($Mark, [byte[]]$Bytes) {
    $d = New-Object Windows.Forms.DataObject; $d.SetText("made-up $Mark $($Bytes[0])")
    $d.SetData($Mark, (New-Object IO.MemoryStream (,$Bytes)))
    [Windows.Forms.Clipboard]::SetDataObject($d, $true, 20, 50); Start-Sleep -Milliseconds 150
}
# The list keeps its message for an empty list as wide text in its own memory.
function Was-Told($Text) { [Shelf]::Count($script:p.Handle, $Text, $true) -gt 0 }
function To-Target { [Shelf]::SetText($box, ''); [void][Shelf]::SetForegroundWindow($form); Start-Sleep -Milliseconds 150 }
function Pasted($Text) { Wait-Until { [Shelf]::GetText($box) -ceq $Text } 3000 }
$today = (Get-Date).ToString('d')
$smile = [char]::ConvertFromUtf32(0x1F600)

$entries = @(
    @{ id = 1; hotkey = 'Ctrl+Alt+F8'; data = @{ title = 'Letter'; text = "Dear {name},`r`non {date}. Bye {Name} {{name}}"; group = 'Work'; pinned = $false; has_blanks = $true } },
    @{ id = 2; hotkey = 'Ctrl+Alt+F7'; data = @{ title = 'Code'; text = 'f {name} {{name}}'; group = 'work'; pinned = $false; has_blanks = $false } },
    @{ id = 3; hotkey = 'Ctrl+Alt+F6'; data = @{ title = 'Escaped'; text = 'only {{name}} {x: 1}'; group = 'Email'; pinned = $false; has_blanks = $true } },
    @{ id = 4; data = @{ title = 'Loose'; text = 'no group'; group = ''; pinned = $false; has_blanks = $true } })
[IO.File]::WriteAllText("$folder\snippets.json", (@{ format = 3; settings = @{ keys = @{ open = $null } }; snippets = $entries } | ConvertTo-Json -Depth 6))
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
    Start-Shelf '--tray'

    # Add from clipboard, with the panel closed.
    $copied = "`r`n   First $smile line {name}`t`r`n  second`nthird  "
    Copy-Text $copied; To-Target; Press @($CTRL, $ALT) 0x41
    [void](Wait-Until { (Read-Snippets $folder).Count -eq 5 })
    $s = Read-Snippets $folder
    Check 'The hotkey saves the clipboard text exactly, without a window' ($s.Count -eq 5 -and $s[4].text -ceq $copied -and (Test-PanelGone) -and [Shelf]::GetForegroundWindow() -eq $form)
    Check 'Title from the first line with text, group Inbox, no blanks' ($s[4].title -ceq "First $smile line {name}" -and $s[4].group -ceq 'Inbox' -and -not $s[4].has_blanks)
    Press @($CTRL, $ALT) 0x41; Host-Command 101
    Check 'The same text is not added twice' ((Read-Snippets $folder).Count -eq 5)
    Copy-Text 'from the tray menu'; Host-Command 101
    Check 'The tray menu adds too' (Wait-Until { (Read-Snippets $folder)[-1].text -ceq 'from the tray menu' })

    # What must not be saved. The button answers with a message box.
    Open-Panel; $before = [IO.File]::ReadAllText("$folder\snippets.json")
    Command $ADD_CLIPBOARD
    Check 'Duplicate: names the snippet that has the text' (Box-Says '*already saved as "from the tray menu"*')
    Copy-Text "  `r`n`t "; Command $ADD_CLIPBOARD
    Check 'Only blank space: says there is no text' (Box-Says '*no text*')
    [Windows.Forms.Clipboard]::Clear(); Start-Sleep -Milliseconds 150; Command $ADD_CLIPBOARD
    Check 'Empty clipboard: says there is no text' (Box-Says '*no text*')
    $picture = New-Object Drawing.Bitmap 4, 4; [Windows.Forms.Clipboard]::SetDataObject($picture, $true, 20, 50); Start-Sleep -Milliseconds 150; Command $ADD_CLIPBOARD
    Check 'A picture: says there is no text' (Box-Says '*no text*')
    Copy-Marked 'ExcludeClipboardContentFromMonitorProcessing' (1, 0, 0, 0); Command $ADD_CLIPBOARD
    Check 'Marked private by a password manager: refused with the reason' (Box-Says '*private*')
    Copy-Marked 'CanIncludeInClipboardHistory' (0, 0, 0, 0); Command $ADD_CLIPBOARD
    Check 'Kept out of clipboard history: refused' (Box-Says '*private*')
    Copy-Marked 'Clipboard Viewer Ignore' (1, 0, 0, 0); Command $ADD_CLIPBOARD
    Check 'The older mark: refused' (Box-Says '*private*')
    Copy-Text 'while locked'
    [void][Shelf]::OpenClipboard($zero); Command $ADD_CLIPBOARD; $told = Box-Says '*another program is using the clipboard*'; [void][Shelf]::CloseClipboard()
    Check 'Clipboard held by another program: reported' $told
    Check 'None of these changed the file' ([IO.File]::ReadAllText("$folder\snippets.json") -ceq $before)
    Copy-Marked 'CanIncludeInClipboardHistory' (1, 0, 0, 0); $early = Was-Told 'Nothing matches your search.'; Search 'zzz'
    Check 'No match: the list says so instead of offering Add' (-not $early -and (Wait-Until { Was-Told 'Nothing matches your search.' }) -and -not (Was-Told 'Nothing here.'))
    Command $ADD_CLIPBOARD
    Check 'Allowed in clipboard history: added, and shown although the search hid it' ((Read-Snippets $folder).Count -eq 7 -and (Rows) -eq 7 -and [Shelf]::Box() -eq $zero)
    Copy-Text 'while editing'; Command $EDIT; [void](Wait-Until { [Shelf]::Editor() -ne $zero })
    [Shelf]::SetText([Shelf]::GetDlgItem([Shelf]::Editor(), $TITLE), 'Half done'); Press @($CTRL, $ALT) 0x41
    $kept = (Editor-Field $TITLE) -ceq 'Half done' -and (Read-Snippets $folder).Count -eq 8
    Send-Shelf ([Shelf]::Editor()) $WM_COMMAND $OK; [void](Wait-Until { [Shelf]::Editor() -eq $zero })
    $s = Read-Snippets $folder
    Check 'Adding while the editor is open keeps both changes' ($kept -and $s.Count -eq 8 -and $s[7].text -ceq 'while editing' -and @($s | Where-Object { $_.title -ceq 'Half done' }).Count -eq 1)

    # Groups.
    Search ''; Pick-Group 3
    Check 'The group list joins Work and work, and shows only that group' ((Group-Text) -eq 'Work' -and (Rows) -eq 2)
    Search 'letter'
    Check 'Search works inside the group' ((Rows) -eq 1)
    $early = Was-Told 'Nothing in this group matches your search.'; Search 'zzz'
    Check 'No match in the group: the list names the group as well' (-not $early -and (Rows) -eq 0 -and (Wait-Until { Was-Told 'Nothing in this group matches your search.' }))
    Search ''; Command $ADD; [void](Wait-Until { [Shelf]::Editor() -ne $zero })
    $count = [Shelf]::SendMessageW([Shelf]::GetDlgItem([Shelf]::Editor(), $GROUP), 0x146, $zero, $zero).ToInt64()
    Check 'A new snippet starts in the shown group, with blanks on and the groups to pick' ((Editor-Field $GROUP) -eq 'Work' -and $count -eq 3 -and [Fill]::IsDlgButtonChecked([Shelf]::Editor(), $BLANKS) -eq 1)
    $body = [Shelf]::GetDlgItem([Shelf]::Editor(), $TEXT)
    Copy-Text "one`ntwo`r`nthree`rfour`n"; [void][Shelf]::SendMessageW($body, 0x302, $zero, $zero)
    Check 'Pasting any kind of line break into the editor shows separate lines' ((Editor-Field $TEXT) -ceq "one`r`ntwo`r`nthree`r`nfour`r`n" -and [Shelf]::SendMessageW($body, 0xBA, $zero, $zero).ToInt64() -eq 5)
    [void][Shelf]::SendMessageW($body, 0xC7, $zero, $zero)
    Check 'One undo takes the paste back' ((Editor-Field $TEXT) -ceq '')
    [Shelf]::SetText($body, 'new one'); [Shelf]::SetText([Shelf]::GetDlgItem([Shelf]::Editor(), $GROUP), 'Another')
    Send-Shelf ([Shelf]::Editor()) $WM_COMMAND $OK; [void](Wait-Until { [Shelf]::Editor() -eq $zero }); Start-Sleep -Milliseconds 100
    Check 'Saving into another group shows it under All groups' ((Group-Text) -eq 'All groups' -and (Rows) -eq 9 -and (Read-Snippets $folder)[8].has_blanks)
    Pick-Group 1; $one = (Group-Text) -eq 'Another' -and (Rows) -eq 1; Command $DELETE
    Check 'When a group becomes empty, all groups show again' ($one -and (Group-Text) -eq 'All groups' -and (Rows) -eq 8)
    Close-Panel

    # Blanks, from the panel.
    To-Target; Open-Panel; Search 'letter'; Press @() $ENTER
    Check 'Enter asks for the first blank' ((Wait-Until { Test-Fill }) -and (Fill-Text $F_LABEL) -ceq 'name (1 of 2)' -and (Fill-Text $OK) -eq '&Next' -and -not [Shelf]::IsWindowEnabled([Shelf]::Panel()))
    Press @() 0x41; Press @() 0x44; Press @() $ENTER
    Check 'The date starts as today, and the same blank is asked once' ((Fill-Text $F_LABEL) -ceq 'date (2 of 2)' -and (Fill-Text $F_VALUE) -ceq $today -and (Fill-Text $OK) -eq '&Paste')
    Fill-Press $F_BACK; $back = Fill-Text $F_VALUE; Fill-Type "A&B {date} $smile"; Fill-Press $OK
    Check 'Back returns with what was typed' ($back -ceq 'ad' -and (Fill-Text $F_VALUE) -ceq $today)
    Press @() $ENTER
    $letter = "Dear A&B {date} $smile,`r`non $today. Bye A&B {date} $smile {name}"
    Check 'The filled text is pasted and both windows close' ((Pasted $letter) -and -not (Test-Fill) -and (Test-PanelGone))
    Open-Panel; Search 'letter'; Press @() $ENTER; [void](Wait-Until { Test-Fill }); Press @() $ESC
    Check 'Esc goes back to the panel and pastes nothing' ((Wait-Until { -not (Test-Fill) }) -and (Test-PanelOpen) -and [Shelf]::GetForegroundWindow() -eq [Shelf]::Panel() -and [Shelf]::GetText($box) -ceq $letter)
    [Shelf]::keybd_event($ENTER, 0, 0, [UIntPtr]::Zero); [void](Wait-Until { Test-Fill })
    foreach ($i in 1..8) { [Shelf]::keybd_event($ENTER, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40 }
    $label = Fill-Text $F_LABEL; [Shelf]::keybd_event($ENTER, 0, 2, [UIntPtr]::Zero)
    Check 'A held Enter key does not skip the blanks' ($label -ceq 'name (1 of 2)' -and (Test-Fill))
    Fill-Press $CANCEL; Close-Panel

    # Blanks, from a hotkey.
    To-Target; Press @($CTRL, $ALT) 0x77
    Check 'A snippet hotkey asks for the blanks without the panel' ((Wait-Until { Test-Fill }) -and (Test-PanelGone) -and [Shelf]::GetForegroundWindow() -eq [Fill]::Window())
    Press @($CTRL, $ALT) 0x76; Start-Sleep -Milliseconds 300
    Check 'Another hotkey meanwhile returns to that question' ((Test-Fill) -and [Shelf]::GetText($box) -eq '')
    Fill-Type 'Ada'; Press @() $ENTER; Fill-Type 'May 1'; Press @() $ENTER
    Check 'It pastes into the window where the keys were pressed' ((Pasted "Dear Ada,`r`non May 1. Bye Ada {name}") -and (Wait-Until { -not (Test-Fill) }) -and [Shelf]::GetForegroundWindow() -eq $form)
    To-Target; Press @($CTRL, $ALT) 0x77; [void](Wait-Until { Test-Fill }); Press @() $ESC
    Check 'Esc returns to that window and pastes nothing' ((Wait-Until { -not (Test-Fill) }) -and (Wait-Until { [Shelf]::GetForegroundWindow() -eq $form }) -and [Shelf]::GetText($box) -eq '')
    To-Target; Press @($CTRL, $ALT) 0x76
    Check 'With Has blanks off, braces are pasted as they are' (Pasted 'f {name} {{name}}')
    To-Target; Press @($CTRL, $ALT) 0x75
    Check 'With only double braces, nothing is asked' ((Pasted 'only {name} {x: 1}') -and -not (Test-Fill))
    To-Target; $all = ''
    foreach ($i in 1..10) {
        Press @($CTRL, $ALT) 0x77; [void](Wait-Until { Test-Fill }); Fill-Type "n$i"; Press @() $ENTER; Fill-Type "d$i"; Press @() $ENTER
        $all += "Dear n$i,`r`non d$i. Bye n$i {name}"; [void](Wait-Until { [Shelf]::GetText($box) -ceq $all } 3000)
    }
    Check 'Ten filled pastes in a row arrive once each' (Pasted $all)
    Press @($CTRL, $ALT) 0x77; [void](Wait-Until { Test-Fill }); Host-Command $CMD_EXIT
    Check 'Exit works while a blank is being asked for' ($script:p.WaitForExit(3000) -and $script:p.ExitCode -eq 0)

    # Open as needed: no tray, so no hotkeys and no notifications.
    Start-Shelf; [void](Wait-Until { Test-PanelOpen }); Search 'letter'; Command $PASTE
    [void](Wait-Until { Test-Fill }); Fill-Type 'Bo'; Fill-Press $OK; Fill-Type 'now'; $label = Fill-Text $OK; Fill-Press $OK
    Check 'Without the tray, the filled text is copied and the app exits' ($label -eq '&Copy' -and $script:p.WaitForExit(3000) -and (Wait-Until { [Windows.Forms.Clipboard]::GetText() -ceq "Dear Bo,`r`non now. Bye Bo {name}" }))

    # A file from v1.4.
    $old = @(@{ id = 1; hotkey = 'Ctrl+Alt+A'; data = @{ title = 'Old'; text = 'Hi {name}'; group = ''; pinned = $false } }, @{ id = 2; data = @{ title = 'Plain'; text = 'p'; group = ''; pinned = $false } })
    [IO.File]::WriteAllText("$folder\snippets.json", (@{ format = 2; settings = @{ keys = @{ open = $null } }; snippets = $old } | ConvertTo-Json -Depth 6))
    Start-Shelf '--tray'; To-Target; Press @($CTRL, $ALT) 0x41
    Check 'An old snippet with braces pastes as before, and keeps its Ctrl+Alt+A' ((Pasted 'Hi {name}') -and -not (Test-Fill))
    Copy-Text 'after upgrade'; Host-Command 101; $j = [IO.File]::ReadAllText("$folder\snippets.json") | ConvertFrom-Json
    Check 'The upgraded file keeps everything' ($j.format -eq 4 -and @($j.snippets).Count -eq 3 -and $j.snippets[0].hotkey -eq 'Ctrl+Alt+A' -and $null -eq $j.settings.keys.add -and $j.snippets[1].data.has_blanks -and -not $j.snippets[0].data.has_blanks)
} finally {
    foreach ($k in $CTRL, $ALT, $ENTER) { [Shelf]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
    if ([Shelf]::Host() -ne $zero) { Host-Command $CMD_EXIT }
    $script:p, $target | Where-Object { $_ -and -not $_.WaitForExit(1000) } | Stop-Process -Force
    "INFO  Clipboard put back: $([SavedClipboard]::Restore())"
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $folder
}
if ($script:failed) { "$($script:failed) failed"; exit 1 } else { 'All passed' }
