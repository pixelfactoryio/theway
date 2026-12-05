//! `theway unlock`: remove refs from the lock, and the cache folders no remaining entry names.

use crate::error::CliError;
use crate::io::Env;
use crate::lock::cache::remove_commit;
use crate::lock::file::{read_lock, write_lock};
use crate::output::print;

use super::lock::parse_refs;

/// `theway unlock <owner>/<repo>@<ref>...`: every argument checked against the grammar and the lock before anything
/// changes; then each entry removed, the lock file written, and the commit's folder removed with its emptied parents
/// when no remaining entry names it (owner and repository compared ignoring ASCII case).
pub fn cmd_unlock(env: &Env, args: &[String]) -> Result<(), CliError> {
    let refs = parse_refs(args)?;
    let home = env.home.as_path();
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
            write_lock(home, &lock)?;
            if !lock.names_commit(&entry.repo, &entry.sha) {
                remove_commit(home, &entry.repo, &entry.sha)?;
            }
        }
        print(&format!("{key}: unlocked\n"));
    }
    Ok(())
}
