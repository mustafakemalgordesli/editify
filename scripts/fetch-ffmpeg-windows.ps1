# Downloads a static LGPL ffmpeg/ffprobe for Windows x64 (FFmpeg-Builds, formerly BtbN)
# into vendor/ffmpeg/windows-x64/. LGPL builds contain no GPL/nonfree code and
# include the Media Foundation and OpenH264 H.264 encoders Editify uses.
$ErrorActionPreference = "Stop"

$Series = "9.1"
$Asset = "ffmpeg-n$Series-latest-win64-lgpl-$Series.zip"
$Url = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/$Asset"

$Root = Split-Path -Parent $PSScriptRoot
$Work = Join-Path $Root "target\ffmpeg-win"
$Out = Join-Path $Root "vendor\ffmpeg\windows-x64"
New-Item -ItemType Directory -Force -Path $Work, $Out | Out-Null

$Zip = Join-Path $Work $Asset
if (-not (Test-Path $Zip)) {
    Write-Host "Downloading $Url"
    Invoke-WebRequest -Uri $Url -OutFile $Zip
}
$Extract = Join-Path $Work "x"
if (Test-Path $Extract) { Remove-Item -Recurse -Force $Extract }
Expand-Archive -Path $Zip -DestinationPath $Extract

$Bin = Get-ChildItem -Path $Extract -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
$Dir = $Bin.Directory.FullName
Copy-Item (Join-Path $Dir "ffmpeg.exe"), (Join-Path $Dir "ffprobe.exe") $Out -Force
$License = Get-ChildItem -Path $Extract -Recurse -Filter "LICENSE.txt" | Select-Object -First 1
if ($License) { Copy-Item $License.FullName (Join-Path $Out "FFMPEG-LICENSE.txt") -Force }
"FFmpeg $Series LGPL static build from FFmpeg-Builds/FFmpeg-Builds: $Url" | Set-Content (Join-Path $Out "FFMPEG-BUILD.txt")

& (Join-Path $Out "ffmpeg.exe") -hide_banner -encoders | Select-String "h264_mf|libopenh264"
Write-Host "Done: $Out"
