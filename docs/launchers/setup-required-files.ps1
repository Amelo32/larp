# Downloads the files this build needs and larp cannot ship, from their official sources only,
# checks each one's digital signature, and puts it where the launchers look:
#   bin\dlss\        NVIDIA DLSS (upscaling, Ray Reconstruction, frame generation)  - github.com/NVIDIA/DLSS
#   bin\streamline\  NVIDIA Streamline (frame generation pacing, Reflex)          - github.com/NVIDIA-RTX/Streamline
#   bin\D3D12\       Microsoft DirectX 12 Agility SDK runtime                       - nuget.org Microsoft.Direct3D.D3D12
# Files already there at the same or a newer version are kept. Run from the Larp folder (0-Setup-Required-Files.bat).
param(
    [string]$Root = $PSScriptRoot,
    [string]$DlssVersion = '310.9.16',
    [string]$StreamlineVersion = '2.14.16',
    [string]$AgilityVersion = '1.621.0'
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Add-Type -AssemblyName System.IO.Compression.FileSystem

$temp = Join-Path ([IO.Path]::GetTempPath()) ('larp-setup-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $temp | Out-Null

function Get-Version([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { return $null }
    $v = (Get-Item -LiteralPath $path).VersionInfo
    return [Version]::new($v.FileMajorPart, $v.FileMinorPart, $v.FileBuildPart, $v.FilePrivatePart)
}

function Test-Signed([string]$path, [string]$signer) {
    $s = Get-AuthenticodeSignature -LiteralPath $path
    if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notlike "*O=$signer*") {
        throw "$([IO.Path]::GetFileName($path)): signature is '$($s.Status)' by '$($s.SignerCertificate.Subject)', expected a valid one by $signer. Not installed."
    }
}

function Install-File([string]$from, [string]$folder, [string]$signer) {
    Test-Signed $from $signer
    New-Item -ItemType Directory -Force $folder | Out-Null
    $name = [IO.Path]::GetFileName($from)
    $to = Join-Path $folder $name
    $new = Get-Version $from
    $old = Get-Version $to
    if ($old -and $old -ge $new) { Write-Host "  $name $old already there, kept"; return }
    Copy-Item -LiteralPath $from -Destination $to -Force
    Write-Host "  $name $new installed" -ForegroundColor Green
}

function Expand-Entries([string]$zip, [string]$pathPart, [string[]]$names, [string]$out) {
    New-Item -ItemType Directory -Force $out | Out-Null
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        foreach ($name in $names) {
            $entry = $archive.Entries | Where-Object { $_.FullName.Replace('\', '/') -like "*$pathPart/$name" } | Select-Object -First 1
            if (-not $entry) { throw "$name not found under $pathPart in $([IO.Path]::GetFileName($zip))" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $out $name), $true)
        }
    } finally { $archive.Dispose() }
}

try {
    Write-Host "NVIDIA DLSS $DlssVersion (about 115 MB)"
    $dlss = Join-Path $temp 'dlss'
    New-Item -ItemType Directory -Force $dlss | Out-Null
    foreach ($name in 'nvngx_dlss.dll', 'nvngx_dlssd.dll', 'nvngx_dlssg.dll') {
        $file = Join-Path $dlss $name
        Invoke-WebRequest -UseBasicParsing -Uri "https://raw.githubusercontent.com/NVIDIA/DLSS/v$DlssVersion/lib/Windows_x86_64/rel/$name" -OutFile $file
        Install-File $file (Join-Path $Root 'bin\dlss') 'NVIDIA Corporation'
    }

    Write-Host "NVIDIA Streamline $StreamlineVersion (about 265 MB download, 5 files kept)"
    $zip = Join-Path $temp 'streamline.zip'
    Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/NVIDIA-RTX/Streamline/releases/download/v$StreamlineVersion/streamline-sdk-v$StreamlineVersion.zip" -OutFile $zip
    $names = 'sl.interposer.dll', 'sl.common.dll', 'sl.dlss_g.dll', 'sl.reflex.dll', 'sl.pcl.dll'
    $sl = Join-Path $temp 'streamline'
    Expand-Entries $zip 'bin/x64' $names $sl
    foreach ($name in $names) { Install-File (Join-Path $sl $name) (Join-Path $Root 'bin\streamline') 'NVIDIA Corporation' }

    Write-Host "DirectX 12 Agility SDK $AgilityVersion (about 30 MB)"
    $pkg = Join-Path $temp 'agility.zip'
    Invoke-WebRequest -UseBasicParsing -Uri "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/$AgilityVersion/microsoft.direct3d.d3d12.$AgilityVersion.nupkg" -OutFile $pkg
    $ag = Join-Path $temp 'agility'
    Expand-Entries $pkg 'build/native/bin/x64' @('D3D12Core.dll', 'd3d12SDKLayers.dll') $ag
    foreach ($name in 'D3D12Core.dll', 'd3d12SDKLayers.dll') { Install-File (Join-Path $ag $name) (Join-Path $Root 'bin\D3D12') 'Microsoft Corporation' }

    Write-Host ''
    Write-Host 'Done. Next: run 2-Fix-NVIDIA-ShaderHeap-RunAsAdmin.bat once (as Administrator), then set the NVIDIA App settings from the README.' -ForegroundColor Green
} finally {
    Remove-Item -Recurse -Force -LiteralPath $temp -ErrorAction SilentlyContinue
}
