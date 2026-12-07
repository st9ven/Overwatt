# Downloads the pinned PresentMon console build (MIT, Intel) into app/resources
# so it ships inside the installer. Used by CI and the release workflow.
# Requires the GitHub CLI with GH_TOKEN set.
$ErrorActionPreference = "Stop"
$version = if ($env:PRESENTMON_VERSION) { $env:PRESENTMON_VERSION } else { "2.6.0" }
$dest = Join-Path $PSScriptRoot "..\app\resources"
New-Item -ItemType Directory -Force $dest | Out-Null

gh release download "v$version" -R GameTechDev/PresentMon -p "PresentMon-$version-x64.exe" -D $dest --clobber
Move-Item -Force (Join-Path $dest "PresentMon-$version-x64.exe") (Join-Path $dest "PresentMon.exe")

# GitHub's license endpoint finds the license file whatever its name is.
$b64 = gh api repos/GameTechDev/PresentMon/license --jq .content
$license = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String(($b64 -join '')))
if ($license -notmatch 'Intel') { throw "Unexpected PresentMon license text" }
Set-Content (Join-Path $dest "PresentMon-LICENSE.txt") $license -Encoding utf8
Write-Host "PresentMon $version ready in $dest"
