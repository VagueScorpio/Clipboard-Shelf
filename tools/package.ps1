# Builds the delivery zip from the last commit plus the release exe.
# Only committed files go in, so private data cannot slip into it.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if (git status --porcelain) { throw 'Commit your changes first.' }
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Build failed.' }
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(\d+\.\d+)').Groups[1].Value
New-Item -ItemType Directory -Force dist | Out-Null
$zip = "dist/ClipboardShelf-v$version.zip"
git archive --format=zip "--add-file=target/release/ClipboardShelf.exe" -o $zip HEAD
if ($LASTEXITCODE) { throw 'Zip failed.' }
Get-Item $zip
