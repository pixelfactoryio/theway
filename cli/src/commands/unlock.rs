//! `theway unlock`: remove refs from the lock, and the cache folders no remaining entry names.

use crate::error::CliError;
use crate::io::Env;
use crate::lock::cache::remove_commit;
use crate::lock::file::{Pin, read_lock, write_lock};
use crate::lock::guard::HomeLock;
use crate::output::{print, warning};

use super::lock::parse_refs;

/// `theway unlock <owner>/<repo>@<ref>...`: every argument checked against the grammar and the lock before anything
/// changes; then each entry removed, the lock file written, and the commit's folder removed with its emptied parents
/// when no remaining entry names it (owner and repository compared ignoring ASCII case). An entry that holds a folder
/// leaves the folder as it is. The lock of the home is held from before `lock.yaml` is read until it returns.
pub fn cmd_unlock(env: &Env, args: &[String]) -> Result<(), CliError> {
    let refs = parse_refs(args)?;
    let home = env.home.as_path();
    let held = HomeLock::acquire(home, &mut warning)?;
    let mut lock = read_lock(home)?;
    if let Some(missing) = refs.iter().find(|r| lock.get(&r.key()).is_none()) {
        return Err(CliError::Message(format!(
            "{} is not locked",
            missing.key()
        )));
    }
    for repo in &refs {
        let key = repo.key();
        if let Some(entry) = lock.remove(&key) {
            write_lock(home, &held, &lock)?;
            if let Pin::Sha(sha) = &entry.pin
                && !lock.names_commit(&entry.repo, sha)
            {
                remove_commit(home, &held, &entry.repo, sha)?;
            }
        }
        print(&format!("{key}: unlocked\n"));
    }
    Ok(())
}
