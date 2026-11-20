use std::collections::HashMap;
use std::path::Path;

use futo_notes_core::e2ee::{self, KeyMaterial};

use crate::checkpoint::{self, ConnectedState};
use crate::server::{Collection, Http, HttpClients, HttpError, StorageBroker};
use crate::sync::{ConnectInfo, SyncErrorKind};

pub(crate) fn http_error(error: HttpError) -> SyncErrorKind {
    if let Some(stop) = crate::server::AccountStop::from_error(&error) {
        return stop.into();
    }
    let status = error.status;
    let message = match status {
        Some(status) => format!("HTTP {status}: {}", error.message),
        None => error.message,
    };
    if status == Some(401) {
        SyncErrorKind::Auth(message)
    } else {
        SyncErrorKind::Http(message)
    }
}

pub(crate) fn collection_error(error: HttpError) -> SyncErrorKind {
    if error.is(404) {
        SyncErrorKind::CollectionGone(format!("HTTP 404: {}", error.message))
    } else {
        http_error(error)
    }
}

async fn create_key_material(password: &str) -> Result<KeyMaterial, SyncErrorKind> {
    let password = password.to_owned();
    let (_, material) = tokio::task::spawn_blocking(move || e2ee::wrap_vault_key(&password))
        .await
        .map_err(|error| SyncErrorKind::Crypto(error.to_string()))?
        .map_err(|error| SyncErrorKind::Crypto(error.to_string()))?;
    Ok(material)
}

async fn load_or_create_key_material(
    http: &Http,
    collection_id: &str,
    password: &str,
) -> Result<KeyMaterial, SyncErrorKind> {
    if let Some(material) = http.key(collection_id).await.map_err(collection_error)? {
        return Ok(material);
    }
    if !http
        .objects(collection_id, 0)
        .await
        .map_err(collection_error)?
        .is_empty()
    {
        return Err(SyncErrorKind::Crypto(
            "collection has objects but no key material; refusing to mint a new vault key".into(),
        ));
    }
    let fresh = create_key_material(password).await?;
    match http.put_key(collection_id, &fresh).await {
        Ok(material) => Ok(material),
        Err(error) if error.is(409) => http
            .key(collection_id)
            .await
            .map_err(collection_error)?
            .ok_or_else(|| {
                SyncErrorKind::Crypto(
                    "vault key claim conflicted but the authoritative key is missing".into(),
                )
            }),
        Err(error) => Err(collection_error(error)),
    }
}

async fn unlock_vault_key(
    password: &str,
    material: KeyMaterial,
) -> Result<[u8; 32], SyncErrorKind> {
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || e2ee::unwrap_vault_key(&password, &material))
        .await
        .map_err(|error| SyncErrorKind::Crypto(error.to_string()))?
        .map_err(|error| SyncErrorKind::Crypto(error.to_string()))
}

fn connected_state(
    root: &Path,
    server: &str,
    token: String,
    user_id: String,
    collection_id: String,
    vault_key: [u8; 32],
) -> ConnectedState {
    let credentials = ConnectedState::new(
        server.trim().trim_end_matches('/').to_owned(),
        token,
        user_id,
        collection_id,
        vault_key,
    );
    adopt_folder_checkpoint(root, credentials)
}

/// The state's credentials over exactly what the folder's own checkpoint
/// holds — what a relaunch would load, whatever this state held before.
pub(crate) fn adopt_folder_checkpoint(root: &Path, state: ConnectedState) -> ConnectedState {
    let loaded = checkpoint::load(root, &state.collection_id);
    with_folder_checkpoint(root, state, loaded)
}

/// [`adopt_folder_checkpoint`] mid-session. Reloading the same checkpoint
/// (after a failed save) keeps what the server refused as too large, or every
/// cycle would send those files again; another checkpoint is another folder.
pub(crate) fn reload_folder_checkpoint(root: &Path, state: ConnectedState) -> ConnectedState {
    let loaded = checkpoint::reload(root, &state.collection_id);
    let oversize_skip = if loaded.checkpoint == state.checkpoint {
        state.oversize_skip.clone()
    } else {
        HashMap::new()
    };
    ConnectedState {
        oversize_skip,
        ..with_folder_checkpoint(root, state, loaded)
    }
}

