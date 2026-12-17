param(
    [string]$Video = "C:\Users\Dell\AppData\Local\Temp\screen_recording_2026-12-11_13-20-21.mp4",
    [string]$OutDir = "D:\PC_DATA\workspace\DocLite_Rust\app\shots\jitter",
    [int]$Count = 12
)
Add-Type -AssemblyName PresentationCore, WindowsBase
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$player = New-Object System.Windows.Media.MediaPlayer
$player.Volume = 0
$player.ScrubbingEnabled = $true
$opened = $false
$player.add_MediaOpened({ $script:opened = $true })
$player.Open([uri]$Video)
for ($i = 0; $i -lt 100 -and -not $opened; $i++) {
    [System.Windows.Threading.Dispatcher]::CurrentDispatcher.Invoke(
        [System.Windows.Threading.DispatcherPriority]::Background,
        [action] { })
    Start-Sleep -Milliseconds 100
}
if (-not $opened) { Write-Output "media did not open"; exit 1 }

$w = $player.NaturalVideoWidth
$h = $player.NaturalVideoHeight
$dur = $player.NaturalDuration.TimeSpan.TotalMilliseconds
Write-Output "size=${w}x${h} duration_ms=$dur"

for ($n = 0; $n -lt $Count; $n++) {
    $ms = [int]($dur * ($n + 0.5) / $Count)
    $player.Position = [TimeSpan]::FromMilliseconds($ms)
    Start-Sleep -Milliseconds 350
    [System.Windows.Threading.Dispatcher]::CurrentDispatcher.Invoke(
        [System.Windows.Threading.DispatcherPriority]::Background,
        [action] { })
    $dv = New-Object System.Windows.Media.DrawingVisual
    $dc = $dv.RenderOpen()
    $rect = New-Object System.Windows.Rect(0, 0, $w, $h)
    $dc.DrawVideo($player, $rect)
    $dc.Close()
    $rtb = New-Object System.Windows.Media.Imaging.RenderTargetBitmap($w, $h, 96, 96, [System.Windows.Media.PixelFormats]::Pbgra32)
    $rtb.Render($dv)
    $enc = New-Object System.Windows.Media.Imaging.PngBitmapEncoder
    $enc.Frames.Add([System.Windows.Media.Imaging.BitmapFrame]::Create($rtb))
    $path = Join-Path $OutDir ("frame_{0:d2}.png" -f $n)
    $fs = [System.IO.File]::Create($path)
    $enc.Save($fs)
    $fs.Close()
    Write-Output "$path at $ms"
}
$player.Close()
