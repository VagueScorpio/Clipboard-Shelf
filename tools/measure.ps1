# Measures the release exe idle in the tray: at first start and after 100 open
# and close cycles, with made-up snippets in a temporary folder. It never trims the working set.
param([int]$Cycles = 100, [int]$SettleSeconds = 5, [int]$IdleSeconds = 15, [int]$Snippets = 200)
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
$folder = New-TestFolder; $Exe = "$folder\ClipboardShelf.exe"
if ($Snippets) {
    Write-Snippets $folder (1..$Snippets | ForEach-Object {
        @{ title = "Sample $_"; text = "Made-up line for sample $_. " * 20; group = "Group $($_ % 7)"; pinned = ($_ % 25 -eq 0) }
    })
}
$p = Start-Process $Exe '--tray' -PassThru
$h = $p.Handle
function Read-Now($Label) {
    $m = [Shelf]::Memory($h); $p.Refresh()
    [pscustomobject]@{
        When = $Label
        'Private WS MB' = [Math]::Round($m.privateWs.ToUInt64() / 1MB, 2)
        'Total WS MB' = [Math]::Round($m.ws.ToUInt64() / 1MB, 2)
        'Commit MB' = [Math]::Round($m.privateCommit.ToUInt64() / 1MB, 2)
        Handles = $p.HandleCount; GDI = [Shelf]::Gdi($h); USER = [Shelf]::User($h); Threads = $p.Threads.Count
    }
}
try {
    if (-not (Wait-Until { [Shelf]::Host() -ne [IntPtr]::Zero })) { throw 'The app did not start.' }
    Start-Sleep $SettleSeconds
    $rows = @(Read-Now 'First start')
    foreach ($i in 1..$Cycles) {
        Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_OPEN
        if (-not (Wait-Until { Test-PanelOpen })) { throw "Cycle ${i}: panel did not open" }
        Start-Sleep -Milliseconds 30   # let it paint
        Send-Shelf ([Shelf]::Panel()) $WM_CLOSE
        if (-not (Wait-Until { Test-PanelGone })) { throw "Cycle ${i}: panel did not close" }
        if ($i -in 1, 10, 50, 100, 200, 300, 400 -and $i -ne $Cycles) { Start-Sleep 1; $rows += Read-Now "After $i" }
    }
    Start-Sleep $SettleSeconds
    $rows += Read-Now "After $Cycles"
    $c0 = [Shelf]::Cycles($h); $t0 = $p.TotalProcessorTime
    Start-Sleep $IdleSeconds
    $p.Refresh()
    $used = [Shelf]::Cycles($h) - $c0
    $rows | Format-Table -AutoSize | Out-String -Width 160
    "Idle for $IdleSeconds s: CPU time $(($p.TotalProcessorTime - $t0).TotalMilliseconds) ms, CPU cycles $used"
    "Exe size: $([Math]::Round((Get-Item $Exe).Length / 1KB)) KB"
} finally {
    Send-Shelf ([Shelf]::Host()) $WM_COMMAND $CMD_EXIT
    if (-not $p.WaitForExit(5000)) { $p | Stop-Process -Force; 'The app had to be stopped by force.' }
    Start-Sleep -Milliseconds 200
    Remove-Item -Recurse -Force $folder
}
