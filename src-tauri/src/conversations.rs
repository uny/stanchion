//! The conversations the shell holds, and the commands the WebView drives them with.
//!
//! One `Arc<dyn Session>` per open conversation, under one lock, and the gate they all
//! share. The commands are thin: each one that drives a conversation names it, hands the
//! call to the core on a blocking thread — a spawn and a write to a process's stdin both
//! block, and a synchronous command would block the main thread with them — and returns
//! what the core said. Nothing here takes or relays an approval decision; the presenter is the gate's
//! ([`crate::presenter::NativeAlert`]), and the WebView learns of a request and of its
//! answer only as `ApprovalRequested` and `ApprovalResolved`. A request over the alert's
//! byte bound is refused before anyone is told of it, and reaches the WebView as a
//! `Diagnostic` and the CLI's own error `ToolResult`; one under it that the laid-out alert
//! finds too tall has already been announced, so it resolves refused and is followed by
//! that `Diagnostic`.
//!
//! Resume: a `SessionId` reaches the WebView in `SessionOpened`, and the WebView asks for
//! a resume by the conversation it was opened in; the shell resumes the session that
//! conversation's sink recorded, with the account and workspace root it was created
//! under, never ones the WebView names. Only an attachment that has reported `Exited`
//! is resumed, and one resume at a time per conversation, so the events of two
//! attachments never interleave on one channel. Sessions are held for the process's
//! life only; a store that survives it is later work (#46).
//!
//! Quit: [`Conversations::shut_down`] runs as the application exits and terminates every
//! open conversation, which ends the tools each CLI started as well as the CLI (the
//! core's `terminate`). Measured before it existed: an approved command ran to its end
//! after the application had quit. Once it has begun, a start or a resume still in
//! flight terminates what it spawned instead of registering it.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use stanchion_core::backend::claude_code::ClaudeCode;
use stanchion_core::backend::{
    AccountId, ConversationId, CredentialOwner, Resume, RunBackend, Session, Start, UserInput,
};
use stanchion_core::consent::Consent;
use tauri::ipc::Channel;

use crate::events::{ChannelSink, ConversationEvent};

/// Why a command could not do what was asked, as the WebView receives it: core-generated
/// text, never a process's own output unescaped.
pub type CommandError = String;

pub struct Conversations {
    backend: Result<ClaudeCode, String>,
    gate: Arc<Consent>,
    next: AtomicU64,
    open: Mutex<HashMap<u64, Open>>,
    /// Set under the `open` lock by `shut_down`; read under it by whatever registers.
    shutting_down: AtomicBool,
}

struct Open {
    account: AccountId,
    session: Arc<dyn Session>,
    /// The sink of the current attachment: it holds the session id and whether the
    /// attachment has ended.
    sink: Arc<ChannelSink>,
    /// Held for the length of a resume, so two cannot race to replace the attachment.
    resuming: Arc<Mutex<()>>,
}

impl Conversations {
    pub fn new(backend: Result<ClaudeCode, String>, gate: Arc<Consent>) -> Self {
        Conversations {
            backend,
            gate,
            next: AtomicU64::new(1),
            open: Mutex::new(HashMap::new()),
            shutting_down: AtomicBool::new(false),
        }
    }

    fn backend(&self) -> Result<&ClaudeCode, CommandError> {
        self.backend
            .as_ref()
            .map_err(|why| format!("the Claude Code backend is not available: {why}"))
    }

    fn open(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Open>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Terminates every open conversation, and every one a start or resume registers from
    /// now on. Returns once each terminate has sent its signals; it does not wait for
    /// `Exited`, which the event loop that is ending would deliver.
    pub fn shut_down(&self) {
        let sessions: Vec<Arc<dyn Session>> = {
            let open = self.open();
            self.shutting_down.store(true, Ordering::SeqCst);
            open.values().map(|o| o.session.clone()).collect()
        };
        for session in sessions {
            let _ = session.terminate();
        }
    }

    /// Refused once `shut_down` has begun: the session just spawned is terminated rather
    /// than left running past the application's exit. Takes the `open` map to show the
    /// caller holds its lock, which is what orders this check against `shut_down`.
    fn refuse_if_shutting_down(
        &self,
        _open: &HashMap<u64, Open>,
        session: &dyn Session,
    ) -> Result<(), CommandError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            let _ = session.terminate();
            return Err("stanchion is quitting".into());
        }
        Ok(())
    }

    /// Terminates the conversation whose attachment is waiting on `invocation`: Cmd-. on
    /// the alert showing it. An invocation no open conversation is waiting on — one already
    /// resolved, or asked by something else — terminates nothing.
    pub fn terminate_waiting_on(&self, invocation: u64) {
        let session = self
            .open()
            .values()
            .find(|o| o.sink.is_pending(invocation))
            .map(|o| o.session.clone());
        if let Some(session) = session {
            let _ = session.terminate();
        }
    }

    fn session(&self, conversation: u64) -> Result<Arc<dyn Session>, CommandError> {
        self.open()
            .get(&conversation)
            .map(|o| o.session.clone())
            .ok_or_else(|| format!("no conversation {conversation}"))
    }
}

