# Turns the fork's newest pre-release into the stable release of the same version, after you have
# tested it: fork-v1.6.0-pre.5 becomes fork-v1.6.0. Run it with promote-pre.bat (one click).
#
# What it does, on GitHub only (no local checkout is touched), after you type YES:
#   1. moves local-131 forward to the pre-release's commit (fast-forward only: it stops if
#      local-131 has commits the pre-release lacks);
#   2. creates the tag fork-v<version> on that commit, which starts the release workflow
#      (build, sign, publish);
#   3. waits for the build, then sets the release's description from
#      tools/release-notes/<version>.md, followed by the SHA-256 list the workflow wrote, and
#      marks it as the latest release.
# It needs the GitHub CLI (gh), signed in with write access to the repository.
#
# -DryRun checks everything and says what it would do, and changes nothing.
param(
    [string]$Repo = 'Amelo32/larp',
    [switch]$DryRun
)
$ErrorActionPreference = 'Continue'

function Fail([string]$message) {
    Write-Host ''
    Write-Host "STOPPED: $message" -ForegroundColor Red
    Write-Host 'Nothing more was changed.'
    exit 1
}

function Invoke-Gh {
    $out = & gh @args
    if ($LASTEXITCODE -ne 0) { Fail "gh $($args -join ' ') failed" }
    return $out
}

if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    Fail 'the GitHub CLI (gh) is not installed: https://cli.github.com'
}
& gh auth status *> $null
if ($LASTEXITCODE -ne 0) { Fail 'gh is not signed in: run "gh auth login" first' }

Write-Host "Looking for the newest pre-release of $Repo..."
$releases = (Invoke-Gh api "repos/$Repo/releases?per_page=50") | Out-String | ConvertFrom-Json
$pre = $releases |
    Where-Object { $_.prerelease -and -not $_.draft } |
    Sort-Object { [datetime]$_.published_at } -Descending |
    Select-Object -First 1
if (-not $pre) { Fail 'no pre-release found' }
$preTag = $pre.tag_name
if ($preTag -notmatch '^fork-v(\d+\.\d+\.\d+)-pre\.(\d+)$') {
    Fail "the newest pre-release, $preTag, is not named fork-v<version>-pre.<n>"
}
$version = $Matches[1]
$tag = "fork-v$version"

$names = @($pre.assets | ForEach-Object { $_.name })
if ($names -notcontains 'SHA256SUMS.txt.sig') {
    Fail "$preTag is not signed (no SHA256SUMS.txt.sig): its build did not finish or signing failed"
}

& gh api "repos/$Repo/git/ref/tags/$tag" *> $null
if ($LASTEXITCODE -eq 0) { Fail "$tag already exists" }

$notesFile = Join-Path $PSScriptRoot "release-notes\$version.md"
if (-not (Test-Path -LiteralPath $notesFile)) {
    Fail "no description for $version : write $notesFile first"
}

$sha = (Invoke-Gh api "repos/$Repo/commits/$preTag" --jq .sha | Out-String).Trim()
$status = (Invoke-Gh api "repos/$Repo/compare/local-131...$sha" --jq .status | Out-String).Trim()
if ($status -ne 'ahead' -and $status -ne 'identical') {
    Fail "local-131 has commits that $preTag does not have (compare: $status). Make a new pre-release with them, test it, then run this again."
}

Write-Host ''
Write-Host "Pre-release : $preTag ($($sha.Substring(0, 10)))"
Write-Host "Becomes     : $tag (stable, the launcher's Stable channel)"
if ($status -eq 'ahead') {
    Write-Host "local-131   : moved forward to $($sha.Substring(0, 10))"
} else {
    Write-Host 'local-131   : already at that commit'
}
Write-Host "Description : $notesFile"
Write-Host ''
if ($DryRun) {
    Write-Host 'Dry run: nothing changed.' -ForegroundColor Yellow
    exit 0
}
$answer = Read-Host "Type YES to release $tag"
if ($answer -cne 'YES') {
    Write-Host 'Cancelled: nothing changed.'
    exit 0
}

if ($status -eq 'ahead') {
    Write-Host 'Moving local-131 forward...'
    Invoke-Gh api -X PATCH "repos/$Repo/git/refs/heads/local-131" -f "sha=$sha" -F force=false | Out-Null
}
Write-Host "Creating the tag $tag..."
Invoke-Gh api -X POST "repos/$Repo/git/refs" -f "ref=refs/tags/$tag" -f "sha=$sha" | Out-Null

Write-Host 'Waiting for the release workflow to start...'
$run = $null
for ($i = 0; $i -lt 40 -and -not $run; $i++) {
    Start-Sleep -Seconds 6
    $id = (& gh run list -R $Repo --workflow release-fork.yml --branch $tag --limit 1 --json databaseId --jq '.[0].databaseId' | Out-String).Trim()
    if ($LASTEXITCODE -eq 0 -and $id) { $run = $id }
}
if (-not $run) { Fail "the release workflow did not start for ${tag}: see https://github.com/$Repo/actions" }
Write-Host "Building (https://github.com/$Repo/actions/runs/$run); this takes a while..."
& gh run watch $run -R $Repo --exit-status --interval 30 *> $null
if ($LASTEXITCODE -ne 0) { Fail "the build of $tag failed: https://github.com/$Repo/actions/runs/$run" }

$body = (Invoke-Gh release view $tag -R $Repo --json body --jq .body) | Out-String
$at = $body.IndexOf('SHA-256:')
if ($at -lt 0) { Fail "the release $tag has no SHA-256 list in its description: description left as the workflow wrote it" }
$notes = (Get-Content -Raw -Encoding UTF8 -LiteralPath $notesFile).TrimEnd() + "`n`n" + $body.Substring($at).TrimEnd() + "`n"
$tmp = Join-Path ([IO.Path]::GetTempPath()) "promote-$tag.md"
[IO.File]::WriteAllText($tmp, $notes, (New-Object Text.UTF8Encoding $false))
Invoke-Gh release edit $tag -R $Repo --notes-file $tmp --latest | Out-Null
Remove-Item -LiteralPath $tmp -ErrorAction SilentlyContinue

Write-Host ''
Write-Host "Done: $tag is the latest stable release." -ForegroundColor Green
Write-Host "https://github.com/$Repo/releases/tag/$tag"
