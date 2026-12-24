param([string]$Output)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$source = [Drawing.Image]::FromFile((Resolve-Path assets\readydrop.png))
$bitmap = [Drawing.Bitmap]::new($source, 256, 256)
$bitmap.Save("$Output\icon.png", [Drawing.Imaging.ImageFormat]::Png)
$bitmap.Dispose()
$source.Dispose()
