$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$srcFile = Join-Path $repoRoot 'tools\hikbridge\Program.cs'
$binDir = Join-Path $repoRoot 'resources\bin'
$outExe = Join-Path $binDir 'hikbridge.exe'
$sdkDest = Join-Path $binDir 'hiksdk'

$csc = 'C:\Windows\Microsoft.NET\Framework\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) {
  throw "Compilador C# não encontrado em $csc"
}

New-Item -ItemType Directory -Force -Path $binDir | Out-Null
& $csc /platform:x86 /optimize+ /nologo /codepage:65001 /reference:System.Drawing.dll /out:$outExe $srcFile
if ($LASTEXITCODE -ne 0) {
  throw "Falha ao compilar hikbridge.exe (exit $LASTEXITCODE)"
}

$sdkCandidates = @(
  'C:\Program Files (x86)\iVMS-4200 Site\iVMS-4200 Client\Client',
  'C:\Program Files\iVMS-4200 Station\iVMS-4200\iVMS-4200 Client'
)
$sdkSrc = $sdkCandidates | Where-Object { Test-Path (Join-Path $_ 'HCNetSDK.dll') } | Select-Object -First 1
if (-not $sdkSrc) {
  throw 'Instalação do iVMS-4200 com HCNetSDK.dll não encontrada.'
}

if (Test-Path $sdkDest) {
  Remove-Item -Path $sdkDest -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $sdkDest | Out-Null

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
    Copy-Item -Path $srcPath -Destination (Join-Path $sdkDest $dll) -Force
  }
}

$comSrc = Join-Path $sdkSrc 'HCNetSDKCom'
$comDest = Join-Path $sdkDest 'HCNetSDKCom'
if (Test-Path $comSrc) {
  New-Item -ItemType Directory -Force -Path $comDest | Out-Null
  Copy-Item -Path (Join-Path $comSrc '*') -Destination $comDest -Recurse -Force
}

Write-Output "hikbridge.exe compilado em: $outExe"
Write-Output "DLLs Hikvision SDK copiadas de: $sdkSrc -> $sdkDest"
