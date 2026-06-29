//! `air` 命令行入口（v0.7）。
//!
//! 子命令：
//! - serve / stop / restart / status / logs
//! - pull / ls / list / rm / ps
//! - run / chat / agent
//! - tools / version / config
//! - update / doctor

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use futures::StreamExt;
use serde_json::json;
use service::ServicePaths;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Duration;

mod service;

#[derive(Parser, Debug)]
#[command(
    name = "air",
    version,
    about = "AIRunning 命令行工具",
    long_about = "AIRunning v0.7 CLI - run, manage, and inspect your local LLM service"
)]
struct Cli {
    /// 服务端 base URL
    #[arg(
        long,
        global = true,
        default_value = "http://127.0.0.1:11434",
        env = "AIRUNNING_HOST"
    )]
    host: String,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// 启动主进程（默认后台）
    Serve {
        /// 前台运行（不 fork）
        #[arg(long)]
        foreground: bool,
        /// 配置文件路径
        #[arg(long, default_value = "config.yaml")]
        config: String,
        /// 启动后自动打开浏览器
        #[arg(long)]
        open: bool,
    },
    /// 优雅停止主进程
    Stop {
        /// 等待优雅退出的秒数
        #[arg(long, default_value_t = 10)]
        timeout: u64,
    },
    /// 重启主进程
    Restart {
        #[arg(long, default_value_t = 10)]
        timeout: u64,
    },
    /// 查看主进程状态
    Status,
    /// 跟踪日志（类似 tail -f）
    Logs {
        /// 显示最近 N 行
        #[arg(long, default_value_t = 50)]
        lines: usize,
        /// 持续跟踪
        #[arg(long, short)]
        follow: bool,
    },
    /// 拉取模型
    Pull {
        /// 模型名（如 qwen2.5:0.5b-instruct-q4_K_M）
        name: String,
    },
    /// 列出本地模型
    #[command(alias = "ls", alias = "list")]
    Ls,
    /// 列出运行中的模型
    Ps,
    /// 删除模型
    Rm { name: String },
    /// 单轮对话
    Run { model: String, prompt: String },
    /// 多轮对话 REPL
    Chat { model: String },
    /// Agent 循环（server-side）
    Agent {
        model: String,
        prompt: String,
        /// JSON 字符串：tools 列表
        #[arg(long)]
        tools: Option<String>,
    },
    /// 列出 server 端内置工具
    Tools,
    /// 显示 / 编辑配置
    Config {
        /// 编辑配置
        #[arg(long)]
        edit: bool,
    },
    /// 显示版本
    Version,
    /// 自我诊断
    Doctor,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();

    match cli.cmd {
        Cmd::Serve { foreground, config, open } => cmd_serve(foreground, &config, open).await,
        Cmd::Stop { timeout } => cmd_stop(timeout).await,
        Cmd::Restart { timeout } => cmd_restart(timeout).await,
        Cmd::Status => cmd_status(&cli.host).await,
        Cmd::Logs { lines, follow } => cmd_logs(lines, follow).await,
        Cmd::Pull { name } => cmd_pull(&cli.host, &name).await,
        Cmd::Ls => cmd_ls(&cli.host).await,
        Cmd::Ps => cmd_ps(&cli.host).await,
        Cmd::Rm { name } => cmd_rm(&cli.host, &name).await,
        Cmd::Run { model, prompt } => cmd_run(&cli.host, &model, &prompt).await,
        Cmd::Chat { model } => cmd_chat(&cli.host, &model).await,
        Cmd::Agent { model, prompt, tools } => cmd_agent(&cli.host, &model, &prompt, tools).await,
        Cmd::Tools => cmd_tools(&cli.host).await,
        Cmd::Config { edit } => cmd_config(edit).await,
        Cmd::Version => cmd_version(),
        Cmd::Doctor => cmd_doctor().await,
    }
}

// ---------- 子命令实现 ----------

