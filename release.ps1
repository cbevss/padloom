# Builds, tests and publishes a Padloom release to GitHub.
# Usage: .\release.ps1 -Version 1.2.0 -Notes "What changed"
# The running app picks the release up through its update check (needs Padloom.exe + Padloom.exe.sha256).
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Notes = "",
    [string]$CommitTrailer = ""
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

Invoke-Checked "cargo test" { cargo test --release }
Invoke-Checked "cargo build" { cargo build --release }

$target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
$exe = Join-Path $target "release\padloom.exe"
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item $exe dist\Padloom.exe -Force
$hash = (Get-FileHash dist\Padloom.exe -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PSScriptRoot\dist\Padloom.exe.sha256", "$hash  Padloom.exe`n", (New-Object Text.UTF8Encoding $false))

$msg = "Release v$Version"
if ($CommitTrailer) { $msg = "$msg`n`n$CommitTrailer" }
Invoke-Checked "git add" { git add -A }
git diff --cached --quiet
if ($LASTEXITCODE -ne 0) { Invoke-Checked "git commit" { git commit -m $msg } }
Invoke-Checked "git tag" { git tag "v$Version" }
Invoke-Checked "git push" { git push origin HEAD --tags }

$notesArg = if ($Notes) { @('--notes', $Notes) } else { @('--generate-notes') }
Invoke-Checked "gh release" { gh release create "v$Version" dist\Padloom.exe dist\Padloom.exe.sha256 --title "Padloom v$Version" @notesArg }
Write-Host "Released v$Version ($hash)"