/// The reason the backend could not be built, or nothing. Shown by the WebView at
/// startup, since a missing `claude` is the first thing a user needs to know.
#[tauri::command]
pub fn backend_status(state: tauri::State<'_, Arc<Conversations>>) -> Option<String> {
    state.backend.as_ref().err().cloned()
}

/// One account as the WebView shows it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct AccountRef {
    pub id: String,
    pub backend: &'static str,
    pub credential_owner: &'static str,
    /// Conversations attached under it now, all of them: one subscription carrying several
    /// is something the user is shown, not something hidden (#45).
    pub open_runs: usize,
}

/// Every account the backend has, with who owns its credential. `running` is the account
/// of each attached conversation.
fn account_rows(
    backend: &dyn RunBackend,
    accounts: Vec<AccountId>,
    running: impl IntoIterator<Item = AccountId>,
) -> Vec<AccountRef> {
    let mut runs: BTreeMap<String, usize> = accounts.into_iter().map(|a| (a.0, 0)).collect();
    // An account that is running is shown even if its directory has gone from under it.
    for account in running {
        *runs.entry(account.0).or_default() += 1;
    }
    let credential_owner = match backend.capabilities().credential_owner {
        CredentialOwner::Core => "core",
        CredentialOwner::Cli => "cli",
    };
    runs.into_iter()
        .map(|(id, open_runs)| AccountRef {
            id,
            backend: backend.kind().label(),
            credential_owner,
            open_runs,
        })
        .collect()
}

/// The accounts, for the user to see and pick from. Read-only, and names only: nothing
/// about an account's sign-in is known here or reported.
#[tauri::command]
pub async fn list_accounts(
    state: tauri::State<'_, Arc<Conversations>>,
) -> Result<Vec<AccountRef>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let backend = state.backend()?;
        let accounts = backend.accounts().map_err(|e| e.to_string())?;
        let running: Vec<AccountId> = state
            .open()
            .values()
            .filter(|o| !o.sink.exited())
            .map(|o| o.account.clone())
            .collect();
        Ok(account_rows(backend, accounts, running))
    })
    .await
    .map_err(|e| format!("command thread: {e}"))?
}

/// Opens a conversation under `account` in `workspace_root`. Returns its id once the
/// process is up; the session id follows on the channel.
#[tauri::command]
pub async fn start_conversation(
    state: tauri::State<'_, Arc<Conversations>>,
    account: String,
    workspace_root: String,
    channel: Channel<ConversationEvent>,
) -> Result<u64, CommandError> {
    if account.is_empty() {
        return Err("an account name is required".into());
    }
    let state = Arc::clone(&state);
    let account = AccountId(account);
    tauri::async_runtime::spawn_blocking(move || {
        let backend = state.backend()?;
        let conversation = state.next.fetch_add(1, Ordering::SeqCst);
        let sink = ChannelSink::new(ConversationId(conversation), channel);
        let session = backend
            .start(Start {
                conversation: ConversationId(conversation),
                account: account.clone(),
                workspace_root: PathBuf::from(workspace_root),
                gate: state.gate.clone(),
                events: sink.clone(),
            })
            .map_err(|e| e.to_string())?;
        let mut open = state.open();
        state.refuse_if_shutting_down(&open, session.as_ref())?;
        open.insert(
            conversation,
            Open {
                account,
                session: Arc::from(session),
                sink,
                resuming: Arc::new(Mutex::new(())),
            },
        );
        Ok(conversation)
    })
    .await
    .map_err(|e| format!("command thread: {e}"))?
}

