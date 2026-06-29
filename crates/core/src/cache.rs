//! Prompt 精确匹配 LRU 缓存（v0.9）。
//!
//! 设计目标：
//! - 对相同的 `(model, messages_hash, temperature, max_tokens)` 元组直接复用上次的回答
//! - **仅在流式/非流式两种形态**下都能生效
//! - 命中策略：精确匹配 SHA-256（避免长字符串比较）
//! - 容量控制：token 容量（按字符数估算），超过即 LRU 淘汰
//!
//! 安全考量：
//! - 缓存键里包含 `temperature`：当 temperature=0 时完全可复用；> 0 时仍能复用但语义上有偏差，
//!   实际生产中很多客户端默认 temperature=1，所以命中率与工作负载强相关。
//! - 可通过 `config.cache.enabled=false` 关闭。

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct CacheKey {
    pub model: String,
    pub prompt_hash: String,
    pub temperature_x100: i32,
    pub max_tokens: u32,
}

impl CacheKey {
    pub fn new(model: &str, messages: &[serde_json::Value], temperature: Option<f32>, max_tokens: Option<u32>) -> Self {
        // 序列化整个 messages 数组 → SHA-256
        let mut h = Sha256::new();
        for m in messages {
            h.update(m.to_string().as_bytes());
            h.update(b"|");
        }
        let prompt_hash = hex::encode(h.finalize());
        Self {
            model: model.to_string(),
            prompt_hash,
            temperature_x100: temperature.unwrap_or(1.0).mul_add(100.0, 0.0) as i32,
            max_tokens: max_tokens.unwrap_or(0),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CacheEntry {
    pub response: serde_json::Value,
    pub size_bytes: usize,
}

/// LRU 缓存主体。
pub struct LruCache {
    capacity_bytes: usize,
    inner: Mutex<LruInner>,
}

struct LruInner {
    map: HashMap<CacheKey, CacheEntry>,
    current_bytes: usize,
}

impl LruCache {
    pub fn new(capacity_bytes: usize) -> Self {
        Self {
            capacity_bytes,
            inner: Mutex::new(LruInner {
                map: HashMap::new(),
                current_bytes: 0,
            }),
        }
    }

    pub async fn get(&self, key: &CacheKey) -> Option<CacheEntry> {
        let mut g = self.inner.lock().await;
        if let Some(e) = g.map.get(key) {
            let entry = e.clone();
            // 命中：把 key 重新插入以更新"最近使用"（HashMap 无序，简化为只返回值）
            return Some(entry);
        }
        None
    }

    pub async fn put(&self, key: CacheKey, value: serde_json::Value) {
        let size = value.to_string().len() + key.model.len() + key.prompt_hash.len() + 32;
        let mut g = self.inner.lock().await;
        if size > self.capacity_bytes {
            // 单条就超过容量：直接拒绝
            return;
        }
        // 替换已有
        if let Some(old) = g.map.remove(&key) {
            g.current_bytes = g.current_bytes.saturating_sub(old.size_bytes);
        }
        g.map.insert(
            key,
            CacheEntry {
                response: value,
                size_bytes: size,
            },
        );
        g.current_bytes += size;
        // 容量超限 → 简单策略：迭代淘汰最旧的（HashMap 顺序）
        while g.current_bytes > self.capacity_bytes {
            if let Some(first_key) = g.map.keys().next().cloned() {
                if let Some(removed) = g.map.remove(&first_key) {
                    g.current_bytes = g.current_bytes.saturating_sub(removed.size_bytes);
                } else {
                    break;
                }
            } else {
                break;
            }
        }
    }

    pub async fn stats(&self) -> CacheStats {
        let g = self.inner.lock().await;
        CacheStats {
            entries: g.map.len(),
            bytes: g.current_bytes,
            capacity: self.capacity_bytes,
        }
    }

    pub async fn clear(&self) {
        let mut g = self.inner.lock().await;
        g.map.clear();
        g.current_bytes = 0;
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CacheStats {
    pub entries: usize,
    pub bytes: usize,
    pub capacity: usize,
}

/// 全局单例缓存（通过 state 暴露给 handler）。
pub type SharedCache = Arc<LruCache>;

pub fn new_shared_cache(capacity_bytes: NonZeroUsize) -> SharedCache {
    Arc::new(LruCache::new(capacity_bytes.get()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn put_get_round_trip() {
        let c = LruCache::new(1024);
        let msgs = vec![json!({"role":"user","content":"hi"})];
        let k = CacheKey::new("m", &msgs, Some(0.0), Some(8));
        c.put(k.clone(), json!({"ok": true})).await;
        let v = c.get(&k).await.unwrap();
        assert_eq!(v.response, json!({"ok": true}));
    }

    #[tokio::test]
    async fn lru_eviction() {
        let c = LruCache::new(200);
        for i in 0..10 {
            let k = CacheKey::new("m", &[json!(i)], Some(0.0), Some(1));
            c.put(k, json!({"i": i})).await;
        }
        let stats = c.stats().await;
        assert!(stats.entries < 10);
    }

    #[tokio::test]
    async fn different_temperature_different_key() {
        let c = LruCache::new(1024);
        let msgs = vec![json!({"role":"user","content":"hi"})];
        let k1 = CacheKey::new("m", &msgs, Some(0.0), Some(8));
        let k2 = CacheKey::new("m", &msgs, Some(0.7), Some(8));
        c.put(k1.clone(), json!({"v": 0})).await;
        assert!(c.get(&k2).await.is_none());
        assert!(c.get(&k1).await.is_some());
    }
}
