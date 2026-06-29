//! 内置工具注册表（v0.4 Agent 循环用）。
//!
//! 工具分为两类：
//! - **server tools**：在主进程内执行，可访问本地资源（时间、模型列表、运行信息等）
//! - **client tools**：由调用方在客户端执行（Web UI、第三方应用等），通过 `/v1/tools` 列举，
//!   不在主进程执行。本模块只负责"描述"。
//!
//! Server 端工具实现：每个工具实现 [`BuiltinTool`] trait。`builtin_tools()` 列出全部，
//! `execute_builtin()` 按名称同步执行。

use crate::error::AppError;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// 工具的 OpenAI 兼容 JSON Schema 参数定义。
pub type JsonSchema = Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    /// 工具种类（OpenAI: "function"）。
    #[serde(rename = "type")]
    pub kind: String,
    pub function: ToolFunctionDescriptor,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFunctionDescriptor {
    pub name: String,
    pub description: String,
    pub parameters: JsonSchema,
}

/// 工具执行结果。成功时为 `Ok(value)`，value 会被序列化为 JSON 字符串送回模型。
pub type ToolOutput = Result<Value, String>;

/// 一个内置工具。
#[async_trait]
pub trait BuiltinTool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn parameters(&self) -> JsonSchema;
    async fn execute(&self, args: Value) -> ToolOutput;
}

// ---------- 内置工具实现 ----------

/// 返回当前时间（UTC ISO 字符串 + Unix 时间戳）。
pub struct GetCurrentTimeTool;

#[async_trait]
impl BuiltinTool for GetCurrentTimeTool {
    fn name(&self) -> &'static str {
        "get_current_time"
    }
    fn description(&self) -> &'static str {
        "返回当前 UTC 时间，格式为 ISO 8601 字符串与 Unix 时间戳（秒）。"
    }
    fn parameters(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "timezone": {
                    "type": "string",
                    "description": "可选时区（如 'Asia/Shanghai'），省略时返回 UTC。"
                }
            },
            "required": []
        })
    }
    async fn execute(&self, _args: Value) -> ToolOutput {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let utc = chrono::DateTime::<chrono::Utc>::from_timestamp(secs as i64, 0)
            .map(|t| t.to_rfc3339())
            .unwrap_or_default();
        Ok(json!({
            "iso8601_utc": utc,
            "unix_timestamp": secs,
        }))
    }
}

/// 安全数学计算器（基于 meval，避免 eval 风险）。
pub struct CalculatorTool;

#[async_trait]
impl BuiltinTool for CalculatorTool {
    fn name(&self) -> &'static str {
        "calculator"
    }
    fn description(&self) -> &'static str {
        "对一个数学表达式求值并返回数值结果。支持 + - * / ^ % 运算、三角函数、log、sqrt 等。例：'2 * (3 + 4)' = 14"
    }
    fn parameters(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "expression": {
                    "type": "string",
                    "description": "待求值的数学表达式，例如 'sqrt(2) + 1'。"
                }
            },
            "required": ["expression"]
        })
    }
    async fn execute(&self, args: Value) -> ToolOutput {
        let expr = args
            .get("expression")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "missing 'expression' (string)".to_string())?;
        match meval::eval_str(expr) {
            Ok(v) => Ok(json!({ "result": v, "expression": expr })),
            Err(e) => Err(format!("math eval failed: {e}")),
        }
    }
}

/// 回显输入（用于联调 / 测试 Agent 循环）。
pub struct EchoTool;

#[async_trait]
impl BuiltinTool for EchoTool {
    fn name(&self) -> &'static str {
        "echo"
    }
    fn description(&self) -> &'static str {
        "把传入的 message 字段原样返回。常用于联调 Agent 循环。"
    }
    fn parameters(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "message": { "type": "string" }
            },
            "required": ["message"]
        })
    }
    async fn execute(&self, args: Value) -> ToolOutput {
        let msg = args
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        Ok(json!({ "echo": msg }))
    }
}

/// 获取服务运行信息（版本、启动时长、模型数等）。
pub struct ServerStatusTool;

#[async_trait]
impl BuiltinTool for ServerStatusTool {
    fn name(&self) -> &'static str {
        "get_server_status"
    }
    fn description(&self) -> &'static str {
        "返回 AIRunning 主进程的状态信息：版本、启动时间、已知后端。"
    }
    fn parameters(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {},
            "required": []
        })
    }
    async fn execute(&self, _args: Value) -> ToolOutput {
        let uptime = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Ok(json!({
            "service": "airunning",
            "version": env!("CARGO_PKG_VERSION"),
            "epoch_seconds": uptime,
        }))
    }
}

// ---------- 注册表 ----------

/// 进程级单例：内置工具表。
#[derive(Clone, Default)]
pub struct ToolRegistry {
    inner: Arc<HashMap<&'static str, Arc<dyn BuiltinTool>>>,
}

impl std::fmt::Debug for ToolRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolRegistry")
            .field("names", &self.inner.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl ToolRegistry {
    pub fn new() -> Self {
        let mut m: HashMap<&'static str, Arc<dyn BuiltinTool>> = HashMap::new();
        for t in [
            Arc::new(GetCurrentTimeTool) as Arc<dyn BuiltinTool>,
            Arc::new(CalculatorTool),
            Arc::new(EchoTool),
            Arc::new(ServerStatusTool),
        ] {
            m.insert(t.name(), t);
        }
        Self {
            inner: Arc::new(m),
        }
    }

    /// 全部 OpenAI 风格 tool 描述。
    pub fn list(&self) -> Vec<ToolDescriptor> {
        self.inner
            .values()
            .map(|t| ToolDescriptor {
                kind: "function".into(),
                function: ToolFunctionDescriptor {
                    name: t.name().to_string(),
                    description: t.description().to_string(),
                    parameters: t.parameters(),
                },
            })
            .collect()
    }

    /// 按名查找。
    pub fn get(&self, name: &str) -> Option<Arc<dyn BuiltinTool>> {
        self.inner.get(name).cloned()
    }

    /// 执行指定的内置工具。返回 JSON 值（成功）或字符串错误。
    pub async fn execute(&self, name: &str, args: Value) -> Result<Value, AppError> {
        let tool = self
            .get(name)
            .ok_or_else(|| AppError::NotFound(format!("tool not found: {name}")))?;
        tool.execute(args)
            .await
            .map_err(AppError::ToolExecutionFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn calculator_basic() {
        let r = ToolRegistry::new();
        let out = r.execute("calculator", json!({"expression": "2*(3+4)"})).await.unwrap();
        assert_eq!(out["result"].as_f64().unwrap(), 14.0);
    }

    #[tokio::test]
    async fn echo_round_trip() {
        let r = ToolRegistry::new();
        let out = r
            .execute("echo", json!({"message": "hello"}))
            .await
            .unwrap();
        assert_eq!(out["echo"], "hello");
    }

    #[tokio::test]
    async fn time_shape() {
        let r = ToolRegistry::new();
        let out = r.execute("get_current_time", json!({})).await.unwrap();
        assert!(out.get("unix_timestamp").is_some());
        assert!(out.get("iso8601_utc").is_some());
    }
}
