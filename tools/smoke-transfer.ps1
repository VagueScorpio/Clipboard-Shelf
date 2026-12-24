# Drives the real exe through exporting and importing, with the real Windows
# file dialog. Leave the mouse and keyboard alone while it runs.
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
. "$PSScriptRoot\drive.ps1"
$IMPORT = 96; $EXPORT = 97
$out = "$folder\out"; [void](New-Item -ItemType Directory $out)
$second_folder = New-TestFolder
function Dialog($Title) { [Dlg]::Find($Title) }
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Dlg {
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string title);
    public static IntPtr Find(string title) { return FindWindowW("#32770", title); }
}
'@
# Types a path into the file dialog, or presses Esc.
function Answer-Dialog($Title, $Path) {
    if (-not (Wait-Until { Test-Shown (Dialog $Title) } 15000)) { return $false }
    [void](Wait-Until { [Shelf]::GetForegroundWindow() -eq (Dialog $Title) } 3000); Start-Sleep -Milliseconds 700
    if ([Shelf]::GetForegroundWindow() -ne (Dialog $Title)) { return $false }
    if ($Path) { [Windows.Forms.SendKeys]::SendWait('^a'); [Windows.Forms.SendKeys]::SendWait($Path); Start-Sleep -Milliseconds 200; [Windows.Forms.SendKeys]::SendWait('{ENTER}') }
    else { [Windows.Forms.SendKeys]::SendWait('{ESC}') }
    $gone = Wait-Until { (Dialog $Title) -eq $zero } 5000; Start-Sleep -Milliseconds 200; $gone
}
function Export-To($Path) { Answer-Dialog 'Export snippets' $Path }
function Import-From($Path) { Settings-Press $IMPORT; Answer-Dialog 'Import snippets' $Path }
function Helpers { @(Get-Process ClipboardShelf -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne $script:p.Id }).Count }
function Private-KB { [Math]::Round([Shelf]::Memory($script:p.Handle).privateWs.ToUInt64() / 1KB) }
function Snippets { ,@((File-Json).snippets) }   # the comma keeps short lists as lists
function Switch-Folder($To) {
    Settings-Press $CANCEL; [void](Wait-Until { [Enc]::Settings() -eq $zero }); Close-Panel; Host-Command $CMD_EXIT; [void]$script:p.WaitForExit(3000)
    $script:folder = $To; Start-Shelf '--tray'; Open-Settings
}
$first_folder = $folder
$han = [string][char]0x6F22
$entries = @(
    @{ id = 1; hotkey = 'Ctrl+Alt+F8'; data = @{ title = 'Zebra title'; text = "zebra`r`ntext $han"; group = 'zebra group'; pinned = $true; has_blanks = $true } },
    @{ id = 2; hotkey = 'Ctrl+Alt+F6'; data = @{ title = 'Zebra letter'; text = 'Dear {name}'; group = ''; pinned = $false; has_blanks = $false } })
