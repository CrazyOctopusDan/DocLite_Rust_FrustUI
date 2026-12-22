# Builds both Windows release packages for DocLite:
#   dist\DocLite-<version>-setup.exe     installer (NSIS, per-user)
#   dist\DocLite-<version>-portable.zip  green / portable version
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1 -SkipBuild -ExePath C:\doclite_build_target\release\doclite.exe
param(
    [string]$Version = "",
    [string]$TargetDir = "",
    [string]$ExePath = "",
    [string]$DistDir = "",
    [string]$NsisExe = "",
    [switch]$SkipBuild,
    [switch]$SkipInstaller,
    [switch]$SkipPortable
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$crate = Join-Path $root "frust_app"
$cargoToml = Join-Path $crate "Cargo.toml"
if (-not $Version) {
    $m = Select-String -LiteralPath $cargoToml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $m) { throw "Cannot read version from $cargoToml" }
    $Version = $m.Matches[0].Groups[1].Value
}
if (-not $DistDir) { $DistDir = Join-Path $root "dist" }
if (-not $TargetDir) {
    if ($env:CARGO_TARGET_DIR) { $TargetDir = $env:CARGO_TARGET_DIR }
    else { $TargetDir = Join-Path $crate "target" }
}

$viVersion = $Version
if ($viVersion -match '^([0-9]+(?:\.[0-9]+){0,3})') { $viVersion = $Matches[1] } else { $viVersion = "0.0.0" }
$parts = @($viVersion.Split('.'))
while ($parts.Count -lt 4) { $parts += "0" }
$viVersion = ($parts[0..3] -join '.')

New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

if (-not $SkipBuild) {
    Push-Location $crate
    try {
        $env:RUSTC_BOOTSTRAP = "1"
        $env:CARGO_TARGET_DIR = $TargetDir
        & cargo build --release --color never
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed ($LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
}

if (-not $ExePath) { $ExePath = Join-Path $TargetDir "release\doclite.exe" }
if (-not (Test-Path -LiteralPath $ExePath)) { throw "Release executable not found: $ExePath" }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path

$work = Join-Path $TargetDir "package\DocLite-$Version"
New-Item -ItemType Directory -Force -Path $work | Out-Null

$results = @()

if (-not $SkipPortable) {
    $portableDir = Join-Path $work "portable"
    if (Test-Path -LiteralPath $portableDir) { Remove-Item -LiteralPath $portableDir -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $portableDir | Out-Null
    Copy-Item -LiteralPath $ExePath -Destination (Join-Path $portableDir "DocLite.exe") -Force
    $readme = @"
DocLite（小文 Doc Lite）绿色版 $Version
========================================
本压缩包为绿色版：解压到任意目录后直接运行 DocLite.exe，无需安装。
不写入 Program Files，也不写开始菜单/桌面快捷方式；卸载时直接删除本目录即可。
文档与界面偏好保存在用户目录（%APPDATA%\DocLite），不会写入程序目录。

安装版请使用同版本的 DocLite-$Version-setup.exe。
"@
    Set-Content -LiteralPath (Join-Path $portableDir "README.txt") -Value $readme -Encoding utf8
    $portableZip = Join-Path $DistDir "DocLite-$Version-portable.zip"
    if (Test-Path -LiteralPath $portableZip) { Remove-Item -LiteralPath $portableZip -Force }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::CreateFromDirectory($portableDir, $portableZip, [System.IO.Compression.CompressionLevel]::Optimal, $false)
    $results += "portable: $portableZip"
}

if (-not $SkipInstaller) {
    function Find-Nsis {
        param([string]$Explicit)
        if ($Explicit -and (Test-Path -LiteralPath $Explicit)) { return (Resolve-Path -LiteralPath $Explicit).Path }
        $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
        if ($cmd) { return $cmd.Source }
        $candidates = @(
            (Join-Path $TargetDir "tools\nsis-3.13\makensis.exe"),
            (Join-Path $TargetDir "tools\nsis-3.10\makensis.exe"),
            (Join-Path $env:ProgramFiles "NSIS\makensis.exe"),
            (Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe")
        )
        foreach ($c in $candidates) {
            if ($c -and (Test-Path -LiteralPath $c)) { return $c }
        }
        $local = Get-ChildItem -LiteralPath (Join-Path $TargetDir "tools") -Recurse -Filter "makensis.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($local) { return $local.FullName }
        return $null
    }

    $makensis = Find-Nsis -Explicit $NsisExe
    if (-not $makensis) {
        # Bootstrap NSIS through winget and unpack the installer with 7-Zip.
        $tools = Join-Path $TargetDir "tools"
        $dl = Join-Path $tools "nsis_dl"
        New-Item -ItemType Directory -Force -Path $dl | Out-Null
        & winget download --id NSIS.NSIS --download-directory $dl --accept-source-agreements --accept-package-agreements --disable-interactivity
        $setup = Get-ChildItem -LiteralPath $dl -Filter "*.exe" -Recurse | Select-Object -First 1
        if (-not $setup) { throw "NSIS not found and winget download did not produce an installer." }
        $seven = @(
            (Join-Path ${env:ProgramFiles} "7-Zip\7z.exe"),
            (Join-Path ${env:ProgramFiles(x86)} "7-Zip\7z.exe"),
            (Join-Path $env:ProgramFiles "7-Zip\7z.exe")
        ) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
        if (-not $seven) { $cmd = Get-Command 7z.exe -ErrorAction SilentlyContinue; if ($cmd) { $seven = $cmd.Source } }
        $nsisDir = Join-Path $tools "nsis-3.13"
        if (-not (Test-Path -LiteralPath $nsisDir)) { New-Item -ItemType Directory -Force -Path $nsisDir | Out-Null }
        if ($seven) {
            & $seven x -y "-o$nsisDir" $setup.FullName *> $null
        } else {
            Start-Process -FilePath $setup.FullName -ArgumentList "/S", "/D=$nsisDir" -Wait
        }
        $makensis = Find-Nsis -Explicit ""
        if (-not $makensis) { throw "Failed to provision NSIS (makensis.exe not found)." }
    }

    $setupExe = Join-Path $DistDir "DocLite-$Version-setup.exe"
    if (Test-Path -LiteralPath $setupExe) { Remove-Item -LiteralPath $setupExe -Force }
    $icon = Join-Path $crate "assets\doclite.ico"
    $defs = Join-Path $work "build_defs.nsh"
    $defsText = @"
!define APP_VERSION "$Version"
!define VI_VERSION "$viVersion"
!define SOURCE_EXE "$ExePath"
!define OUTPUT_FILE "$setupExe"
!define ICON_FILE "$icon"
"@
    Set-Content -LiteralPath $defs -Value $defsText -Encoding utf8
    $nsi = Join-Path $crate "installer\doclite.nsi"
    & $makensis /V2 "/DGENERATED_DEFS=$defs" $nsi
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $setupExe)) {
        throw "makensis failed ($LASTEXITCODE)"
    }
    $results += "installer: $setupExe"
}

$results | ForEach-Object { Write-Output $_ }