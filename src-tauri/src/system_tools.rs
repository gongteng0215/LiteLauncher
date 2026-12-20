//! Native Windows system utilities exposed to permission-authorized plugins
//! (Port Helper, Hardware Inspector, File Hash).

use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::Path,
    process::Command,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde::Serialize;
use serde_json::{json, Value};
use sha1::Digest as _;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortEntry {
    pub protocol: String,
    pub local_addr: String,
    pub port: u16,
    pub state: String,
    pub pid: u32,
    pub process_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub mount: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub hostname: String,
    pub os_version: String,
    pub arch: String,
    pub cpu_name: String,
    pub cpu_cores: usize,
    pub cpu_mhz: u32,
    pub memory_total_bytes: u64,
    pub memory_avail_bytes: u64,
    pub memory_used_bytes: u64,
    pub memory_load_percent: u32,
    pub uptime_secs: u64,
    pub gpus: Vec<String>,
    pub disks: Vec<DiskInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileHashResult {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
    pub sha512: String,
    pub elapsed_ms: u64,
}

fn hidden_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn load_pid_names() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    let Ok(out) = hidden_cmd("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .output()
    else {
        return map;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('"') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split("\",\"").collect();
        if parts.len() >= 2 {
            let name = parts[0].trim_start_matches('"').to_string();
            let pid_str = parts[1].trim_matches('"');
            if let Ok(pid) = pid_str.parse::<u32>() {
                map.insert(pid, name);
            }
        }
    }
    map
}

fn parse_port(endpoint: &str) -> Option<u16> {
    let idx = endpoint.rfind(':')?;
    endpoint[idx + 1..].parse::<u16>().ok()
}

pub fn list_ports() -> Result<Vec<PortEntry>, String> {
    let pid_names = load_pid_names();
    let out = hidden_cmd("netstat")
        .args(["-ano"])
        .output()
        .map_err(|e| format!("netstat failed: {}", e))?;
    let text = String::from_utf8_lossy(&out.stdout);

    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let proto = cols[0].to_uppercase();
        if proto != "TCP" && proto != "UDP" {
            continue;
        }
        let local_addr = cols[1].to_string();
        let Some(port) = parse_port(&local_addr) else {
            continue;
        };
        let (state, pid_str) = if proto == "TCP" && cols.len() >= 5 {
            (cols[3].to_string(), cols[4])
        } else if proto == "UDP" && cols.len() >= 4 {
            ("UDP".to_string(), cols[3])
        } else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if pid == 0 {
            continue;
        }
        let key = (proto.clone(), local_addr.clone(), pid, state.clone());
        if !seen.insert(key) {
            continue;
        }
        let process_name = pid_names
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| format!("PID {}", pid));
        entries.push(PortEntry {
            protocol: proto,
            local_addr,
            port,
            state,
            pid,
            process_name,
        });
    }

    // Show LISTENING / UDP first, then sort by port ascending.
    entries.sort_by(|a, b| {
        let a_listen = a.state == "LISTENING" || a.protocol == "UDP";
        let b_listen = b.state == "LISTENING" || b.protocol == "UDP";
        b_listen
            .cmp(&a_listen)
            .then_with(|| a.port.cmp(&b.port))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    Ok(entries)
}

pub fn kill_process(pid: u32) -> Result<(), String> {
    if pid <= 4 {
        return Err("Refusing to terminate system process".to_string());
    }
    if pid == std::process::id() {
        return Err("Refusing to terminate LiteLauncher Air itself".to_string());
    }
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE},
        };
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, false, pid)
                .map_err(|e| format!("Cannot open process {}: {}", pid, e))?;
            let res = TerminateProcess(handle, 1);
            let _ = CloseHandle(handle);
            res.map_err(|e| format!("Cannot terminate process {}: {}", pid, e))?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        Err("Unsupported platform".to_string())
    }
}

