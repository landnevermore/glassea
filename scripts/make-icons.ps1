# Rendert assets/glassea-icon.svg zu glassea-icon.png, glassea.ico und glassea-64.rgba.
# Braucht Microsoft Edge (headless Screenshot) und .NET System.Drawing.
param(
    [string]$Svg = (Join-Path $PSScriptRoot '..\assets\glassea-icon.svg'),
    [string]$OutDir = (Join-Path $PSScriptRoot '..\assets')
)
$ErrorActionPreference = 'Stop'
$Svg = (Resolve-Path $Svg).Path
$OutDir = (Resolve-Path $OutDir).Path
$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
if (-not (Test-Path $edge)) { throw "Edge nicht gefunden: $edge" }

$tmp = Join-Path $env:TEMP 'glassea-icons'
New-Item -ItemType Directory -Force $tmp | Out-Null
$png256 = Join-Path $tmp 'glassea-256.png'
if (Test-Path $png256) { Remove-Item $png256 -Force }
$ErrorActionPreference = 'Continue'
& $edge --headless=new --disable-gpu --hide-scrollbars --default-background-color=00000000 --window-size=256,256 --screenshot="$png256" ([Uri]$Svg).AbsoluteUri 2>$null | Out-Null
$ErrorActionPreference = 'Stop'
Start-Sleep -Milliseconds 800
if (-not (Test-Path $png256)) { throw 'Edge-Screenshot fehlgeschlagen' }

Add-Type -AssemblyName System.Drawing
$src = [System.Drawing.Image]::FromFile($png256)
$sizes = 16, 32, 48, 64, 128, 256
foreach ($s in $sizes) {
    $bmp = New-Object System.Drawing.Bitmap($s, $s)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.DrawImage($src, 0, 0, $s, $s)
    $g.Dispose()
    $bmp.Save((Join-Path $tmp "icon-$s.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}
$src.Dispose()
Copy-Item (Join-Path $tmp 'icon-256.png') (Join-Path $OutDir 'glassea-icon.png') -Force

# ICO mit klassischen BMP-Frames (winres/rc kann keine PNG-Frames verarbeiten).
$frames = @()
foreach ($s in $sizes) {
    $bmp = New-Object System.Drawing.Bitmap((Join-Path $tmp "icon-$s.png"))
    $rect = New-Object System.Drawing.Rectangle(0, 0, $s, $s)
    $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stride = $data.Stride
    $abs = [Math]::Abs($stride)
    $raw = New-Object byte[] ($abs * $s)
    [Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)
    $bmp.UnlockBits($data)
    $bottomUp = $stride -lt 0
    $maskRow = [Math]::Ceiling([Math]::Ceiling($s / 8) / 4) * 4
    $mask = New-Object byte[] ($maskRow * $s)
    $ms = New-Object IO.MemoryStream
    $w = New-Object IO.BinaryWriter($ms)
    $w.Write([UInt32]40); $w.Write([Int32]$s); $w.Write([Int32]($s * 2)); $w.Write([UInt16]1); $w.Write([UInt16]32)
    $w.Write([UInt32]0); $w.Write([UInt32]($raw.Length + $mask.Length))
    $w.Write([Int32]0); $w.Write([Int32]0); $w.Write([UInt32]0); $w.Write([UInt32]0)
    if ($bottomUp) { $w.Write($raw) } else { for ($y = $s - 1; $y -ge 0; $y--) { $w.Write($raw, $y * $abs, $abs) } }
    $w.Write($mask)
    $w.Flush()
    $frames += , @{ Size = $s; Data = $ms.ToArray() }
    $w.Dispose(); $bmp.Dispose()
}
$ms = New-Object IO.MemoryStream
$bw = New-Object IO.BinaryWriter($ms)
$bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]$frames.Count)
$offset = 6 + 16 * $frames.Count
foreach ($f in $frames) {
    $d = if ($f.Size -eq 256) { 0 } else { $f.Size }
    $bw.Write([Byte]$d); $bw.Write([Byte]$d); $bw.Write([Byte]0); $bw.Write([Byte]0)
    $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$f.Data.Length); $bw.Write([UInt32]$offset)
    $offset += $f.Data.Length
}
foreach ($f in $frames) { $bw.Write($f.Data) }
$bw.Flush()
[IO.File]::WriteAllBytes((Join-Path $OutDir 'glassea.ico'), $ms.ToArray())

# Roh-RGBA 64x64 für das Fenster-Icon (wird zur Laufzeit in der Akzentfarbe eingefärbt).
$bmp = New-Object System.Drawing.Bitmap((Join-Path $tmp 'icon-64.png'))
$out = New-Object byte[] ($bmp.Width * $bmp.Height * 4)
$i = 0
for ($y = 0; $y -lt $bmp.Height; $y++) {
    for ($x = 0; $x -lt $bmp.Width; $x++) {
        $c = $bmp.GetPixel($x, $y)
        $out[$i] = $c.R; $out[$i + 1] = $c.G; $out[$i + 2] = $c.B; $out[$i + 3] = $c.A
        $i += 4
    }
}
$bmp.Dispose()
[IO.File]::WriteAllBytes((Join-Path $OutDir 'glassea-64.rgba'), $out)
Get-ChildItem $OutDir -Filter 'glassea*' | Select-Object Name, Length
