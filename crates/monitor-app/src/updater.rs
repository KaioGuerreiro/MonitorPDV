use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

pub const GITHUB_REPO: &str = "KaioGuerreiro/MonitorPDV";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/KaioGuerreiro/MonitorPDV/releases/latest";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub expected_sha256: Option<String>,
}

#[derive(Debug)]
pub struct DownloadProgress {
    downloaded: AtomicU64,
    total: AtomicU64,
}

impl DownloadProgress {
    pub fn new(total: u64) -> Self {
        Self {
            downloaded: AtomicU64::new(0),
            total: AtomicU64::new(total),
        }
    }

    pub fn add(&self, bytes: u64) {
        self.downloaded.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn set_total(&self, total: u64) {
        if total > 0 {
            self.total.store(total, Ordering::Relaxed);
        }
    }

    pub fn snapshot(&self) -> (u64, u64) {
        (
            self.downloaded.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    pub fn fraction(&self) -> f32 {
        let (done, total) = self.snapshot();
        if total == 0 {
            0.0
        } else {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        }
    }
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let without_build = stripped.split('+').next().unwrap_or(stripped);
    let (core, is_prerelease) = match without_build.split_once('-') {
        Some((c, pre)) => (c, !pre.trim().is_empty()),
        None => (without_build, false),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let major = parts[0].parse::<u64>().ok()?;
    let minor = if parts.len() >= 2 {
        parts[1].parse::<u64>().ok()?
    } else {
        0
    };
    let patch = if parts.len() == 3 {
        parts[2].parse::<u64>().ok()?
    } else {
        0
    };
    Some((major, minor, patch, is_prerelease))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let Some((cmaj, cmin, cpat, cpre)) = parse_semver(current) else {
        return false;
    };
    let Some((nmaj, nmin, npat, npre)) = parse_semver(candidate) else {
        return false;
    };
    match (nmaj, nmin, npat).cmp(&(cmaj, cmin, cpat)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cpre && !npre,
    }
}

fn find_hex64(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_hexdigit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            if i - start == 64 {
                return Some(text[start..i].to_ascii_lowercase());
            }
        } else {
            i += 1;
        }
    }
    None
}

fn extract_sha256_for_asset(body: &str, asset_name: &str) -> Option<String> {
    let asset_lower = asset_name.to_ascii_lowercase();
    for line in body.lines() {
        if line.to_ascii_lowercase().contains(&asset_lower) {
            if let Some(hash) = find_hex64(line) {
                return Some(hash);
            }
        }
    }
    for line in body.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("sha256") || lower.contains("sha-256") {
            if let Some(hash) = find_hex64(line) {
                return Some(hash);
            }
        }
    }
    None
}

pub fn parse_github_release(json: &str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Resposta inválida do GitHub: {e}"))?;

    if v.get("draft").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Err("Release é rascunho (draft).".to_string());
    }
    if v.get("prerelease").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Err("Release é pré-lançamento (prerelease).".to_string());
    }

    let tag_name = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Release sem tag_name.".to_string())?
        .to_string();

    if parse_semver(&tag_name).is_none() {
        return Err(format!("Tag de versão inválida: {tag_name}"));
    }

    let version = tag_name
        .strip_prefix('v')
        .or_else(|| tag_name.strip_prefix('V'))
        .unwrap_or(&tag_name)
        .to_string();

    let title = v
        .get("name")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag_name)
        .to_string();

    let notes = v
        .get("body")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();

    let html_url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .unwrap_or(&format!("https://github.com/{GITHUB_REPO}/releases/latest"))
        .to_string();

    let assets = v
        .get("assets")
        .and_then(|x| x.as_array())
        .ok_or_else(|| "Release sem lista de arquivos (assets).".to_string())?;

    let mut candidates: Vec<(i32, String, String, u64)> = Vec::new();
    for asset in assets {
        let Some(name) = asset.get("name").and_then(|x| x.as_str()) else {
            continue;
        };
        let Some(url) = asset.get("browser_download_url").and_then(|x| x.as_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".zip") || url.trim().is_empty() {
            continue;
        }
        let size = asset.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
        let score = if lower.contains("win64") && lower.contains("rust") {
            30
        } else if lower.contains("win64") {
            20
        } else if lower.contains("rust") {
            10
        } else {
            0
        };
        candidates.push((score, name.to_string(), url.to_string(), size));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let (_, asset_name, asset_url, asset_size) = candidates
        .into_iter()
        .next()
        .ok_or_else(|| "Nenhum pacote .zip encontrado nesta release.".to_string())?;

    let expected_sha256 = extract_sha256_for_asset(&notes, &asset_name);

    Ok(ReleaseInfo {
        tag_name,
        version,
        title,
        notes,
        html_url,
        asset_name,
        asset_url,
        asset_size,
        expected_sha256,
    })
}