pub fn hash_file(path: &str) -> Result<FileHashResult, String> {
    let start = std::time::Instant::now();
    let p = Path::new(path);
    let meta = std::fs::metadata(p).map_err(|e| format!("Cannot read file: {}", e))?;
    if !meta.is_file() {
        return Err("Selected path is not a file".to_string());
    }
    let mut file = File::open(p).map_err(|e| format!("Cannot open file: {}", e))?;

    let mut md5_ctx = md5::Context::new();
    let mut sha1_ctx = sha1::Sha1::new();
    let mut sha256_ctx = sha2::Sha256::new();
    let mut sha512_ctx = sha2::Sha512::new();

    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let slice = &buf[..n];
        md5_ctx.consume(slice);
        sha1_ctx.update(slice);
        sha256_ctx.update(slice);
        sha512_ctx.update(slice);
    }

    let md5_hex = format!("{:x}", md5_ctx.compute());
    let sha1_hex = bytes_to_hex(&sha1_ctx.finalize());
    let sha256_hex = bytes_to_hex(&sha256_ctx.finalize());
    let sha512_hex = bytes_to_hex(&sha512_ctx.finalize());

    let file_name = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());

    Ok(FileHashResult {
        path: path.to_string(),
        file_name,
        size_bytes: meta.len(),
        md5: md5_hex,
        sha1: sha1_hex,
        sha256: sha256_hex,
        sha512: sha512_hex,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayMonitorInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub refresh_hz: Option<u32>,
    pub is_primary: bool,
}

static HW_CACHE: OnceLock<Mutex<Option<(Instant, Value)>>> = OnceLock::new();

const HW_PROBE_SCRIPT: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$OutputEncoding = [Console]::OutputEncoding
$t = 12
$tOpt = 6

function NormKey($v) { if (-not $v) { return $null }; (($v.ToUpperInvariant()) -replace '[^A-Z0-9]', '') }
function PciKey($v) { if ($v -and $v -match '(?i)VEN_([0-9A-F]{4}).*DEV_([0-9A-F]{4})') { return ('VEN_{0}&DEV_{1}' -f $Matches[1], $Matches[2]).ToUpperInvariant() }; return $null }
function ToU64($v) {
  try {
    if ($null -eq $v -or $v -eq '') { return $null }
    if ($v -is [byte[]]) { if ($v.Length -lt 8) { return $null }; $n = [BitConverter]::ToUInt64($v, 0) } else { $n = [uint64]$v }
    if ($n -gt 0) { return $n } else { return $null }
  } catch { return $null }
}

$cs = Get-CimInstance Win32_ComputerSystem -OperationTimeoutSec $t | Select-Object Name, Manufacturer, Model, SystemType, TotalPhysicalMemory
$os = Get-CimInstance Win32_OperatingSystem -OperationTimeoutSec $t | Select-Object Caption, Version, BuildNumber, OSArchitecture, LastBootUpTime, InstallDate, FreePhysicalMemory, TotalVisibleMemorySize
$bb = Get-CimInstance Win32_BaseBoard -OperationTimeoutSec $t | Select-Object Manufacturer, Product, Version, SerialNumber
$bios = Get-CimInstance Win32_BIOS -OperationTimeoutSec $t | Select-Object Manufacturer, SMBIOSBIOSVersion, Version, ReleaseDate, SerialNumber
$mems = @(Get-CimInstance Win32_PhysicalMemory -OperationTimeoutSec $t | Select-Object BankLabel, DeviceLocator, Manufacturer, PartNumber, SerialNumber, Capacity, Speed, ConfiguredClockSpeed, FormFactor, SMBIOSMemoryType)

$acpiTemp = $null
try {
  $zones = @(Get-CimInstance -Namespace 'root/wmi' -ClassName MSAcpi_ThermalZoneTemperature -OperationTimeoutSec $tOpt | ForEach-Object { if ($_.CurrentTemperature -gt 0) { [math]::Round(($_.CurrentTemperature / 10.0) - 273.15, 1) } })
  if ($zones.Count -gt 0) { $acpiTemp = [math]::Round((($zones | Measure-Object -Average).Average), 1) }
} catch {}

$cpus = @(Get-CimInstance Win32_Processor -OperationTimeoutSec $t | Select-Object Name, Manufacturer, Description, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed, CurrentClockSpeed, SocketDesignation, AddressWidth, VirtualizationFirmwareEnabled | ForEach-Object {
  $_ | Add-Member -NotePropertyName TemperatureCelsius -NotePropertyValue $acpiTemp -PassThru
})

$gpuMemByPci = @{}
try {
  foreach ($vk in @(Get-ChildItem 'Registry::HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Video' -Recurse | Where-Object { $_.PSChildName -match '^000[0-9]$' })) {
    $vp = Get-ItemProperty $vk.PSPath
    $pk = PciKey ([string]$vp.MatchingDeviceId)
    $mb = ToU64 $vp.'HardwareInformation.qwMemorySize'
    if ($pk -and $mb -and (-not $gpuMemByPci.ContainsKey($pk) -or $mb -gt $gpuMemByPci[$pk])) { $gpuMemByPci[$pk] = $mb }
  }
} catch {}

$nvByName = @{}
try {
  $nv = Get-Command 'nvidia-smi.exe'
  if ($nv) {
    foreach ($line in @(& $nv.Source '--query-gpu=name,memory.total,temperature.gpu,utilization.gpu' '--format=csv,noheader,nounits' 2>$null)) {
      $p = @($line -split ',')
      if ($p.Count -ge 2) {
        $nk = NormKey $p[0]
        if ($nk) {
          $nvByName[$nk] = @{
            mem = [uint64][math]::Round(([double]$p[1]) * 1MB)
            temp = if ($p.Count -ge 3 -and $p[2].Trim() -match '^\d+') { [double]$p[2].Trim() } else { $null }
            util = if ($p.Count -ge 4 -and $p[3].Trim() -match '^\d+') { [double]$p[3].Trim() } else { $null }
          }
        }
      }
    }
  }
} catch {}

$gpus = @(Get-CimInstance Win32_VideoController -OperationTimeoutSec $tOpt | Select-Object Name, AdapterCompatibility, AdapterRAM, DriverVersion, DriverDate, VideoProcessor, CurrentHorizontalResolution, CurrentVerticalResolution, CurrentRefreshRate, Status, PNPDeviceID | ForEach-Object {
  $pk = PciKey $_.PNPDeviceID
  $nk = NormKey $_.Name
  $vram = $null; $vsrc = $null; $gtemp = $null; $gutil = $null
  if ($nk -and $nvByName.ContainsKey($nk)) {
    $vram = $nvByName[$nk].mem; $vsrc = 'nvidia-smi'; $gtemp = $nvByName[$nk].temp; $gutil = $nvByName[$nk].util
  } elseif ($pk -and $gpuMemByPci.ContainsKey($pk)) {
    $vram = $gpuMemByPci[$pk]; $vsrc = 'registry-qword'
  } elseif ($_.AdapterRAM -and $_.AdapterRAM -lt 4293918720) {
    $vram = [uint64]$_.AdapterRAM; $vsrc = 'wmi-uint32'
  }
  [pscustomobject]@{
    name = $_.Name; vendor = $_.AdapterCompatibility; vramBytes = $vram; vramSource = $vsrc
    driverVersion = $_.DriverVersion; driverDate = if ($_.DriverDate) { $_.DriverDate.ToString('yyyy-MM-dd') } else { $null }
    videoProcessor = $_.VideoProcessor; width = $_.CurrentHorizontalResolution; height = $_.CurrentVerticalResolution
    refreshRate = $_.CurrentRefreshRate; status = $_.Status; temperatureCelsius = $gtemp; utilizationPercent = $gutil
  }
})

$physDisks = @(Get-CimInstance -Namespace 'root/Microsoft/Windows/Storage' -ClassName MSFT_PhysicalDisk -OperationTimeoutSec $tOpt | Select-Object FriendlyName, SerialNumber, MediaType, BusType, Size, HealthStatus, OperationalStatus, FirmwareVersion, LogicalSectorSize, PhysicalSectorSize)
$smarts = @(Get-CimInstance -Namespace 'root/wmi' -ClassName MSStorageDriver_FailurePredictStatus -OperationTimeoutSec $tOpt | Select-Object InstanceName, PredictFailure)

$disks = @()
foreach ($d in @(Get-CimInstance Win32_DiskDrive -OperationTimeoutSec $tOpt | Sort-Object Index)) {
  $vols = @()
  foreach ($part in @(Get-CimAssociatedInstance -InputObject $d -Association 'Win32_DiskDriveToDiskPartition' -OperationTimeoutSec $tOpt)) {
    foreach ($v in @(Get-CimAssociatedInstance -InputObject $part -Association 'Win32_LogicalDiskToPartition' -OperationTimeoutSec $tOpt)) {
      $vols += [pscustomobject]@{ deviceId = $v.DeviceID; volumeName = $v.VolumeName; fileSystem = $v.FileSystem; size = $v.Size; freeSpace = $v.FreeSpace }
    }
  }
  $pd = $null
  foreach ($p in $physDisks) {
    if (($p.SerialNumber -and $d.SerialNumber -and $p.SerialNumber.Trim() -eq $d.SerialNumber.Trim()) -or ($p.FriendlyName -and $d.Model -and $p.FriendlyName.Trim() -eq $d.Model.Trim())) { $pd = $p; break }
  }
  $sm = $null
  $dk = NormKey $d.PNPDeviceID; $sk = NormKey $d.SerialNumber
  foreach ($s in $smarts) {
    $ik = NormKey $s.InstanceName
    if ($ik -and (($dk -and $ik.Contains($dk)) -or ($sk -and $ik.Contains($sk)))) { $sm = $s; break }
  }
  $disks += [pscustomobject]@{
    index = $d.Index; model = $d.Model; serialNumber = if ($d.SerialNumber) { $d.SerialNumber.Trim() } else { $null }
    interfaceType = $d.InterfaceType; size = $d.Size; partitions = $d.Partitions
    firmware = if ($pd -and $pd.FirmwareVersion) { $pd.FirmwareVersion } else { $d.FirmwareRevision }
    mediaType = if ($pd) { $pd.MediaType } else { $d.MediaType }
    busType = if ($pd) { $pd.BusType } else { $null }
    healthStatus = if ($pd) { $pd.HealthStatus } else { $null }
    operationalStatus = if ($pd) { $pd.OperationalStatus } else { $null }
    smartPredictFailure = if ($sm) { $sm.PredictFailure } else { $null }
    volumes = $vols
  }
}

$obj = [pscustomobject]@{
  collectedAt = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
  computerSystem = $cs
  operatingSystem = [pscustomobject]@{
    caption = $os.Caption; version = $os.Version; buildNumber = $os.BuildNumber; arch = $os.OSArchitecture
    lastBootUpTime = if ($os.LastBootUpTime) { $os.LastBootUpTime.ToString('yyyy-MM-dd HH:mm:ss') } else { $null }
    installDate = if ($os.InstallDate) { $os.InstallDate.ToString('yyyy-MM-dd') } else { $null }
  }
  baseBoard = $bb
  bios = [pscustomobject]@{
    manufacturer = $bios.Manufacturer; smbiosVersion = $bios.SMBIOSBIOSVersion; version = $bios.Version
    releaseDate = if ($bios.ReleaseDate) { $bios.ReleaseDate.ToString('yyyy-MM-dd') } else { $null }
    serialNumber = $bios.SerialNumber
  }
  cpus = $cpus
  memoryModules = $mems
  gpus = $gpus
  disks = $disks
}
$json = $obj | ConvertTo-Json -Depth 7 -Compress
[Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($json))
"#;

pub fn get_hardware_detailed(
    force_refresh: bool,
    displays: Vec<DisplayMonitorInfo>,
) -> Result<Value, String> {
    let cache = HW_CACHE.get_or_init(|| Mutex::new(None));
    if !force_refresh {
        if let Ok(guard) = cache.lock() {
            if let Some((at, ref val)) = *guard {
                if at.elapsed() < Duration::from_secs(60) {
                    let mut cloned = val.clone();
                    if let Ok(live) = get_hardware_info() {
                        cloned["live"] = json!(live);
                    }
                    cloned["displays"] = json!(displays);
                    return Ok(cloned);
                }
            }
        }
    }

    let start = Instant::now();
    let live = get_hardware_info()?;

    let mut parsed: Value = json!({});
    #[cfg(windows)]
    {
        let encoded_cmd = {
            let utf16: Vec<u8> = HW_PROBE_SCRIPT
                .encode_utf16()
                .flat_map(|u| u.to_le_bytes())
                .collect();
            BASE64.encode(utf16)
        };
        let out = hidden_cmd("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded_cmd,
            ])
            .output()
            .map_err(|e| format!("Hardware probe failed: {}", e))?;

        let b64 = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if let Some(last_line) = b64.lines().last() {
            if let Ok(raw_bytes) = BASE64.decode(last_line.trim()) {
                if let Ok(v) = serde_json::from_slice::<Value>(&raw_bytes) {
                    parsed = v;
                }
            }
        }
    }

    if !parsed.is_object() {
        parsed = json!({});
    }
    parsed["live"] = json!(live);
    parsed["displays"] = json!(displays);
    parsed["probeDurationMs"] = json!(start.elapsed().as_millis() as u64);

    if let Ok(mut guard) = cache.lock() {
        *guard = Some((Instant::now(), parsed.clone()));
    }
    Ok(parsed)
}

