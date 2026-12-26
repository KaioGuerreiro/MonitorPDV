$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$llvmBin = Join-Path $env:LOCALAPPDATA 'MonitorPDV-tools\llvm-mingw\bin'
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$env:PATH = "$cargoBin;$llvmBin;$env:PATH"

Push-Location $repoRoot
try {
  Write-Output "=== [1/3] Compilando monitor-pdv-hik.exe (i686-pc-windows-gnullvm release) ==="
  cargo build --release --target i686-pc-windows-gnullvm -p monitor-hik
  if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar monitor-hik (exit $LASTEXITCODE)" }

  Write-Output "=== [2/3] Compilando MonitorPDV.exe (x86_64-pc-windows-gnullvm release) ==="
  cargo build --release --target x86_64-pc-windows-gnullvm -p monitor-app
  if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar monitor-app (exit $LASTEXITCODE)" }

  Write-Output "=== [3/3] Montando dist-rust/MonitorPDV ==="
  $distDir = Join-Path $repoRoot 'dist-rust\MonitorPDV'
  if (Test-Path $distDir) {
    Remove-Item -Recurse -Force $distDir
  }
  New-Item -ItemType Directory -Force -Path $distDir | Out-Null

  Copy-Item (Join-Path $repoRoot 'target\x86_64-pc-windows-gnullvm\release\MonitorPDV.exe') -Destination $distDir -Force
  Copy-Item (Join-Path $repoRoot 'target\i686-pc-windows-gnullvm\release\monitor-pdv-hik.exe') -Destination $distDir -Force

  $hikSrc = Join-Path $repoRoot 'resources\bin\hiksdk'
  if (Test-Path $hikSrc) {
    Copy-Item -Path $hikSrc -Destination (Join-Path $distDir 'hiksdk') -Recurse -Force
  } else {
    Write-Warning "resources/bin/hiksdk não encontrado; copie as DLLs do iVMS-4200 para dist-rust/MonitorPDV/hiksdk."
  }

  $assetsSrc = Join-Path $repoRoot 'assets'
  if (Test-Path $assetsSrc) {
    Copy-Item -Path $assetsSrc -Destination (Join-Path $distDir 'assets') -Recurse -Force
  }

  Get-ChildItem $distDir -File | Select-Object Name, @{N='MB';E={[math]::Round($_.Length/1MB, 2)}} | Format-Table -AutoSize
  Write-Output "Pacote nativo Rust pronto em: $distDir"
} finally {
  Pop-Location
}