fn with_folder_checkpoint(
    root: &Path,
    state: ConnectedState,
    loaded: checkpoint::Loaded,
) -> ConnectedState {
    // Local renames from here on refer to this collection's checkpoint. An
    // unreadable journal is reported by the first cycle that needs it.
    let _ =
        futo_notes_core::files::rename_journal::set_rename_scope(root, Some(&state.collection_id));
    ConnectedState {
        object_map: loaded.object_map,
        pending_creates: loaded.pending_creates,
        max_version: loaded.max_version,
        pull_cursor: loaded.pull_cursor,
        oversize_skip: HashMap::new(),
        checkpoint: loaded.checkpoint,
        folders: loaded.folders,
        ..state
    }
}

fn canonical_collection_id(collections: Vec<Collection>) -> Option<String> {
    collections
        .into_iter()
        .min_by(|left, right| {
            left.created_at
                .cmp(&right.created_at)
                .then_with(|| left.id.cmp(&right.id))
        })
        .map(|collection| collection.id)
}

/// What authenticating against the server yields: who you are, which collection
/// this device syncs, and the session token — everything except the vault key.
/// Unlocking turns it into a usable session.
///
/// Password mode composes [`authenticate`] and [`unlock_with_password`] inside
/// [`connect`], so a caller never has to remember the ordering. The two verbs
/// are separate because the hosted flow authenticates once and then unlocks by
/// a different door (a recovery key or a paired device).
pub struct AuthenticatedSession {
    /// The server address exactly as the caller gave it.
    pub server_url: String,
    pub user_id: String,
    pub token: String,
    pub collection_id: String,
    pub auth_mode: String,
    /// The authenticated client this session was born with. Kept so unlocking
    /// reuses the same connection pool instead of opening a second one.
    http: Http,
}

/// Logs in and resolves the collection to sync, creating one if the account has
/// none. Produces no vault key: the notes stay locked until [`unlock_with_password`].
pub(crate) async fn authenticate(
    clients: &HttpClients,
    server: &str,
    password: &str,
) -> Result<AuthenticatedSession, SyncErrorKind> {
    let anonymous = clients.for_base(server).map_err(http_error)?;
    let auth_mode = anonymous.auth_mode().await.map_err(http_error)?;
    let (user_id, token) = anonymous
        .login(&auth_mode, password)
        .await
        .map_err(|error| SyncErrorKind::Auth(error.to_string()))?;
    let http = anonymous.token(token.clone());
    let collection_id = match canonical_collection_id(http.collections().await.map_err(http_error)?)
    {
        Some(id) => id,
        None => {
            http.create_collection().await.map_err(http_error)?;
            canonical_collection_id(http.collections().await.map_err(http_error)?).ok_or_else(
                || SyncErrorKind::Http("server returned no collection after creation".into()),
            )?
        }
    };
    Ok(AuthenticatedSession {
        server_url: server.to_owned(),
        user_id,
        token,
        collection_id,
        auth_mode,
        http,
    })
}

/// Derives the vault key for an authenticated session from the vault password.
/// A collection with no key material yet and no objects gets one minted here —
/// that is how a fresh password-mode vault is born.
pub(crate) async fn unlock_with_password(
    session: &AuthenticatedSession,
    password: &str,
) -> Result<[u8; 32], SyncErrorKind> {
    let material =
        load_or_create_key_material(&session.http, &session.collection_id, password).await?;
    unlock_vault_key(password, material).await
}

