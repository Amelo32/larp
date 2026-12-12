# Builds larp.exe from this source tree and packs the fork's ready-to-run zips into dist\:
#   larp-fork-<version>-windows-nvidia-FULL.zip    a complete Larp\ folder for a first install
#   larp-fork-<version>-windows-nvidia-UPDATE.zip  bin\larp.exe and bin\shader-replace\ only, to extract over an install
#   SHA256SUMS.txt                                  the zips' and larp.exe's SHA-256
# NVIDIA's DLSS / Streamline and Microsoft's Agility SDK are not packed (their licences do not allow it):
# 0-Setup-Required-Files.bat in the zip downloads them from the official sources.
# SDL3.dll (zlib licence; 8BitDo, flight sticks and other pads) is downloaded from libsdl.org's GitHub release and packed.
# Used by .github/workflows/release-fork.yml; runs the same on a PC: powershell -File tools\package-fork.ps1
param(
    [string]$Version = '',
    [switch]$SkipBuild,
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
    Write-Host 'Building larp.exe (release)'
    cargo build --release -p larp
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
}
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' }
$exe = Join-Path $targetDir 'release\larp.exe'
$replace = Join-Path $repo 'target\shader-replace'
if (-not (Test-Path -LiteralPath $exe)) { throw "no $exe" }
if (-not (Get-ChildItem -LiteralPath $replace -File -ErrorAction SilentlyContinue)) { throw "no compiled replacement shaders in $replace (the build writes them)" }

$dist = Join-Path $repo 'dist'
$stage = Join-Path $dist 'stage'
Remove-Item -Recurse -Force -LiteralPath $stage -ErrorAction SilentlyContinue
$root = Join-Path $stage 'Larp'
$bin = Join-Path $root 'bin'
New-Item -ItemType Directory -Force $bin, (Join-Path $root 'profile') | Out-Null

Copy-Item -LiteralPath $exe -Destination $bin
Copy-Item -Recurse -LiteralPath $replace -Destination (Join-Path $bin 'shader-replace')

$launchers = Join-Path $repo 'docs\launchers'
Get-ChildItem -LiteralPath $launchers -File | Where-Object { $_.Extension -in '.bat', '.ps1', '.ini' } |
    ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $root }
Copy-Item -Path (Join-Path $launchers 'profile\*') -Destination (Join-Path $root 'profile')
Copy-Item -LiteralPath (Join-Path $repo 'docs\controls.example.ini') -Destination $root
Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $root 'LICENSE.txt')
$advisor = Join-Path $root 'tools\perf-advisor'
New-Item -ItemType Directory -Force $advisor | Out-Null
Copy-Item -Path (Join-Path $repo 'tools\perf-advisor\*') -Include '*.py', '*.md' -Destination $advisor
@"
LarpCity fork (local-131) $Version - for higher-end NVIDIA PCs.

1. 0-Setup-Required-Files.bat        downloads NVIDIA DLSS, NVIDIA Streamline and the DirectX 12 Agility SDK
2. 1-Select-Game-Folder.bat          pick the folder with game_scarlett_master.exe
3. 2-Fix-NVIDIA-ShaderHeap-RunAsAdmin.bat   once, as Administrator
4. NVIDIA App settings for bin\larp.exe: see https://github.com/Amelo32/larp (required: add larp.exe, force Frame Generation preset B under DLSS Override - Model Presets, V-Sync On)
5. Play-TUNED-SeriesX-Gamepad-Xbox.bat        the tuned settings (change only the upscaler %, aim for ~90% GPU busy in F9)
   Play-LARPCITY-DEFAULTS-SeriesX-Gamepad-Xbox.bat   LarpCity's defaults
6. 8-Perf-Advisor.bat                 optional: a window beside the game that says which setting to change (needs Python 3)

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
# The update also carries the launchers, the tuned profile and the advisor (not game-dir.txt or
# anything under data\: the tuned launcher replaces settings-tuned.ini itself when the profile changes).
Get-ChildItem -LiteralPath $launchers -File | Where-Object { $_.Extension -in '.bat', '.ps1' } |
    ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $upStage 'Larp') }
New-Item -ItemType Directory -Force (Join-Path $upStage 'Larp\profile'), (Join-Path $upStage 'Larp\tools\perf-advisor') | Out-Null
Copy-Item -Path (Join-Path $launchers 'profile\*') -Destination (Join-Path $upStage 'Larp\profile')
Copy-Item -Path (Join-Path $repo 'tools\perf-advisor\*') -Include '*.py', '*.md' -Destination (Join-Path $upStage 'Larp\tools\perf-advisor')
[IO.Compression.ZipFile]::CreateFromDirectory($upStage, $update, [IO.Compression.CompressionLevel]::Optimal, $false)
Remove-Item -Recurse -Force -LiteralPath $stage, $upStage

$sums = foreach ($f in @($full, $update, $exe)) { '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $f).Hash, [IO.Path]::GetFileName($f) }
$sums | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS.txt')
$sums | ForEach-Object { Write-Host $_ }
Write-Host "Packed into $dist" -ForegroundColor Green
