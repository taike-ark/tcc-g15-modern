param(
    [Parameter(Mandatory = $true)][string]$Path,
    [Parameter(Mandatory = $true)][string]$Out,
    [Parameter(Mandatory = $true)][int]$W,
    [Parameter(Mandatory = $true)][int]$H,
    [double]$Scale = 2.0
)

Add-Type -AssemblyName PresentationCore, PresentationFramework, WindowsBase

$xaml = Get-Content -LiteralPath $Path -Raw -Encoding UTF8
$reader = New-Object System.Xml.XmlNodeReader ([xml]$xaml)
$root = [Windows.Markup.XamlReader]::Load($reader)

$root.Measure([System.Windows.Size]::new([double]$W, [double]$H))
$root.Arrange([System.Windows.Rect]::new(0, 0, [double]$W, [double]$H))
$root.UpdateLayout()

$rtb = New-Object System.Windows.Media.Imaging.RenderTargetBitmap ([int]($W * $Scale)), ([int]($H * $Scale)), (96.0 * $Scale), (96.0 * $Scale), ([System.Windows.Media.PixelFormats]::Pbgra32)
$rtb.Render($root)

$enc = New-Object System.Windows.Media.Imaging.PngBitmapEncoder
$enc.Frames.Add([System.Windows.Media.Imaging.BitmapFrame]::Create($rtb))
$fs = [System.IO.File]::Create($Out)
$enc.Save($fs)
$fs.Close()
Write-Host ("rendered: " + $Out)
