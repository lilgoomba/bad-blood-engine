$ErrorActionPreference = 'Stop'
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot '../..')
Set-Location $RepoRoot

$env:CMAKE_POLICY_VERSION_MINIMUM = '3.5'
cargo build --release --locked -p bb --features "bb/bundled,bb/windows-gui"

$Stage = Join-Path $RepoRoot 'build/bad-blood-engine-windows-portable-x86_64'
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $Stage 'gamedata') | Out-Null

Copy-Item 'target/release/bb.exe' (Join-Path $Stage 'bad-blood-engine.exe')
Copy-Item 'LICENSE' (Join-Path $Stage 'LICENSE.txt')
Copy-Item 'README.md' (Join-Path $Stage 'README.md')
Copy-Item 'packaging/windows/README.txt' (Join-Path $Stage 'WINDOWS-README.txt')
Copy-Item 'packaging/windows/portable.txt' (Join-Path $Stage 'gamedata/README.txt')

$Commit = git rev-parse HEAD
"Source: $Commit" | Out-File -Encoding utf8 (Join-Path $Stage 'BUILD-INFO.txt')

$ZipPath = Join-Path $RepoRoot 'build/bad-blood-engine-windows-portable-x86_64.zip'
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Compress-Archive -Path $Stage -DestinationPath $ZipPath
Write-Host "Built $ZipPath"
