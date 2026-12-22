# Draws assets/app.ico: three jars on a shelf. Run only when the icon changes.
Add-Type -AssemblyName System.Drawing
$out = Join-Path $PSScriptRoot '..\assets\app.ico'
$images = foreach ($s in 16, 20, 24, 32, 48, 64, 256) {
    $bmp = New-Object Drawing.Bitmap $s, $s
    $g = [Drawing.Graphics]::FromImage($bmp)
    $k = $s / 16
    function Fill-Box($color, $x, $y, $w, $h) {
        $b = New-Object Drawing.SolidBrush ([Drawing.ColorTranslator]::FromHtml($color))
        $x0 = [Math]::Round($x * $k); $y0 = [Math]::Round($y * $k)
        $x1 = [Math]::Round(($x + $w) * $k); $y1 = [Math]::Round(($y + $h) * $k)
        $g.FillRectangle($b, [int]$x0, [int]$y0, [int]($x1 - $x0), [int]($y1 - $y0))
        $b.Dispose()
    }
    $jars = @(@(1, '#D9482B'), @(6, '#E9A820'), @(11, '#2F9E6E'))
    foreach ($j in $jars) {
        Fill-Box '#8A94A0' $j[0] 2 4 2      # lid
        Fill-Box $j[1] $j[0] 4 4 8          # jar
        Fill-Box '#FFFFFF' $j[0] 7 4 2      # label
    }
    Fill-Box '#8B5A33' 0 12 16 2            # shelf
    $g.Dispose()
    $ms = New-Object IO.MemoryStream
    $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    [pscustomobject]@{ Size = $s; Bytes = $ms.ToArray() }
}
$fs = [IO.File]::Create($out)
$w = New-Object IO.BinaryWriter $fs
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($i in $images) {
    $dim = [byte]($i.Size % 256)
    $w.Write($dim); $w.Write($dim); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$i.Bytes.Length); $w.Write([uint32]$offset)
    $offset += $i.Bytes.Length
}
foreach ($i in $images) { $w.Write($i.Bytes) }
$w.Close()
