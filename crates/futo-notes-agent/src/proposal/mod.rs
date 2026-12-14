use futo_notes_model::split_id;
use futo_notes_store::MutationResult;
use serde::{Deserialize, Serialize};

use crate::{OperationKind, OperationView, ProposalView, UndoReport};

mod apply;
mod diff;
mod recover;
mod validate;

pub(crate) use apply::{apply, undo, update_seen};
pub(crate) use recover::recover;
pub(crate) use validate::validate;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Proposal {
    pub id: String,
    pub summary: String,
    pub ops: Vec<Operation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Operation {
    Create {
        id: String,
        content: String,
    },
    Edit {
        id: String,
        before: String,
        after: String,
    },
    Delete {
        id: String,
        before: String,
    },
    /// `before`: the note's text when proposed (None in a conversation saved before it
    /// was recorded). The apply is refused if the text changed since.
    Rename {
        from: String,
        to: String,
        #[serde(default)]
        before: Option<String>,
    },
    Move {
        from: String,
        to: String,
        #[serde(default)]
        before: Option<String>,
    },
}

impl Operation {
    /// The model's name for the op, as used in tool results.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Create { .. } => "create",
            Self::Edit { .. } => "edit",
            Self::Delete { .. } => "delete",
            Self::Rename { .. } => "rename",
            Self::Move { .. } => "move",
        }
    }

    /// The note the op names: the new id for Create, the source id otherwise.
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Create { id, .. } | Self::Edit { id, .. } | Self::Delete { id, .. } => id,
            Self::Rename { from, .. } | Self::Move { from, .. } => from,
        }
    }
}

/// What undo needs: one step per applied operation, in apply order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct UndoRecord {
    pub summary: String,
    pub steps: Vec<UndoStep>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub(crate) enum UndoStep {
    Created {
        id: String,
        after: String,
    },
    Edited {
        id: String,
        before: String,
        after: String,
    },
    Deleted {
        id: String,
        before: String,
    },
    /// `before`/`after`: the moved note's own text either side (a link to itself is
    /// rewritten too); `before` is None in a record saved before it was kept.
    /// `relinked`: the other notes whose backlinks the rename rewrote, exactly.
    Renamed {
        from: String,
        to: String,
        after: String,
        #[serde(default)]
        before: Option<String>,
        #[serde(default)]
        relinked: Vec<Relinked>,
    },
}

/// A note whose backlinks a rename rewrote, by its id after the rename.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Relinked {
    pub id: String,
    pub before: String,
    pub after: String,
}

impl Proposal {
    pub(crate) fn view(&self) -> ProposalView {
        ProposalView {
            id: self.id.clone(),
            summary: self.summary.clone(),
            operations: self.ops.iter().map(operation_view).collect(),
        }
    }
}

fn operation_view(op: &Operation) -> OperationView {
    let (folder, title) = split_id(op.id());
    let mut view = OperationView {
        kind: OperationKind::Create,
        id: op.id().to_owned(),
        title,
        folder,
        new_title: None,
        new_folder: None,
        content: None,
        diff: Vec::new(),
    };
    match op {
        Operation::Create { content, .. } => view.content = Some(content.clone()),
        Operation::Edit { before, after, .. } => {
            view.kind = OperationKind::Edit;
            view.diff = diff::lines(before, after);
        }
        Operation::Delete { before, .. } => {
            view.kind = OperationKind::Delete;
            view.content = Some(before.clone());
        }
        Operation::Rename { to, .. } => {
            view.kind = OperationKind::Rename;
            view.new_title = Some(split_id(to).1);
        }
        Operation::Move { to, .. } => {
            view.kind = OperationKind::Move;
            view.new_folder = Some(split_id(to).0);
        }
    }
    view
}

#[derive(Serialize)]
struct Invalid<'a> {
    status: &'static str,
    errors: &'a [String],
    note: &'static str,
}

#[derive(Serialize)]
struct Rejected<'a> {
    status: &'static str,
    reason: Option<&'a str>,
    note: &'static str,
}

#[derive(Serialize)]
struct Dismissed {
    status: &'static str,
    note: &'static str,
}

pub(crate) fn invalid_result(errors: &[String]) -> String {
    to_json(&Invalid {
        status: "invalid",
        errors,
        note: "Nothing was shown to the user. Fix the operations and call propose_changes again.",
    })
}

pub(crate) fn rejected_result(reason: Option<&str>) -> String {
    to_json(&Rejected {
        status: "rejected",
        reason,
        note: "Nothing was changed. Take the reason into account; propose again or ask.",
    })
}

pub(crate) fn dismissed_result() -> String {
    to_json(&Dismissed {
        status: "dismissed",
        note: "The user stopped without deciding. Nothing was changed.",
    })
}

pub(super) fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|error| format!("{{\"error\":\"{error}\"}}"))
}

pub(crate) struct Applied {
    pub mutations: Vec<MutationResult>,
    pub undo: UndoRecord,
    pub applied: u32,
    pub total: u32,
    pub failure: Option<String>,
    pub tool_result: String,
}

pub(crate) struct Undone {
    pub report: UndoReport,
    pub model_note: String,
    pub forget: Vec<String>,
}
