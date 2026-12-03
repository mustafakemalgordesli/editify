# Builds dist/Editify-<version>-windows-x64-setup.exe (NSIS installer) and a
# portable zip. Run scripts/fetch-ffmpeg-windows.ps1 first (once).
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (-not (Test-Path "vendor\ffmpeg\windows-x64\ffmpeg.exe")) { throw "Run scripts/fetch-ffmpeg-windows.ps1 first" }
$Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$CfgVersion = (Select-String -Path packaging\windows.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($Version -ne $CfgVersion) { throw "packaging/windows.toml version ($CfgVersion) != Cargo.toml ($Version)" }

# Code signing, only when a certificate is provided (see docs/signing.md):
# WINDOWS_CERTIFICATE = the .pfx file as base64, WINDOWS_CERTIFICATE_PASSWORD.
# Signed files don't trigger the SmartScreen "unknown publisher" warning
# (an OV certificate still needs some download reputation first).
$SignTool = $null
$Pfx = $null
if ($env:WINDOWS_CERTIFICATE) {
    $Pfx = Join-Path $env:TEMP "editify-signing.pfx"
    [IO.File]::WriteAllBytes($Pfx, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE))
    $SignTool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Recurse -Filter signtool.exe |
        Where-Object { $_.FullName -like "*\x64\*" } | Sort-Object FullName -Descending | Select-Object -First 1
    if (-not $SignTool) { throw "signtool.exe not found (Windows SDK)" }
}
function Sign-File($Path) {
    if (-not $SignTool) { return }
    & $SignTool.FullName sign /f $Pfx /p $env:WINDOWS_CERTIFICATE_PASSWORD /fd SHA256 `
        /tr http://timestamp.digicert.com /td SHA256 /d "Editify" $Path
    if ($LASTEXITCODE -ne 0) { throw "signing $Path failed" }
}

# Build and sign the app first, so the installer and the zip carry the signed exe
# (cargo packager's own build step then finds it up to date).
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
# The desktop and Start menu shortcuts show the icon embedded in the exe
# (build.rs); fail here rather than ship one that shows the generic icon.
Add-Type -Namespace Editify -Name Shell -MemberDefinition @"
[DllImport("shell32.dll", CharSet = CharSet.Unicode)]
public static extern uint ExtractIconEx(string file, int index, IntPtr[] large, IntPtr[] small, uint count);
"@
$IconCount = [Editify.Shell]::ExtractIconEx((Resolve-Path "target\release\editify.exe").Path, -1, $null, $null, 0)
if ($IconCount -lt 1) { throw "target\release\editify.exe has no embedded icon (build.rs / winresource)" }
Write-Host "editify.exe carries $IconCount icon(s)"
Sign-File "target\release\editify.exe"

cargo packager -c packaging/windows.toml --release -f nsis
if ($LASTEXITCODE -ne 0) { throw "cargo packager failed" }
$Setup = Get-ChildItem "dist\windows" -Recurse -Filter "*.exe" | Select-Object -First 1
Copy-Item $Setup.FullName "dist\Editify-$Version-windows-x64-setup.exe" -Force
Sign-File "dist\Editify-$Version-windows-x64-setup.exe"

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
if ($Pfx) { Remove-Item $Pfx -Force }
Write-Host "Created dist\Editify-$Version-windows-x64-setup.exe and $Zip"
