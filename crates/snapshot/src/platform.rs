use std::path::{Path, PathBuf};

use envpilot_knowledge::Platform;
use envpilot_os::{Command, Os};

use crate::model::SystemInfo;

/// 系统信息按平台分支：只跑确定性的只读探测，不问模型。
/// macOS 走 `sw_vers` / `sysctl`，Linux 读 `/etc/os-release` 与 `/proc`，
/// Windows 先只给编译目标架构，其余探测随后补。
pub fn system_info(os: &dyn Os) -> SystemInfo {
    system_info_for(os, Platform::current())
}

/// 指定平台：真机上取 [`Platform::current`]，测试里可以按任意平台回放。
pub fn system_info_for(os: &dyn Os, platform: Platform) -> SystemInfo {
    match platform {
        Platform::Macos => macos_info(os),
        Platform::Linux => linux_info(os),
        Platform::Windows => windows_info(os),
    }
}

/// `brew` 在 `<prefix>/bin/brew`，所以前缀就是它上两级目录。Linuxbrew 同理。
fn homebrew_prefix(os: &dyn Os) -> Option<PathBuf> {
    os.which("brew")
        .first()
        .and_then(|brew| brew.parent())
        .and_then(|bin| bin.parent())
        .map(Path::to_path_buf)
}

fn macos_info(os: &dyn Os) -> SystemInfo {
    let (disk_total_bytes, disk_free_bytes) = stdout_of(os, &Command::new("df", ["-k", "/"]))
        .and_then(|output| parse_df(&output))
        .unwrap_or((None, None));

    SystemInfo {
        os: "macos".to_string(),
        os_version: stdout_of(os, &Command::new("sw_vers", ["-productVersion"])),
        arch: std::env::consts::ARCH.to_string(),
        cpu: stdout_of(os, &Command::new("sysctl", ["-n", "machdep.cpu.brand_string"])),
        gpu: stdout_of(os, &Command::new("system_profiler", ["SPDisplaysDataType"]))
            .and_then(|output| parse_gpu(&output)),
        memory_bytes: stdout_of(os, &Command::new("sysctl", ["-n", "hw.memsize"]))
            .and_then(|output| output.parse().ok()),
        disk_total_bytes,
        disk_free_bytes,
        homebrew_prefix: homebrew_prefix(os),
    }
}

fn linux_info(os: &dyn Os) -> SystemInfo {
    let os_release = os.read_file(Path::new("/etc/os-release")).ok();
    let cpuinfo = os.read_file(Path::new("/proc/cpuinfo")).ok();
    let meminfo = os.read_file(Path::new("/proc/meminfo")).ok();
    let (disk_total_bytes, disk_free_bytes) = stdout_of(os, &Command::new("df", ["-k", "/"]))
        .and_then(|output| parse_df(&output))
        .unwrap_or((None, None));

    SystemInfo {
        os: "linux".to_string(),
        os_version: os_release.as_deref().and_then(parse_os_release),
        arch: std::env::consts::ARCH.to_string(),
        cpu: cpuinfo.as_deref().and_then(parse_cpu_model),
        // 发行版太多，显卡信息先如实留空，不猜。
        gpu: None,
        memory_bytes: meminfo.as_deref().and_then(parse_mem_total),
        disk_total_bytes,
        disk_free_bytes,
        homebrew_prefix: homebrew_prefix(os),
    }
}

/// 一条 PowerShell 读取 CPU / GPU / 内存 / C 盘容量，输出 `KEY=VALUE` 行。
/// 只读，不接收任何外部输入；四条 WMI 查询合并成一次调用，避免每条命令的开销。
const WINDOWS_HARDWARE_PROBE: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
$gpu = (Get-CimInstance Win32_VideoController | Select-Object -First 1).Name
$mem = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
$disk = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='C:'"
Write-Output "CPU=$cpu"
Write-Output "GPU=$gpu"
Write-Output "MEM=$mem"
Write-Output "DISK_TOTAL=$($disk.Size)"
Write-Output "DISK_FREE=$($disk.FreeSpace)"
"#;

