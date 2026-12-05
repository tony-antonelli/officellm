use std::collections::HashMap;
use std::sync::Arc;

use crate::domain::project::DEFAULT_KIND;
use crate::error::{AppError, AppResult};
use crate::ports::{AgentRuntime, DocumentCompiler, RunHost};

#[derive(Clone, Default)]
pub struct Compilers {
    by_kind: HashMap<String, Arc<dyn DocumentCompiler>>,
}

impl Compilers {
    pub fn with(mut self, c: Arc<dyn DocumentCompiler>) -> Self {
        self.by_kind.insert(c.kind().to_string(), c);
        self
    }

    pub fn for_kind(&self, kind: &str) -> AppResult<Arc<dyn DocumentCompiler>> {
        let k = if kind.is_empty() { DEFAULT_KIND } else { kind };
        self.by_kind.get(k).cloned().ok_or_else(|| {
            AppError::msg(tr!(
                "Chưa hỗ trợ loại tài liệu \"{}\".",
                "Document type \"{}\" is not supported yet.",
                k
            ))
        })
    }
}

#[derive(Clone, Default)]
pub struct Llms {
    list: Vec<Arc<dyn AgentRuntime>>,
}

impl Llms {
    pub fn with(mut self, p: Arc<dyn AgentRuntime>) -> Self {
        self.list.push(p);
        self
    }

    pub fn all(&self) -> &[Arc<dyn AgentRuntime>] {
        &self.list
    }

    pub fn get(&self, id: &str) -> AppResult<Arc<dyn AgentRuntime>> {
        self.list
            .iter()
            .find(|p| p.id() == id)
            .cloned()
            .ok_or_else(|| AppError::msg(tr!("Chưa hỗ trợ AI \"{}\".", "Unknown LLM \"{}\".", id)))
    }
}

#[derive(Clone, Default)]
pub struct Hosts {
    list: Vec<Arc<dyn RunHost>>,
}

impl Hosts {
    pub fn with(mut self, h: Arc<dyn RunHost>) -> Self {
        self.list.push(h);
        self
    }

    pub fn default_host(&self) -> AppResult<Arc<dyn RunHost>> {
        self.list.first().cloned().ok_or_else(|| {
            AppError::msg(tr!(
                "Chưa có chỗ để chạy trợ lý.",
                "No place to run agents is configured."
            ))
        })
    }

    pub fn get(&self, id: &str) -> AppResult<Arc<dyn RunHost>> {
        if id.is_empty() {
            return self.default_host();
        }
        self.list
            .iter()
            .find(|h| h.id() == id)
            .cloned()
            .ok_or_else(|| {
                AppError::msg(tr!(
                    "Chưa hỗ trợ chạy trợ lý ở \"{}\".",
                    "Run host \"{}\" is not supported yet.",
                    id
                ))
            })
    }
}
