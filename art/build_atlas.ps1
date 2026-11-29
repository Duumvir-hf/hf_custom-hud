# Build the `large` dashboard atlas: take a 1060 x 338 frame and place it at 1:1 in the top-left
# corner of a 4096 x 4096 transparent PNG, which is the size every Media/Tex slice is loaded at.
#
#   powershell -ExecutionPolicy Bypass -File art\build_atlas.ps1 -Source ref\largehud_new.png
#
# -CutWindows additionally erases the two ship-panel windows to alpha 0, for a build that draws the
# panels *behind* the frame. The current dashboard draws them over the art, so the art's opaque
# screens are what you want and the switch stays off.
#
# PowerShell note: the parameter is `[string]$Source`, and variables are case-insensitive, so do not
# reuse `$source` for the loaded bitmap - the type constraint would turn it into a string.

param(
    [Parameter(Mandatory = $true)][string]$Source,
    [string]$Destination = 'release\Media\Tex\Midground6.png',
    [switch]$CutWindows
)

Add-Type -AssemblyName System.Drawing

# The windows, in artwork pixels (must match src/example2.rs).
$windows = @(
    @{ X = 675; Y = 139; W = 187; H = 145 },  # enemy ship panel
    @{ X = 4;   Y = 124; W = 210; H = 210 }   # player x-ray
)

$sourcePath = (Resolve-Path -LiteralPath $Source).Path
$frame = [System.Drawing.Image]::FromFile($sourcePath)
if ($frame.Width -ne 1060 -or $frame.Height -ne 338) {
    throw "Expected a 1060 x 338 frame, got $($frame.Width) x $($frame.Height)"
}

if ($CutWindows) {
    $editable = New-Object System.Drawing.Bitmap 1060, 338, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $paste = [System.Drawing.Graphics]::FromImage($editable)
    $paste.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceCopy
    $paste.DrawImage($frame, 0, 0, 1060, 338)
    $paste.Dispose()
    $transparent = [System.Drawing.Color]::FromArgb(0, 0, 0, 0)
    foreach ($window in $windows) {
        for ($y = $window.Y; $y -lt $window.Y + $window.H; $y++) {
            for ($x = $window.X; $x -lt $window.X + $window.W; $x++) {
                $editable.SetPixel($x, $y, $transparent)
            }
        }
    }
    $frame.Dispose()
    $frame = $editable
}

$atlas = New-Object System.Drawing.Bitmap 4096, 4096, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$graphics = [System.Drawing.Graphics]::FromImage($atlas)
$graphics.Clear([System.Drawing.Color]::Transparent)
$graphics.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceCopy
$graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
$graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
$graphics.DrawImage(
    $frame,
    (New-Object System.Drawing.Rectangle 0, 0, 1060, 338),
    (New-Object System.Drawing.Rectangle 0, 0, 1060, 338),
    [System.Drawing.GraphicsUnit]::Pixel)
$graphics.Dispose()
$atlas.Save((Join-Path (Get-Location) $Destination), [System.Drawing.Imaging.ImageFormat]::Png)
$atlas.Dispose()
$frame.Dispose()

$written = Get-Item $Destination
"wrote $($written.FullName) ($($written.Length) bytes)"
