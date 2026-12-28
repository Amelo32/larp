# Packs the larp-more-better build a fork release offers beside LarpSandwich
# (larpmorebetter-<version>-<tag>.zip, its files under Larp\ as LarpLauncher's updater installs
# them into the LarpMoreBetter folder beside it).
#
# Starts from larp-more-better's own release zip (larp-more-better/larp-more-better, v0.9.1 on: the
# Native Setup layout) and replaces what the fork's larp-more-better branch builds, both with
# `cargo build -p larp --lib --target x86_64-pc-windows-msvc`:
#   tools\larp_runtime.dll         dist profile,           RUSTFLAGS=-C target-cpu=x86-64-v3
#   tools\larp_runtime_znver5.dll  release-znver5 profile, RUSTFLAGS=-C target-cpu=znver5
# Its Native Setup puts the one for the player's CPU beside the game. release-manifest.json gets
# their SHA-256 and size and the fork's commit (its launcher and updater read it), and FORK.txt says
# what the fork changed and marks the install for the update guard.
# Supply the built larp-launcher.exe with that guard. Optional portable presets go into presets/.
#
# NVIDIA's DLLs (bin\streamline\*.dll) are left out, as the LarpCity and LarpSandwich zips leave
# them: the updater puts the same pinned bytes in (apps/larp-launcher/src/update.rs,
# MORE_BETTER_NVIDIA), so their lines in release-manifest.json stay true.
#
# Attach the zip to the release before pushing its tag: the release workflow puts its SHA-256 in
# the signed checksums (it brings in every larpmorebetter-*.zip of the release).
#   powershell -File tools\pack-more-better.ps1 -Original <LarpMoreBetter-0.9.1.zip> `
#     -ZenDll <release-znver5\larp_runtime.dll> -V3Dll <dist\larp_runtime.dll> `
#     -LauncherExe <fork larp-launcher.exe> -LauncherCommit <launcher source commit> `
#     -Tag <fork tag> -Commit <runtime source commit> -Branch <branch> -Out <dir outside the tree>
param(
    [Parameter(Mandatory)] [string]$Original,
    [Parameter(Mandatory)] [string]$ZenDll,
    [Parameter(Mandatory)] [string]$V3Dll,
    [Parameter(Mandatory)] [string]$LauncherExe,
    [Parameter(Mandatory)] [string]$LauncherCommit,
    [Parameter(Mandatory)] [string]$Tag,
    [Parameter(Mandatory)] [string]$Commit,
    [Parameter(Mandatory)] [string]$Branch,
    [string]$Out = 'dist-more-better',
    [string[]]$Preset = @(),
    # One line per change, for FORK.txt.
    [string[]]$Changes = @(
        'Streamline frame generation presents on a GPU queue of its own (LARP_SL_PRESENT_QUEUE=0 for the graphics queue).'
    )
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
if ($Tag -notmatch '^fork-v\d+(\.\d+){2,3}(-pre\.\d+)?$') { throw "not a fork tag: $Tag" }
if ($Commit -notmatch '^[0-9a-f]{40}$') { throw "not a full commit: $Commit" }
if ($LauncherCommit -notmatch '^[0-9a-f]{40}$') { throw "not a full launcher commit: $LauncherCommit" }

$replaced = @{
    'larp-launcher.exe'           = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $LauncherExe))
    'tools/larp_runtime.dll'        = [IO.File]::ReadAllBytes((Resolve-Path $V3Dll))
    'tools/larp_runtime_znver5.dll' = [IO.File]::ReadAllBytes((Resolve-Path $ZenDll))
}
$sha = [Security.Cryptography.SHA256]::Create()
function Hex([byte[]]$b) { -join ($sha.ComputeHash($b) | ForEach-Object { $_.ToString('x2') }) }
if ((Hex $replaced['tools/larp_runtime.dll']) -eq (Hex $replaced['tools/larp_runtime_znver5.dll'])) { throw 'both runtimes are the same file' }
$launcher = [Text.Encoding]::UTF8.GetString($replaced['larp-launcher.exe'])
if (-not $launcher.Contains('Use LarpLauncher ')) { throw 'supply the fork launcher built with upstream updates disabled' }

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

$manifestName = 'release-manifest.json'
foreach ($need in @($manifestName) + @($replaced.Keys)) {
    if (-not $files.Contains($need)) { throw "the original zip has no $need" }
}
$text = [Text.Encoding]::UTF8.GetString($files[$manifestName])
$manifest = $text | ConvertFrom-Json
if ($manifest.package_format -ne 'moonshot-v1') { throw "unexpected package format: $($manifest.package_format)" }
$version = $manifest.version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "unexpected larp-more-better version: $version" }