$keys = @{ keys = @{ open = 'Ctrl+Alt+F7' } }
[IO.File]::WriteAllText("$first_folder\snippets.json", (@{ format = 4; settings = $keys; snippets = $entries } | ConvertTo-Json -Depth 6))
$mine = @{ id = 7; hotkey = 'Ctrl+Alt+F8'; data = @{ title = 'Mine'; text = 'stays'; group = ''; pinned = $false; has_blanks = $false } }
[IO.File]::WriteAllText("$second_folder\snippets.json", (@{ format = 4; settings = $keys; snippets = @($mine) } | ConvertTo-Json -Depth 6))
try {
    # Exporting plain text.
    Start-Shelf '--tray'; Open-Settings; Start-Sleep -Milliseconds 500; $before = Private-KB
    Settings-Press $EXPORT; [void](Box-Says '*include your settings*' $NO); $asked = Box-Says '*encrypt the 2 snippets*' $NO; $warned = Box-Says '*plain text*' $NO; Start-Sleep -Milliseconds 300
    Check 'A plain export warns, and No stops it' ($asked -and $warned -and (Dialog 'Export snippets') -eq $zero -and @(Get-ChildItem $out).Count -eq 0)
    Settings-Press $EXPORT; [void](Box-Says '*include your settings*' $NO); [void](Box-Says '*' $NO); [void](Box-Says '*' $YES); $cancelled = Export-To $null
    Check 'Esc in the file dialog stops it, and Settings gets the keyboard back' ($cancelled -and [Shelf]::Box() -eq $zero -and (Wait-Until { [Shelf]::GetForegroundWindow() -eq [Enc]::Settings() }) -and [Shelf]::IsWindowEnabled([Enc]::Settings()))
    Settings-Press $EXPORT; [void](Box-Says '*include your settings*' $NO); [void](Box-Says '*' $NO); [void](Box-Says '*' $YES); [void](Export-To "$out\plain.json"); $said = Box-Says '*Exported 2 snippets*plain.json'
    $j = [IO.File]::ReadAllText("$out\plain.json") | ConvertFrom-Json
    Check 'The plain file has every snippet and no settings' ($said -and @($j.snippets).Count -eq 2 -and $j.snippets[0].data.text -ceq $entries[0].data.text -and $j.snippets[0].hotkey -eq 'Ctrl+Alt+F8' -and $null -eq $j.settings)
    $after = Private-KB
    Check "The file dialog leaves no process and little memory behind ($before KB, then $after KB)" ((Helpers) -eq 0 -and $after - $before -lt 400)
    $own = [IO.File]::ReadAllText("$folder\snippets.json")
    Settings-Press $EXPORT; [void](Box-Says '*include your settings*' $NO); [void](Box-Says '*' $NO); [void](Box-Says '*' $YES); [void](Export-To "$folder\snippets.json")
    # Windows asks about replacing the file first.
    if (Wait-Until { (Dialog 'Confirm Save As') -ne $zero } 1500) { [Windows.Forms.SendKeys]::SendWait('%y') }
    Check 'It refuses to write over its own file' ((Box-Says '*Clipboard Shelf itself uses*') -and [IO.File]::ReadAllText("$folder\snippets.json") -ceq $own)

    # Exporting encrypted while the shelf is not.
    Settings-Press $EXPORT; [void](Box-Says '*include your settings*' $NO); [void](Box-Says '*' $YES); [void](Wait-Prompt); Type-In 0 $first; Type-In 1 $first; Answer-Prompt $OK
    [void](Wait-Until { (Test-Prompt) -and [Shelf]::GetText([Shelf]::GetDlgItem([Enc]::Prompt(), $B1)) -like '????-*' } 5000)
    $recovery = [Shelf]::GetText([Shelf]::GetDlgItem([Enc]::Prompt(), $B1)); Answer-Prompt $OK
    [void](Export-To "$out\sealed.json"); $said = Box-Says '*Exported 2 snippets*'
    Check 'An encrypted file has no readable text, and the shelf stays as it was' ($said -and [IO.File]::ReadAllText("$out\sealed.json") -notmatch '(?i)zebra|Dear' -and $null -eq (File-Json).vault)
    Check 'Nothing else is left beside the files' (@(Get-ChildItem $out).Count -eq 2)

    # Importing into another shelf.
    Switch-Folder $second_folder
    foreach ($bad in @('not json', 'nothing like a shelf'), @('newer', '{"format":99}'), @('cut', '{"format":4,"snippets":[{"id":1,"data":{"title":"x"')) {
        [IO.File]::WriteAllText("$out\bad.json", $bad[1]); [void](Import-From "$out\bad.json")
        Check "A bad file is refused: $($bad[0])" ((Box-Says 'Nothing was added.*') -and (Snippets).Count -eq 1)
    }
    [void](Import-From "$out\sealed.json"); [void](Wait-Prompt); Type-In 0 'wrong password'; Answer-Prompt $OK
    $wrong = Box-Says '*password is wrong*'
    Type-In 0 $first; Answer-Prompt $OK; [void](Wait-NoPrompt)
    $asked = Box-Says '*Add 2 snippets*own snippets and settings stay*' $CANCEL; Start-Sleep -Milliseconds 200
    Check 'An encrypted file needs its password, and Cancel adds nothing' ($wrong -and $asked -and (Snippets).Count -eq 1)
    [void](Import-From "$out\sealed.json"); [void](Wait-Prompt); Answer-Prompt $OTHER; Start-Sleep -Milliseconds 300; Type-In 0 $recovery; Answer-Prompt $OK; [void](Wait-NoPrompt)
    [void](Box-Says '*Add 2*' $OK); $said = Box-Says '*Added 2 snippets*1 hotkey was left out*'
    $s = Snippets
    Check 'The recovery key opens it, and everything arrives exactly' ($said -and $s.Count -eq 3 -and $s[0].data.title -ceq 'Mine' -and $s[1].data.text -ceq $entries[0].data.text -and $s[1].data.group -ceq 'zebra group' -and $s[1].data.pinned -and -not $s[2].data.has_blanks)
    Check 'A hotkey that is in use stays with its owner' ($s[0].hotkey -eq 'Ctrl+Alt+F8' -and $null -eq $s[1].hotkey -and $s[2].hotkey -eq 'Ctrl+Alt+F6')
    Check 'The panel shows them' ((Rows) -eq 3)
    [void](Import-From "$out\plain.json")
    Check 'Importing the same snippets again adds nothing' ((Box-Says '*already here*') -and (Snippets).Count -eq 3)

    # With encryption on.
    [void](Turn-On); Answer-Prompt $OK; [void](Wait-Until { (Setting-Text 90) -like 'Encryption is on*' })
    Settings-Press $EXPORT; [void](Box-Says '*include your settings*' $NO); $asked = Box-Says '*password and the recovery key that you use now*' $YES; [void](Export-To "$out\same.json"); [void](Box-Says '*Exported 3*')
    Check 'With encryption on, the export uses the same password' ($asked -and [IO.File]::ReadAllText("$out\same.json") -notmatch '(?i)zebra|stays' -and $null -ne ([IO.File]::ReadAllText("$out\same.json") | ConvertFrom-Json).vault)
    $more = @{ id = 1; data = @{ title = 'Late'; text = 'late zebra'; group = ''; pinned = $false; has_blanks = $false } }
    [IO.File]::WriteAllText("$out\more.json", (@{ format = 4; snippets = @($more) } | ConvertTo-Json -Depth 6))
    [void](Import-From "$out\more.json"); [void](Box-Says '*Add 1 snippet from*' $OK); [void](Box-Says '*Added 1 snippet.*')
    Check 'Snippets imported into an encrypted shelf are encrypted' ((Snippets).Count -eq 4 -and [IO.File]::ReadAllText("$folder\snippets.json") -notmatch '(?i)zebra' -and [IO.File]::ReadAllText("$folder\snippets.json.bak") -notmatch '(?i)zebra')
    Settings-Press $IMPORT; $open = Wait-Until { Test-Shown (Dialog 'Import snippets') } 15000; Start-Sleep -Milliseconds 400
    Send-Shelf ([Shelf]::Host()) 0x2B1 7   # what Windows sends when it locks
    Check 'A lock closes the file dialog too' ($open -and (Wait-Until { (Dialog 'Import snippets') -eq $zero -and (Test-PanelGone) }) -and (Wait-Until { (Helpers) -eq 0 }) -and -not $script:p.HasExited)
    Switch-Folder $first_folder
    [void](Import-From "$out\same.json"); [void](Wait-Prompt); Type-In 0 $first; Answer-Prompt $OK; [void](Wait-NoPrompt)
    Check 'A shelf without encryption can import that file' ((Box-Says '*Add 1 snippet from*2 snippets in it are already here*' $OK) -and (Box-Says '*Added 1 snippet.*1 hotkey*') -and (Snippets)[2].data.text -ceq 'stays')
    # Settings in the file.
    Settings-Press $EXPORT; $stopped = (Box-Says '*Export 3 snippets*include your settings*' $CANCEL) -and [Shelf]::Box() -eq $zero
    Settings-Press $EXPORT; [void](Box-Says '*include*' $YES); [void](Box-Says '*' $NO); [void](Box-Says '*' $YES); [void](Export-To "$out\full.json"); $said = Box-Says '*Exported 3 snippets and your settings to*'
    $full = [IO.File]::ReadAllText("$out\full.json"); $j = $full | ConvertFrom-Json
    Check 'An export can include the settings' ($stopped -and $said -and @($j.snippets).Count -eq 3 -and $j.settings.keys.open -eq 'Ctrl+Alt+F7' -and $j.settings.lock_minutes -eq 10)
    [void](Import-From "$out\full.json")
    Check 'The same settings are not offered' (Box-Says '*already here*')
    $j.settings.stay_in_tray = $true; $j.settings.copy_only = $true; $j.settings.lock_minutes = 7; $j.settings.keys.edit = 'Ctrl+Alt+F8'
    $extra = '{"id":99,"data":{"title":"Extra","text":"extra","group":"","pinned":false,"has_blanks":false}}' | ConvertFrom-Json
    $j.snippets = @($j.snippets) + $extra; [IO.File]::WriteAllText("$out\other.json", ($j | ConvertTo-Json -Depth 8))
    $same = [IO.File]::ReadAllText("$folder\snippets.json")
    [void](Import-From "$out\other.json"); $asked = Box-Says '*Add 1 snippet from*settings that differ*' $CANCEL; Start-Sleep -Milliseconds 200
    Check 'Cancel takes nothing' ($asked -and [IO.File]::ReadAllText("$folder\snippets.json") -ceq $same)
    [void](Import-From "$out\other.json"); [void](Box-Says '*Add 1 snippet from*' $NO); $said = Box-Says 'Added 1 snippet.'
    Check 'No adds only the snippets' ($said -and (Snippets).Count -eq 4 -and (File-Json).settings.lock_minutes -eq 10)
    [void](Import-From "$out\other.json"); $asked = Box-Says '*no new snippets*Replace your settings*' $YES; $said = Box-Says 'Your settings were replaced.*1 hotkey was left out*'
    $s = (File-Json).settings
    Check 'Yes replaces the settings, and a snippet keeps its keys' ($asked -and $said -and (Snippets).Count -eq 4 -and $s.lock_minutes -eq 7 -and $s.copy_only -and $s.stay_in_tray -and $null -eq $s.keys.edit -and (Snippets)[0].hotkey -eq 'Ctrl+Alt+F8')
    Check 'The open Settings window shows them, and Save keeps them' ((Setting-Text 94) -eq '7' -and $(Settings-Press $OK; Wait-Until { [Enc]::Settings() -eq $zero }) -and ((File-Json).settings | ConvertTo-Json -Depth 5) -eq ($s | ConvertTo-Json -Depth 5))

    # From the tray menu, with the panel closed and minimized.
    Close-Panel; Host-Command 106; $open = Answer-Dialog 'Import snippets' "$out\plain.json"
    Check 'Import in the tray menu works' ($open -and (Box-Says '*already here*') -and (Test-PanelOpen))
    [void](Minimize-Panel); Host-Command 107
    Check 'Export in the tray menu works, also when minimized' ((Box-Says '*include your settings*' $CANCEL) -and -not (Test-Minimized))
} finally {
    if ([Shelf]::Host() -ne $zero) { if ([Shelf]::Box() -ne $zero) { Send-Shelf ([Shelf]::Box()) $WM_COMMAND $CANCEL }; Settings-Press $CANCEL; Start-Sleep -Milliseconds 200; Host-Command $CMD_EXIT }
    Get-Process ClipboardShelf -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$first_folder*" -or $_.Path -like "$second_folder*" } | ForEach-Object { if (-not $_.WaitForExit(1500)) { $_ | Stop-Process -Force } }
    "INFO  Clipboard put back: $([SavedClipboard]::Restore())"
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $first_folder, $second_folder
    if ($script:failed) { "$($script:failed) failed" } else { 'All passed' }
}
if ($script:failed) { exit 1 }