#[derive(Debug, Default, PartialEq, Eq)]
struct WindowsProbe {
    cpu: Option<String>,
    gpu: Option<String>,
    memory_bytes: Option<u64>,
    disk_total_bytes: Option<u64>,
    disk_free_bytes: Option<u64>,
}

fn parse_windows_probe(output: &str) -> WindowsProbe {
    let mut probe = WindowsProbe::default();
    for line in output.lines() {
        let Some((key, value)) = line.trim().split_once('=') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key {
            "CPU" => probe.cpu = Some(value.to_string()),
            "GPU" => probe.gpu = Some(value.to_string()),
            "MEM" => probe.memory_bytes = value.parse().ok(),
            "DISK_TOTAL" => probe.disk_total_bytes = value.parse().ok(),
            "DISK_FREE" => probe.disk_free_bytes = value.parse().ok(),
            _ => {}
        }
    }
    probe
}

fn windows_info(os: &dyn Os) -> SystemInfo {
    let probe = stdout_of(
        os,
        &Command::new(
            "powershell",
            [
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                WINDOWS_HARDWARE_PROBE,
            ],
        ),
    )
    .map(|output| parse_windows_probe(&output))
    .unwrap_or_default();

    SystemInfo {
        os: "windows".to_string(),
        os_version: stdout_of(os, &Command::new("cmd", ["/c", "ver"]))
            .and_then(|output| parse_windows_version(&output)),
        arch: std::env::consts::ARCH.to_string(),
        cpu: probe.cpu,
        gpu: probe.gpu,
        memory_bytes: probe.memory_bytes,
        disk_total_bytes: probe.disk_total_bytes,
        disk_free_bytes: probe.disk_free_bytes,
        homebrew_prefix: None,
    }
}

/// `cmd /c ver` 的输出：`Microsoft Windows [Version 10.0.22631.4890]`。
fn parse_windows_version(output: &str) -> Option<String> {
    let start = output.find("Version ")? + "Version ".len();
    let version: String = output[start..]
        .chars()
        .take_while(|ch| !ch.is_whitespace() && *ch != ']')
        .collect();
    (!version.is_empty()).then_some(version)
}

/// 跑一条只读命令拿它的 stdout；跑不起来或输出为空都当作「探测不到」。
fn stdout_of(os: &dyn Os, command: &Command) -> Option<String> {
    let output = os.run(command).ok()?;
    if !output.success() {
        return None;
    }
    let trimmed = output.stdout.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// `system_profiler SPDisplaysDataType` 里第一行 `Chipset Model:` 的值。
fn parse_gpu(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let model = line.trim().strip_prefix("Chipset Model:")?.trim();
        (!model.is_empty()).then(|| model.to_string())
    })
}

/// `/etc/os-release` 里的 `PRETTY_NAME="Ubuntu 24.04.2 LTS"`。
fn parse_os_release(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line
            .trim()
            .strip_prefix("PRETTY_NAME=")?
            .trim()
            .trim_matches('"')
            .trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// `/proc/cpuinfo` 里的 `model name: AMD Ryzen 7`。
fn parse_cpu_model(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.trim() != "model name" {
            return None;
        }
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// `/proc/meminfo` 的 `MemTotal: 16384000 kB`，单位换成字节。
fn parse_mem_total(text: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("MemTotal:")?;
        let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
        Some(kb * 1024)
    })
}

/// `df -k /` 数据行里的总容量与可用容量，单位字节。
fn parse_df(output: &str) -> Option<(Option<u64>, Option<u64>)> {
    let line = output
        .lines()
        .skip(1)
        .find(|line| !line.trim().is_empty())?;
    let mut fields = line.split_whitespace();
    let _filesystem = fields.next()?;
    let total = fields.next()?.parse::<u64>().ok().map(|blocks| blocks * 1024);
    let _used = fields.next()?;
    let free = fields.next()?.parse::<u64>().ok().map(|blocks| blocks * 1024);
    Some((total, free))
}

