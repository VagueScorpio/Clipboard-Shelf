# Drives the real exe through adding, changing and recovering snippets.
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
$script:failed = 0
$folder = New-TestFolder
$script:p = $null
function Check($Name, $Ok) {
    if ($Ok) { "PASS  $Name" } else { "FAIL  $Name"; $script:failed++ }
}
function Start-Shelf {
    $script:p = Start-Process "$folder\ClipboardShelf.exe" -PassThru; [void]$script:p.Handle
}
function Open-Shelf { Start-Shelf; if (-not (Wait-Until { Test-PanelOpen })) { throw 'The panel did not open.' } }
function Close-Shelf {
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
    if (-not $script:p.WaitForExit(5000)) { throw 'The app did not close.' }
}
function Press($Button) { [void][Shelf]::SendMessageW([Shelf]::Panel(), $WM_COMMAND, [IntPtr]$Button, [IntPtr]::Zero) }
function Press-Editor($Button) { Send-Shelf ([Shelf]::Editor()) $WM_COMMAND $Button }
function Test-EditorOpen { $e = [Shelf]::Editor(); $e -ne [IntPtr]::Zero -and [Shelf]::IsWindowVisible($e) }
function Test-EditorGone { [Shelf]::Editor() -eq [IntPtr]::Zero }
function Set-Field($Id, $Value) { [Shelf]::SetText([Shelf]::GetDlgItem([Shelf]::Editor(), $Id), $Value) }
function Get-Field($Id) { [Shelf]::GetText([Shelf]::GetDlgItem([Shelf]::Editor(), $Id)) }
function Answer($Button) {
    if (-not (Wait-Until { [Shelf]::Box() -ne [IntPtr]::Zero })) { return $false }
    Start-Sleep -Milliseconds 100
    Send-Shelf ([Shelf]::Box()) $WM_COMMAND $Button
    Wait-Until { [Shelf]::Box() -eq [IntPtr]::Zero }
}
function Test-Enabled($Id) { [Shelf]::IsWindowEnabled([Shelf]::GetDlgItem([Shelf]::Panel(), $Id)) }
$unicode = "First line`r`n  h$([char]0xE9)llo $([char]::ConvertFromUtf32(0x1F600)) $([char]0x6F22)`r`n`tend  "
try {
    Open-Shelf
    Check 'Empty shelf: no file is written until something is saved' (-not (Test-Path "$folder\snippets.json"))
    Check 'Empty shelf: Edit, Duplicate, Delete and Undo are off' (-not ((Test-Enabled $EDIT) -or (Test-Enabled $DUPLICATE) -or (Test-Enabled $DELETE) -or (Test-Enabled $UNDO)))

    Check 'Empty shelf: the list offers Add' (Wait-Until { [Shelf]::Count($script:p.Handle, 'Nothing here. Choose Add to store a snippet.', $true) -gt 0 })

    Press $ADD
    Check 'Add opens the editor and disables the panel' ((Wait-Until { Test-EditorOpen }) -and -not [Shelf]::IsWindowEnabled([Shelf]::Panel()))
    Press-Editor $OK
    Check 'Saving without text is refused' ((Answer $DISMISS) -and (Test-EditorOpen))
    Set-Field $TEXT $unicode
    Set-Field $GROUP ' Letters '
    Press-Editor $OK
    Check 'Save closes the editor' (Wait-Until { Test-EditorGone })
    $s = Read-Snippets $folder
    Check 'Multi-line Unicode text is saved exactly' ($s.Count -eq 1 -and $s[0].text -ceq $unicode)
    Check 'Blank title comes from the first line' ($s[0].title -ceq 'First line' -and $s[0].group -ceq 'Letters')
    Check 'The panel is active again' ([Shelf]::IsWindowEnabled([Shelf]::Panel()) -and (Test-Enabled $EDIT))

    Press $EDIT; [void](Wait-Until { Test-EditorOpen })
    Check 'The editor shows the saved text' ((Get-Field $TEXT) -ceq $unicode)
    Set-Field $TITLE 'Changed'
    [void][Shelf]::SendMessageW([Shelf]::GetDlgItem([Shelf]::Editor(), $PINNED), 0xF1, [IntPtr]1, [IntPtr]::Zero)
    Press-Editor $OK; [void](Wait-Until { Test-EditorGone })
    $s = Read-Snippets $folder
    Check 'Edit changes title and pin, and leaves the text alone' ($s[0].title -ceq 'Changed' -and $s[0].pinned -and $s[0].text -ceq $unicode)

    Press $EDIT; [void](Wait-Until { Test-EditorOpen })
    Press-Editor $CANCEL
    Check 'Cancel without changes closes at once' (Wait-Until { Test-EditorGone })
    Press $EDIT; [void](Wait-Until { Test-EditorOpen })
    Set-Field $TEXT 'half-finished'
    Press-Editor $CANCEL
    Check 'Cancel with changes asks, and No keeps the editor' ((Answer $NO) -and (Test-EditorOpen) -and (Get-Field $TEXT) -ceq 'half-finished')
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
    Check 'Closing the panel also asks' ((Answer $NO) -and (Test-EditorOpen) -and (Test-PanelOpen))
    Press-Editor $CANCEL
    Check 'Yes discards the changes' ((Answer $YES) -and (Wait-Until { Test-EditorGone }) -and (Read-Snippets $folder)[0].text -ceq $unicode)

    Press $DUPLICATE
    $s = Read-Snippets $folder
    Check 'Duplicate adds a copy' ($s.Count -eq 2 -and $s[1].title -ceq 'Changed (copy)' -and $s[1].text -ceq $unicode)
    Press $DELETE; $one = Read-Snippets $folder
    Press $DELETE; $none = Read-Snippets $folder
    Check 'Delete removes the selected snippet' ($one.Count -eq 1 -and $none.Count -eq 0)
    Check 'The backup holds the state before the last change' ((Read-Snippets $folder 'snippets.json.bak').Count -eq 1)
    Press $UNDO; Press $UNDO
    Check 'Undo brings both back, then turns off' ((Read-Snippets $folder).Count -eq 2 -and -not (Test-Enabled $UNDO))
    $list = [Shelf]::GetDlgItem([Shelf]::Panel(), $LIST)
    Send-Shelf $list 0x100 0x2E   # Delete key
    Check 'The Delete key deletes' (Wait-Until { (Read-Snippets $folder).Count -eq 1 })
    Press $UNDO
    Press $EDIT; [void](Wait-Until { Test-EditorOpen })
    Send-Shelf ([Shelf]::GetDlgItem([Shelf]::Editor(), $TITLE)) 0x100 0x1B   # Esc key
    Check 'Esc closes the editor but not the panel' ((Wait-Until { Test-EditorGone }) -and (Test-PanelOpen))
    # Esc and Enter inside the text box must not save or lose typing.
    Press $EDIT; [void](Wait-Until { Test-EditorOpen })
    Send-Shelf ([Shelf]::GetDlgItem([Shelf]::Editor(), $TEXT)) 0x100 0x0D
    Start-Sleep -Milliseconds 200
    Check 'Enter in the text box starts a new line' ((Test-EditorOpen) -and (Get-Field $TEXT) -ceq "`r`n$unicode")
    Send-Shelf ([Shelf]::GetDlgItem([Shelf]::Editor(), $TEXT)) 0x100 0x1B
    Check 'Esc in the text box asks before discarding' ((Answer $YES) -and (Wait-Until { Test-EditorGone }))

    # Hold the file open so the save fails.
    $before = [IO.File]::ReadAllText("$folder\snippets.json")
    $lock = [IO.File]::Open("$folder\snippets.json", 'Open', 'Read', 'None')
    Press $ADD; [void](Wait-Until { Test-EditorOpen })
    Set-Field $TEXT 'typed while locked'
    Press-Editor $OK
    Check 'Locked file: the user is told and the editor keeps the text' ((Answer $DISMISS) -and (Test-EditorOpen) -and (Get-Field $TEXT) -ceq 'typed while locked')
    $lock.Close()
    Press-Editor $OK
    Check 'Saving again works once it is free' ((Wait-Until { Test-EditorGone }) -and (Read-Snippets $folder).Count -eq 3)

    [IO.File]::WriteAllText("$folder\snippets.json", $before)
    Send-Shelf ([Shelf]::Panel()) $WM_COMMAND $DELETE
    Check 'A file changed by another program is not overwritten' ((Answer $DISMISS) -and [IO.File]::ReadAllText("$folder\snippets.json") -ceq $before)
    Close-Shelf
    Open-Shelf
    Press $EDIT; [void](Wait-Until { Test-EditorOpen })
    Check 'Snippets are there after a restart' ((Get-Field $TEXT) -ceq $unicode)
    Press-Editor $CANCEL; [void](Wait-Until { Test-EditorGone }); Close-Shelf

    [IO.File]::WriteAllText("$folder\snippets.json", '{ damaged')
    Start-Shelf
    Check 'Damaged file: No changes nothing and closes' ((Answer $NO) -and $script:p.WaitForExit(5000) -and [IO.File]::ReadAllText("$folder\snippets.json") -ceq '{ damaged')
    Start-Shelf
    Check 'Damaged file: Yes restores the backup' ((Answer $YES) -and (Wait-Until { Test-PanelOpen }) -and (Read-Snippets $folder).Count -eq 2)
    $kept = @(Get-ChildItem $folder 'snippets.damaged-*.json')
    Check 'The damaged file is kept under a new name' ($kept.Count -eq 1 -and [IO.File]::ReadAllText($kept[0].FullName) -ceq '{ damaged')
    Close-Shelf

    [IO.File]::WriteAllText("$folder\snippets.json", '{"format":99}')
    Start-Shelf
    Check 'A newer file is refused and left alone' ((Answer $DISMISS) -and $script:p.WaitForExit(5000) -and [IO.File]::ReadAllText("$folder\snippets.json") -ceq '{"format":99}')

    # A folder the app cannot write to, with a choice remembered earlier.
    $other = New-TestFolder; $profile2 = New-TestFolder
    Remove-Item "$folder\snippets.json*"
    [void](New-Item -ItemType Directory "$profile2\ClipboardShelf")
    $user = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    [void](icacls $folder /deny "*${user}:(WD,AD)")
    $env:LOCALAPPDATA = $profile2
    Start-Shelf
    Check 'Read-only folder: the user is told, and Cancel closes' ((Answer $CANCEL) -and $script:p.WaitForExit(5000))
    Start-Shelf
    [void](Answer $OK)
    $opened = Wait-Until { [Shelf]::Picker() -ne [IntPtr]::Zero }
    Start-Sleep -Milliseconds 300
    Send-Shelf ([Shelf]::Picker()) $WM_COMMAND $CANCEL
    Check 'Read-only folder: OK opens the folder picker, and Cancel closes' ($opened -and $script:p.WaitForExit(5000) -and -not (Test-Path "$profile2\ClipboardShelf\folder.txt"))
    [IO.File]::WriteAllText("$profile2\ClipboardShelf\folder.txt", $other)
    Open-Shelf
    Press $ADD; [void](Wait-Until { Test-EditorOpen })
    Set-Field $TEXT 'stored elsewhere'; Press-Editor $OK; [void](Wait-Until { Test-EditorGone })
    Check 'Read-only folder: the remembered folder is used' ((Read-Snippets $other)[0].text -ceq 'stored elsewhere')
    Close-Shelf
} finally {
    if ($script:p -and -not $script:p.HasExited) { $script:p | Stop-Process -Force; Start-Sleep -Milliseconds 200 }
    if ($user) { [void](icacls $folder /remove:d "*$user") }
    $folder, $other, $profile2 | Where-Object { $_ } | Remove-Item -Recurse -Force
}
if ($script:failed) { "$($script:failed) failed"; exit 1 } else { 'All passed' }
