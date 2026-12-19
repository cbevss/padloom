# Publishes a Padloom release.
# Usage: .\release.ps1 -Version 1.2.0 -Notes "What changed"
# By default this bumps the version, commits, tags and pushes; GitHub Actions then tests, builds and
# publishes the release (.github/workflows/release.yml), so its progress shows on the Actions tab.
# -Local does all of it on this PC instead, as before.
# The running app picks the release up through its update check (needs Padloom.exe; verified with the SHA-256 GitHub publishes).
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Notes = "",
    [string]$CommitTrailer = "",
    [switch]$Local
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Invoke-Checked([string]$What, [scriptblock]$Cmd) {
    & $Cmd
    if ($LASTEXITCODE -ne 0) { throw "$What failed (exit $LASTEXITCODE)" }
}

if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 1.2.3" }
if (git tag --list "v$Version") { throw "Tag v$Version already exists" }

$toml = [IO.File]::ReadAllText("$PSScriptRoot\Cargo.toml").TrimStart([char]0xFEFF)
$toml = ([regex]'(?m)^version = ".*"').Replace($toml, "version = `"$Version`"", 1)
[IO.File]::WriteAllText("$PSScriptRoot\Cargo.toml", $toml, (New-Object Text.UTF8Encoding $false))

$installerToml = [IO.File]::ReadAllText("$PSScriptRoot\installer\Cargo.toml")
$installerToml = ([regex]'(?m)^version = ".*"').Replace($installerToml, "version = `"$Version`"", 1)
[IO.File]::WriteAllText("$PSScriptRoot\installer\Cargo.toml", $installerToml, (New-Object Text.UTF8Encoding $false))

if ($Local) {
    Invoke-Checked "cargo test" { cargo test --release }
    Invoke-Checked "cargo build" { cargo build --release }

    $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    $exe = Join-Path $target "release\padloom.exe"
    New-Item -ItemType Directory -Force out | Out-Null
    Copy-Item $exe out\Padloom.exe -Force

    # The installer embeds the exact app binary built above.
    $env:PADLOOM_EXE = (Resolve-Path out\Padloom.exe).Path
    Invoke-Checked "installer tests" { cargo test --release -p padloom-setup }
    Invoke-Checked "installer build" { cargo build --release -p padloom-setup }
    Remove-Item Env:PADLOOM_EXE
    Copy-Item (Join-Path $target "release\PadloomSetup.exe") out\PadloomSetup.exe -Force
    $hash = (Get-FileHash out\Padloom.exe -Algorithm SHA256).Hash.ToLower()
    [IO.File]::WriteAllText("$PSScriptRoot\out\Padloom.exe.sha256", "$hash  Padloom.exe`n", (New-Object Text.UTF8Encoding $false))
} else {
    # Bring Cargo.lock in line with the new version; the workflow builds with --locked.
    Invoke-Checked "cargo metadata" { cargo metadata --format-version 1 | Out-Null }
}

$msg = "Release v$Version"
if ($CommitTrailer) { $msg = "$msg`n`n$CommitTrailer" }
Invoke-Checked "git add" { git add -A }
git diff --cached --quiet
if ($LASTEXITCODE -ne 0) { Invoke-Checked "git commit" { git commit -m $msg } }
# The tag's message carries the notes: the workflow publishes them with the release.
$tagMsg = Join-Path ([IO.Path]::GetTempPath()) "padloom-tag-$Version.txt"
[IO.File]::WriteAllText($tagMsg, $(if ($Notes) { $Notes } else { "Padloom v$Version" }), (New-Object Text.UTF8Encoding $false))
Invoke-Checked "git tag" { git tag -a "v$Version" --cleanup=verbatim -F $tagMsg }
Remove-Item $tagMsg
Invoke-Checked "git push" { git push origin HEAD "v$Version" }

if (-not $Local) {
    $repo = gh repo view --json url -q .url
    Write-Host "Pushed v$Version. GitHub is now testing, building and publishing it."
    Write-Host "Follow it at $repo/actions/workflows/release.yml"
    return
}

# @( ) keeps a one-item list a list: without it the lone flag is splatted letter by letter.
$notesArg = @(if ($Notes) { @('--notes', $Notes) } else { @('--generate-notes') })
Invoke-Checked "gh release" { gh release create "v$Version" "out\PadloomSetup.exe#PadloomSetup.exe (installer, download this)" "out\Padloom.exe#Padloom.exe (app only, no install)" --title "Padloom v$Version" @notesArg }
Write-Host "Released v$Version ($hash)"
