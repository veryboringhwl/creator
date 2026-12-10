pub mod js;
pub mod lint;
pub mod react_compiler;

use std::collections::HashMap;
use std::sync::Arc;

use crate::build::{SourceKind, SourceNode};
use crate::core::{BuildEnvironment, Result};

#[derive(Debug, Clone)]
pub struct TranspileOutput {
    pub code: String,
    pub source_map: Option<String>,
}

pub struct TranspileContext {
    pub env: Arc<BuildEnvironment>,
    pub timestamp: u128,
    pub module_name: String,
    dep_timestamps: HashMap<String, u128>,
}

impl TranspileContext {
    pub fn new(
        env: Arc<BuildEnvironment>,
        timestamp: u128,
        module_name: String,
        dep_timestamps: HashMap<String, u128>,
    ) -> Self {
        Self {
            env,
            timestamp,
            module_name,
            dep_timestamps,
        }
    }

    pub fn resolve_dep_timestamp(&self, module_name: &str) -> Option<u128> {
        self.dep_timestamps.get(module_name).copied()
    }
}

pub trait Transpile: Send + Sync {
    fn kind(&self) -> SourceKind;

    fn transpile(&self, node: &SourceNode, ctx: &TranspileContext) -> Result<TranspileOutput>;
}
