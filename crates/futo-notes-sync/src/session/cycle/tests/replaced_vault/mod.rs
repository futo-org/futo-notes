//! A vault folder replaced while the session lives: the in-memory object map
//! describes a folder that is gone, and must never turn its absence into
//! remote deletes.

use super::*;

mod missing_folder;
mod session_fixtures;
mod swapped_folder;
mod unsaved_progress;

use session_fixtures::*;
