# Drives the real exe through searching, copying and pasting. It pastes into
# its own small test window. Leave the mouse and keyboard alone while it runs.
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
[SavedClipboard]::Save()
$script:failed = 0
$folder = New-TestFolder
$script:p = $null; $target = $null
function Check($Name, $Ok) {
    if ($Ok) { "PASS  $Name" } else { "FAIL  $Name"; $script:failed++ }
}
function Start-Shelf($Arguments) {
    $script:p = if ($Arguments) { Start-Process "$folder\ClipboardShelf.exe" $Arguments -PassThru } else { Start-Process "$folder\ClipboardShelf.exe" -PassThru }
    [void]$script:p.Handle
}
function Item($Id) { [Shelf]::GetDlgItem([Shelf]::Panel(), $Id) }
function Rows { [Shelf]::SendMessageW((Item $LIST), 0x1004, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64() }
function Row { [Shelf]::SendMessageW((Item $LIST), 0x100C, [IntPtr](-1), [IntPtr]2).ToInt64() }
function Search($Text) { [Shelf]::SetText((Item $SEARCH), $Text) }
function Key($Control, $Code) { Send-Shelf (Item $Control) 0x100 $Code; Start-Sleep -Milliseconds 80 }
$e = [char]0xE9; $smile = [char]::ConvertFromUtf32(0x1F600)
$poem = "Line one $e`r`n`tline two $smile`r`n`r`nlast {name}  "
Write-Snippets $folder @(
    @{ title = 'Alpha'; text = 'first text'; group = 'Letters'; pinned = $false },
    @{ title = 'Beta'; text = $poem; group = 'Poems'; pinned = $false },
    @{ title = 'Gamma'; text = 'mentions alpha'; group = 'Letters'; pinned = $true },
    @{ title = 'Delta'; text = "one`ntwo"; group = "Caf$e"; pinned = $false })
try {
    # Open as needed: Enter copies and closes.
    Start-Shelf; [void](Wait-Until { Test-PanelOpen })
    Check 'All snippets show at first' ((Rows) -eq 4 -and (Row) -eq 0)
    Check 'The button says Copy when the app does not stay running' ([Shelf]::GetText((Item $PASTE)) -eq '&Copy')
    Search 'ALPHA'
    Check 'Search finds titles and text in any case' ((Rows) -eq 2)
    Search "caf$e two"
    Check 'Search finds group and text words together' ((Rows) -eq 1)
    Search 'nothing like this'
    Check 'No match: empty list, Copy is off, Enter does nothing' ((Rows) -eq 0 -and -not [Shelf]::IsWindowEnabled((Item $PASTE)))
    Key $SEARCH 0x0D
    Check 'The panel stays open' (Test-PanelOpen)
    Search ''
    Check 'Clearing the search shows everything' ((Rows) -eq 4)
    Key $SEARCH 0x28; Key $SEARCH 0x28; $down = Row; Key $SEARCH 0x26; $up = Row
    Check 'Arrow keys in the search box move the selection' ($down -eq 2 -and $up -eq 1)
    Send-Shelf (Item $LIST) 0x102 0x62; Start-Sleep -Milliseconds 80   # types "b" in the list
    Check 'Typing in the list goes to the search box' ([Shelf]::GetText((Item $SEARCH)) -ceq 'b' -and [Shelf]::Focus([Shelf]::Panel()) -eq (Item $SEARCH))
    Search 'beta'
    Key $SEARCH 0x0D
    Check 'Enter copies and the app exits' ($script:p.WaitForExit(5000) -and $script:p.ExitCode -eq 0)
    Check 'The copied text is exact and stays after exit' ([Windows.Forms.Clipboard]::GetText() -ceq $poem)

    # Tray mode: paste into another window.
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
    [void][Shelf]::SetForegroundWindow($form); Start-Sleep -Milliseconds 200
    "INFO  Test window is active: $([Shelf]::GetForegroundWindow() -eq $form)"
    Start-Shelf '--tray'; [void](Wait-Until { [Shelf]::Host() -ne [IntPtr]::Zero })
    function Open-Panel { Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_OPEN; [void](Wait-Until { Test-PanelOpen }); Start-Sleep -Milliseconds 150 }
    Open-Panel
    "INFO  Panel is active: $([Shelf]::GetForegroundWindow() -eq [Shelf]::Panel())"
    Check 'The button says Paste in tray mode' ([Shelf]::GetText((Item $PASTE)) -eq '&Paste')
    Search 'beta'; Key $SEARCH 0x0D
    Check 'Enter pastes multi-line Unicode text into the last window' (Wait-Until { [Shelf]::GetText($box) -ceq $poem })
    Check 'The panel closes and the window is active again' ((Test-PanelGone) -and [Shelf]::GetForegroundWindow() -eq $form)
    [Shelf]::SetText($box, ''); Open-Panel; [void](Minimize-Panel)
    $back = Wait-Until { [Shelf]::GetForegroundWindow() -eq $form }
    [void](Restore-Panel); [void][Shelf]::SetForegroundWindow([Shelf]::Panel()); Start-Sleep -Milliseconds 200
    Search 'first'; Key $SEARCH 0x0D
    Check 'After minimizing and restoring, Enter still pastes into the last window' ($back -and (Wait-Until { [Shelf]::GetText($box) -ceq 'first text' }) -and (Test-PanelGone))
    [Shelf]::SetText($box, '')
    foreach ($i in 1..20) { Open-Panel; Search 'first'; Key $SEARCH 0x0D; [void](Wait-Until { [Shelf]::GetText($box).Length -ge 10 * $i } 2000) }
    Check 'Twenty pastes in a row arrive once each' (Wait-Until { [Shelf]::GetText($box) -ceq ('first text' * 20) } 2000)
    [Shelf]::SetText($box, '')
    Open-Panel; Search 'first'
    [Shelf]::keybd_event(0x10, 0, 0, [UIntPtr]::Zero)   # Shift down
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $PASTE
    Start-Sleep -Milliseconds 500
    $held = [Shelf]::GetText($box) -ceq '' -and (Test-PanelOpen)
    [Shelf]::keybd_event(0x10, 0, 2, [UIntPtr]::Zero)   # Shift up
    Check 'A held Shift key delays the paste until it is released' ($held -and (Wait-Until { [Shelf]::GetText($box) -ceq 'first text' }))

    [Shelf]::SetText($box, '')
    Open-Panel; Search 'first'
    [void][Shelf]::OpenClipboard([IntPtr]::Zero)
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $PASTE
    $told = Wait-Until { [Shelf]::Box() -ne [IntPtr]::Zero }
    [void][Shelf]::CloseClipboard()
    Start-Sleep -Milliseconds 100
    Send-Shelf ([Shelf]::Box()) $WM_COMMAND $DISMISS
    [void](Wait-Until { [Shelf]::Box() -eq [IntPtr]::Zero })
    Check 'Locked clipboard: the user is told and nothing is pasted' ($told -and (Test-PanelOpen) -and [Shelf]::GetText($box) -ceq '')
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $PASTE
    Check 'Trying again works once it is free' (Wait-Until { [Shelf]::GetText($box) -ceq 'first text' })
    Open-Panel
    $target | Stop-Process -Force; [void]$target.WaitForExit(3000)
    # Another window is active now, so stop before anything could be pasted there.
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
    Check 'The target closing does not harm the panel' ((Wait-Until { Test-PanelGone }) -and -not $script:p.HasExited)
} finally {
    [Shelf]::keybd_event(0x10, 0, 2, [UIntPtr]::Zero)   # never leave Shift down
    if ([Shelf]::Host() -ne [IntPtr]::Zero) { Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_EXIT }
    $script:p, $target | Where-Object { $_ -and -not $_.WaitForExit(2000) } | Stop-Process -Force
    "INFO  Clipboard put back: $([SavedClipboard]::Restore())"
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $folder
}
if ($script:failed) { "$($script:failed) failed"; exit 1 } else { 'All passed' }
