//! Writes the TypeScript shapes of the WASM facade's JSON payloads
//! (packages/editor/src/wasmPayloads.d.ts) from the Rust types themselves, so the desktop
//! page cannot drift from them. `just editor-payload-types` regenerates the file;
//! `wasm_payload_types_are_current` fails when it is stale.
use crate::host::ToolbarManifest;
use crate::*;
use std::path::PathBuf;

const UPDATE_ENV: &str = "FUTO_UPDATE_EDITOR_PAYLOAD_TYPES";

fn render() -> String {
    use specta::TypeCollection;

    let types = TypeCollection::default()
        .register::<Affinity>()
        .register::<Applied>()
        .register::<AtomDescription>()
        .register::<BlockCommand>()
        .register::<BlockDescription>()
        .register::<CodeBlockDescription>()
        .register::<CodeBlockHeader>()
        .register::<CodeLineDescription>()
        .register::<Composition>()
        .register::<Correspondence>()
        .register::<DisplayRange>()
        .register::<DisplayUtf16Range>()
        .register::<FindReport>()
        .register::<FindScanRequest>()
        .register::<FindScanResult>()
        .register::<HostAck>()
        .register::<HostError>()
        .register::<HostRequest>()
        .register::<HostSnapshot>()
        .register::<ImageDescription>()
        .register::<InlineFormat>()
        .register::<InputAction>()
        .register::<LinkDescription>()
        .register::<ListDescription>()
        .register::<NoteIdChange>()
        .register::<ParagraphKey>()
        .register::<PortableStatus>()
        .register::<ProjectionSlice>()
        .register::<RelinkOffer>()
        .register::<SelectionChange>()
        .register::<SemanticRun>()
        .register::<SourceRange>()
        .register::<TableCommand>()
        .register::<TableControls>()
        .register::<TableDescription>()
        .register::<TableKey>()
        .register::<PortableTableStep>()
        .register::<ToolbarCommand>()
        .register::<ToolbarManifest>()
        .register::<ToolbarState>()
        .register::<ViewChange>()
        .register::<WikilinkCandidate>()
        .register::<WikilinkCompletion>();
    export(types)
}

fn export(mut types: specta::TypeCollection) -> String {
    use specta_typescript::{BigIntExportBehavior, Typescript};

    // Payloads leave Rust: describe what serializing them writes. specta-serde marks a
    // `#[serde(default)]` field optional (it may be absent when read back), but serializing
    // always writes it, so only `skip_serializing_if` leaves a field optional here.
    specta_serde::apply(&mut types, specta_serde::SerdeMode::Serialize)
        .expect("apply serde attributes");
    types.iter_mut(|named| written_fields_are_required(named.ty_mut()));

    let mut exporter: specta_typescript::Exporter = Typescript::default()
        // The facade's integers are JS-safe (`validate_wire` refuses larger ones) and cross as
        // JSON numbers; u64 parameters are `bigint` only at the method call boundary.
        .bigint(BigIntExportBehavior::Number)
        .header(
            "// GENERATED FILE — DO NOT EDIT.\n// The JSON payloads of the editor engine's WASM facade (crates/futo-notes-editor/src/wasm*.rs),\n// written from the Rust types by crates/futo-notes-editor/src/wasm_payload_types.rs.\n// Regenerate: `just editor-payload-types`.\n",
        )
        .into();
    // Serde attributes were applied above.
    exporter.serde = None;
    exporter
        .export(&types)
        .expect("export the WASM payload types to TypeScript")
}

fn written_fields_are_required(ty: &mut specta::datatype::DataType) {
    use specta::datatype::{DataType, Field, Fields};
    fn field(field: &mut Field) {
        let skip = skip_serializing_if(field);
        let skipped_when_empty = skip.is_some();
        let skipped_when_none = skip == Some("Option::is_none");
        if field.optional() && !skipped_when_empty {
            field.set_optional(false);
        }
        if let Some(ty) = field.ty_mut() {
            // An `Option` skipped when `None` is absent, never `null`.
            if skipped_when_none {
                if let DataType::Nullable(inner) = ty {
                    *ty = (**inner).clone();
                }
            }
            written_fields_are_required(ty);
        }
    }
    fn fields(fields: &mut Fields) {
        match fields {
            Fields::Unit => {}
            Fields::Unnamed(unnamed) => unnamed.fields_mut().iter_mut().for_each(field),
            Fields::Named(named) => named.fields_mut().iter_mut().for_each(|(_, f)| field(f)),
        }
    }
    match ty {
        DataType::Struct(s) => fields(s.fields_mut()),
        DataType::Enum(e) => e
            .variants_mut()
            .iter_mut()
            .for_each(|(_, v)| fields(v.fields_mut())),
        DataType::Nullable(inner) => written_fields_are_required(inner),
        _ => {}
    }
}

/// The field's `#[serde(skip_serializing_if = "…")]` predicate, read from the attribute's
/// structure (never its text, which also holds the doc comments).
fn skip_serializing_if(field: &specta::datatype::Field) -> Option<&str> {
    use specta::datatype::{RuntimeLiteral, RuntimeMeta, RuntimeNestedMeta, RuntimeValue};
    field
        .attributes()
        .iter()
        .filter(|attribute| attribute.path == "serde")
        .filter_map(|attribute| match &attribute.kind {
            RuntimeMeta::List(items) => Some(items),
            _ => None,
        })
        .flatten()
        .find_map(|item| match item {
            RuntimeNestedMeta::Meta(RuntimeMeta::NameValue {
                key,
                value: RuntimeValue::Literal(RuntimeLiteral::Str(predicate)),
            }) if key == "skip_serializing_if" => Some(predicate.as_str()),
            _ => None,
        })
}

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/editor/src/wasmPayloads.d.ts")
}

#[test]
fn wasm_payload_types_are_current() {
    let generated = render();
    if std::env::var_os(UPDATE_ENV).is_some() {
        std::fs::write(path(), generated).expect("write wasmPayloads.d.ts");
        return;
    }
    // A Windows checkout may hold the file with CRLF endings.
    let current = std::fs::read_to_string(path())
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        current == generated,
        "{} is stale; run `just editor-payload-types`",
        path().display()
    );
}

#[test]
fn only_a_field_skipped_when_none_drops_null() {
    #[derive(serde::Serialize, specta::Type)]
    struct Probe {
        #[serde(skip_serializing_if = "Option::is_none")]
        absent_when_none: Option<String>,
        /// Not `Option::is_none`: this one writes `null`.
        #[serde(skip_serializing_if = "Option::is_some")]
        null_when_none: Option<String>,
        #[serde(default)]
        always_written: Option<String>,
    }
    let generated = export(specta::TypeCollection::default().register::<Probe>());
    assert!(
        generated.contains("absent_when_none?: string,"),
        "{generated}"
    );
    assert!(
        generated.contains("null_when_none?: string | null,"),
        "{generated}"
    );
    assert!(
        generated.contains("always_written: string | null,"),
        "{generated}"
    );
}