# The original's own manifest says what it shipped: check it before changing anything.
$listed = @($manifest.files.PSObject.Properties)
foreach ($f in $listed) {
    if (-not $files.Contains($f.Name)) { throw "the original zip has no $($f.Name)" }
    if ((Hex $files[$f.Name]) -ne $f.Value.sha256) { throw "$($f.Name) does not match the original's own manifest" }
}
foreach ($rel in $files.Keys) {
    if ($rel -ne $manifestName -and $listed.Name -notcontains $rel) { throw "the original's manifest does not list $rel" }
}

foreach ($rel in @($replaced.Keys)) { $files[$rel] = $replaced[$rel] }
$fork = @(
    "larp-more-better $version for $Tag - the Amelo32/larp fork's build (Windows x64, NVIDIA)"
    ''
    "larp-more-better $version, with the fork's changes:"
    ($Changes | ForEach-Object { "- $_" })
    ''
    "Source (GPL-3.0-or-later): https://github.com/Amelo32/larp/tree/$Branch (commit $Commit),"
    "also attached to the release as larp-more-better-source-$version-$Tag.tar.gz."
    'Upstream: https://github.com/larp-more-better/larp-more-better (its credits are in THIRD-PARTY.txt).'
    'NVIDIA DLSS and Streamline: put in by LarpLauncher, the same files the upstream release ships.'
    'Use LarpLauncher > Updates to update this fork.'
    ''
) -join "`r`n"
$added = [ordered]@{ 'FORK.txt' = [Text.Encoding]::UTF8.GetBytes($fork) }
foreach ($path in $Preset) {
    $name = Split-Path -Leaf $path
    if ($name -notmatch '^[a-z0-9][a-z0-9_-]*\.toml$') { throw "invalid portable preset filename: $name" }
    $rel = "presets/$name"
    if ($added.Contains($rel)) { throw "preset filename supplied twice: $name" }
    $added[$rel] = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $path))
}
foreach ($rel in $added.Keys) {
    if ($files.Contains($rel)) { throw "the original zip already has $rel" }
    $files[$rel] = $added[$rel]
}

# release-manifest.json is edited as text, so everything else in it stays as upstream wrote it.
function Edit([string]$pattern, [string]$with) {
    if ([regex]::Matches($script:text, $pattern).Count -ne 1) { throw "release-manifest.json: not exactly one match for $pattern" }
    $script:text = [regex]::Replace($script:text, $pattern, $with)
}
foreach ($rel in $replaced.Keys) {
    Edit ('("' + [regex]::Escape($rel) + '":\s*\{\s*"sha256":\s*")[0-9a-f]{64}(",\s*"size":\s*)\d+') ('${1}' + (Hex $files[$rel]) + '${2}' + $files[$rel].Length)
}
Edit '("runtime":\s*\{\s*"commit":\s*")[0-9a-f]{40}' ('${1}' + $Commit)
Edit '("launcher":\s*\{\s*"commit":\s*")[0-9a-f]{40}' ('${1}' + $LauncherCommit)
$newEntries = foreach ($rel in $added.Keys) {
    "`n    `"$rel`": {`n      `"sha256`": `"$(Hex $files[$rel])`",`n      `"size`": $($files[$rel].Length)`n    },"
}
Edit '("files":\s*\{)' ('${1}' + ($newEntries -join ''))
$files[$manifestName] = [Text.Encoding]::UTF8.GetBytes($text)
foreach ($f in ($text | ConvertFrom-Json).files.PSObject.Properties) {
    if ((Hex $files[$f.Name]) -ne $f.Value.sha256 -or $files[$f.Name].Length -ne $f.Value.size) { throw "$($f.Name): the new manifest is wrong" }
}

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$zipPath = Join-Path (Resolve-Path $Out) "larpmorebetter-$version-$Tag.zip"
if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath }
$dst = [IO.Compression.ZipFile]::Open($zipPath, 'Create')
try {
    foreach ($rel in $files.Keys) {
        # NVIDIA's DLLs; their licence texts stay.
        if ($rel -like 'bin/streamline/*.dll') { continue }
        $e = $dst.CreateEntry("Larp/$rel", [IO.Compression.CompressionLevel]::Optimal)
        $s = $e.Open(); try { $s.Write($files[$rel], 0, $files[$rel].Length) } finally { $s.Dispose() }
    }
} finally { $dst.Dispose() }
'{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash, (Split-Path -Leaf $zipPath)
