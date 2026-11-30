# Velopack release for the GPUI build, adapted from scripts/build-windows.ps1.
# The package keeps the reference id, executable name, channel and signed feed,
# so installed Nexa copies update in place. WebView2 is not required.
# Only prototype/ files are used. The feed is signed by the prototype's own
# `nexa-sign` tool, which writes the same signature as `tauri signer sign` and
# reads the same TAURI_SIGNING_PRIVATE_KEY(_PATH/_PASSWORD) variables.
# Requirements: Rust/MSVC, .NET 8 (Velopack CLI) and Node.js for the validators.
param(
    [string]$SigningKeyPath = (Join-Path $env:LOCALAPPDATA "NexaNew\signing\updater.key"),
    [string]$ReleaseNotesPath,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$prototypePath = Split-Path -Parent $PSScriptRoot
$manifestPath = Join-Path $prototypePath "Cargo.toml"
$previousLocation = Get-Location
$previousKeyPath = $env:TAURI_SIGNING_PRIVATE_KEY_PATH

try {
    Set-Location -LiteralPath $prototypePath
    node scripts/validate-release.mjs
    if ($LASTEXITCODE -ne 0) { throw "Release version validation failed" }

    $releaseVersion = (Select-String -LiteralPath $manifestPath -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

    if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
        if (-not (Test-Path -LiteralPath $SigningKeyPath -PathType Leaf)) {
            throw "Updater signing key not found. Supply -SigningKeyPath or TAURI_SIGNING_PRIVATE_KEY."
        }
        $env:TAURI_SIGNING_PRIVATE_KEY_PATH = $SigningKeyPath
    }

    if (-not $SkipBuild) {
        cargo build --release --locked --manifest-path $manifestPath
        if ($LASTEXITCODE -ne 0) { throw "Windows application build failed" }
    }

    # The signer is always (re)built so -SkipBuild still has a current copy.
    cargo build --release --locked --manifest-path $manifestPath --bin nexa-sign
    if ($LASTEXITCODE -ne 0) { throw "Feed signer build failed" }

    $targetPath = Join-Path $prototypePath "target"
    $stagingPath = Join-Path $targetPath "velopack-stage"
    $outputPath = Join-Path $targetPath "release\bundle\velopack\$releaseVersion"

    # Stage only the application, never Cargo's entire release directory.
    New-Item -ItemType Directory -Path $stagingPath -Force | Out-Null
    New-Item -ItemType Directory -Path $outputPath -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $targetPath "release\nexa.exe") -Destination (Join-Path $stagingPath "nexa.exe") -Force

    $packArguments = @(
        "pack", "--packId", "Nexa", "--packVersion", $releaseVersion,
        "--packDir", $stagingPath, "--mainExe", "nexa.exe",
        "--packTitle", "Nexa", "--packAuthors", "Envo1d",
        "--runtime", "win-x64", "--channel", "win-x64",
        "--delta", "None",
        "--icon", (Join-Path $prototypePath "assets\icon.ico"),
        "--outputDir", $outputPath
    )
    if ($ReleaseNotesPath) {
        # Relative notes paths resolve against the caller's directory.
        $notesPath = Join-Path $previousLocation.Path $ReleaseNotesPath
        if ([System.IO.Path]::IsPathRooted($ReleaseNotesPath)) { $notesPath = $ReleaseNotesPath }
        $packArguments += @("--releaseNotes", (Resolve-Path -LiteralPath $notesPath).Path)
    }
    & (Join-Path $PSScriptRoot "velopack.ps1") @packArguments

    # Writes releases.win-x64.json.sig exactly like `tauri signer sign --app-version`.
    $feedPath = Join-Path $outputPath "releases.win-x64.json"
    & (Join-Path $targetPath "release\nexa-sign.exe") --app-version $releaseVersion $feedPath
    if ($LASTEXITCODE -ne 0) { throw "Velopack feed signing failed" }

    node scripts/validate-velopack.mjs $outputPath
    if ($LASTEXITCODE -ne 0) { throw "Velopack artifact validation failed" }

    Write-Host "Velopack setup and signed update feed: $outputPath"
} finally {
    $env:TAURI_SIGNING_PRIVATE_KEY_PATH = $previousKeyPath
    Set-Location -LiteralPath $previousLocation.Path
}
