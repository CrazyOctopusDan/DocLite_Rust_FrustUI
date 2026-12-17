param(
    [string]$Video = "C:\Users\Dell\AppData\Local\Temp\screen_recording_2026-12-11_13-20-21.mp4",
    [int]$StepMs = 50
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
$dur = [int]$player.NaturalDuration.TimeSpan.TotalMilliseconds
Write-Output "size=${w}x${h} duration_ms=$dur step=$StepMs"

# Ink features for the paragraph's two lines, and for the heading.
$regions = @{
    h1 = @(0, 40, 1026, 130)
    l1 = @(0, 140, 1026, 180)
    l2 = @(0, 180, 1026, 235)
}
$t = 0
while ($t -lt $dur) {
    $player.Position = [TimeSpan]::FromMilliseconds($t)
    Start-Sleep -Milliseconds 180
    [System.Windows.Threading.Dispatcher]::CurrentDispatcher.Invoke(
        [System.Windows.Threading.DispatcherPriority]::Background, [action] { })
    $dv = New-Object System.Windows.Media.DrawingVisual
    $dc = $dv.RenderOpen()
    $dc.DrawVideo($player, (New-Object System.Windows.Rect(0, 0, $w, $h)))
    $dc.Close()
    $rtb = New-Object System.Windows.Media.Imaging.RenderTargetBitmap($w, $h, 96, 96, [System.Windows.Media.PixelFormats]::Pbgra32)
    $rtb.Render($dv)
    $stride = $w * 4
    $buf = New-Object byte[] ($stride * $h)
    $rtb.CopyPixels($buf, $stride, 0)
    $parts = New-Object System.Collections.Generic.List[string]
    foreach ($key in @('h1', 'l1', 'l2')) {
        $r = $regions[$key]
        $minX = 9999; $minY = 9999; $ink = 0
        for ($y = $r[1]; $y -lt $r[3]; $y++) {
            for ($x = $r[0]; $x -lt $r[2]; $x++) {
                $i = $y * $stride + $x * 4
                if (($buf[$i] + $buf[$i + 1] + $buf[$i + 2]) -lt 300) {
                    $ink++
                    if ($x -lt $minX) { $minX = $x }
                    if ($y -lt $minY) { $minY = $y }
                }
            }
        }
        $parts.Add("$key=${minX},${minY},$ink")
    }
    Write-Output ("t={0} {1}" -f $t, ($parts -join " "))
    $t += $StepMs
}
$player.Close()
