# Downloads the pinned PresentMon console build (MIT, Intel) into app/resources
# so it ships inside the installer and the CLI zip. Used by CI and releases.
# Requires the GitHub CLI with GH_TOKEN set.
#
# Integrity: the file must match the SHA-256 that GitHub publishes for the release
# asset and, once pinned, the value in tools/presentmon.sha256. Any mismatch fails.
$ErrorActionPreference = "Stop"
$version = if ($env:PRESENTMON_VERSION) { $env:PRESENTMON_VERSION } else { "2.6.0" }
$asset = "PresentMon-$version-x64.exe"
$dest = Join-Path $PSScriptRoot "..\app\resources"
New-Item -ItemType Directory -Force $dest | Out-Null

gh release download "v$version" -R GameTechDev/PresentMon -p $asset -D $dest --clobber
$file = Join-Path $dest $asset
$actual = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
Write-Host "PresentMon $version SHA-256: $actual"

$published = gh api "repos/GameTechDev/PresentMon/releases/tags/v$version" --jq ".assets[] | select(.name == \"$asset\") | .digest"
if ($published) {
    $published = $published.Trim().ToLower() -replace '^sha256:', ''
    if ($published -ne $actual) { throw "PresentMon hash $actual does not match GitHub's published digest $published" }
    Write-Host "Matches the digest GitHub publishes for $asset."
}

$pinFile = Join-Path $PSScriptRoot "presentmon.sha256"
if (Test-Path $pinFile) {
    $pinned = (Get-Content $pinFile -Raw).Trim().ToLower()
    if ($pinned -ne $actual) { throw "PresentMon hash $actual does not match the pinned value $pinned" }
    Write-Host "Matches the pinned hash in tools/presentmon.sha256."
}

Move-Item -Force $file (Join-Path $dest "PresentMon.exe")

# GitHub's license endpoint finds the license file whatever its name is.
$b64 = gh api repos/GameTechDev/PresentMon/license --jq .content
$license = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String(($b64 -join '')))
if ($license -notmatch 'Intel') { throw "Unexpected PresentMon license text" }
Set-Content (Join-Path $dest "PresentMon-LICENSE.txt") $license -Encoding utf8
Write-Host "PresentMon $version ready in $dest"