pub fn check_for_updates() -> Result<Option<ReleaseInfo>, String> {
    let bytes = winhttp_get_bytes(LATEST_RELEASE_API_URL)?;
    let text = String::from_utf8(bytes)
        .map_err(|e| format!("Resposta do GitHub não está em UTF-8: {e}"))?;
    let info = parse_github_release(&text)?;
    if is_newer_version(CURRENT_VERSION, &info.tag_name) {
        Ok(Some(info))
    } else {
        Ok(None)
    }
}

pub fn download_verify_and_extract(
    info: &ReleaseInfo,
    progress: &DownloadProgress,
) -> Result<(PathBuf, PathBuf), String> {
    if info.asset_size > 0 {
        progress.set_total(info.asset_size);
    }
    let safe_tag: String = info
        .tag_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let work_dir = std::env::temp_dir().join(format!("MonitorPDV-update-{safe_tag}"));
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir)
        .map_err(|e| format!("Não foi possível criar pasta temporária: {e}"))?;

    let zip_path = work_dir.join(&info.asset_name);
    winhttp_download_to_file(&info.asset_url, &zip_path, progress)?;

    let extract_dir = work_dir.join("extracted");
    verify_and_extract_zip(&zip_path, &extract_dir, info.expected_sha256.as_deref())?;
    Ok((work_dir, extract_dir))
}

pub fn verify_and_extract_zip(
    zip_path: &Path,
    extract_dir: &Path,
    expected_sha256: Option<&str>,
) -> Result<(), String> {
    if let Some(expected) = expected_sha256 {
        let actual = compute_file_sha256(zip_path)?;
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err(format!(
                "Falha na verificação SHA-256 do pacote.\nEsperado: {}\nRecebido: {}",
                expected.trim().to_ascii_lowercase(),
                actual
            ));
        }
    }

    if extract_dir.exists() {
        let _ = fs::remove_dir_all(extract_dir);
    }
    fs::create_dir_all(extract_dir)
        .map_err(|e| format!("Erro criando pasta de extração: {e}"))?;

    let file = File::open(zip_path).map_err(|e| format!("Erro abrindo pacote ZIP: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Pacote ZIP inválido ou corrompido: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Erro lendo item do ZIP: {e}"))?;

        let raw_name = entry.name().to_string();
        if raw_name.starts_with('/') || raw_name.starts_with('\\') || raw_name.contains(':') {
            return Err(format!("Caminho inseguro no pacote ZIP: {raw_name}"));
        }
        let Some(rel_path) = entry.enclosed_name() else {
            return Err(format!("Caminho inseguro (Zip-Slip) detectado: {raw_name}"));
        };
        for comp in rel_path.components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(format!("Caminho proibido no pacote ZIP: {raw_name}"));
                }
                _ => {}
            }
        }

        let out_path = extract_dir.join(&rel_path);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Erro criando diretório {}: {e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Erro criando diretório {}: {e}", parent.display()))?;
            }
            let mut out_file = File::create(&out_path)
                .map_err(|e| format!("Erro extraindo {}: {e}", out_path.display()))?;
            std::io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Erro gravando {}: {e}", out_path.display()))?;
        }
    }

    let exe_path = extract_dir.join("MonitorPDV.exe");
    if !exe_path.is_file() {
        return Err("O pacote baixado não contém MonitorPDV.exe na raiz.".to_string());
    }
    let mut magic = [0u8; 2];
    File::open(&exe_path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|e| format!("Erro validando MonitorPDV.exe extraído: {e}"))?;
    if &magic != b"MZ" {
        return Err("MonitorPDV.exe extraído não é um executável Windows válido.".to_string());
    }

    Ok(())
}

fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Erro lendo arquivo para SHA-256: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Erro lendo arquivo para SHA-256: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn ps_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".monitorpdv-write-test-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn prepare_and_launch_self_update(
    work_dir: &Path,
    extract_dir: &Path,
    install_dir: &Path,
    current_pid: u32,
    hik_pid: u32,
) -> Result<(), String> {
    let script_path = work_dir.join("apply-update.ps1");
    let log_path = std::env::temp_dir().join("monitorpdv-update.log");

    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
$sourceDir = {source_dir}
$installDir = {install_dir}
$workDir = {work_dir}
$currentPid = {current_pid}
$hikPid = {hik_pid}
$logPath = {log_path}

function Write-Log($msg) {{
    $ts = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'
    Add-Content -Path $logPath -Value "[$ts] $msg" -Encoding UTF8 -ErrorAction SilentlyContinue
}}

function Wait-And-Stop($procId) {{
    if ($procId -le 0) {{ return }}
    for ($i = 0; $i -lt 40; $i++) {{
        $p = Get-Process -Id $procId -ErrorAction SilentlyContinue
        if (-not $p) {{ return }}
        Start-Sleep -Milliseconds 250
    }}
    Write-Log "Forcando encerramento do PID $procId"
    Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
}}

try {{
    Write-Log "Iniciando atualizacao de $sourceDir para $installDir"
    Wait-And-Stop $currentPid
    Wait-And-Stop $hikPid
    Start-Sleep -Milliseconds 400

    $items = @('MonitorPDV.exe', 'monitor-pdv-hik.exe', 'assets', 'copy-hiksdk.ps1', 'LEIA-ME.txt')
    foreach ($item in $items) {{
        $src = Join-Path $sourceDir $item
        if (-not (Test-Path $src)) {{ continue }}
        $dst = Join-Path $installDir $item
        $copied = $false
        for ($attempt = 1; $attempt -le 6; $attempt++) {{
            try {{
                if ((Get-Item $src).PSIsContainer) {{
                    if (-not (Test-Path $dst)) {{ New-Item -ItemType Directory -Path $dst -Force | Out-Null }}
                    Copy-Item -Path (Join-Path $src '*') -Destination $dst -Recurse -Force
                }} else {{
                    Copy-Item -Path $src -Destination $dst -Force
                }}
                $copied = $true
                break
            }} catch {{
                Write-Log "Tentativa $attempt falhou para $item : $_"
                Start-Sleep -Milliseconds 500
            }}
        }}
        if (-not $copied) {{
            throw "Falha ao copiar $item para $installDir"
        }}
    }}

    $targetExe = Join-Path $installDir 'MonitorPDV.exe'
    Write-Log "Reiniciando $targetExe"
    Start-Process -FilePath $targetExe -WorkingDirectory $installDir

    Start-Sleep -Milliseconds 500
    Remove-Item -Path $workDir -Recurse -Force -ErrorAction SilentlyContinue
    Write-Log "Atualizacao concluida com sucesso."
}} catch {{
    Write-Log "ERRO FATAL: $_"
    exit 1
}}
"#,
        source_dir = ps_single_quote(&extract_dir.to_string_lossy()),
        install_dir = ps_single_quote(&install_dir.to_string_lossy()),
        work_dir = ps_single_quote(&work_dir.to_string_lossy()),
        current_pid = current_pid,
        hik_pid = hik_pid,
        log_path = ps_single_quote(&log_path.to_string_lossy()),
    );

    fs::write(&script_path, script)
        .map_err(|e| format!("Não foi possível gravar script de atualização: {e}"))?;

    let args = format!(
        "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File {}",
        quote_win_arg(&script_path.to_string_lossy())
    );

    if is_dir_writable(install_dir) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(&script_path)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("Não foi possível iniciar o atualizador: {e}"))?;
        }
        #[cfg(not(windows))]
        {
            let _ = args;
            return Err("Auto-atualização suportada apenas no Windows.".to_string());
        }
    } else {
        #[cfg(windows)]
        {
            shell_execute("runas", "powershell.exe", Some(&args))?;
        }
        #[cfg(not(windows))]
        {
            let _ = args;
            return Err("Auto-atualização suportada apenas no Windows.".to_string());
        }
    }

    Ok(())
}

fn quote_win_arg(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\\\""))
}

