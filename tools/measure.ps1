# Measures the release exe idle in the tray: at first start and after 100 open
# and close cycles. It never trims the working set.
param([int]$Cycles = 100, [int]$SettleSeconds = 5, [int]$IdleSeconds = 15)
. "$PSScriptRoot\common.ps1"
Assert-NotRunning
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
        if ($i -in 1, 10, 50) { Start-Sleep 1; $rows += Read-Now "After $i" }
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
}
