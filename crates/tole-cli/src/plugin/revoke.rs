//! `tole plugin revoke`: withdraws an approval, or one secret of it.

use tole_core::plugin_lock::{self, Lockfile};

use super::cmd::{consent, Ctx};
use super::gate::{record_event, record_secret};
use super::lock_edit;

/// `tole plugin revoke <name> --secret <NAME>`: withdraws one grant. The
/// server stays approved but is started without that secret from now on; a
/// process already running keeps what it got (rotate the secret).
pub(super) fn revoke_secret(
    ctx: &mut Ctx<'_>,
    name: &str,
    secret: &str,
    expect: Option<&str>,
    project: bool,
) -> Result<String, String> {
    let path = if project {
        ctx.project_path()
    } else {
        ctx.user.clone().ok_or("no tole data dir: no user lock")?
    };
    let entry = Lockfile::load(&path)?
        .servers
        .remove(name)
        .ok_or_else(|| format!("`{}` is not in {}", ctx.clean(name), path.display()))?;
    let hash = entry.manifest_hash.clone();
    if !entry.secrets.iter().any(|s| s == secret) {
        return Err(format!(
            "`{}` holds no grant for `{}` in {}",
            ctx.clean(name),
            ctx.clean(secret),
            path.display()
        ));
    }
    // An entry approved before grants were recorded (#825) is not tracked by
    // the ledger. Adopting it records what stays granted, so what is adopted
    // is the owner's decision at a terminal, shown in the prompt: a script's
    // `--hash` (or a `--hash` typed at a terminal, which shows nothing) only
    // narrows and leaves the entry untracked, otherwise a secret added to
    // the lock by hand would become permanent through a narrowing command.
    let kept: Vec<String> = entry
        .secrets
        .iter()
        .filter(|s| *s != secret)
        .cloned()
        .collect();
    let untracked = !project
        && ctx.user.as_deref().is_some_and(|user| {
            plugin_lock::read_ledger(&user.with_file_name(plugin_lock::LEDGER_FILE))
                .ok()
                .flatten()
                .is_some_and(|l| !plugin_lock::secrets_recorded(&l, name))
        });
    let adopt = untracked && ctx.interactive && expect.is_none();
    let mut q = format!(
        "Withdraw secret {} from `{}`? It stays approved without it.\n",
        ctx.clean(secret),
        ctx.clean(name)
    );
    if adopt && !kept.is_empty() {
        q.push_str(&format!(
            "The ledger will record these grants as yours, as they are in the lock: {}\n\
             (a secret you did not grant: say no, and remove it from the lock first)\n",
            ctx.clean(&kept.join(", "))
        ));
    }
    q.push_str("[y/N] ");
    consent(ctx, &hash, expect, &q)?;
    lock_edit::edit(ctx.user.as_deref(), &path, |lock| {
        lock_edit::reviewed(lock, name, &entry)?
            .secrets
            .retain(|s| s != secret);
        // The ledger first (as `revoke`): a lock that then cannot be written
        // still has a record that the grant is gone, and the check against the
        // ledger blocks the server until it is approved again. A project revoke
        // only narrows and is recorded as such.
        if let Some(user) = ctx.user.as_deref() {
            let event = if project {
                "secret_revoke_project"
            } else {
                "secret_revoke"
            };
            if adopt {
                for kept in &kept {
                    record_secret(user, "secret_grant", name, kept);
                }
            }
            record_secret(user, event, name, secret);
        }
        Ok(())
    })?;
    let mut out = format!(
        "withdrew secret {secret} from `{name}` in {}: it is not passed when the server starts \
         again; a process that is already running keeps it, so rotate the secret if you no \
         longer trust the server\n",
        path.display()
    );
    if untracked && !adopt && !kept.is_empty() {
        out.push_str(
            "the remaining grants are still not recorded in your ledger (a hand-added one is \
             not detected): run `tole plugin approve` at a terminal, or this command without \
             --hash at one, to record them\n",
        );
    }
    Ok(ctx.clean(&out))
}

/// `tole plugin revoke <name>`: the server does not register until approved
/// again.
pub(super) fn revoke(
    ctx: &mut Ctx<'_>,
    name: &str,
    expect: Option<&str>,
    project: bool,
) -> Result<String, String> {
    let path = if project {
        ctx.project_path()
    } else {
        ctx.user.clone().ok_or("no tole data dir: no user lock")?
    };
    let entry = Lockfile::load(&path)?
        .servers
        .remove(name)
        .ok_or_else(|| format!("`{}` is not in {}", ctx.clean(name), path.display()))?;
    let q = format!(
        "Revoke `{}` ({})? It will not register until approved again. [y/N] ",
        ctx.clean(name),
        entry.manifest_hash
    );
    consent(ctx, &entry.manifest_hash, expect, &q)?;
    lock_edit::edit(ctx.user.as_deref(), &path, |lock| {
        lock_edit::reviewed(lock, name, &entry)?.revoked = true;
        // The ledger first: if the lock then cannot be written, the record
        // already says revoked and the server stays blocked (fail closed). A
        // project revoke only narrows, so it is recorded as such and does not
        // outlive the project lock.
        if let Some(user) = ctx.user.as_deref() {
            let event = if project { "revoke_project" } else { "revoke" };
            record_event(user, event, name, &entry.manifest_hash);
        }
        Ok(())
    })?;
    let mut out = format!(
        "revoked `{name}` in {}: it is not started again until you approve it again \
         (`tole plugin approve {name}`)\n",
        path.display()
    );
    if entry.secrets.is_empty() {
        out.push_str("it held no granted secret\n");
    } else {
        out.push_str(&format!(
            "it was granted these secrets: rotate them if you no longer trust it: {}\n",
            entry.secrets.join(", ")
        ));
    }
    Ok(ctx.clean(&out))
}
