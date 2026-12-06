//! The lock of remote repositories: the `<owner>/<repo>@<ref>` grammar (`refs`), `<home>/lock.yaml` (`file`), the
//! cache of locked commits under `<home>/cache/` (`cache`), the `git` processes that resolve a ref and fill the
//! cache (`fetch`), and locking one ref with no option (`plain`).

pub mod cache;
pub mod fetch;
pub mod file;
pub mod plain;
pub mod refs;
