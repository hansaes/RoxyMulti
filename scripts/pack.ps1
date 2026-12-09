# Pack the tauri build output into a portable zip: RoxyMulti.exe + assets + bin
# (kept ASCII-only: Windows PowerShell 5 reads BOM-less scripts as ANSI)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$ver = (Get-Content -Raw (Join-Path $root 'package.json') | ConvertFrom-Json).version
$target = Join-Path $root 'src-tauri\target\release'
$out = Join-Path $root 'release'
$stage = Join-Path $out 'RoxyMulti'
$zip = Join-Path $out "RoxyMulti-$ver-win-x64.zip"

if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item (Join-Path $target 'RoxyMulti.exe') $stage
Copy-Item -Recurse (Join-Path $root 'assets') $stage
Copy-Item -Recurse (Join-Path $root 'bin') $stage

if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal
$mb = [math]::Round((Get-Item $zip).Length / 1MB, 1)
Write-Host "Packed: $zip ($mb MB)"
