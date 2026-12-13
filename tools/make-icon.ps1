param([string]$outDir = ".")
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'
$S = 1024

function C([int]$a, [int]$r, [int]$g, [int]$b) { [System.Drawing.Color]::FromArgb($a, $r, $g, $b) }
function P([float]$x, [float]$y) { New-Object System.Drawing.PointF($x, $y) }

function New-RoundRect([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

# Ant silhouette (head up = flying "against gravity")
function New-AntPath {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $p.FillMode = 'Winding'
    $p.AddEllipse(512 - 122, 560, 244, 300)       # abdomen
    $p.AddEllipse(512 - 64, 405, 128, 165)        # thorax
    $p.AddEllipse(512 - 86, 222, 172, 172)        # head
    $legPen = New-Object System.Drawing.Pen([System.Drawing.Color]::White, 40)
    $legPen.StartCap = 'Round'; $legPen.EndCap = 'Round'; $legPen.LineJoin = 'Round'
    $antPen = New-Object System.Drawing.Pen([System.Drawing.Color]::White, 30)
    $antPen.StartCap = 'Round'; $antPen.EndCap = 'Round'; $antPen.LineJoin = 'Round'
    $legs = @(
        @((P 480 455), (P 380 400), (P 318 300)),
        @((P 478 495), (P 350 500), (P 262 580)),
        @((P 482 535), (P 385 620), (P 330 745))
    )
    $antennae = @(, @((P 478 250), (P 425 160), (P 352 122)))
    foreach ($side in 1, -1) {
        foreach ($set in @(@($legs, $legPen), @($antennae, $antPen))) {
            foreach ($line in $set[0]) {
                $pts = [System.Drawing.PointF[]]($line | ForEach-Object { P (512 + $side * ($_.X - 512)) $_.Y })
                $lp = New-Object System.Drawing.Drawing2D.GraphicsPath
                $lp.AddLines($pts)
                $lp.Widen($set[1])
                $p.AddPath($lp, $false)
            }
        }
    }
    $p
}

function Add-Ring([System.Drawing.Graphics]$g, [bool]$front) {
    $state = $g.Save()
    $g.TranslateTransform(512, 560)
    $g.RotateTransform(-18)
    if ($front) { $g.SetClip((New-Object System.Drawing.RectangleF(-600, 0, 1200, 600))) }
    else { $g.SetClip((New-Object System.Drawing.RectangleF(-600, -600, 1200, 600))) }
    $rect = New-Object System.Drawing.RectangleF(-400, -118, 800, 236)
    $br = New-Object System.Drawing.Drawing2D.LinearGradientBrush((P -440 0), (P 440 0), (C 255 125 249 255), (C 255 255 214 102))
    $pen = New-Object System.Drawing.Pen($br, 34)
    if (-not $front) { $pen.Color = (C 150 255 255 255); $pen = New-Object System.Drawing.Pen((C 120 210 230 255), 30) }
    $g.DrawEllipse($pen, $rect)
    $g.Restore($state)
}

$bmp = New-Object System.Drawing.Bitmap($S, $S, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = 'AntiAlias'; $g.PixelOffsetMode = 'HighQuality'; $g.CompositingQuality = 'HighQuality'
$g.Clear([System.Drawing.Color]::Transparent)

# Glass tile with aurora gradient
$tile = New-RoundRect 40 40 944 944 230
$bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush((P 40 40), (P 984 984), (C 255 59 130 246), (C 255 236 72 153))
$blend = New-Object System.Drawing.Drawing2D.ColorBlend(3)
$blend.Colors = @((C 255 56 132 255), (C 255 124 77 255), (C 255 236 72 153))
$blend.Positions = @(0.0, 0.55, 1.0)
$bg.InterpolationColors = $blend
$g.FillPath($bg, $tile)

# Soft inner glow blobs (aurora)
$g.SetClip($tile)
foreach ($b in @(@(150, 620, 520, (C 90 34 211 238)), @(560, 80, 460, (C 70 255 255 255)))) {
    $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $gp.AddEllipse([float]$b[0], [float]$b[1], [float]$b[2], [float]$b[2])
    $pb = New-Object System.Drawing.Drawing2D.PathGradientBrush($gp)
    $pb.CenterColor = $b[3]; $pb.SurroundColors = @((C 0 255 255 255))
    $g.FillPath($pb, $gp)
}
# Top glass sheen
$sheen = New-Object System.Drawing.Drawing2D.LinearGradientBrush((P 0 40), (P 0 520), (C 95 255 255 255), (C 0 255 255 255))
$g.FillRectangle($sheen, 40, 40, 944, 480)
$g.ResetClip()

$g.TranslateTransform(512, 530); $g.ScaleTransform(0.86, 0.86); $g.TranslateTransform(-512, -512)
# Back half of orbit ring (behind the ant)
Add-Ring $g $false

# Ant: drop shadow, then body
$ant = New-AntPath
for ($i = 6; $i -ge 1; $i--) {
    $sh = $ant.Clone()
    $m = New-Object System.Drawing.Drawing2D.Matrix
    $m.Translate(0, 10 + $i * 5)
    $sh.Transform($m)
    $g.FillPath((New-Object System.Drawing.SolidBrush((C 16 20 10 60))), $sh)
}
$antBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush((P 0 120), (P 0 860), (C 255 255 255 255), (C 255 226 232 255))
$g.FillPath($antBrush, $ant)

# Front half of orbit ring + sparkle
Add-Ring $g $true
function Add-Sparkle([float]$cx, [float]$cy, [float]$r) {
    $sp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $k = $r * 0.22
    $sp.AddPolygon([System.Drawing.PointF[]]@((P $cx ($cy - $r)), (P ($cx + $k) ($cy - $k)), (P ($cx + $r) $cy), (P ($cx + $k) ($cy + $k)), (P $cx ($cy + $r)), (P ($cx - $k) ($cy + $k)), (P ($cx - $r) $cy), (P ($cx - $k) ($cy - $k))))
    $g.FillPath((New-Object System.Drawing.SolidBrush((C 255 255 255 255))), $sp)
}
Add-Sparkle 812 250 62
Add-Sparkle 222 300 34

$g.ResetTransform()
# Glass rim
$rim = New-Object System.Drawing.Pen((C 110 255 255 255), 10)
$g.DrawPath($rim, (New-RoundRect 45 45 934 934 225))
$g.Dispose()

$master = Join-Path $outDir "icon-1024.png"
$bmp.Save($master, [System.Drawing.Imaging.ImageFormat]::Png)

# Downscaled PNGs + multi-size ICO (PNG-compressed entries)
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$pngs = @{}
foreach ($sz in $sizes) {
    $small = New-Object System.Drawing.Bitmap($sz, $sz, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $sg = [System.Drawing.Graphics]::FromImage($small)
    $sg.InterpolationMode = 'HighQualityBicubic'; $sg.PixelOffsetMode = 'HighQuality'; $sg.CompositingQuality = 'HighQuality'
    $sg.DrawImage($bmp, 0, 0, $sz, $sz)
    $sg.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $small.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngs[$sz] = $ms.ToArray()
    if ($sz -eq 256) { [System.IO.File]::WriteAllBytes((Join-Path $outDir "icon.png"), $pngs[$sz]) }
    $small.Dispose()
}
$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter($out)
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($sz in $sizes) {
    $dim = if ($sz -ge 256) { 0 } else { $sz }
    $w.Write([byte]$dim); $w.Write([byte]$dim); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pngs[$sz].Length); $w.Write([uint32]$offset)
    $offset += $pngs[$sz].Length
}
foreach ($sz in $sizes) { $w.Write($pngs[$sz]) }
$w.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $outDir "icon.ico"), $out.ToArray())
$bmp.Dispose()
"ok"
