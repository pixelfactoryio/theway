//! The lock of remote repositories: the `<owner>/<repo>@<ref>` grammar (`refs`), `<home>/lock.yaml` (`file`), the
//! cache of locked commits under `<home>/cache/` (`cache`), and the `git` processes that resolve a ref and fill the
//! cache (`fetch`).

pub mod cache;
pub mod fetch;
pub mod file;
pub mod refs;
