# Builds the app and its installer, which is the same program under another name.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
# The notices list what is built in; they need Node.js to bring up to date.
if (Get-Command node -ErrorAction SilentlyContinue) {
    node notices.js
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
cargo build --release -p markdown --bin markdown
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$version = (Get-Item target\release\markdown.exe).VersionInfo.ProductVersion
New-Item -ItemType Directory -Force dist | Out-Null
$setup = "dist\MarkDown-Setup-$version.exe"
Copy-Item target\release\markdown.exe $setup -Force
Write-Output "Made $setup"
