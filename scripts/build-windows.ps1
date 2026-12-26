# Velopack release for the GPUI build, adapted from the previous release script.
# The package keeps the reference id, executable name, channel and signed feed,
# so installed Nexa copies update in place. WebView2 is not required.
# Only repository files are used. The feed is signed by the repository's own
# `nexa-sign` tool, which writes the same signature as the legacy signer CLI and
# reads the same NEXA_SIGNING_PRIVATE_KEY(_PATH/_PASSWORD) variables.
# Requirements: Rust/MSVC, .NET 8 (Velopack CLI) and Node.js for the validators.
param(
    [string]$SigningKeyPath = (Join-Path $env:LOCALAPPDATA "NexaNew\signing\updater.key"),
    [string]$ReleaseNotesPath,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$rootPath = Split-Path -Parent $PSScriptRoot
$manifestPath = Join-Path $rootPath "Cargo.toml"
$previousLocation = Get-Location
$previousKeyPath = $env:NEXA_SIGNING_PRIVATE_KEY_PATH
# Builds and packaging tools run without the key; only the signer gets it back.
# Empty values stay: an empty password variable tells the signer there is none.
$hiddenSecrets = @{}

try {
    foreach ($name in "NEXA_SIGNING_PRIVATE_KEY", "NEXA_SIGNING_PRIVATE_KEY_PASSWORD") {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ($value) {
            $hiddenSecrets[$name] = $value
            Remove-Item -LiteralPath "Env:$name"
        }
    }

    Set-Location -LiteralPath $rootPath
    node scripts/validate-release.mjs
    if ($LASTEXITCODE -ne 0) { throw "Release version validation failed" }

    # The same single source as scripts/cargo-version.mjs: [workspace.package].
    $workspacePackage = (Get-Content -LiteralPath $manifestPath -Raw) -split '(?m)^(?=\[)' |
        Where-Object { $_.StartsWith("[workspace.package]") }
    if ($workspacePackage -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw "Cargo.toml has no [workspace.package] version" }
    $releaseVersion = $Matches[1]

    if (-not $hiddenSecrets.ContainsKey("NEXA_SIGNING_PRIVATE_KEY")) {
        if (-not (Test-Path -LiteralPath $SigningKeyPath -PathType Leaf)) {
            throw "Updater signing key not found. Supply -SigningKeyPath or NEXA_SIGNING_PRIVATE_KEY."
        }
        $env:NEXA_SIGNING_PRIVATE_KEY_PATH = $SigningKeyPath
    }

    if (-not $SkipBuild) {
        # Every release is built with cadence's FFmpeg decoder, which needs the pinned headers
        # (FFMPEG_DIR from .cargo/config.toml) and libclang; the setup is skipped once present.
        & (Join-Path $PSScriptRoot "setup-ffmpeg-dev.ps1")
        cargo build --release --locked --manifest-path $manifestPath
        if ($LASTEXITCODE -ne 0) { throw "Windows application build failed" }
    }

    # The signer is always (re)built so -SkipBuild still has a current copy.
    cargo build --release --locked --manifest-path $manifestPath --bin nexa-sign
    if ($LASTEXITCODE -ne 0) { throw "Feed signer build failed" }

    $targetPath = Join-Path $rootPath "target"
    $stagingPath = Join-Path $targetPath "velopack-stage"
    $outputPath = Join-Path $targetPath "release\bundle\velopack\$releaseVersion"

    # Stage only the application and its third-party notices, never Cargo's entire release directory.
    New-Item -ItemType Directory -Path $stagingPath -Force | Out-Null
    New-Item -ItemType Directory -Path $outputPath -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $targetPath "release\nexa.exe") -Destination (Join-Path $stagingPath "nexa.exe") -Force
    Copy-Item -LiteralPath (Join-Path $rootPath "NOTICE") -Destination (Join-Path $stagingPath "NOTICE") -Force

    $packArguments = @(
        "pack", "--packId", "Nexa", "--packVersion", $releaseVersion,
        "--packDir", $stagingPath, "--mainExe", "nexa.exe",
        "--packTitle", "Nexa", "--packAuthors", "Envo1d",
        "--runtime", "win-x64", "--channel", "win-x64",
        "--delta", "None",
        "--icon", (Join-Path $rootPath "assets\icon.ico"),
        "--outputDir", $outputPath
    )
    if ($ReleaseNotesPath) {
        # Relative notes paths resolve against the caller's directory.
        $notesPath = Join-Path $previousLocation.Path $ReleaseNotesPath
        if ([System.IO.Path]::IsPathRooted($ReleaseNotesPath)) { $notesPath = $ReleaseNotesPath }
        $packArguments += @("--releaseNotes", (Resolve-Path -LiteralPath $notesPath).Path)
    }
    & (Join-Path $PSScriptRoot "velopack.ps1") @packArguments

    # Writes releases.win-x64.json.sig in the update-feed signature format.
    $feedPath = Join-Path $outputPath "releases.win-x64.json"
    foreach ($name in $hiddenSecrets.Keys) {
        [Environment]::SetEnvironmentVariable($name, $hiddenSecrets[$name])
    }
    & (Join-Path $targetPath "release\nexa-sign.exe") --app-version $releaseVersion $feedPath
    if ($LASTEXITCODE -ne 0) { throw "Velopack feed signing failed" }

    node scripts/validate-velopack.mjs $outputPath
    if ($LASTEXITCODE -ne 0) { throw "Velopack artifact validation failed" }

    Write-Host "Velopack setup and signed update feed: $outputPath"
} finally {
    foreach ($name in $hiddenSecrets.Keys) {
        [Environment]::SetEnvironmentVariable($name, $hiddenSecrets[$name])
    }
    $env:NEXA_SIGNING_PRIVATE_KEY_PATH = $previousKeyPath
    Set-Location -LiteralPath $previousLocation.Path
}
