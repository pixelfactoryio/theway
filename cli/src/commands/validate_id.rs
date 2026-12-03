//! `theway validate-id`.

use crate::error::CliError;
use crate::ids::{series_reason, standalone_reason};
use crate::text::escaped;

/// `theway validate-id <id> [--series]`: fails with the reason when `id` breaks the verb-prefixed kebab-case grammar
/// of a change ID, or of a series member's ID with `--series`.
pub fn cmd_validate_id(id: &str, series: bool) -> Result<(), CliError> {
    let checked = if series {
        series_reason(id)
    } else {
        standalone_reason(id)
    };
    checked.map_err(|reason| {
        CliError::Message(format!("invalid change id '{}': {reason}", escaped(id)))
    })
}
