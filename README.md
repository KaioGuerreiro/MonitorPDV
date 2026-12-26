# MonitorPDV v2.0.0 (100% Nativo em Rust)

Aplicação desktop Windows para monitoramento simultâneo de PDVs (Tela **VNC** + **Câmera** via RTSP ou Hikvision SDK) em múltiplas TVs com rotação automática de páginas.

A partir da **v2.0.0**, o MonitorPDV conta com uma reescrita **100% nativa em Rust** (GPU direta via Vulkan/DX12 + WGSL, cliente VNC RFB 3.8 próprio, daemon único 32-bit para Hikvision SDK e decodificação de vídeo via Windows Media Foundation), mantendo total compatibilidade com o arquivo de configuração `%APPDATA%\monitor-pdv\config.json` da versão Electron anterior.

## Comparativo v2.0 (Rust) vs v1.0 (Electron)

| Recurso | v1.0 (Electron) | v2.0 (100% Rust) |
| :--- | :---: | :---: |
| Tamanho do app (sem `hiksdk/`) | `264,97 MB` | **`17,43 MB`** (**15,2× menor**) |
| Binários principais | Electron + Node + `go2rtc.exe` + N× `hikbridge.exe` (.NET) | `MonitorPDV.exe` (`14,96 MB`) + `monitor-pdv-hik.exe` (`2,47 MB`) |
| Pipeline Hikvision H.265 | YV12 → loop RGB C# → GDI+ JPEG → `go2rtc` → WS → Chromium | **Daemon único** → **YV12 cru** → **shader WGSL na GPU** |
| Cliente VNC | `@novnc/novnc` + proxy WebSocket em Node.js | **RFB 3.3/3.7/3.8 nativo em Rust** (sem WebSocket/JS) |
| Dependências externas de runtime | Chromium / .NET Framework | **100% DLLs nativas do Windows + UCRT** |

## Arquitetura do Workspace Rust

- **`crates/monitor-core`**: configuração (`config.json` compatível, backup atômico, CSV/iVMS-4200), `RotationEngine` (`per-tv` e `global`) e protocolo binário IPC `YV12`.
- **`crates/monitor-hik`** (`monitor-pdv-hik.exe`, 32-bit): daemon residente único que carrega `HCNetSDK.dll`/`PlayCtrl.dll`, compartilha login por DVR, consulta canais/EZVIZ via ISAPI e entrega frames `YV12` crus com pausa automática para cards ocultos.
- **`crates/monitor-vnc`**: cliente RFB 3.3/3.7/3.8 nativo (`None` e `VNC DES`, encodings `Raw`, `CopyRect`, `RRE`, `Hextile`, `Zlib`, `ZRLE`, `Tight Fill/Basic/JPEG`, `DesktopSize`, watchdog e input completo).
- **`crates/monitor-media`**: supervisor do daemon Hikvision, cliente RTSP nativo (`retina` TCP), decoder **Windows Media Foundation** (H.264/HEVC → `NV12`), decoder MJPEG e pool de concorrência.
- **`crates/monitor-gpu`**: renderizador `wgpu` com shaders WGSL nativos para `YV12`, `NV12` e `RGBA` (`fill`, `cover`, `contain`) sem re-upload em frames estáticos.
- **`crates/monitor-app`** (`MonitorPDV.exe`, 64-bit): app multi-TV `winit` + `wgpu` + `egui`, Visão Ampliada com controle VNC e captura PNG, Central de Configuração em 4 abas, bandeja do sistema, atalho global `Ctrl+Shift+F2`, single-instance e autostart no Windows.

## Principais Recursos

- **Monitoramento Multi-TV (até 6 TVs):** distribuição `per-tv` ou em lote sincronizado (`global`), grades `2×3`, `3×2` ou dinâmica, divisão horizontal/vertical, proporção VNC/Câmera ajustável e tela cheia por monitor.
- **Warm Card Pool:** pré-carregamento da próxima página e preservação das conexões entre trocas de tela, pausando cópia/renderização de cards ocultos.
- **Watchdogs anti-congelamento:** reconexão automática para VNC (sonda RFB 1×1) e câmeras (detecção de ausência de frames).
- **Central de Configuração (`F2` ou `Ctrl+Shift+F2`):** PDVs agrupados por loja, reordenação, carregamento dinâmico de canais do DVR, gerador em lote, importação de DVRs do iVMS-4200 (`.csv`), mapeamento/identificação de monitores e backup JSON/CSV.
- **Visão Ampliada (duplo clique ou `+`):** VNC em alta resolução + câmera em `main-stream`, alternância entre Somente Visualização / Controle Ativo e captura PNG (`1280×520`) em `Imagens\MonitorPDV`.

## Como Usar o Pacote do Release (Windows x64)

1. Baixe `MonitorPDV-v2.0.0-win64-rust.zip` na aba **Releases** e extraia em uma pasta (ex.: `C:\MonitorPDV`).
2. Para DVRs no modo **Hikvision SDK / iVMS-4200**:
   - Se o **iVMS-4200** já estiver instalado no mesmo PC, o `monitor-pdv-hik.exe` localiza as DLLs automaticamente.
   - Para tornar a pasta portátil (sem depender do iVMS-4200 em outra máquina), execute `copy-hiksdk.ps1` no PowerShell para copiar as DLLs proprietárias do SDK para `hiksdk\` ao lado do executável:
     ```powershell
     powershell -ExecutionPolicy Bypass -File .\copy-hiksdk.ps1
     ```
3. Execute **`MonitorPDV.exe`**.

> As DLLs proprietárias do `HCNetSDK`/`PlayCtrl` não são redistribuídas no repositório nem no `.zip` do release.

## Como Compilar do Código-Fonte (Rust)

Pré-requisitos no Windows 10/11 x64:
- **Rust** (`stable-x86_64-pc-windows-gnullvm` + target `i686-pc-windows-gnullvm`)
- **llvm-mingw** (UCRT) em `%LOCALAPPDATA%\MonitorPDV-tools\llvm-mingw\bin` (ou no `PATH`)
- **iVMS-4200** instalado (ou DLLs do SDK em `resources/bin/hiksdk/`)

Executar testes e compilar release:

```powershell
cargo test --target x86_64-pc-windows-gnullvm --workspace
cargo test --target i686-pc-windows-gnullvm -p monitor-hik
powershell -ExecutionPolicy Bypass -File scripts/build-rust.ps1
```

Os executáveis e recursos serão montados em `dist-rust/MonitorPDV/`.

## Persistência de Configurações

As configurações reais de lojas, PDVs, DVRs, endereços IP e senhas são salvas fora do repositório em:

```text
%APPDATA%\monitor-pdv\config.json
```

## Atalhos na Tela da TV

- `F2` (ou `Ctrl+Shift+F2`): abre as **Configurações**
- `F11`: alterna tela cheia na TV focada
- `Espaço`: pausa ou retoma a rotação
- `←` / `→`: volta ou avança a página manualmente
- **Duplo clique** em qualquer card (ou botão `+`): abre a **Visão Ampliada**
- `Esc`: fecha a Visão Ampliada

## Versão Legada (Electron v1.0)

Os arquivos originais em Electron permanecem preservados no repositório (`src/`, `tools/`, `package.json`, `scripts/smoke-test.js`). Para executá-los:

```powershell
npm.cmd install
powershell -ExecutionPolicy Bypass -File scripts/download-go2rtc.ps1
powershell -ExecutionPolicy Bypass -File scripts/build-hikbridge.ps1
npm.cmd start
```
