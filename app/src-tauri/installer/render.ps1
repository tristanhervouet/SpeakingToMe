# Renders sidebar.html and header.html into the 24-bit BMP files the NSIS
# installer needs (headless Edge for the drawing, System.Drawing for BMP).
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
$profile = Join-Path $env:TEMP "stm-installer-render"
Add-Type -AssemblyName System.Drawing
foreach ($img in @(@{ name = "sidebar"; w = 164; h = 314 }, @{ name = "header"; w = 150; h = 57 })) {
    $png = Join-Path $env:TEMP "$($img.name).png"
    $url = "file:///" + ((Join-Path $here "$($img.name).html") -replace "\\", "/")
    & $edge --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 `
        "--window-size=$($img.w),$($img.h)" --virtual-time-budget=2000 "--user-data-dir=$profile" `
        "--screenshot=$png" $url 2>&1 | Out-Null
    $src = [System.Drawing.Image]::FromFile($png)
    $bmp = New-Object System.Drawing.Bitmap($img.w, $img.h, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.DrawImage($src, 0, 0, $img.w, $img.h)
    $g.Dispose(); $src.Dispose()
    $bmp.Save((Join-Path $here "$($img.name).bmp"), [System.Drawing.Imaging.ImageFormat]::Bmp)
    $bmp.Dispose()
    Copy-Item $png (Join-Path $env:TEMP "$($img.name)-preview.png") -Force
}
"ok"