pub(crate) async fn connect(
    clients: &HttpClients,
    root: &Path,
    server: &str,
    password: &str,
) -> Result<(ConnectedState, ConnectInfo), SyncErrorKind> {
    let session = authenticate(clients, server, password).await?;
    let vault_key = unlock_with_password(&session, password).await?;
    let mut state = connected_state(
        root,
        &session.server_url,
        session.token.clone(),
        session.user_id.clone(),
        session.collection_id.clone(),
        vault_key,
    );
    checkpoint::save(root, &mut state).map_err(SyncErrorKind::Io)?;
    Ok((
        state,
        ConnectInfo {
            user_id: session.user_id,
            collection_id: session.collection_id,
            token: session.token,
            auth_mode: session.auth_mode,
        },
    ))
}

/// Builds a session from secrets a hosted setup already holds.
///
/// Nothing is fetched and nothing is derived: the hosted wizard has already
/// signed in, resolved the collection, and unwrapped the vault key by whichever
/// door the person used, so the only thing left is to hand those facts to the
/// sync engine. That is why this is the one connect with no password and no
/// network — a hosted device set up by password, by recovery key, or by a
/// paired device reaches here identically (ADR 0003, decision 4).
///
/// A server that keeps blobs in a region gets its storage broker here, over
/// the device's secret store; the first blob a cycle moves is what exchanges
/// the stored refresh token, so this stays free of the network too.
pub(crate) fn hosted(
    clients: &HttpClients,
    root: &Path,
    credentials: crate::HostedCredentials,
) -> Result<ConnectedState, SyncErrorKind> {
    let crate::HostedCredentials {
        server_url,
        token,
        user_id,
        collection_id,
        vault_key,
        regional_storage,
    } = credentials;
    let mut state = connected_state(root, &server_url, token, user_id, collection_id, vault_key);
    state.storage = regional_storage
        .map(|secrets| StorageBroker::new(&server_url, clients.clone(), secrets, root));
    checkpoint::save(root, &mut state).map_err(SyncErrorKind::Io)?;
    Ok(state)
}

pub(crate) async fn resume(
    clients: &HttpClients,
    root: &Path,
    server: &str,
    token: &str,
    user_id: &str,
    collection_id: &str,
    password: &str,
) -> Result<ConnectedState, SyncErrorKind> {
    let http = clients.for_base(server).map_err(http_error)?.token(token);
    let material = http
        .key(collection_id)
        .await
        .map_err(collection_error)?
        .ok_or_else(|| SyncErrorKind::Crypto("vault key material missing on server".into()))?;
    let vault_key = unlock_vault_key(password, material).await?;
    Ok(connected_state(
        root,
        server,
        token.to_owned(),
        user_id.to_owned(),
        collection_id.to_owned(),
        vault_key,
    ))
}

pub(crate) fn client(clients: &HttpClients, state: &ConnectedState) -> Result<Http, SyncErrorKind> {
    Ok(clients
        .for_base(&state.base_url)
        .map_err(http_error)?
        .token(state.token.clone())
        .storage(state.storage.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unauthorized_collection_request_preserves_status_and_auth_kind() {
        let error = collection_error(HttpError {
            purge_at: None,
            code: None,
            status: Some(401),
            message: "session expired or invalid".into(),
        });

        assert!(matches!(error, SyncErrorKind::Auth(_)));
        assert_eq!(error.to_string(), "HTTP 401: session expired or invalid");
    }

    #[test]
    fn canonical_collection_prefers_earliest_creation_then_id() {
        let collections = vec![
            Collection {
                id: "later".into(),
                created_at: "2026-07-24T14:30:40.500Z".into(),
            },
            Collection {
                id: "second-at-same-time".into(),
                created_at: "2026-07-24T14:30:40.400Z".into(),
            },
            Collection {
                id: "first-at-same-time".into(),
                created_at: "2026-07-24T14:30:40.400Z".into(),
            },
        ];

        assert_eq!(
            canonical_collection_id(collections).as_deref(),
            Some("first-at-same-time")
        );
    }

    #[test]
    fn canonical_collection_rejects_an_empty_list() {
        assert_eq!(canonical_collection_id(Vec::new()), None);
    }
}
