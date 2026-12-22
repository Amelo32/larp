# Packs the larp-more-better build a fork release offers beside LarpSandwich
# (larp-more-better-<version>-<tag>.zip, its files under Larp\ as LarpLauncher's updater installs
# them into the LarpMoreBetter folder beside it).
#
# Starts from larp-more-better's own release zip (larp-more-better/larp-more-better, v0.8.1 on) and
# replaces what the fork's larp-more-better branch builds:
#   bin\larp.exe         dist profile,           RUSTFLAGS=-C target-cpu=x86-64-v3
#   bin\larp-znver5.exe  release-znver5 profile, RUSTFLAGS=-C target-cpu=znver5
#   larp-launcher.exe    with -LauncherExe only: release profile of the branch's launcher\ workspace,
#                        built from a checkout without CRLF conversion (core.autocrlf=false), as it
#                        checks signed data it embeds; otherwise its own launcher stays (it identifies
#                        the engine by bin\version.json, not by the exes).
# bin\BUILD.txt and bin\SHA256SUMS.txt get the new exes' SHA-256 (and BUILD.txt's), and FORK.txt
# says what the fork changed and where its source is. Every other file stays byte for byte.
#
# NVIDIA's DLLs (bin\dlss\*.dll, bin\streamline\*.dll) are left out, as the LarpCity and LarpSandwich
# zips leave them: the updater puts the same pinned bytes in (apps/larp-launcher/src/update.rs,
# MORE_BETTER_NVIDIA), so their lines in bin\SHA256SUMS.txt stay true.
#
# Attach the zip to the release before pushing its tag: the release workflow puts its SHA-256 in
# the signed checksums (it brings in every larp-more-better-*.zip of the release).
#   powershell -File tools\pack-more-better.ps1 -Original <LarpMoreBetter-0.8.1.zip> `
#     -ZenExe <...\larp-znver5.exe> -V3Exe <...\larp.exe> -Tag fork-v1.7.0-pre.1 `
#     -Commit <larp-more-better branch commit> -Branch lmb-0.8.1-amelo -Out <dir outside the tree>
param(
    [Parameter(Mandatory)] [string]$Original,
    [Parameter(Mandatory)] [string]$ZenExe,
    [Parameter(Mandatory)] [string]$V3Exe,
    [string]$LauncherExe,
    [Parameter(Mandatory)] [string]$Tag,
    [Parameter(Mandatory)] [string]$Commit,
    [Parameter(Mandatory)] [string]$Branch,
    [string]$Out = 'dist-more-better',
    # One line per change, for FORK.txt.
    [string[]]$Changes = @(
        'DLSS Ray Reconstruction gets the scene colour before and after the fog composite (DLSSD.ColorBeforeFog / ColorAfterFog), same frame and texture only.',
        'The reflection upscale switch is read and written under one lock by all its callers, so a stale GI tier can no longer leave full-size reflections behind the half-size upscale (the dot grid).'
    )
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
if ($Tag -notmatch '^fork-v\d+(\.\d+){2,3}(-pre\.\d+)?$') { throw "not a fork tag: $Tag" }
if ($Commit -notmatch '^[0-9a-f]{7,40}$') { throw "not a commit: $Commit" }

$nvidia = @(
    'bin/dlss/nvngx_dlssd.dll', 'bin/streamline/nvngx_dlss.dll', 'bin/streamline/nvngx_dlssg.dll',
    'bin/streamline/sl.common.dll', 'bin/streamline/sl.dlss.dll', 'bin/streamline/sl.dlss_g.dll',
    'bin/streamline/sl.interposer.dll', 'bin/streamline/sl.pcl.dll', 'bin/streamline/sl.reflex.dll'
)
$replaced = @{
    'bin/larp.exe'        = [IO.File]::ReadAllBytes((Resolve-Path $V3Exe))
    'bin/larp-znver5.exe' = [IO.File]::ReadAllBytes((Resolve-Path $ZenExe))
}
if ($LauncherExe) { $replaced['larp-launcher.exe'] = [IO.File]::ReadAllBytes((Resolve-Path $LauncherExe)) }
$sha = [Security.Cryptography.SHA256]::Create()
function Hex([byte[]]$b) { -join ($sha.ComputeHash($b) | ForEach-Object { $_.ToString('x2') }) }

# Read the whole original first: BUILD.txt and SHA256SUMS.txt are rewritten from what goes in.
$src = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $Original))
$files = [ordered]@{}
try {
    foreach ($entry in $src.Entries) {
        $full = $entry.FullName -replace '\\', '/'
        if ($full.EndsWith('/')) { continue }
        $parts = $full -split '/', 2
        if ($parts.Count -lt 2) { continue }
        $rel = $parts[1]
        if ($rel -match '(^|/)\.\.(/|$)' -or $rel.StartsWith('/') -or $rel -match ':') { throw "unsafe path in the original zip: $full" }
        if ($files.Contains($rel)) { throw "the original zip has $rel twice" }
        $ms = New-Object IO.MemoryStream
        $s = $entry.Open(); try { $s.CopyTo($ms) } finally { $s.Dispose() }
        $files[$rel] = $ms.ToArray()
    }
} finally { $src.Dispose() }

