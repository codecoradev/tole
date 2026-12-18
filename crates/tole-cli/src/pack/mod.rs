//! `tole pack` (#1394): template packs. A pack is ONE TOML file that holds a
//! profile (persona text), optional skills (text) and agent cron jobs. `apply`
//! creates what is missing and opens what exists, so applying a pack twice is
//! the same as applying it once.
//!
//! Decisions (see `docs/automation-design.md`, "Template packs", and
//! `docs/threat-model.md`):
//!
//! - **Owner only.** `apply` refuses under an agent session like `cron create`
//!   and `sandbox set`. `list` and `apply --dry-run` write nothing and stay open.
//!   The module needs `shell-tools` (the cron half does), so the whole command
//!   is gated on it.
//! - **Plan, then confirm.** The full plan is printed (persona, skill text, each
//!   job's schedule, prompt and limits) and `[y/N]` is asked; `--yes` skips the
//!   question, `--dry-run` stops after the plan.
//! - **Idempotent by existence, nothing changed in place.** See [`plan`].
//! - **"Paused" is honest.** A profile has no paused state (it is dormant by
//!   construction). The equivalents: every job is saved paused (`tole cron
//!   resume` enables it), a skill is written unapproved, and no `allow` is
//!   set anywhere, so a run can only read.
//! - **Not transactional.** Persona file, skill files, the profile table in the
//!   user config, then the jobs; a re-run completes a partial apply.
//! - **No model names.** `model_tier` is a printed hint; jobs run on the
//!   router or environment default.
//!
//! Not yet: hooks and webhook routes, the cron `watch` field, directory packs,
//! updating an existing object in place, `tole pack enable`, a catalog, model
//! names, credential wiring.

mod apply;
mod cmd;
pub(crate) mod config_edit;
pub(crate) mod files;
mod plan;
mod schema;
mod seeds;
mod show;

pub use apply::execute;
pub use cmd::{cli, PackAction};
pub use config_edit::{add_profile, prepared, read_user_config};
pub use files::{create_new, create_new_with, read_pack, replace_config, Fill};
pub use plan::{applied, plan, Env, Plan, State};
pub use schema::{JobSpec, Pack, ProfileSpec, SkillSpec, FORMAT, MAX_PACK_BYTES};
pub use seeds::{find as example, Example, EXAMPLES};
pub use show::render;
