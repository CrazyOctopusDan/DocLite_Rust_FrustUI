param(
    [string]$Video = "C:\Users\Dell\AppData\Local\Temp\screen_recording_2026-12-11_13-20-21.mp4",
    [string]$OutDir = "D:\PC_DATA\workspace\DocLite_Rust\app\shots\jitter"
)
Add-Type -AssemblyName PresentationCore, WindowsBase
$player = New-Object System.Windows.Media.MediaPlayer
$player.Volume = 0
$player.ScrubbingEnabled = $true
$opened = $false
$player.add_MediaOpened({ $script:opened = $true })
$player.Open([uri]$Video)
for ($i = 0; $i -lt 100 -and -not $opened; $i++) {
    [System.Windows.Threading.Dispatcher]::CurrentDispatcher.Invoke(
        [System.Windows.Threading.DispatcherPriority]::Background, [action] { })
    Start-Sleep -Milliseconds 100
}
if (-not $opened) { Write-Output "open failed"; exit 1 }
$w = $player.NaturalVideoWidth
$h = $player.NaturalVideoHeight
foreach ($ms in @(1698, 1764, 1896, 1929, 2259, 2457, 2589, 2787, 3050)) {
    $player.Position = [TimeSpan]::FromMilliseconds($ms)
    Start-Sleep -Milliseconds 250
    [System.Windows.Threading.Dispatcher]::CurrentDispatcher.Invoke(
        [System.Windows.Threading.DispatcherPriority]::Background, [action] { })
    $dv = New-Object System.Windows.Media.DrawingVisual
    $dc = $dv.RenderOpen()
    $dc.DrawVideo($player, (New-Object System.Windows.Rect(0, 0, $w, $h)))
    $dc.Close()
    $rtb = New-Object System.Windows.Media.Imaging.RenderTargetBitmap($w, $h, 96, 96, [System.Windows.Media.PixelFormats]::Pbgra32)
    $rtb.Render($dv)
    $enc = New-Object System.Windows.Media.Imaging.PngBitmapEncoder
    $enc.Frames.Add([System.Windows.Media.Imaging.BitmapFrame]::Create($rtb))
    $path = Join-Path $OutDir ("f_{0:d4}.png" -f $ms)
    $fs = [System.IO.File]::Create($path)
    $enc.Save($fs)
    $fs.Close()
    Write-Output $path
}
$player.Close()
