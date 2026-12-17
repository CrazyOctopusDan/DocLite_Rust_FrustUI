param(
    [string]$Video = "C:\Users\Dell\AppData\Local\Temp\screen_recording_2026-12-11_13-20-21.mp4",
    [int]$StepMs = 33,
    [int]$From = 1500,
    [int]$To = 3200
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

function Measure-Ink($buf, $stride, $x0, $y0, $x1, $y1) {
    $minY = 9999; $maxY = -1; $minX = 9999; $ink = 0
    for ($y = $y0; $y -lt $y1; $y++) {
        for ($x = $x0; $x -lt $x1; $x++) {
            $i = $y * $stride + $x * 4
            if (($buf[$i] + $buf[$i + 1] + $buf[$i + 2]) -lt 330) {
                $ink++
                if ($y -lt $minY) { $minY = $y }
                if ($y -gt $maxY) { $maxY = $y }
                if ($x -lt $minX) { $minX = $x }
            }
        }
    }
    return "$minY,$maxY,$minX,$ink"
}

$t = $From
$prev = ""
while ($t -lt $To) {
    $player.Position = [TimeSpan]::FromMilliseconds($t)
    Start-Sleep -Milliseconds 120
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
    $l1 = Measure-Ink $buf $stride 0 128 1026 177
    $l2 = Measure-Ink $buf $stride 0 177 1026 232
    $line = "t=$t l1=[$l1] l2=[$l2]"
    if ($line -ne $prev) { Write-Output $line; $prev = $line }
    $t += $StepMs
}
$player.Close()