pub fn open_url_in_browser(url: &str) {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return;
    }
    #[cfg(windows)]
    {
        let _ = shell_execute("open", trimmed, None);
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn shell_execute(verb: &str, file: &str, params: Option<&str>) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb_w = to_wide(verb);
    let file_w = to_wide(file);
    let params_w = params.map(to_wide);
    let params_ptr = params_w
        .as_ref()
        .map(|v| v.as_ptr())
        .unwrap_or(std::ptr::null());

    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            file_w.as_ptr(),
            params_ptr,
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;

    if res <= 32 {
        Err(format!("ShellExecuteW({verb}) falhou (código {res})"))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
struct WinHttpHandle(*mut core::ffi::c_void);

#[cfg(windows)]
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
struct WinHttpResponse {
    _session: WinHttpHandle,
    _connect: WinHttpHandle,
    request: WinHttpHandle,
    content_length: u64,
}

#[cfg(windows)]
fn winhttp_open_get(url_str: &str, extra_headers: Option<&str>) -> Result<WinHttpResponse, String> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
        WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    let parsed = url::Url::parse(url_str).map_err(|e| format!("URL inválida: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("Apenas conexões HTTPS são permitidas para atualizações.".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL sem host.".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(443);
    let mut path_and_query = parsed.path().to_string();
    if path_and_query.is_empty() {
        path_and_query.push('/');
    }
    if let Some(q) = parsed.query() {
        path_and_query.push('?');
        path_and_query.push_str(q);
    }

    let ua_w = to_wide(&format!("MonitorPDV/{CURRENT_VERSION}"));
    let session_raw = unsafe {
        WinHttpOpen(
            ua_w.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if session_raw.is_null() {
        return Err(format!("WinHttpOpen falhou (erro {})", unsafe { GetLastError() }));
    }
    let session = WinHttpHandle(session_raw);

    unsafe {
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 60_000);
        let redirect_policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        WinHttpSetOption(
            session.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &redirect_policy as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    let host_w = to_wide(host);
    let connect_raw = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) };
    if connect_raw.is_null() {
        return Err(format!("WinHttpConnect falhou (erro {})", unsafe {
            GetLastError()
        }));
    }
    let connect = WinHttpHandle(connect_raw);

    let verb_w = to_wide("GET");
    let path_w = to_wide(&path_and_query);
    let req_raw = unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if req_raw.is_null() {
        return Err(format!("WinHttpOpenRequest falhou (erro {})", unsafe {
            GetLastError()
        }));
    }
    let request = WinHttpHandle(req_raw);

    unsafe {
        let redirect_policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &redirect_policy as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    let headers_w = extra_headers.map(to_wide);
    let (headers_ptr, headers_len) = match &headers_w {
        Some(v) => (v.as_ptr(), (v.len().saturating_sub(1)) as u32),
        None => (std::ptr::null(), 0),
    };

    let sent = unsafe {
        WinHttpSendRequest(
            request.0,
            headers_ptr,
            headers_len,
            std::ptr::null(),
            0,
            0,
            0,
        )
    };
    if sent == 0 {
        return Err(format!("Falha ao conectar ao GitHub (erro {})", unsafe {
            GetLastError()
        }));
    }

    let received = unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) };
    if received == 0 {
        return Err(format!(
            "Falha ao receber resposta do GitHub (erro {})",
            unsafe { GetLastError() }
        ));
    }

    let mut status_code: u32 = 0;
    let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
    let ok_status = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status_code as *mut u32 as *mut core::ffi::c_void,
            &mut status_size,
            std::ptr::null_mut(),
        )
    };
    if ok_status == 0 {
        return Err("Não foi possível ler o código HTTP da resposta.".to_string());
    }
    if !(200..300).contains(&status_code) {
        return Err(format!("GitHub retornou HTTP {status_code}."));
    }

    let mut content_length: u64 = 0;
    let mut cl_buf = [0u16; 32];
    let mut cl_size = (cl_buf.len() * std::mem::size_of::<u16>()) as u32;
    let ok_cl = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            std::ptr::null(),
            cl_buf.as_mut_ptr() as *mut core::ffi::c_void,
            &mut cl_size,
            std::ptr::null_mut(),
        )
    };
    if ok_cl != 0 {
        let len_u16 = (cl_size as usize) / 2;
        let s = String::from_utf16_lossy(&cl_buf[..len_u16.min(cl_buf.len())]);
        if let Ok(parsed_len) = s.trim_matches('\0').trim().parse::<u64>() {
            content_length = parsed_len;
        }
    }

    Ok(WinHttpResponse {
        _session: session,
        _connect: connect,
        request,
        content_length,
    })
}

