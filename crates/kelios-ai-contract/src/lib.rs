//! Closed editor tools: schemas, local validation, redacted reads and intentions.
//! No HTTP, credentials, filesystem access, Apply or source deletion exists here.
use kelios_project::*;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{borrow::Cow, sync::OnceLock};

pub const CAPABILITY_VERSION: u32 = 2;
pub const MAX_CALL_BYTES: usize = 64 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const SPEEDS: [u16; 5] = [250, 500, 1000, 2000, 3000];

#[path = "contract/arguments.rs"]
mod arguments;
#[path = "contract/instructions.rs"]
mod instructions;
#[path = "contract/reads.rs"]
mod reads;
#[path = "contract/registry.rs"]
mod registry;
#[path = "contract/scalars.rs"]
mod scalars;

pub use arguments::*;
pub use instructions::{Instruction, instruction};
pub use reads::{ReadPermission, read};
pub use registry::{
    Access, BLOCKED, Capability, ValidatedCall, capabilities, markdown_inventory, validate_call,
};
pub use scalars::{Effect, Entity, Ticks};

#[cfg(test)]
pub mod fake_provider {
    use super::*;
    /// Scripted fixture only. It is not a production natural-language fallback.
    pub fn plan(script: &[(String, Value)]) -> Result<Vec<Instruction>, String> {
        if script.len() > 32 {
            return Err("fake provider call budget exceeded".into());
        }
        script
            .iter()
            .map(|(name, args)| instruction(validate_call(name, args.clone())?))
            .collect()
    }
}

#[cfg(test)]
mod tests;
