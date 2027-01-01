//! SQLite 持久化层：schema 版本迁移、项目/目录/接口/环境/历史/测试/流程/Mock/设置的 CRUD。
//! 自 0.6.6 起按领域拆分为 db/ 子模块；公开 API 与拆分前完全一致（db::xxx 路径不变）。

mod apis;
mod changelog;
mod envs;
mod flows;
mod folders;
mod history;
mod init;
mod mock_rules;
mod projects;
mod schema;
mod settings;
mod testing;
mod trash;
mod util;

#[cfg(test)]
mod tests;

pub use apis::*;
pub use changelog::*;
pub use envs::*;
pub use flows::*;
pub use folders::*;
pub use history::*;
pub use init::*;
pub use mock_rules::*;
pub use projects::*;
pub use schema::*;
pub use settings::*;
pub use testing::*;
pub use trash::*;

// util 中的共享助手保持内部可见，仅把 crate 外部实际引用的项重新导出，维持既有 db:: 路径。
pub use util::{entity_uid, now, project_workspace_id, resolve_active_env_for_project, workspace_active_env_id};
