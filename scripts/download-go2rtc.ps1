$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $root 'resources\bin'
$exePath = Join-Path $binDir 'go2rtc.exe'
$zipUrl = 'https://github.com/AlexxIT/go2rtc/releases/download/v1.10.0/go2rtc_win64.zip'
$tempZip = Join-Path $env:TEMP ("go2rtc_win64_" + [guid]::NewGuid().ToString('N') + ".zip")

New-Item -ItemType Directory -Force -Path $binDir | Out-Null

Write-Host "Baixando go2rtc v1.10.0 de $zipUrl..."
Invoke-WebRequest -Uri $zipUrl -OutFile $tempZip -UseBasicParsing

try {
    $extractDir = Join-Path $env:TEMP ("go2rtc_extract_" + [guid]::NewGuid().ToString('N'))
    Expand-Archive -Path $tempZip -DestinationPath $extractDir -Force
    $found = Get-ChildItem -Path $extractDir -Filter '*.exe' -Recurse | Select-Object -First 1
    if (-not $found) {
        $all = (Get-ChildItem -Path $extractDir -Recurse | Select-Object -ExpandProperty Name) -join ', '
        throw "Nenhum executável .exe encontrado dentro do pacote baixado ($all)."
    }
    Copy-Item -Path $found.FullName -Destination $exePath -Force
    Write-Host "go2rtc.exe salvo em: $exePath"
} finally {
    if (Test-Path $tempZip) { Remove-Item $tempZip -Force -ErrorAction SilentlyContinue }
    if ($extractDir -and (Test-Path $extractDir)) { Remove-Item $extractDir -Recurse -Force -ErrorAction SilentlyContinue }
}

& $exePath --version
