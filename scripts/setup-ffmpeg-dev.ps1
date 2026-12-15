<#
.SYNOPSIS
  Downloads the FFmpeg headers and import libraries the video engine builds against.

.DESCRIPTION
  cadence's optional FFmpeg decoder is compiled against FFmpeg's headers (bindings are
  generated with libclang). Nothing from this folder is shipped: the application loads
  FFmpeg's DLLs at run time, and only after the user agrees (see crates/nexa-ffmpeg).
  The release is the same pinned BtbN LGPL build the application installs, so the major
  versions always match. The result goes to target/build-tools/ffmpeg-dev, which
  .cargo/config.toml passes to the build as FFMPEG_DIR.
#>
[CmdletBinding()]
param(
  [string]$Destination = (Join-Path $PSScriptRoot "..\target\build-tools\ffmpeg-dev")
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

# Keep in sync with RELEASE in crates/nexa-ffmpeg/src/lib.rs.
$Build = "n9.1-7-gb19b76de55"
$Url = "https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-$Build-win64-lgpl-shared-9.1.zip"
$Sha256 = "6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7"

$Destination = [System.IO.Path]::GetFullPath($Destination)
$Marker = Join-Path $Destination "BUILD"
if ((Test-Path $Marker) -and ((Get-Content $Marker -Raw).Trim() -eq $Build)) {
  Write-Host "FFmpeg $Build headers are already in $Destination"
  return
}

$Work = Join-Path ([System.IO.Path]::GetTempPath()) ("nexa-ffmpeg-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $Work | Out-Null
try {
  $Archive = Join-Path $Work "ffmpeg.zip"
  Write-Host "Downloading FFmpeg $Build (about 83 MB)..."
  Invoke-WebRequest -Uri $Url -OutFile $Archive -UseBasicParsing

  $Actual = (Get-FileHash -Algorithm SHA256 -Path $Archive).Hash.ToLowerInvariant()
  if ($Actual -ne $Sha256) {
    throw "The downloaded FFmpeg archive does not match the pinned checksum ($Actual)."
  }

  Expand-Archive -Path $Archive -DestinationPath $Work
  $Root = Join-Path $Work "ffmpeg-$Build-win64-lgpl-shared-9.1"

  if (Test-Path $Destination) { Remove-Item -Recurse -Force $Destination }
  New-Item -ItemType Directory -Path $Destination | Out-Null
  Copy-Item -Recurse (Join-Path $Root "include") (Join-Path $Destination "include")
  Copy-Item -Recurse (Join-Path $Root "lib") (Join-Path $Destination "lib")
  Set-Content -Path $Marker -Value $Build -NoNewline
  Write-Host "FFmpeg headers are ready in $Destination"
}
finally {
  Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
}
