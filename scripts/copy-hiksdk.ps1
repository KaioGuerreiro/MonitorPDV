param(
  [string]$DestDir = ""
)

$ErrorActionPreference = 'Stop'

if ([string]::IsNullOrWhiteSpace($DestDir)) {
  $DestDir = Join-Path $PSScriptRoot 'hiksdk'
}

$sdkCandidates = @(
  'C:\Program Files (x86)\iVMS-4200 Site\iVMS-4200 Client\Client',
  'C:\Program Files\iVMS-4200 Station\iVMS-4200\iVMS-4200 Client'
)
$sdkSrc = $sdkCandidates | Where-Object { Test-Path (Join-Path $_ 'HCNetSDK.dll') } | Select-Object -First 1
if (-not $sdkSrc) {
  throw 'Instalação do iVMS-4200 com HCNetSDK.dll não encontrada. Instale o iVMS-4200 ou copie as DLLs manualmente para hiksdk\.'
}

if (Test-Path $DestDir) {
  Remove-Item -Path $DestDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $DestDir | Out-Null

$rootDlls = @(
  'HCNetSDK.dll',
  'HCCore.dll',
  'HCNetUtils.dll',
  'StreamTransClient.dll',
  'SystemTransform.dll',
  'PlayCtrl.dll',
  'AnalyzeData.dll',
  'QosControl.dll',
  'NPQos.dll',
  'HXVA.dll',
  'AudioProcess.dll',
  'AudioRender.dll',
  'AudioIntercom.dll',
  'SuperRender.dll',
  'MP_VIE.dll',
  'YUVProcess.dll',
  'D3Dcompiler_47.dll',
  'OpenAL32.dll',
  'hpr.dll',
  'hlog.dll',
  'zlib1.dll',
  'opensslwrap.dll',
  'libssl-1_1.dll',
  'libcrypto-1_1.dll',
  'libssl-3.dll',
  'libcrypto-3.dll',
  'libeay32.dll',
  'ssleay32.dll',
  'msvcr90.dll',
  'msvcp90.dll',
  'msvcr120.dll',
  'msvcp120.dll',
  'vcruntime140.dll',
  'msvcp140.dll'
)

foreach ($dll in $rootDlls) {
  $srcPath = Join-Path $sdkSrc $dll
  if (Test-Path $srcPath) {
    Copy-Item -Path $srcPath -Destination (Join-Path $DestDir $dll) -Force
  }
}

$comSrc = Join-Path $sdkSrc 'HCNetSDKCom'
$comDest = Join-Path $DestDir 'HCNetSDKCom'
if (Test-Path $comSrc) {
  New-Item -ItemType Directory -Force -Path $comDest | Out-Null
  Copy-Item -Path (Join-Path $comSrc '*') -Destination $comDest -Recurse -Force
}

Write-Output "DLLs Hikvision SDK copiadas com sucesso de:"
Write-Output "  $sdkSrc"
Write-Output "Para:"
Write-Output "  $DestDir"