#[cfg(windows)]
pub fn winhttp_get_bytes(url_str: &str) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{WinHttpQueryDataAvailable, WinHttpReadData};

    let resp = winhttp_open_get(
        url_str,
        Some("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28"),
    )?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 32_768];
    const MAX_API_BYTES: usize = 8 * 1024 * 1024;

    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(resp.request.0, &mut avail) } == 0 {
            return Err(format!("Erro lendo resposta HTTP (erro {})", unsafe {
                GetLastError()
            }));
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(buf.len()) as u32;
        let mut read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                resp.request.0,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                to_read,
                &mut read,
            )
        } == 0
        {
            return Err(format!("Erro ao ler dados HTTP (erro {})", unsafe {
                GetLastError()
            }));
        }
        if read == 0 {
            break;
        }
        out.extend_from_slice(&buf[..read as usize]);
        if out.len() > MAX_API_BYTES {
            return Err("Resposta do GitHub excedeu o limite esperado.".to_string());
        }
    }

    Ok(out)
}

#[cfg(not(windows))]
pub fn winhttp_get_bytes(_url_str: &str) -> Result<Vec<u8>, String> {
    Err("WinHTTP disponível apenas no Windows.".to_string())
}

#[cfg(windows)]
pub fn winhttp_download_to_file(
    url_str: &str,
    dest: &Path,
    progress: &DownloadProgress,
) -> Result<u64, String> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{WinHttpQueryDataAvailable, WinHttpReadData};

    let resp = winhttp_open_get(url_str, Some("Accept: application/octet-stream"))?;
    if resp.content_length > 0 {
        progress.set_total(resp.content_length);
    }

    let part_path = dest.with_extension("zip.part");
    let file = File::create(&part_path)
        .map_err(|e| format!("Erro criando arquivo temporário de download: {e}"))?;
    let mut writer = BufWriter::new(file);
    let mut buf = vec![0u8; 65_536];
    let mut total_written: u64 = 0;

    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(resp.request.0, &mut avail) } == 0 {
            let _ = fs::remove_file(&part_path);
            return Err(format!("Erro durante o download (erro {})", unsafe {
                GetLastError()
            }));
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(buf.len()) as u32;
        let mut read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                resp.request.0,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                to_read,
                &mut read,
            )
        } == 0
        {
            let _ = fs::remove_file(&part_path);
            return Err(format!("Erro lendo stream de download (erro {})", unsafe {
                GetLastError()
            }));
        }
        if read == 0 {
            break;
        }
        if let Err(e) = writer.write_all(&buf[..read as usize]) {
            let _ = fs::remove_file(&part_path);
            return Err(format!("Erro gravando arquivo baixado: {e}"));
        }
        total_written += read as u64;
        progress.add(read as u64);
    }

    writer
        .flush()
        .map_err(|e| format!("Erro finalizando arquivo baixado: {e}"))?;
    drop(writer);

    if total_written == 0 {
        let _ = fs::remove_file(&part_path);
        return Err("Arquivo baixado está vazio.".to_string());
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part_path, dest)
        .map_err(|e| format!("Erro movendo arquivo baixado: {e}"))?;

    Ok(total_written)
}

