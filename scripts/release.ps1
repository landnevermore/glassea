param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$')]
    [string]$Version
)
$ErrorActionPreference = 'Stop'

if (git status --porcelain) { throw 'Working tree is not clean. Commit or stash first.' }

$cargo = Get-Content Cargo.toml -Raw
if ($cargo -notmatch '(?m)^version = "([^"]+)"') { throw 'package version not found in Cargo.toml' }
$old = $Matches[1]
if ($old -eq $Version) { throw "Cargo.toml is already at $Version" }

$cargo = $cargo -replace "(?m)^version = `"$([regex]::Escape($old))`"", "version = `"$Version`""
Set-Content Cargo.toml $cargo -NoNewline
cargo update -p glassea

git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "chore(release): v$Version"
git tag -a "v$Version" -m "v$Version"
git push --follow-tags

Write-Host "Released v$Version. The tag push builds the exe and attaches it to the GitHub release."
