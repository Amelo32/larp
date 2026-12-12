# Builds larp.exe from this source tree and packs the fork's ready-to-run zips into dist\:
#   larp-fork-<version>-windows-nvidia-FULL.zip    a complete Larp\ folder for a first install
#   larp-fork-<version>-windows-nvidia-UPDATE.zip  bin\larp.exe and bin\shader-replace\ only, to extract over an install
#   SHA256SUMS.txt                                  the zips' and larp.exe's SHA-256
# NVIDIA's DLSS / Streamline and Microsoft's Agility SDK are not packed (their licences do not allow it):
# 0-Setup-Required-Files.bat in the zip downloads them from the official sources.
# SDL3.dll (zlib licence; 8BitDo, flight sticks and other pads) is downloaded from libsdl.org's GitHub release and packed.
# Used by .github/workflows/release-fork.yml; runs the same on a PC: powershell -File tools\package-fork.ps1
# -ReuseFrom <a previous release's UPDATE zip>: packs that zip's bin\larp.exe and bin\shader-replace\
# instead of building them (the workflow passes it when no source of larp.exe changed), so the
# players' pipeline cache, which is tied to larp.exe's bytes, stays valid. Only the launcher is built.
param(
    [string]$Version = '',
    [switch]$SkipBuild,
    [string]$ReuseFrom = '',
    [string]$SdlVersion = '3.4.22',
    [string]$SdlSha256 = '6CFFCF8ABEA2D0368AC7685E1E9BDF02A4F8D02BC33F623801F5898DE70C9AA1'
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Add-Type -AssemblyName System.IO.Compression.FileSystem

$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
if (-not $Version) {
    $sha = (git rev-parse --short HEAD).Trim()
    $Version = "$(Get-Date -Format 'yyyyMMdd')-$sha"
}

if (-not $SkipBuild) {
    if ($ReuseFrom) {
        Write-Host "Building LarpLauncher.exe only (larp.exe reused from $([IO.Path]::GetFileName($ReuseFrom)))"
        cargo build --release -p larp-launcher
    } else {
        Write-Host 'Building larp.exe (release)'
        cargo build --release -p larp -p larp-launcher
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
}
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' }
$exe = Join-Path $targetDir 'release\larp.exe'
$launcher = Join-Path $targetDir 'release\LarpLauncher.exe'
if (-not (Test-Path -LiteralPath $launcher)) { throw "no $launcher" }
$replace = Join-Path $repo 'target\shader-replace'
if ($ReuseFrom) {
    # The previous release's larp.exe and its replacement shaders, byte for byte.
    $reuse = Join-Path $repo 'dist-reuse'
    Remove-Item -Recurse -Force -LiteralPath $reuse -ErrorAction SilentlyContinue
    $z = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $ReuseFrom))
    try {
        foreach ($e in $z.Entries) {
            $n = $e.FullName -replace '\\', '/'
            if ($n -eq 'Larp/bin/larp.exe' -or ($n -like 'Larp/bin/shader-replace/*' -and $e.Name)) {
                $out = Join-Path $reuse ($n.Substring('Larp/bin/'.Length))
                New-Item -ItemType Directory -Force (Split-Path -Parent $out) | Out-Null
                [IO.Compression.ZipFileExtensions]::ExtractToFile($e, $out, $true)
            }
        }
    } finally { $z.Dispose() }
    $exe = Join-Path $reuse 'larp.exe'
    $replace = Join-Path $reuse 'shader-replace'
}
if (-not (Test-Path -LiteralPath $exe)) { throw "no $exe" }
if (-not (Get-ChildItem -LiteralPath $replace -File -ErrorAction SilentlyContinue)) { throw "no compiled replacement shaders in $replace (the build writes them)" }

$dist = Join-Path $repo 'dist'
$stage = Join-Path $dist 'stage'
Remove-Item -Recurse -Force -LiteralPath $stage -ErrorAction SilentlyContinue
$root = Join-Path $stage 'Larp'
$bin = Join-Path $root 'bin'
$scripts = Join-Path $root 'scripts'
New-Item -ItemType Directory -Force $bin, (Join-Path $root 'profile'), $scripts | Out-Null

Copy-Item -LiteralPath $exe -Destination $bin
Copy-Item -Recurse -LiteralPath $replace -Destination (Join-Path $bin 'shader-replace')

# One program to start: LarpLauncher.exe. The batch launchers and the setup script are kept
# in scripts\ (they find the Larp folder above them) for those who prefer them.
Copy-Item -LiteralPath $launcher -Destination $root
$Version | Set-Content -Encoding ascii -NoNewline (Join-Path $root 'VERSION.txt')
$launchers = Join-Path $repo 'docs\launchers'
Get-ChildItem -LiteralPath $launchers -File | Where-Object { $_.Extension -in '.bat', '.ps1' } |
    ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $scripts }
Get-ChildItem -LiteralPath $launchers -File | Where-Object { $_.Extension -eq '.ini' } |
    ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $root }