async fn cmd_serve(foreground: bool, config: &str, open: bool) -> Result<()> {
    let paths = ServicePaths::discover();
    if foreground {
        // 直接 exec core binary（不 fork）
        println!("starting airunning (foreground): {}", paths.core_binary.display());
        let status = std::process::Command::new(&paths.core_binary)
            .env("AIRUNNING_CONFIG", config)
            .status()
            .context("spawn airunning-core")?;
        std::process::exit(status.code().unwrap_or(1));
    }
    let pid = service::start_background(&paths, config)?;
    println!("airunning started in background, pid={pid}");
    println!("log: {}", paths.log_file.display());
    println!("pid file: {}", paths.pid_file.display());
    if open {
        let _ = open::that_detached("http://127.0.0.1:11434/");
    }
    // 等 3s 看 health
    for i in 0..15 {
        if health_ok(&"http://127.0.0.1:11434".to_string()).await {
            println!("✓ service healthy after {}ms", i * 200);
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    eprintln!("warning: service did not become healthy within 3s. tail logs: air logs");
    Ok(())
}

async fn cmd_stop(timeout: u64) -> Result<()> {
    let paths = ServicePaths::discover();
    service::stop_service(&paths, timeout)?;
    println!("✓ airunning stopped");
    Ok(())
}

async fn cmd_restart(timeout: u64) -> Result<()> {
    let paths = ServicePaths::discover();
    let _ = service::stop_service(&paths, timeout);
    let pid = service::start_background(&paths, "config.yaml")?;
    println!("✓ restarted, pid={pid}");
    Ok(())
}

async fn cmd_status(host: &str) -> Result<()> {
    let paths = ServicePaths::discover();
    let pid = service::read_pid(&paths.pid_file);
    let alive = pid.map(service::pid_alive).unwrap_or(false);
    println!("service:");
    println!("  binary:  {}", paths.core_binary.display());
    println!("  pid:     {}", pid.map(|p| p.to_string()).unwrap_or_else(|| "—".into()));
    println!("  alive:   {}", if alive { "yes" } else { "no" });
    println!("  log:     {}", paths.log_file.display());
    println!("  home:    {}", paths.home.display());

    println!("\nhealthz:");
    let url = format!("{host}/healthz");
    match reqwest::get(&url).await {
        Ok(r) if r.status().is_success() => {
            let v: serde_json::Value = r.json().await?;
            println!("  ✓ {}", serde_json::to_string(&v)?);
        }
        Ok(r) => println!("  ✗ status {}", r.status()),
        Err(e) => println!("  ✗ unreachable: {e}"),
    }
    Ok(())
}

async fn cmd_logs(lines: usize, follow: bool) -> Result<()> {
    let paths = ServicePaths::discover();
    if !paths.log_file.exists() {
        eprintln!("no log file at {}", paths.log_file.display());
        return Ok(());
    }
    if follow {
        // tail -f：每 200ms 增量读
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(&paths.log_file)?;
        file.seek(SeekFrom::End(0))?;
        let mut buf = String::new();
        loop {
            file.read_to_string(&mut buf)?;
            if !buf.is_empty() {
                print!("{buf}");
                io::stdout().flush()?;
                buf.clear();
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    } else {
        // 读最后 N 行
        let content = std::fs::read_to_string(&paths.log_file)?;
        let total = content.lines().count();
        for line in content.lines().skip(total.saturating_sub(lines)) {
            println!("{line}");
        }
    }
    Ok(())
}

async fn cmd_pull(host: &str, name: &str) -> Result<()> {
    println!("pulling {name}…");
    let url = format!("{host}/api/pull");
    let resp = reqwest::Client::new()
        .post(&url)
        .json(&json!({ "model": name, "stream": true }))
        .send()
        .await?;
    if !resp.status().is_success() {
        bail!("pull failed: {} {resp}", resp.status());
    }
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(idx) = buf.find("\n") {
            let line = buf[..idx].to_string();
            buf.drain(..idx + 1);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                print_pull_progress(&v);
            }
        }
    }
    println!("\n✓ {name} ready");
    Ok(())
}

fn print_pull_progress(v: &serde_json::Value) {
    let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
    let total = v.get("total").and_then(|n| n.as_u64()).unwrap_or(0);
    let completed = v.get("completed").and_then(|n| n.as_u64()).unwrap_or(0);
    if total > 0 {
        let pct = (completed as f64 / total as f64 * 100.0).min(100.0);
        let bar_w = 30;
        let filled = (pct / 100.0 * bar_w as f64) as usize;
        let bar: String = "█".repeat(filled) + &"░".repeat(bar_w - filled);
        print!("\r{bar} {pct:5.1}%  {status}  ", );
        let _ = io::stdout().flush();
    } else if !status.is_empty() {
        println!("{status}");
    }
}

async fn cmd_ls(host: &str) -> Result<()> {
    let resp: serde_json::Value = reqwest::get(format!("{host}/api/tags")).await?.json().await?;
    let models = resp.get("models").and_then(|m| m.as_array()).cloned().unwrap_or_default();
    if models.is_empty() {
        println!("(no local models)");
        return Ok(());
    }
    println!("{:<40} {:>10}  {:<10}  modified", "NAME", "SIZE", "FAMILY");
    for m in models {
        let name = m.get("name").and_then(|s| s.as_str()).unwrap_or("?");
        let size = m.get("size").and_then(|n| n.as_u64()).unwrap_or(0);
        let family = m.get("details").and_then(|d| d.get("family")).and_then(|s| s.as_str()).unwrap_or("-");
        let modified = m.get("modified_at").and_then(|s| s.as_str()).unwrap_or("-");
        println!("{name:<40} {:>10}  {family:<10}  {modified}", format_bytes(size));
    }
    Ok(())
}

async fn cmd_ps(host: &str) -> Result<()> {
    let resp: serde_json::Value = reqwest::get(format!("{host}/api/ps")).await?.json().await?;
    let models = resp.get("models").and_then(|m| m.as_array()).cloned().unwrap_or_default();
    if models.is_empty() {
        println!("(no models loaded)");
        return Ok(());
    }
    for m in models {
        let name = m.get("name").and_then(|s| s.as_str()).unwrap_or("?");
        let size = m.get("size").and_then(|n| n.as_u64()).unwrap_or(0);
        let vram = m.get("size_vram").and_then(|n| n.as_u64()).unwrap_or(0);
        let until = m.get("expires_at").and_then(|s| s.as_str()).unwrap_or("-");
        println!("{name:<40}  ram={}  vram={}  expires={until}", format_bytes(size), format_bytes(vram));
    }
    Ok(())
}

async fn cmd_rm(host: &str, name: &str) -> Result<()> {
    let resp = reqwest::Client::new()
        .post(&format!("{host}/api/delete"))
        .json(&json!({ "name": name }))
        .send()
        .await?;
    if !resp.status().is_success() {
        bail!("delete failed: {}", resp.status());
    }
    println!("✓ deleted {name}");
    Ok(())
}

async fn cmd_run(host: &str, model: &str, prompt: &str) -> Result<()> {
    let url = format!("{host}/api/generate");
    let resp = reqwest::Client::new()
        .post(&url)
        .json(&json!({ "model": model, "prompt": prompt, "stream": false }))
        .send()
        .await?;
    let v: serde_json::Value = resp.json().await?;
    if let Some(text) = v.get("response").and_then(|s| s.as_str()) {
        println!("{text}");
    } else {
        println!("{}", serde_json::to_string_pretty(&v)?);
    }
    Ok(())
}

async fn cmd_chat(host: &str, model: &str) -> Result<()> {
    let url = format!("{host}/api/chat");
    let mut messages = Vec::new();
    println!("AIRunning chat REPL · model={model}");
    println!("type /exit to quit, /clear to reset, /model <name> to switch\n");
    loop {
        print!("> ");
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            break;
        }
        let user_input = line.trim();
        if user_input.is_empty() {
            continue;
        }
        if user_input == "/exit" || user_input == "/quit" {
            break;
        }
        if user_input == "/clear" {
            messages.clear();
            println!("(cleared)");
            continue;
        }
        if let Some(rest) = user_input.strip_prefix("/model ") {
            // 简单切换（修改 host 里的 model 参数）
            // 真实实现应让 model 可变
            println!("(note: switch model by re-running: air chat {})", rest.trim());
            continue;
        }

        messages.push(json!({ "role": "user", "content": user_input }));
        let resp = reqwest::Client::new()
            .post(&url)
            .json(&json!({ "model": model, "messages": messages, "stream": true }))
            .send()
            .await?;
        if !resp.status().is_success() {
            eprintln!("✗ {}", resp.status());
            continue;
        }
        let mut stream = resp.bytes_stream();
        let mut assistant = String::new();
        let mut buffer = String::new();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            buffer.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(idx) = buffer.find("\n\n") {
                let frame = buffer[..idx].to_string();
                buffer.drain(..idx + 2);
                for line in frame.lines() {
                    if let Some(data) = line.strip_prefix("data: ") {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(data) {
                            if let Some(content) = v
                                .get("message")
                                .and_then(|m| m.get("content"))
                                .and_then(|c| c.as_str())
                            {
                                print!("{content}");
                                io::stdout().flush()?;
                                assistant.push_str(content);
                            }
                        }
                    }
                }
            }
        }
        println!();
        messages.push(json!({ "role": "assistant", "content": assistant }));
    }
    Ok(())
}

