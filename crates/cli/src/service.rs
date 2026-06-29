//! 服务守护（v0.7）。
//!
//! 职责：
//! - PID 文件（写到 `$AIRUNNING_HOME/run/airunning.pid` 或 `~/.airunning/run/`）
//! - 后台启动（nohup / Detach on Windows）
//! - 优雅停止（SIGTERM / 平台等价）
//! - 探测已有进程
//!
//! 设计原则：CLI 不直接 fork；它把 airunning-core 跑成子进程，PID 由 CLI 记下。

use anyhow::{anyhow, bail, Context, Result};
use std::path::PathBuf;
use std::process::Stdio;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct ServicePaths {
    pub home: PathBuf,
    pub pid_file: PathBuf,
    pub log_file: PathBuf,
    pub core_binary: PathBuf,
}

impl ServicePaths {
    pub fn discover() -> Self {
        let home = std::env::var("AIRUNNING_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| default_home());
        let run_dir = home.join("run");
        std::fs::create_dir_all(&run_dir).ok();
        Self {
            home: home.clone(),
            pid_file: run_dir.join("airunning.pid"),
            log_file: home.join("logs").join("airunning.log"),
            core_binary: locate_core_binary(&home),
        }
    }
}

fn default_home() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".airunning");
    }
    if cfg!(target_os = "windows") {
        if let Some(app) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(app).join("AIRunning");
        }
    }
    PathBuf::from(".airunning")
}

fn locate_core_binary(home: &PathBuf) -> PathBuf {
    let bin_name = if cfg!(target_os = "windows") {
        "airunning-core.exe"
    } else {
        "airunning-core"
    };
    // 1. PATH
    if let Ok(p) = which::which(bin_name) {
        return p;
    }
    // 2. 同目录
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let c = dir.join(bin_name);
            if c.exists() {
                return c;
            }
            let c = dir.join("bin").join(bin_name);
            if c.exists() {
                return c;
            }
        }
    }
    // 3. $AIRUNNING_HOME/bin
    home.join("bin").join(bin_name)
}

/// 读 PID 文件，返回 Some(pid) 或 None。
pub fn read_pid(path: &PathBuf) -> Option<u32> {
    let content = std::fs::read_to_string(path).ok()?;
    content.trim().parse().ok()
}

/// 写 PID 文件（覆盖）。
pub fn write_pid(path: &PathBuf, pid: u32) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    std::fs::write(path, pid.to_string())?;
    Ok(())
}

pub fn clear_pid(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
}

/// 探测某 pid 是否在跑。
pub fn pid_alive(pid: u32) -> bool {
    use sysinfo::{Pid, System};
    let s = System::new_all();
    s.process(Pid::from_u32(pid)).is_some()
}

/// 后台启动 airunning-core。
pub fn start_background(paths: &ServicePaths, config_path: &str) -> Result<u32> {
    if !paths.core_binary.exists() {
        bail!(
            "airunning-core not found at {}. please build it first: `cargo build -p airunning-core --release`",
            paths.core_binary.display()
        );
    }
    if let Some(old) = read_pid(&paths.pid_file) {
        if pid_alive(old) {
            bail!("airunning already running with pid {old}");
        }
        clear_pid(&paths.pid_file);
    }

    if let Some(parent) = paths.log_file.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&paths.log_file)
        .with_context(|| format!("open log file {}", paths.log_file.display()))?;

    let mut cmd = std::process::Command::new(&paths.core_binary);
    cmd.env("AIRUNNING_CONFIG", config_path)
        .env("AIRUNNING_NO_BROWSER", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        // 简单守护：setsid 脱离控制终端
        use std::os::unix::process::CommandExt;
        // SAFETY: pre_exec 接受 unsafe fn；这里用 std 的 pre_exec 直接传给 libc::setsid
        unsafe {
            cmd.pre_exec(|| {
                // setsid(): 让子进程成为新会话的领头进程
                libc_setsid();
                Ok(())
            });
        }
    }

    let child = cmd.spawn().context("spawn airunning-core")?;
    let pid = child.id();
    write_pid(&paths.pid_file, pid)?;
    Ok(pid)
}

/// 优雅停止服务：发 SIGTERM（Unix）/ 调 TerminateProcess（Windows）。
pub fn stop_service(paths: &ServicePaths, timeout_secs: u64) -> Result<()> {
    let pid = read_pid(&paths.pid_file)
        .ok_or_else(|| anyhow!("no pid file at {}", paths.pid_file.display()))?;
    if !pid_alive(pid) {
        clear_pid(&paths.pid_file);
        return Ok(());
    }
    send_term(pid)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    while std::time::Instant::now() < deadline {
        if !pid_alive(pid) {
            clear_pid(&paths.pid_file);
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // 超时：强杀
    send_kill(pid).ok();
    clear_pid(&paths.pid_file);
    Ok(())
}

#[cfg(unix)]
fn send_term(pid: u32) -> Result<()> {
    // SIGTERM = 15
    let res = unsafe { libc_kill(pid as i32, 15) };
    if res != 0 {
        bail!("kill SIGTERM failed for pid {pid}");
    }
    Ok(())
}

#[cfg(unix)]
fn send_kill(pid: u32) -> Result<()> {
    let res = unsafe { libc_kill(pid as i32, 9) }; // SIGKILL = 9
    if res != 0 {
        bail!("kill SIGKILL failed for pid {pid}");
    }
    Ok(())
}

#[cfg(windows)]
fn send_term(pid: u32) -> Result<()> {
    // 用 taskkill 优雅结束（/T 结束子进程）
    let status = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T"])
        .status()
        .context("taskkill failed")?;
    if !status.success() {
        bail!("taskkill returned {}", status);
    }
    Ok(())
}

#[cfg(windows)]
fn send_kill(pid: u32) -> Result<()> {
    let status = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .status()
        .context("taskkill /F failed")?;
    if !status.success() {
        bail!("taskkill /F returned {}", status);
    }
    Ok(())
}

// ---------- libc 包装 ----------

#[cfg(unix)]
extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
    fn setsid() -> i32;
}

#[cfg(unix)]
unsafe fn libc_kill(pid: i32, sig: i32) -> i32 {
    kill(pid, sig)
}

#[cfg(unix)]
unsafe fn libc_setsid() -> i32 {
    setsid()
}