#[cfg(not(windows))]
pub fn winhttp_download_to_file(
    _url_str: &str,
    _dest: &Path,
    _progress: &DownloadProgress,
) -> Result<u64, String> {
    Err("WinHTTP disponível apenas no Windows.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_semver_comparison() {
        assert_eq!(parse_semver("v2.0.0"), Some((2, 0, 0, false)));
        assert_eq!(parse_semver("2.1"), Some((2, 1, 0, false)));
        assert_eq!(parse_semver("v2.1.0-beta.1"), Some((2, 1, 0, true)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("2.0.0", "v2.0.1"));
        assert!(is_newer_version("2.0.0", "v2.1.0"));
        assert!(is_newer_version("2.0.0", "3.0.0"));
        assert!(is_newer_version("2.1.0-rc1", "v2.1.0"));

        assert!(!is_newer_version("2.0.0", "v2.0.0"));
        assert!(!is_newer_version("2.0.0", "v1.9.9"));
        assert!(!is_newer_version("2.1.0", "v2.1.0-beta.1"));
        assert!(!is_newer_version("2.0.0", "not-a-version"));
    }

    #[test]
    fn test_parse_github_release_and_sha256() {
        let sample = r#"{
            "tag_name": "v2.1.0",
            "name": "MonitorPDV v2.1.0",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/KaioGuerreiro/MonitorPDV/releases/tag/v2.1.0",
            "body": "Notas da versao\n\n- `other-linux.zip`: `1111111111111111111111111111111111111111111111111111111111111111`\n- `MonitorPDV-v2.1.0-win64-rust.zip`: `AEFC3F7411AD4F0E7F803847341D489EEF98472A0B243760AEAC1B2ADC8DC291`",
            "assets": [
                {
                    "name": "MonitorPDV-src.zip",
                    "browser_download_url": "https://github.com/example/src.zip",
                    "size": 1024
                },
                {
                    "name": "MonitorPDV-v2.1.0-win64-rust.zip",
                    "browser_download_url": "https://github.com/example/MonitorPDV-v2.1.0-win64-rust.zip",
                    "size": 7081878
                }
            ]
        }"#;

        let info = parse_github_release(sample).expect("parse ok");
        assert_eq!(info.tag_name, "v2.1.0");
        assert_eq!(info.version, "2.1.0");
        assert_eq!(info.asset_name, "MonitorPDV-v2.1.0-win64-rust.zip");
        assert_eq!(info.asset_size, 7081878);
        assert_eq!(
            info.expected_sha256.as_deref(),
            Some("aefc3f7411ad4f0e7f803847341d489eef98472a0b243760aeac1b2adc8dc291")
        );

        let draft = r#"{"tag_name":"v9.9.9","draft":true,"prerelease":false,"assets":[]}"#;
        assert!(parse_github_release(draft).is_err());

        let pre = r#"{"tag_name":"v9.9.9","draft":false,"prerelease":true,"assets":[]}"#;
        assert!(parse_github_release(pre).is_err());
    }

    #[test]
    fn test_zip_verify_extract_and_zipslip_rejection() {
        let base = std::env::temp_dir().join(format!("monitorpdv-upd-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // 1. Valid ZIP + SHA-256 verification
        let good_zip = base.join("good.zip");
        {
            let f = File::create(&good_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("MonitorPDV.exe", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"MZfake-exe-content").unwrap();
            zw.start_file("assets/readme.txt", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"ok").unwrap();
            zw.finish().unwrap();
        }
        let hash = compute_file_sha256(&good_zip).unwrap();
        let extract_good = base.join("out_good");
        verify_and_extract_zip(&good_zip, &extract_good, Some(&hash)).expect("valid zip ok");
        assert!(extract_good.join("MonitorPDV.exe").is_file());
        assert!(extract_good.join("assets").join("readme.txt").is_file());

        // Bad SHA-256 must fail
        let bad_hash = "0".repeat(64);
        assert!(verify_and_extract_zip(&good_zip, &extract_good, Some(&bad_hash)).is_err());

        // 2. Zip-Slip must fail
        let slip_zip = base.join("slip.zip");
        {
            let f = File::create(&slip_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("../evil.exe", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"MZevil").unwrap();
            zw.finish().unwrap();
        }
        let extract_slip = base.join("out_slip");
        assert!(verify_and_extract_zip(&slip_zip, &extract_slip, None).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn test_winhttp_live_github_latest_release() {
        let bytes = winhttp_get_bytes(LATEST_RELEASE_API_URL)
            .expect("WinHTTP GET latest release from GitHub failed");
        let text = String::from_utf8(bytes).expect("utf-8");
        let info = parse_github_release(&text).expect("parse live GitHub release failed");
        println!(
            "Live release: {} | asset={} ({} bytes) | sha256={:?}",
            info.tag_name, info.asset_name, info.asset_size, info.expected_sha256
        );
        assert!(info.asset_name.to_ascii_lowercase().ends_with(".zip"));
        assert!(info.asset_url.starts_with("https://"));
        assert!(info.expected_sha256.as_ref().map(|h| h.len() == 64).unwrap_or(false));
    }
}