async fn cmd_agent(host: &str, model: &str, prompt: &str, tools_json: Option<String>) -> Result<()> {
    let url = format!("{host}/v1/agent/chat");
    let body = if let Some(s) = tools_json {
        let tools: serde_json::Value = serde_json::from_str(&s)
            .context("invalid --tools JSON")?;
        json!({
            "model": model,
            "messages": [{ "role": "user", "content": prompt }],
            "tools": tools,
        })
    } else {
        json!({
            "model": model,
            "messages": [{ "role": "user", "content": prompt }],
        })
    };
    let resp = reqwest::Client::new()
        .post(&url)
        .json(&body)
        .send()
        .await?;
    if !resp.status().is_success() {
        eprintln!("✗ {} {}", resp.status(), resp.text().await?);
        return Ok(());
    }
    let v: serde_json::Value = resp.json().await?;
    println!("iterations:  {}", v.get("iterations").and_then(|n| n.as_u64()).unwrap_or(0));
    println!("termination: {}", v.get("termination").and_then(|s| s.as_str()).unwrap_or("?"));
    println!("\nfinal assistant:");
    if let Some(msgs) = v.get("messages").and_then(|m| m.as_array()) {
        if let Some(last) = msgs.last() {
            if let Some(content) = last.get("content").and_then(|s| s.as_str()) {
                println!("{content}");
            }
        }
    }
    println!("\ntool invocations:");
    if let Some(invs) = v.get("tool_invocations").and_then(|m| m.as_array()) {
        for inv in invs {
            let name = inv.get("name").and_then(|s| s.as_str()).unwrap_or("?");
            let args = inv.get("arguments").cloned().unwrap_or(json!(null));
            let ok = inv.get("result").map(|r| !r.to_string().contains("\"error\"")).unwrap_or(false);
            println!("  {}{} args={}", if ok { "✓" } else { "✗" }, name, args);
        }
    }
    Ok(())
}

