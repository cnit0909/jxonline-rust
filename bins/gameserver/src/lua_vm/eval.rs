//! Re-exports pure NPC and skill script evaluators from `jx-combat` and `jx-player`.

pub use jx_combat::npc_eval::{
    NpcComputedStats, NpcFormulaParams, NpcLevelDataParams, NpcLevelScriptEvaluator,
};
pub use jx_player::skill_eval::{eval_skill_script_attribs, eval_skill_script_attribs_ordered};