Copy-Item -Path (Join-Path $launchers 'profile\*') -Destination (Join-Path $root 'profile')
Copy-Item -LiteralPath (Join-Path $repo 'docs\controls.example.ini') -Destination $root
Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $root 'LICENSE.txt')
# Built-in VI-Ultrawide by outcome (MIT): its licence and credits ship beside the build.
$uwLicenses = Join-Path $root 'licenses\VI-Ultrawide'
New-Item -ItemType Directory -Force $uwLicenses | Out-Null
Copy-Item -LiteralPath (Join-Path $repo 'crates\larp-ultrawide\LICENSE') -Destination (Join-Path $uwLicenses 'LICENSE.txt')
Copy-Item -LiteralPath (Join-Path $repo 'crates\larp-ultrawide\CREDITS.txt') -Destination $uwLicenses
$advisor = Join-Path $root 'tools\perf-advisor'
New-Item -ItemType Directory -Force $advisor | Out-Null
Copy-Item -Path (Join-Path $repo 'tools\perf-advisor\*') -Include '*.py', '*.md' -Destination $advisor
@"
LarpCity fork (local-131) $Version - for higher-end NVIDIA PCs.

Start LarpLauncher.exe. It does the rest:
  Setup        picks the game folder, downloads NVIDIA DLSS, Streamline and the DirectX 12 Agility SDK
               from their official sources (signatures checked), sets the NVIDIA shader heap
  Graphics     settings tuned to your card, memory and screen for a steady 30 fps with the clearest picture
  Play         starts the game (gamepad or keyboard and mouse)
  Performance  live fps, GPU load, video memory and stutter, with which setting to change
  Updates      signed updates from the fork's GitHub releases (off unless you turn them on)

One thing it cannot set: in the NVIDIA App, add bin\larp.exe and set DLSS Override - Model Presets >
Frame Generation preset B, and Vertical Sync On. See https://github.com/Amelo32/larp

The old batch launchers are in scripts\.
No game files are included: you need your own copy of the game.
"@ | Set-Content -Encoding ascii (Join-Path $root 'START-HERE.txt')

Write-Host "SDL3 $SdlVersion"
$sdlZip = Join-Path $dist 'sdl3.zip'
Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/libsdl-org/SDL/releases/download/release-$SdlVersion/SDL3-$SdlVersion-win32-x64.zip" -OutFile $sdlZip
$archive = [IO.Compression.ZipFile]::OpenRead($sdlZip)
try {
    foreach ($pair in @(@('SDL3.dll', 'SDL3.dll'), @('LICENSE.txt', 'SDL3-LICENSE.txt'))) {
        $entry = $archive.Entries | Where-Object { $_.Name -eq $pair[0] } | Select-Object -First 1
        if (-not $entry) { throw "$($pair[0]) not in the SDL3 zip" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $bin $pair[1]), $true)
    }
} finally { $archive.Dispose(); Remove-Item -Force -LiteralPath $sdlZip }
$got = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $bin 'SDL3.dll')).Hash
if ($got -ne $SdlSha256) { throw "SDL3.dll SHA-256 $got, expected $SdlSha256" }

$full = Join-Path $dist "larp-fork-$Version-windows-nvidia-FULL.zip"
$update = Join-Path $dist "larp-fork-$Version-windows-nvidia-UPDATE.zip"
Remove-Item -Force -LiteralPath $full, $update -ErrorAction SilentlyContinue
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $full, [IO.Compression.CompressionLevel]::Optimal, $false)

$upStage = Join-Path $dist 'stage-update'
Remove-Item -Recurse -Force -LiteralPath $upStage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $upStage 'Larp\bin') | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $upStage 'Larp\bin')
Copy-Item -Recurse -LiteralPath $replace -Destination (Join-Path $upStage 'Larp\bin\shader-replace')
# The update also carries the launcher, the scripts, the tuned profile and the advisor (not
# game-dir.txt or anything under data\: the tuned launcher replaces settings-tuned.ini itself when
# the profile changes).
New-Item -ItemType Directory -Force (Join-Path $upStage 'Larp\profile'), (Join-Path $upStage 'Larp\tools\perf-advisor'), (Join-Path $upStage 'Larp\scripts') | Out-Null
Copy-Item -LiteralPath $launcher -Destination (Join-Path $upStage 'Larp')
$Version | Set-Content -Encoding ascii -NoNewline (Join-Path $upStage 'Larp\VERSION.txt')
Get-ChildItem -LiteralPath $launchers -File | Where-Object { $_.Extension -in '.bat', '.ps1' } |
    ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $upStage 'Larp\scripts') }
Copy-Item -Path (Join-Path $launchers 'profile\*') -Destination (Join-Path $upStage 'Larp\profile')
Copy-Item -Path (Join-Path $repo 'tools\perf-advisor\*') -Include '*.py', '*.md' -Destination (Join-Path $upStage 'Larp\tools\perf-advisor')
[IO.Compression.ZipFile]::CreateFromDirectory($upStage, $update, [IO.Compression.CompressionLevel]::Optimal, $false)
Remove-Item -Recurse -Force -LiteralPath $stage, $upStage

$sums = foreach ($f in @($full, $update, $exe, $launcher)) { '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $f).Hash, [IO.Path]::GetFileName($f) }
$sums | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS.txt')
$sums | ForEach-Object { Write-Host $_ }
Write-Host "Packed into $dist" -ForegroundColor Green