#[cfg(test)]
mod tests {
    use super::*;
    use envpilot_os::fake::FakeOs;
    use envpilot_os::CommandOutput;

    fn output(stdout: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(0),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn gpu_comes_from_the_chipset_model_line() {
        let output = "Graphics/Displays:\n\n    Apple M2 Pro:\n\n      Chipset Model: Apple M2 Pro\n      Type: GPU\n";
        assert_eq!(parse_gpu(output).as_deref(), Some("Apple M2 Pro"));
        assert_eq!(parse_gpu("没有显卡信息"), None);
    }

    #[test]
    fn df_reports_total_and_free_in_bytes() {
        let output = "Filesystem   512-blocks      Used Available Capacity iused      ifree %iused  Mounted on\n\
                      /dev/disk3s1s1 976490568  20971520 800000000     3%  600000   488000000    1%   /\n";
        assert_eq!(
            parse_df(output),
            Some((Some(976_490_568 * 1024), Some(800_000_000 * 1024)))
        );
        assert_eq!(parse_df("garbage"), None);
    }

    #[test]
    fn windows_hardware_probe_is_parsed() {
        let output = "CPU=AMD Ryzen 7 7840U\r\nGPU=AMD Radeon 780M\r\nMEM=17179869184\r\nDISK_TOTAL=511000000000\r\nDISK_FREE=300000000000\r\n";
        let probe = parse_windows_probe(output);

        assert_eq!(probe.cpu.as_deref(), Some("AMD Ryzen 7 7840U"));
        assert_eq!(probe.gpu.as_deref(), Some("AMD Radeon 780M"));
        assert_eq!(probe.memory_bytes, Some(17_179_869_184));
        assert_eq!(probe.disk_total_bytes, Some(511_000_000_000));
        assert_eq!(probe.disk_free_bytes, Some(300_000_000_000));

        // 探测失败或字段为空时保持 None，不填假数据。
        assert_eq!(parse_windows_probe("CPU=\r\nMEM=not-a-number\r\n"), WindowsProbe::default());
    }

    #[test]
    fn windows_version_comes_from_cmd_ver() {
        assert_eq!(
            parse_windows_version("Microsoft Windows [Version 10.0.22631.4890]\r\n").as_deref(),
            Some("10.0.22631.4890")
        );
        assert_eq!(parse_windows_version("没有版本信息"), None);
    }

    #[test]
    fn linux_system_info_reads_os_release_cpu_and_memory() {
        let os = FakeOs::new();
        os.with_file(
            "/etc/os-release",
            "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.2 LTS\"\nVERSION_ID=\"24.04\"\n",
        )
        .with_file(
            "/proc/cpuinfo",
            "processor\t: 0\nmodel name\t: AMD Ryzen 7 7840U\n\nprocessor\t: 1\nmodel name\t: AMD Ryzen 7 7840U\n",
        )
        .with_file("/proc/meminfo", "MemTotal:       16384000 kB\nMemFree:  100 kB\n")
        .on(
            Command::new("df", ["-k", "/"]),
            output(
                "Filesystem     1024-blocks    Used Available Capacity Mounted on\n/dev/sda1        100000   40000     60000      40% /\n",
            ),
        );

        let info = linux_info(&os);

        assert_eq!(info.os, "linux");
        assert_eq!(info.os_version.as_deref(), Some("Ubuntu 24.04.2 LTS"));
        assert_eq!(info.cpu.as_deref(), Some("AMD Ryzen 7 7840U"));
        assert_eq!(info.memory_bytes, Some(16_384_000 * 1024));
        assert_eq!(info.disk_total_bytes, Some(100_000 * 1024));
        assert_eq!(info.disk_free_bytes, Some(60_000 * 1024));
        assert_eq!(info.gpu, None);
    }
}