async fn cmd_tools(host: &str) -> Result<()> {
    let url = format!("{host}/v1/tools");
    let v: serde_json::Value = reqwest::get(&url).await?.json().await?;
    let tools = v.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    println!("server built-in tools ({}):", tools.len());
    for t in tools {
        let name = t.get("function").and_then(|f| f.get("name")).and_then(|s| s.as_str()).unwrap_or("?");
        let desc = t.get("function").and_then(|f| f.get("description")).and_then(|s| s.as_str()).unwrap_or("");
        println!("  • {name:<24}  {desc}");
    }
    Ok(())
}

async fn cmd_config(edit: bool) -> Result<()> {
    let path = std::env::var("AIRUNNING_CONFIG").unwrap_or_else(|_| "config.yaml".into());
    if edit {
        let _ = open::that_detached(&path);
        println!("opening {path} in default editor…");
        return Ok(());
    }
    let cfg = airunning_core::AppConfig::load(&path).context("load config")?;
    println!("# {}", path);
    println!("{}", serde_yaml::to_string(&cfg)?);
    Ok(())
}

fn cmd_version() {
    println!("air {}", env!("CARGO_PKG_VERSION"));
    println!("  rust:    {}", rustc_version_runtime::version());
    println!("  target:  {}", std::env::consts::ARCH);
    println!("  os:      {}", std::env::consts::OS);
    println!("  home:    {}",
        std::env::var("AIRUNNING_HOME")
            .unwrap_or_else(|_| ServicePaths::discover().home.display().to_string())
    );
}

async fn cmd_doctor() -> Result<()> {
    println!("AIRunning doctor\n");
    let paths = ServicePaths::discover();
    println!("[home]           {}", paths.home.display());
    println!("[core-binary]    {} {}",
        paths.core_binary.display(),
        if paths.core_binary.exists() { "✓" } else { "✗ missing" }
    );
    println!("[log-file]       {} {}",
        paths.log_file.display(),
        if paths.log_file.exists() { "✓" } else { "✗ not created yet" }
    );
    println!("[pid-file]       {} {}",
        paths.pid_file.display(),
        if let Some(p) = service::read_pid(&paths.pid_file) {
            if service::pid_alive(p) { format!("✓ pid={p}") } else { format!("✗ stale pid={p}") }
        } else { "— not running".into() }
    );
    println!("[healthz]        {}", if health_ok(&"http://127.0.0.1:11434".to_string()).await {
        "✓ ok".to_string()
    } else {
        "✗ unreachable".to_string()
    });
    println!("[python-venv]    checking…");
    if let Ok(out) = std::process::Command::new("python").arg("--version").output() {
        println!("                 {}", String::from_utf8_lossy(&out.stdout).trim());
    } else {
        println!("                 ✗ python not on PATH");
    }
    Ok(())
}

// ---------- helpers ----------

async fn health_ok(host: &str) -> bool {
    reqwest::get(format!("{host}/healthz"))
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

fn format_bytes(b: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", UNITS[i])
}

mod open {
    // 轻量替代 crate
    pub fn that_detached(target: &str) -> std::io::Result<()> {
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("cmd").args(["/C", "start", "", target]).spawn().map(|_| ())
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(target).spawn().map(|_| ())
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open").arg(target).spawn().map(|_| ())
        }
    }
}