#[tauri::command]
pub async fn send_input(
    state: tauri::State<'_, Arc<Conversations>>,
    conversation: u64,
    text: String,
) -> Result<u64, CommandError> {
    let session = state.session(conversation)?;
    tauri::async_runtime::spawn_blocking(move || {
        session
            .send(UserInput { text })
            .map(|turn| turn.raw())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("command thread: {e}"))?
}

#[tauri::command]
pub async fn interrupt_conversation(
    state: tauri::State<'_, Arc<Conversations>>,
    conversation: u64,
) -> Result<(), CommandError> {
    let session = state.session(conversation)?;
    tauri::async_runtime::spawn_blocking(move || session.interrupt().map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("command thread: {e}"))?
}

/// Ends the attachment. The conversation stays open with its session id, so it can be
/// resumed; `Exited` arrives on its channel.
#[tauri::command]
pub async fn terminate_conversation(
    state: tauri::State<'_, Arc<Conversations>>,
    conversation: u64,
) -> Result<(), CommandError> {
    let session = state.session(conversation)?;
    tauri::async_runtime::spawn_blocking(move || session.terminate().map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("command thread: {e}"))?
}

/// Reattaches to the session this conversation reported, on the same channel, once the
/// attachment before it has reported `Exited`. The account and workspace root are the
/// stored session's; nothing from the WebView names either.
#[tauri::command]
pub async fn resume_conversation(
    state: tauri::State<'_, Arc<Conversations>>,
    conversation: u64,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let backend = state.backend()?;
        let (resuming, previous) = {
            let open = state.open();
            let open = open
                .get(&conversation)
                .ok_or_else(|| format!("no conversation {conversation}"))?;
            (open.resuming.clone(), open.sink.clone())
        };
        // One resume at a time: the checks below are against the attachment that is
        // current while this lock is held, and the replacement happens under it.
        let _resuming = resuming.lock().unwrap_or_else(|e| e.into_inner());
        let current = state
            .open()
            .get(&conversation)
            .map(|o| o.sink.clone())
            .ok_or_else(|| format!("no conversation {conversation}"))?;
        if !Arc::ptr_eq(&current, &previous) {
            return Err("this conversation was just resumed".into());
        }
        if !current.exited() {
            return Err("this conversation is still attached; terminate it first".into());
        }
        let id = current
            .session()
            .ok_or_else(|| "this conversation has no session id to resume".to_string())?;
        let sink = ChannelSink::new(ConversationId(conversation), current.channel().clone());
        let session = backend
            .resume(Resume {
                conversation: ConversationId(conversation),
                session: id,
                gate: state.gate.clone(),
                events: sink.clone(),
            })
            .map_err(|e| e.to_string())?;
        let mut open = state.open();
        state.refuse_if_shutting_down(&open, session.as_ref())?;
        if let Some(open) = open.get_mut(&conversation) {
            open.session = Arc::from(session);
            open.sink = sink;
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("command thread: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use stanchion_core::backend::claude_code::{ConfigRoot, SocketDir};

    #[test]
    fn an_account_shows_its_credential_owner_and_every_open_run() {
        let base = std::env::temp_dir().join(format!("stanchion-accounts-{}", std::process::id()));
        let backend = ClaudeCode::new(
            "/nonexistent/claude",
            ConfigRoot::new(base.join("cfg")).unwrap(),
            "/nonexistent/helper",
            SocketDir::new(base.join("s")).unwrap(),
        );
        let account = |name: &str| AccountId(name.into());
        let rows = account_rows(
            &backend,
            vec![account("alice"), account("bob")],
            [account("bob"), account("carol"), account("bob")],
        );
        let _ = std::fs::remove_dir_all(&base);

        let row = |id: &str, open_runs| AccountRef {
            id: id.into(),
            backend: "claude-code",
            credential_owner: "cli",
            open_runs,
        };
        assert_eq!(rows, [row("alice", 0), row("bob", 2), row("carol", 1)]);
        // The shape `AccountRef` in `src/ui/events.ts` reads.
        assert_eq!(
            serde_json::to_value(&rows[1]).unwrap(),
            serde_json::json!({
                "id": "bob",
                "backend": "claude-code",
                "credential_owner": "cli",
                "open_runs": 2,
            })
        );
    }
}
