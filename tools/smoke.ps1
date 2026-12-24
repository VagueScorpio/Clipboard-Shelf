# Drives the real exe and checks how it starts, hands over and exits.
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
$folder = New-TestFolder; $Exe = "$folder\ClipboardShelf.exe"
$script:failed = 0
$started = @()
function Check($Name, $Ok) {
    if ($Ok) { "PASS  $Name" } else { "FAIL  $Name"; $script:failed++ }
}
function Start-Shelf($Arguments) {
    $p = if ($Arguments) { Start-Process $Exe $Arguments -PassThru } else { Start-Process $Exe -PassThru }
    [void]$p.Handle   # keeps ExitCode readable
    $script:started += $p
    $p
}
try {
    $a = Start-Shelf
    Check 'Open as needed: launch shows the panel' (Wait-Until { Test-PanelOpen })
    $b = Start-Shelf
    Check 'Second launch exits by itself' ($b.WaitForExit(5000) -and $b.ExitCode -eq 0)
    Check 'First copy is still running' (-not $a.HasExited)
    # Switch away and back, then use the keyboard.
    $panel = [Shelf]::Panel(); $box = [Shelf]::GetDlgItem($panel, $SEARCH)
    Check 'The search box has the keyboard focus' (Wait-Until { [Shelf]::Focus($panel) -eq $box } 1000)
    foreach ($state in 0, 1) { [void][Shelf]::SendMessageW($panel, 6, [IntPtr]$state, [IntPtr]::Zero) }
    Check 'Focus returns after switching away and back' ([Shelf]::Focus($panel) -eq $box)
    Check 'Enter has a default button' ([Shelf]::SendMessageW($panel, 0x400, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64() -eq 0x534B0010)
    Check 'The panel has a minimize button and a taskbar button' (([Shelf]::GetWindowLongW($panel, -16) -band 0x20000) -and [Shelf]::GetWindow($panel, 4) -eq [IntPtr]::Zero -and -not ([Shelf]::GetWindowLongW($panel, -20) -band 0x80))
    $before = [Shelf]::Focus($panel); $min = Minimize-Panel; Start-Sleep -Milliseconds 300
    Check 'Minimizing keeps the panel and the app' ($min -and [Shelf]::Panel() -eq $panel -and -not $a.HasExited)
    Check 'The taskbar button brings it back, ready to type' ((Restore-Panel) -and (Wait-Until { [Shelf]::Focus($panel) -eq $box } 1000))
    [void](Minimize-Panel); $again = Start-Shelf
    Check 'Launching again brings a minimized panel back' ((Wait-Until { -not (Test-Minimized) }) -and [Shelf]::Panel() -eq $panel -and (Wait-Until { [Shelf]::Focus($panel) -eq $box } 1000) -and $again.WaitForExit(5000))
    Send-Shelf ([Shelf]::Panel()) 0x100 0x1B   # Esc key down
    Check 'Esc closes the panel and nothing stays running' ($a.WaitForExit(5000) -and $a.ExitCode -eq 0)

    $c = Start-Shelf '--tray'
    Check 'Tray: starts and waits' (Wait-Until { [Shelf]::Host() -ne [IntPtr]::Zero })
    Start-Sleep -Milliseconds 300
    Check 'Tray: no panel at start' (Test-PanelGone)
    Check 'Tray: Windows reports the icon' (Wait-Until { [Shelf]::HasIcon([Shelf]::Host()) })
    # What Explorer sends after it restarts.
    Send-Shelf ([Shelf]::Host()) ([Shelf]::RegisterWindowMessageW('TaskbarCreated'))
    Start-Sleep -Milliseconds 200
    Check 'Tray: keeps the icon after the Explorer restart message' ([Shelf]::HasIcon([Shelf]::Host()))
    $d = Start-Shelf
    Check 'Tray: launching again opens the panel' (Wait-Until { Test-PanelOpen })
    Check 'Tray: the second copy exits' ($d.WaitForExit(5000) -and $d.ExitCode -eq 0)
    Check 'Tray: the open panel has a taskbar button too' ([Shelf]::GetWindow([Shelf]::Panel(), 4) -eq [IntPtr]::Zero)
    $min = Minimize-Panel; Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_OPEN
    Check 'Tray: Open brings a minimized panel back' ($min -and (Wait-Until { -not (Test-Minimized) }))
    foreach ($i in 1..50) { [void](Minimize-Panel); [void](Restore-Panel) }
    Check 'Tray: fifty rounds of minimizing leave it working' ((Test-PanelOpen) -and -not $c.HasExited -and (Wait-Until { [Shelf]::Focus([Shelf]::Panel()) -eq [Shelf]::GetDlgItem([Shelf]::Panel(), $SEARCH) } 1000))
    [void](Minimize-Panel)
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
    Check 'Tray: closing a minimized panel destroys it' (Wait-Until { Test-PanelGone })
    Start-Sleep -Milliseconds 300
    Check 'Tray: app keeps running after close' (-not $c.HasExited)
    Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_OPEN
    Check 'Tray: Open command works' (Wait-Until { Test-PanelOpen })
    Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_EXIT
    Check 'Tray: Exit works with the panel open' ($c.WaitForExit(5000) -and $c.ExitCode -eq 0)

    $e = Start-Shelf
    [void](Wait-Until { Test-PanelOpen })
    $f = Start-Shelf '--tray'
    [void]$f.WaitForExit(5000)
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
    [void](Wait-Until { Test-PanelGone })
    Start-Sleep -Milliseconds 300
    Check 'Starting with --tray moves an open copy into the tray' (-not $e.HasExited)
    Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_EXIT
    [void]$e.WaitForExit(5000)

    # Launches while the previous copy is still closing.
    $lost = 0
    foreach ($i in 1..10) {
        $p = Start-Shelf
        if (-not (Wait-Until { Test-PanelOpen })) { $lost++ }
        Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
        [void](Wait-Until { Test-PanelGone })
    }
    Check 'Ten quick close-and-relaunch rounds all show the panel' ($lost -eq 0)

    # Several launches at the same moment.
    $many = 1..6 | ForEach-Object { Start-Shelf }
    Check 'Six launches at once show the panel' (Wait-Until { Test-PanelOpen })
    Check 'Only one of them stays' (Wait-Until { @($many | Where-Object { -not $_.HasExited }).Count -eq 1 })
    Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
    Check 'Nothing is left running' (Wait-Until { @($started | Where-Object { -not $_.HasExited }).Count -eq 0 })
} finally {
    $started | Where-Object { -not $_.HasExited } | Stop-Process -Force
    Start-Sleep -Milliseconds 200
    Remove-Item -Recurse -Force $folder
}
if ($script:failed) { "$($script:failed) failed"; exit 1 } else { 'All passed' }
