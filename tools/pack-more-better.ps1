# Packs the larp-more-better build that a fork release offers beside LarpCity
# (larp-more-better-<tag>.zip, its files under Larp\ as the launcher's picker installs them).
#
# Starts from larp-more-better's own release zip and replaces what the frontier branch builds:
#   bin\larp-znver5.exe  release-znver5 profile, RUSTFLAGS=-C target-cpu=znver5
#   bin\larp.exe         dist profile,           RUSTFLAGS=-C target-cpu=x86-64-v3
#   larp-launcher.exe    launcher\ built from an LF checkout, its v0.6 pins set to the two exes above
# Every other file stays byte for byte, since the v0.6 launcher checks them against its signed list.
# env.ini is added (the player's own file: the picker writes it only where there is none) to turn on
# DLSS's reactive mask, which the v0.6 launch plan turns off.
#
# -WithoutNvidia leaves out bin\dlss and bin\streamline (NVIDIA's DLLs), as the LarpCity zips do.
#
# Attach the zip to the release before pushing its tag: the release workflow puts its SHA-256 in
# the signed checksums.
#   powershell -File tools\pack-more-better.ps1 -Original <larp-more-better-v0.6.3-universal.zip> `
#     -ZenExe <...\larp.exe> -V3Exe <...\larp.exe> -Launcher <...\larp-launcher.exe> -Tag fork-v1.6.4-pre.6 `
#     -Commit <frontier commit>
param(
    [Parameter(Mandatory)] [string]$Original,
    [Parameter(Mandatory)] [string]$ZenExe,
    [Parameter(Mandatory)] [string]$V3Exe,
    [Parameter(Mandatory)] [string]$Launcher,
    [Parameter(Mandatory)] [string]$Tag,
    [Parameter(Mandatory)] [string]$Commit,
    [string]$Out = 'dist-more-better',
    [switch]$WithoutNvidia
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem

if ($Tag -notmatch '^fork-v\d+(\.\d+){2,3}(-pre\.\d+)?$') { throw "not a fork tag: $Tag" }
$replaced = @{
    'bin/larp-znver5.exe' = [IO.File]::ReadAllBytes((Resolve-Path $ZenExe))
    'bin/larp.exe'        = [IO.File]::ReadAllBytes((Resolve-Path $V3Exe))
    'larp-launcher.exe'   = [IO.File]::ReadAllBytes((Resolve-Path $Launcher))
}
$sha = [Security.Cryptography.SHA256]::Create()
function Hex([byte[]]$b) { -join ($sha.ComputeHash($b) | ForEach-Object { $_.ToString('x2') }) }

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$zipPath = Join-Path (Resolve-Path $Out) "larp-more-better-$Tag.zip"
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
    foreach ($entry in $src.Entries) {
        if (-not $entry.Name) { continue }                       # a folder
        $parts = $entry.FullName -split '/', 2
        if ($parts.Count -lt 2) { continue }
        $rel = $parts[1]
        if ($rel -match '(^|/)\.\.(/|$)' -or $rel.StartsWith('/')) { throw "unsafe path in the original zip: $($entry.FullName)" }
        if ($rel -eq 'SHA256SUMS.txt') { continue }              # written anew below
        if ($WithoutNvidia -and ($rel -like 'bin/dlss/*' -or $rel -like 'bin/streamline/*')) { continue }
        if ($replaced.ContainsKey($rel)) { Put $rel $replaced[$rel]; $replaced.Remove($rel); continue }
        $ms = New-Object IO.MemoryStream
        $s = $entry.Open(); try { $s.CopyTo($ms) } finally { $s.Dispose() }
        $data = $ms.ToArray()
        if ($rel -eq 'BUILD.txt') {
            $text = [Text.Encoding]::UTF8.GetString($data)
            $text = $text -replace '(?m)^bin/larp-znver5\.exe\.sha256=.*$', "bin/larp-znver5.exe.sha256=$(Hex ([IO.File]::ReadAllBytes((Resolve-Path $ZenExe))))"
            $text = $text -replace '(?m)^bin/larp\.exe\.sha256=.*$', "bin/larp.exe.sha256=$(Hex ([IO.File]::ReadAllBytes((Resolve-Path $V3Exe))))"
            $text = $text -replace '(?m)^larp-launcher\.exe\.sha256=.*$', "larp-launcher.exe.sha256=$(Hex ([IO.File]::ReadAllBytes((Resolve-Path $Launcher))))"
            $text = $text.TrimEnd() + "`r`nfork_release=$Tag`r`nfork_commit=$Commit (Amelo32/larp branch frontier)`r`n"
            $data = [Text.Encoding]::UTF8.GetBytes($text)
        }
        Put $rel $data
    }
    if ($replaced.Count) { throw "the original zip has no $($replaced.Keys -join ', ')" }
    Put 'env.ini' ([Text.Encoding]::ASCII.GetBytes("# The fork's build: give DLSS the game's reactive mask (the v0.6 launch plan turns it off).`r`nLARP_DLSS_REACTIVE = 1`r`n"))
    Put 'SHA256SUMS.txt' ([Text.Encoding]::ASCII.GetBytes((($sums | Sort-Object { $_.Substring(66) }) -join "`n") + "`n"))
} finally {
    $dst.Dispose(); $src.Dispose()
}
$h = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash
Write-Host ("{0}  {1}" -f $h, [IO.Path]::GetFileName($zipPath))
Write-Host "Packed $zipPath" -ForegroundColor Green
