# Packs the LarpSandwich build a fork release offers (larpsandwich-<tag>.zip, its files under Larp\
# as LarpLauncher's updater installs them into the LarpSandwich folder beside it).
#
# Starts from LarpSandwich's own release zip (MishuMocha/LarpSandwich) and replaces what our
# LarpSandwich branch builds:
#   bin\larp.exe         release profile, RUSTFLAGS=-C target-cpu=x86-64-v3 (as upstream builds it)
#   bin\larp-znver5.exe  release-znver5 profile, RUSTFLAGS=-C target-cpu=znver5 (added)
#   LarpSandwich.exe     launcher\stub, which embeds launcher\LarpSandwich-Launcher.ps1
#   README.md            the branch's README
# and writes BUILD.txt anew. Every other file stays byte for byte. NVIDIA's DLLs (bin\dlss,
# bin\streamline) are left out, as the LarpCity zips leave them: the updater puts the pinned
# versions in (apps/larp-launcher/src/update.rs, fill_nvidia).
#
# Attach the zip to the release before pushing its tag: the release workflow puts its SHA-256 in
# the signed checksums.
#   powershell -File tools\pack-sandwich.ps1 -Original <LarpSandwich-v0.1.6-beta-win64.zip> `
#     -ZenExe <...\larp.exe> -V3Exe <...\larp.exe> -Launcher <...\LarpSandwich.exe> `
#     -Readme <...\README.md> -Tag fork-v1.6.7-pre.1 -Commit <LarpSandwich commit> -Out <dir>
param(
    [Parameter(Mandatory)] [string]$Original,
    [Parameter(Mandatory)] [string]$ZenExe,
    [Parameter(Mandatory)] [string]$V3Exe,
    [Parameter(Mandatory)] [string]$Launcher,
    [Parameter(Mandatory)] [string]$Readme,
    [Parameter(Mandatory)] [string]$Tag,
    [Parameter(Mandatory)] [string]$Commit,
    [string]$Out = 'dist-sandwich',
    # Shader replacements our branch changed (hashes): their compiled .dxil, in both heap-size
    # folders, come from -ShaderDir (the build's target\shader-replace); the rest stay upstream's.
    [string]$ShaderDir,
    [string[]]$Shaders = @(),
    # The whole compiled shader-replace folder from -ShaderDir instead of upstream's (the branch builds
    # every replacement): upstream's entries there are dropped, every file of the folder is added.
    [switch]$AllShaders,
    # The LarpSandwich release the zip starts from, for BUILD.txt.
    [string]$Base = 'v0.1.6-beta'
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
if ($Tag -notmatch '^fork-v\d+(\.\d+){2,3}(-pre\.\d+)?$') { throw "not a fork tag: $Tag" }
if ($Commit -notmatch '^[0-9a-f]{7,40}$') { throw "not a commit: $Commit" }
$replaced = @{
    'bin/larp.exe'        = [IO.File]::ReadAllBytes((Resolve-Path $V3Exe))
    'bin/larp-znver5.exe' = [IO.File]::ReadAllBytes((Resolve-Path $ZenExe))
    'LarpSandwich.exe'    = [IO.File]::ReadAllBytes((Resolve-Path $Launcher))
    'README.md'           = [IO.File]::ReadAllBytes((Resolve-Path $Readme))
}
$Shaders = @($Shaders | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })   # -File passes a list as one string
if ($Shaders.Count -and -not $ShaderDir) { throw '-Shaders needs -ShaderDir' }
foreach ($h in $Shaders) {
    if ($h -notmatch '^[0-9a-f]{16}$') { throw "not a shader hash: $h" }
    foreach ($sub in '', 'heap-2097152/') {
        $file = Join-Path $ShaderDir ($sub + "$h.compute.dxil")
        if (-not (Test-Path -LiteralPath $file)) { throw "no compiled shader: $file" }
        $replaced["bin/shader-replace/$sub$h.compute.dxil"] = [IO.File]::ReadAllBytes((Resolve-Path $file))
    }
}
if ($AllShaders) {
    if (-not $ShaderDir) { throw '-AllShaders needs -ShaderDir' }
    $dir = (Resolve-Path $ShaderDir).Path
    foreach ($f in Get-ChildItem -LiteralPath $dir -File -Recurse) {
        $rel = $f.FullName.Substring($dir.Length).TrimStart('\', '/') -replace '\\', '/'
        $replaced["bin/shader-replace/$rel"] = [IO.File]::ReadAllBytes($f.FullName)
    }
    if (-not ($replaced.Keys | Where-Object { $_ -like 'bin/shader-replace/*.dxil' })) { throw "no compiled shaders in $dir" }
}
$required = if ($AllShaders) { @() } else { @($replaced.Keys | Where-Object { $_ -like 'bin/shader-replace/*' }) }
$sha = [Security.Cryptography.SHA256]::Create()
function Hex([byte[]]$b) { -join ($sha.ComputeHash($b) | ForEach-Object { $_.ToString('x2') }) }
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$zipPath = Join-Path (Resolve-Path $Out) "larpsandwich-$Tag.zip"
if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath }
$src = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $Original))
$dst = [IO.Compression.ZipFile]::Open($zipPath, 'Create')
$sums = New-Object System.Collections.Generic.List[string]
function Put([string]$rel, [byte[]]$data) {
    $e = $dst.CreateEntry("Larp/$rel", [IO.Compression.CompressionLevel]::Optimal)
    $s = $e.Open(); try { $s.Write($data, 0, $data.Length) } finally { $s.Dispose() }
    $sums.Add(('{0}  {1}' -f (Hex $data), $rel))
}
try {
    $seen = @{}
    foreach ($entry in $src.Entries) {
        $full = $entry.FullName -replace '\\', '/'        # the upstream zip is made on Windows
        if ($full.EndsWith('/')) { continue }               # a folder
        $parts = $full -split '/', 2
        if ($parts.Count -lt 2) { continue }
        $rel = $parts[1]
        if ($rel -match '(^|/)\.\.(/|$)' -or $rel.StartsWith('/') -or $rel -match ':') { throw "unsafe path in the original zip: $full" }
        if ($rel -eq 'SHA256SUMS.txt' -or $rel -eq 'BUILD.txt') { continue }   # written anew below
        if ($rel -like 'bin/dlss/*' -or $rel -like 'bin/streamline/*') { continue }
        if ($AllShaders -and $rel -like 'bin/shader-replace/*' -and -not $replaced.ContainsKey($rel)) { continue }
        if ($seen.ContainsKey($rel)) { throw "the original zip has $rel twice" }
        $seen[$rel] = $true
        if ($replaced.ContainsKey($rel)) { Put $rel $replaced[$rel]; $replaced.Remove($rel); continue }
        $ms = New-Object IO.MemoryStream
        $s = $entry.Open(); try { $s.CopyTo($ms) } finally { $s.Dispose() }
        Put $rel $ms.ToArray()
    }
    $unmatched = @($required | Where-Object { $replaced.ContainsKey($_) })
    if ($unmatched) { throw "the original zip has no $($unmatched -join ', ') to replace" }
    foreach ($rel in @($replaced.Keys)) { Put $rel $replaced[$rel] }   # bin/larp-znver5.exe is new
    $build = @(
        "LarpSandwich for $Tag - Windows x64, NVIDIA"
        "Base: MishuMocha/LarpSandwich $Base (from larp-more-better), with the fork's changes"
        "Source: LarpSandwich commit $Commit (GPL-3.0-or-later)"
        "bin\larp.exe: Cargo release, target-cpu=x86-64-v3"
        "bin\larp-znver5.exe: Cargo release-znver5, target-cpu=znver5 (picked automatically on Zen 5)"
        "NVIDIA DLSS 310.9.16 and Streamline 2.14.16: put in by LarpLauncher from NVIDIA's own downloads"
        ""
    ) -join "`r`n"
    Put 'BUILD.txt' ([Text.Encoding]::ASCII.GetBytes($build))
    $sums.Sort([StringComparer]::Ordinal)
    Put 'SHA256SUMS.txt' ([Text.Encoding]::ASCII.GetBytes(($sums -join "`n") + "`n"))
} finally {
    $dst.Dispose(); $src.Dispose()
}
'{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash, (Split-Path -Leaf $zipPath)
