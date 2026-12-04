use std::sync::Arc;

use crate::domain::catalog::LlmInfo;
use crate::error::{AppError, AppResult};
use crate::ports::{AgentRuntime, TurnHandle, TurnRequest, TurnSink};

pub struct NotYetSupported {
    pub id: &'static str,
    pub name: &'static str,
}

impl AgentRuntime for NotYetSupported {
    fn id(&self) -> &str {
        self.id
    }

    fn info(&self) -> LlmInfo {
        super::detect(self.id, self.name, &tr!("Sắp hỗ trợ", "Coming soon"), false)
    }

    fn start(
        &self,
        _turn: TurnRequest,
        _sink: Arc<dyn TurnSink>,
    ) -> AppResult<Box<dyn TurnHandle>> {
        Err(AppError::msg(tr!(
            "{} chưa được hỗ trợ.",
            "{} is not supported yet.",
            self.name
        )))
    }
}
