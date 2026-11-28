# Builds dist/Editify-<version>-windows-x64-setup.exe (NSIS installer) and a
# portable zip. Run scripts/fetch-ffmpeg-windows.ps1 first (once).
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (-not (Test-Path "vendor\ffmpeg\windows-x64\ffmpeg.exe")) { throw "Run scripts/fetch-ffmpeg-windows.ps1 first" }
$Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$CfgVersion = (Select-String -Path packaging\windows.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($Version -ne $CfgVersion) { throw "packaging/windows.toml version ($CfgVersion) != Cargo.toml ($Version)" }

cargo packager -c packaging/windows.toml --release -f nsis
if ($LASTEXITCODE -ne 0) { throw "cargo packager failed" }
$Setup = Get-ChildItem "dist\windows" -Recurse -Filter "*.exe" | Select-Object -First 1
Copy-Item $Setup.FullName "dist\Editify-$Version-windows-x64-setup.exe" -Force

# Portable zip: unpack and run, nothing to install.
$Stage = Join-Path $env:TEMP "editify-portable"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path "$Stage\Editify\licenses" | Out-Null
Copy-Item "target\release\editify.exe" "$Stage\Editify\Editify.exe"
Copy-Item "vendor\ffmpeg\windows-x64\ffmpeg.exe", "vendor\ffmpeg\windows-x64\ffprobe.exe" "$Stage\Editify\"
Copy-Item "vendor\ffmpeg\windows-x64\FFMPEG-*.txt", "LICENSES\*" "$Stage\Editify\licenses\"
$Zip = "dist\Editify-$Version-windows-x64-portable.zip"
if (Test-Path $Zip) { Remove-Item $Zip }
Compress-Archive -Path "$Stage\Editify" -DestinationPath $Zip
Write-Host "Created dist\Editify-$Version-windows-x64-setup.exe and $Zip"