pub fn get_hardware_info() -> Result<HardwareInfo, String> {
    let hostname = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows".to_string());
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    #[cfg(windows)]
    {
        win_hw::collect(hostname, cpu_cores)
    }
    #[cfg(not(windows))]
    {
        Ok(HardwareInfo {
            hostname,
            os_version: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            cpu_name: "Unknown CPU".to_string(),
            cpu_cores,
            cpu_mhz: 0,
            memory_total_bytes: 0,
            memory_avail_bytes: 0,
            memory_used_bytes: 0,
            memory_load_percent: 0,
            uptime_secs: 0,
            gpus: Vec::new(),
            disks: Vec::new(),
        })
    }
}

#[cfg(windows)]
mod win_hw {
    use std::{ffi::OsStr, mem::size_of, os::windows::ffi::OsStrExt};

    use windows::{
        core::PCWSTR,
        Win32::{
            Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDriveStringsW},
            System::{
                Registry::{
                    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE,
                    KEY_READ, REG_VALUE_TYPE,
                },
                SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
            },
        },
    };

    use super::{DiskInfo, HardwareInfo};

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn reg_read_string(root: HKEY, subkey: &str, name: &str) -> Option<String> {
        unsafe {
            let sub_w = to_wide(subkey);
            let name_w = to_wide(name);
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), Some(0), KEY_READ, &mut hkey).is_err() {
                return None;
            }
            let mut ty = REG_VALUE_TYPE::default();
            let mut len = 0u32;
            let ok = RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut ty),
                None,
                Some(&mut len),
            )
            .is_ok();
            let mut out = None;
            if ok && len >= 2 {
                let mut buf = vec![0u8; len as usize];
                if RegQueryValueExW(
                    hkey,
                    PCWSTR(name_w.as_ptr()),
                    None,
                    Some(&mut ty),
                    Some(buf.as_mut_ptr()),
                    Some(&mut len),
                )
                .is_ok()
                {
                    let units: Vec<u16> = buf[..len as usize]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|&u| u != 0)
                        .collect();
                    let s = String::from_utf16_lossy(&units).trim().to_string();
                    if !s.is_empty() {
                        out = Some(s);
                    }
                }
            }
            let _ = RegCloseKey(hkey);
            out
        }
    }

    fn reg_read_u32(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
        unsafe {
            let sub_w = to_wide(subkey);
            let name_w = to_wide(name);
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), Some(0), KEY_READ, &mut hkey).is_err() {
                return None;
            }
            let mut ty = REG_VALUE_TYPE::default();
            let mut val = 0u32;
            let mut len = size_of::<u32>() as u32;
            let ok = RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut ty),
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut len),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok {
                Some(val)
            } else {
                None
            }
        }
    }

    fn list_gpus() -> Vec<String> {
        let mut gpus = Vec::new();
        for idx in 0..8 {
            let key = format!(
                r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{:04}",
                idx
            );
            if let Some(name) = reg_read_string(HKEY_LOCAL_MACHINE, &key, "DriverDesc") {
                if !gpus.contains(&name) {
                    gpus.push(name);
                }
            }
        }
        gpus
    }

    fn list_disks() -> Vec<DiskInfo> {
        let mut disks = Vec::new();
        unsafe {
            let mut buf = vec![0u16; 512];
            let len = GetLogicalDriveStringsW(Some(&mut buf)) as usize;
            if len == 0 {
                return disks;
            }
            for part in buf[..len].split(|&c| c == 0) {
                if part.is_empty() {
                    continue;
                }
                let mount = String::from_utf16_lossy(part);
                let mut wide = part.to_vec();
                wide.push(0);
                let mut free_avail = 0u64;
                let mut total = 0u64;
                let mut total_free = 0u64;
                if GetDiskFreeSpaceExW(
                    PCWSTR(wide.as_ptr()),
                    Some(&mut free_avail),
                    Some(&mut total),
                    Some(&mut total_free),
                )
                .is_ok()
                    && total > 0
                {
                    disks.push(DiskInfo {
                        mount,
                        total_bytes: total,
                        free_bytes: total_free,
                        used_bytes: total.saturating_sub(total_free),
                    });
                }
            }
        }
        disks
    }

    pub fn collect(hostname: String, cpu_cores: usize) -> Result<HardwareInfo, String> {
        let cpu_name = reg_read_string(
            HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .unwrap_or_else(|| "Unknown CPU".to_string());

        let cpu_mhz = reg_read_u32(
            HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "~MHz",
        )
        .unwrap_or(0);

        let product = reg_read_string(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "ProductName",
        )
        .unwrap_or_else(|| "Windows".to_string());
        let display_ver = reg_read_string(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "DisplayVersion",
        )
        .unwrap_or_default();
        let build = reg_read_string(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuildNumber",
        )
        .unwrap_or_default();
        let product_fixed = if build.parse::<u32>().unwrap_or(0) >= 22000 {
            product.replace("Windows 10", "Windows 11")
        } else {
            product
        };
        let os_version = [product_fixed, display_ver, format!("Build {}", build)]
            .into_iter()
            .filter(|s| !s.trim().is_empty() && s != "Build ")
            .collect::<Vec<_>>()
            .join(" ");

        let mut mem = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut mem);
        }
        let uptime_secs = unsafe { GetTickCount64() } / 1000;

        Ok(HardwareInfo {
            hostname,
            os_version,
            arch: std::env::consts::ARCH.to_string(),
            cpu_name,
            cpu_cores,
            cpu_mhz,
            memory_total_bytes: mem.ullTotalPhys,
            memory_avail_bytes: mem.ullAvailPhys,
            memory_used_bytes: mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys),
            memory_load_percent: mem.dwMemoryLoad,
            uptime_secs,
            gpus: list_gpus(),
            disks: list_disks(),
        })
    }
}
