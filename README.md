# MonitorPDV

Aplicação desktop Windows (Electron) para monitoramento simultâneo de PDVs (Tela **VNC** + **Câmera** via RTSP ou Hikvision SDK) em múltiplas TVs com rotação automática de páginas.

## Principais Recursos

- **Monitoramento Multi-TV (até 3 TVs):** distribuição configurável por TV (`per-tv`) ou em lote sincronizado (`global`), com até 6 PDVs por tela (`2×3` ou `3×2`) e suporte a tela cheia por monitor.
- **Tela VNC + Câmera no mesmo card:** cliente `@novnc/novnc` integrado com ponte WebSocket autenticada em loopback (`127.0.0.1`) e streaming via `go2rtc` (`WebRTC → MSE → MJPEG`).
- **Suporte nativo a DVRs Hikvision (`hikbridge.exe`):** ponte C# 32-bit utilizando o `HCNetSDK` e `PlayCtrl` (inclui listagem automática de canais analógicos/IP via ISAPI, descriptografia EZVIZ quando habilitada e fallback automático H.265/HEVC → MJPEG em escala reduzida para grade).
- **Warm Card Pool:** pré-carregamento da próxima página e preservação das conexões ativas entre trocas de tela para alternância instantânea, pausando a decodificação visual enquanto os cards ficam fora da tela.
- **Watchdogs anti-congelamento:** reconexão automática para VNC (sonda RFB periódica + ping WebSocket + `keepalive` TCP) e câmeras (detecção de ausência de novos quadros em WebRTC/MSE/MJPEG).
- **Tela de Configuração (`F2`):** PDVs agrupados em submenus expansíveis por loja, reordenação por arrastar e soltar, seleção dinâmica de canais do DVR, gerador em lote, importação de DVRs do iVMS-4200 (`.csv`) e backup/restauração em JSON/CSV.

## Pré-requisitos (Ambiente de Desenvolvimento)

- **Windows 10/11 (x64)**
- **Node.js 18+** (`npm`)
- **.NET Framework 4.x** (`C:\Windows\Microsoft.NET\Framework\v4.0.30319\csc.exe`) para compilar `tools/hikbridge/Program.cs`
- **iVMS-4200** instalado localmente (usado pelo script de build para copiar as DLLs nativas do `HCNetSDK` / `PlayCtrl` para `resources/bin/hiksdk/`)

## Como Instalar e Executar

> No PowerShell com política restrita para scripts `.ps1`, utilize `npm.cmd` e `npx.cmd`.

1. Instalar dependências Node.js:
   ```powershell
   npm.cmd install
   ```

2. Baixar o binário `go2rtc.exe` para `resources/bin/`:
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts/download-go2rtc.ps1
   ```

3. Compilar o `hikbridge.exe` e copiar as DLLs do SDK a partir do iVMS-4200 local:
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts/build-hikbridge.ps1
   ```

4. Gerar o bundle do renderer e rodar os testes automatizados:
   ```powershell
   npm.cmd run build:renderer
   npm.cmd test
   ```

5. Iniciar a aplicação em modo desenvolvimento:
   ```powershell
   npm.cmd start
   ```

## Como Gerar o Executável (.exe)

```powershell
npm.cmd run build:exe
```

Os artefatos serão gerados em `dist/` (`dist\win-unpacked\MonitorPDV.exe` e `dist\MonitorPDV-Portable.exe`), ignorados pelo Git.

## Persistência de Configurações

As configurações reais de lojas, PDVs, DVRs, endereços IP e senhas são salvas fora do repositório, em:

```text
%APPDATA%\monitor-pdv\config.json
```

## Atalhos na Tela da TV

- `F2` (ou `Ctrl+Shift+F2`): abre as **Configurações**
- `F11`: alterna tela cheia na TV focada
- `Espaço`: pausa ou retoma a rotação
- `←` / `→`: volta ou avança a página manualmente
- **Duplo clique** em qualquer card: abre a **Visão Ampliada** (com opção de controle VNC, câmera em resolução principal e captura PNG para `Imagens\MonitorPDV`)
