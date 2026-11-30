# Builds, tests and publishes a Padloom release to GitHub.
# Usage: .\release.ps1 -Version 1.2.0 -Notes "What changed"
# The running app picks the release up through its update check (needs Padloom.exe; verified with the SHA-256 GitHub publishes).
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
New-Item -ItemType Directory -Force out | Out-Null
Copy-Item $exe out\Padloom.exe -Force

# The installer embeds the exact app binary built above.
$installerToml = [IO.File]::ReadAllText("$PSScriptRoot\installer\Cargo.toml")
$installerToml = ([regex]'(?m)^version = ".*"').Replace($installerToml, "version = `"$Version`"", 1)
[IO.File]::WriteAllText("$PSScriptRoot\installer\Cargo.toml", $installerToml, (New-Object Text.UTF8Encoding $false))
$env:PADLOOM_EXE = (Resolve-Path out\Padloom.exe).Path
Invoke-Checked "installer tests" { cargo test --release -p padloom-setup }
Invoke-Checked "installer build" { cargo build --release -p padloom-setup }
Remove-Item Env:PADLOOM_EXE
Copy-Item (Join-Path $target "release\PadloomSetup.exe") out\PadloomSetup.exe -Force
$hash = (Get-FileHash out\Padloom.exe -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PSScriptRoot\out\Padloom.exe.sha256", "$hash  Padloom.exe`n", (New-Object Text.UTF8Encoding $false))

$msg = "Release v$Version"
if ($CommitTrailer) { $msg = "$msg`n`n$CommitTrailer" }
Invoke-Checked "git add" { git add -A }
git diff --cached --quiet
if ($LASTEXITCODE -ne 0) { Invoke-Checked "git commit" { git commit -m $msg } }
Invoke-Checked "git tag" { git tag "v$Version" }
Invoke-Checked "git push" { git push origin HEAD --tags }

$notesArg = if ($Notes) { @('--notes', $Notes) } else { @('--generate-notes') }
Invoke-Checked "gh release" { gh release create "v$Version" "out\PadloomSetup.exe#PadloomSetup.exe (installer, download this)" "out\Padloom.exe#Padloom.exe (app only, no install)" --title "Padloom v$Version" @notesArg }
Write-Host "Released v$Version ($hash)"
