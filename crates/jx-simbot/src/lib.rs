//! Lightweight SHXT simbot addon crate.
//!
//! Holds pure configuration, separate JSON/JSONL persistence (`SimbotStore`),
//! and bot data models isolated from `gameserver` and `goddess`.

pub mod activities;
pub mod auto_preset;
pub mod brain;
pub mod chat;
pub mod chatter;
pub mod config;
pub mod companion_edit;
pub mod companion_equip;
pub mod companion_paths;
pub mod companion_squad;
pub mod companion_store;
pub mod companion_support;
pub mod economy;
pub mod events;
pub mod llm_chat;
pub mod lod;
pub mod model;
pub mod schedule;
pub mod sect;
pub mod store;

pub use activities::{
    plan_boss_raid_parties, plan_pld_wave, plan_tongkim_assignments, TongKimSide, TongKimTier,
};
pub use auto_preset::{
    default_preset_for_faction, resolve_archetype_preset, select_next_skill, FactionAutoPreset,
};
pub use chat::{
    pick_map_filler_line, ChatContext, ChatVars, ChatVarsOwned, MapFillerChatKind,
    TemplateChatEngine,
};
pub use chatter::{ChatEventsConfig, EventChat, News};
pub use config::{
    ActivitiesConfig, ArchetypeConfig, BlockedOptionRule, ConfigError, DaTauConfig, EconomyConfig,
    GoldenBossConfig, LlmChatConfig, MapFillerConfig, PldConfig, QuestsConfig, SimbotConfig,
    StallAnchor, StallCatalogItem, StallsConfig, TongKimConfig, TrainMapBand,
    MAX_MAP_FILLER_TARGET,
};
pub use llm_chat::{
    build_shxt_prompt, sanitize_llm_line, ChatProvider, ChatProviderStats, LlmChatProvider,
    LlmError, TemplateChatProvider,
};
pub use economy::{
    pick_greeting, pick_stall_position, price_with_variance, EconomyPolicy, OptionFilter,
    TradeDecision,
};
pub use events::{Event, EventKind, EventLog, EventLogConfig, Reason};
pub use lod::{classify_lod, LodCounts};
pub use model::{
    ActiveQuest, ActivityKind, BotProfile, BotQuests, BotSnapshot, BotStallConfig, GrudgeEntry, LedgerEntry,
    LedgerKind, LodTier, BOTS_SCHEMA_VERSION,
};
pub use schedule::{circadian_target, select_train_map};
pub use store::{utc_day_index, FileSimbotStore, SimbotStore, StoreError};
