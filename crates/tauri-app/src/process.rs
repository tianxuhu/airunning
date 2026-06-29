//! 子进程管理：启动 / 停止 / 状态查询 `airunning-core` 主进程。

use anyhow::{anyhow, Context, Result};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use sysinfo::Pid;
use tauri::AppHandle;
use tokio::process::{Child, Command};

#[derive(Default)]
pub struct ProcessState {
    /// 子进程 PID，0 表示未启动
    pid: AtomicU32,
    /// 是否由本管理器启动的（true = 我们拥有，false = 外部启动）
    owned: AtomicBool,
}

pub struct ProcessManager {
    state: std::sync::Arc<std::sync::Mutex<ProcessState>>,
    child: std::sync::Arc<std::sync::Mutex<Option<Child>>>,
}

impl ProcessManager {
    pub fn new() -> Self {
        Self {
            state: std::sync::Arc::new(std::sync::Mutex::new(ProcessState::default())),
            child: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    pub fn is_running(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.pid.load(Ordering::Relaxed) != 0
    }

    pub fn pid(&self) -> u32 {
        let s = self.state.lock().unwrap();
        s.pid.load(Ordering::Relaxed)
    }

    /// 探测 `airunning-core` 是否已起，没起就 spawn 一个。
    /// 探测顺序：127.0.0.1:11434 /healthz → 不在则启动
    pub async fn spawn_if_needed(&self, _app: &AppHandle) -> Result<()> {
        if health_ok().await {
            log::info!("airunning-core already running, attaching as external");
            let mut s = self.state.lock().unwrap();
            s.pid.store(0, Ordering::Relaxed);
            s.owned.store(false, Ordering::Relaxed);
            return Ok(());
        }

        let core_path = locate_core_binary()?;
        log::info!("spawning airunning-core at {:?}", core_path);

        let mut cmd = Command::new(&core_path);
        cmd.env("AIRUNNING_DESKTOP_PARENT", std::process::id().to_string())
            .env("AIRUNNING_NO_BROWSER", "1")
            .env_remove("RUST_LOG")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn {core_path:?}"))?;
        let pid = child.id().ok_or_else(|| anyhow!("no pid"))?.unwrap_or(0);
        log::info!("airunning-core spawned with pid={}", pid);

        {
            let mut s = self.state.lock().unwrap();
            s.pid.store(pid, Ordering::Relaxed);
            s.owned.store(true, Ordering::Relaxed);
        }
        {
            let mut c = self.child.lock().unwrap();
            *c = Some(child);
        }

        // 等待健康检查通过
        for _ in 0..50 {
            if health_ok().await {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        Err(anyhow!("airunning-core did not become healthy within 10s"))
    }

    /// 优雅停掉子进程（仅当我们 own 时）。
    pub async fn stop(&self) -> Result<()> {
        let owned = {
            let s = self.state.lock().unwrap();
            s.owned.load(Ordering::Relaxed)
        };
        if !owned {
            return Ok(());
        }
        let mut c = self.child.lock().unwrap();
        if let Some(child) = c.as_mut() {
            log::info!("killing airunning-core…");
            let _ = child.start_kill();
            // 等待子进程退出
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await;
        }
        *c = None;
        let s = self.state.lock().unwrap();
        s.pid.store(0, Ordering::Relaxed);
        Ok(())
    }
}

/// 探测 `airunning-core` 端口健康。
async fn health_ok() -> bool {
    let url = "http://127.0.0.1:11434/healthz";
    match reqwest_get(url).await {
        Ok(200) => true,
        _ => false,
    }
}

async fn reqwest_get(url: &str) -> Result<u16> {
    // 轻量 HTTP 探测，避免引入完整 reqwest 依赖
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    let host_port = url.trim_start_matches("http://").trim_end_matches("/healthz");
    let mut stream =
        TcpStream::connect_timeout(&host_port.parse().unwrap_or("127.0.0.1:11434".parse().unwrap()), Duration::from_millis(500))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let req = format!(
        "GET /healthz HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n",
        host_port
    );
    stream.write_all(req.as_bytes())?;
    let mut buf = [0u8; 64];
    let n = stream.read(&mut buf)?;
    let resp = String::from_utf8_lossy(&buf[..n]);
    if let Some(line) = resp.lines().next() {
        if let Some(code_str) = line.split_whitespace().nth(1) {
            return Ok(code_str.parse().unwrap_or(0));
        }
    }
    Ok(0)
}

/// 在 PATH / 安装目录 / 当前目录 / 可执行文件同目录中找 `airunning-core`。
fn locate_core_binary() -> Result<PathBuf> {
    let bin_name = if cfg!(target_os = "windows") {
        "airunning-core.exe"
    } else {
        "airunning-core"
    };

    // 1. PATH
    if let Ok(p) = which::which(bin_name) {
        return Ok(p);
    }
    // 2. 当前可执行文件同目录
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(bin_name);
            if candidate.exists() {
                return Ok(candidate);
            }
            // 3. 上一级 ../bin
            let candidate = dir.join("bin").join(bin_name);
            if candidate.exists() {
                return Ok(candidate);
            }
        }
    }
    // 4. 常见的 cargo / 用户安装路径
    let candidates: Vec<PathBuf> = vec![
        "./target/release/".into(),
        "./target/debug/".into(),
        format!("$HOME/.local/bin/{bin_name}").into(),
    ];
    for c in candidates {
        if c.exists() {
            return Ok(c);
        }
    }
    Err(anyhow!(
        "airunning-core binary not found; install or build it first"
    ))
}

/// sysinfo Pid 转换（备用于外部进程检查）。
pub fn pid_to_sysinfo(pid: u32) -> Pid {
    Pid::from_u32(pid)
}