foreach ($need in @('larp-launcher.exe', 'bin/version.json', 'bin/BUILD.txt', 'bin/SHA256SUMS.txt') + @($replaced.Keys) + $nvidia) {
    if (-not $files.Contains($need)) { throw "the original zip has no $need" }
}
$version = ([Text.Encoding]::UTF8.GetString($files['bin/version.json']) | ConvertFrom-Json).version
if ($version -notmatch '^v?\d+\.\d+\.\d+$') { throw "unexpected larp-more-better version: $version" }
$version = $version.TrimStart('v')

# The original's own list says what it shipped: check it before changing anything.
$listed = @{}
foreach ($line in ([Text.Encoding]::ASCII.GetString($files['bin/SHA256SUMS.txt']) -split "`r?`n")) {
    if ($line -match '^([0-9a-f]{64})\s+\*?(.+)$') { $listed[$Matches[2]] = $Matches[1] }
}
foreach ($rel in $files.Keys) {
    if ($rel -eq 'bin/SHA256SUMS.txt') { continue }
    if ($listed.ContainsKey($rel) -and $listed[$rel] -ne (Hex $files[$rel])) { throw "$rel does not match the original's own SHA256SUMS.txt" }
}

foreach ($rel in @($replaced.Keys)) { $files[$rel] = $replaced[$rel] }
$build = [Text.Encoding]::UTF8.GetString($files['bin/BUILD.txt'])
foreach ($rel in $replaced.Keys) {
    $pattern = '(?m)^' + [regex]::Escape($rel) + '\.sha256=.*$'
    if ($build -notmatch $pattern) { throw "BUILD.txt has no $rel.sha256 line" }
    $build = $build -replace $pattern, "$rel.sha256=$(Hex $files[$rel])"
}
$build = $build.TrimEnd() + "`nfork_release=$Tag`nfork_commit=$Commit (Amelo32/larp branch $Branch)`n"
$files['bin/BUILD.txt'] = [Text.Encoding]::UTF8.GetBytes($build)
$fork = @(
    "larp-more-better $version for $Tag - the Amelo32/larp fork's build (Windows x64, NVIDIA)"
    ''
    "larp-more-better $version, with the fork's changes:"
    ($Changes | ForEach-Object { "- $_" })
    ''
    "Source (GPL-3.0-or-later): https://github.com/Amelo32/larp/tree/$Branch (commit $Commit),"
    "also attached to the release as larp-more-better-source-$version-$Tag.tar.gz."
    'Upstream: https://github.com/larp-more-better/larp-more-better (its own credits are in its README and bin\legal\).'
    'NVIDIA DLSS and Streamline: put in by LarpLauncher, the same files the upstream release ships.'
    ''
) -join "`r`n"
$files['FORK.txt'] = [Text.Encoding]::UTF8.GetBytes($fork)

# bin\SHA256SUMS.txt: the original's lines in their order with the new hashes, FORK.txt added.
$lines = foreach ($line in ([Text.Encoding]::ASCII.GetString($files['bin/SHA256SUMS.txt']) -split "`r?`n")) {
    if ($line -match '^([0-9a-f]{64})(\s+\*?)(.+)$' -and $files.Contains($Matches[3])) { '{0}{1}{2}' -f (Hex $files[$Matches[3]]), $Matches[2], $Matches[3] }
    elseif ($line) { $line }
}
$lines = @($lines) + ('{0}  FORK.txt' -f (Hex $files['FORK.txt']))
$files['bin/SHA256SUMS.txt'] = [Text.Encoding]::ASCII.GetBytes(($lines -join "`n") + "`n")

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$zipPath = Join-Path (Resolve-Path $Out) "larp-more-better-$version-$Tag.zip"
if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath }
$dst = [IO.Compression.ZipFile]::Open($zipPath, 'Create')
try {
    foreach ($rel in $files.Keys) {
        if ($nvidia -contains $rel) { continue }
        $e = $dst.CreateEntry("Larp/$rel", [IO.Compression.CompressionLevel]::Optimal)
        $s = $e.Open(); try { $s.Write($files[$rel], 0, $files[$rel].Length) } finally { $s.Dispose() }
    }
} finally { $dst.Dispose() }
'{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash, (Split-Path -Leaf $zipPath)
