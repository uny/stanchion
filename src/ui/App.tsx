import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { AccountRef, ConversationEvent, EventRef } from "./events";
import { describe } from "./events";

/**
 * The least UI that exercises the Claude Code backend from the shell: open a conversation
 * under an account name in a workspace, send input, watch every event the backend
 * reports, interrupt, terminate, resume. Two conversations side by side is the point
 * (#46). Nothing here answers an approval; the dialog is the shell's native alert, and
 * this view only reports what happened to it: an approval event when a request is shown
 * and when it is answered, or — for a request too long to show in full — a diagnostic and
 * an error tool result, preceded by a refused approval event when the alert learned that
 * only once laid out.
 */

interface Conversation {
  id: number;
  account: string;
  workspaceRoot: string;
  lines: Line[];
  exited: boolean;
  hasSession: boolean;
}

interface Line {
  key: number;
  event: EventRef;
}

let nextKey = 1;

export function App() {
  const [version, setVersion] = useState<string | null>(null);
  const [backendError, setBackendError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [account, setAccount] = useState("");
  const [workspaceRoot, setWorkspaceRoot] = useState("");
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [starting, setStarting] = useState(false);
  const [accounts, setAccounts] = useState<AccountRef[]>([]);
  // Apart from `error`, which is a command's: a list that reads again clears only its own.
  const [accountsError, setAccountsError] = useState<string | null>(null);
  const accountsRequest = useRef(0);

  useEffect(() => {
    invoke<string>("core_version")
      .then(setVersion)
      .catch((cause: unknown) => setError(String(cause)));
    invoke<string | null>("backend_status")
      .then((why) => {
        setBackendError(why);
        if (why === null) refreshAccounts();
      })
      .catch((cause: unknown) => setError(String(cause)));
  }, []);

  // A reloaded view has lost the channels that report `exited`, so the count is also read
  // again when the user comes back to the window.
  useEffect(() => {
    if (backendError !== null) return;
    const onFocus = () => refreshAccounts();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [backendError]);

  // The core's list and the shell's count: this view's conversations are lost on a reload,
  // and the runs under them are not. Only the latest answer is kept, since two may cross.
  const refreshAccounts = () => {
    const request = ++accountsRequest.current;
    invoke<AccountRef[]>("list_accounts")
      .then((rows) => {
        if (request !== accountsRequest.current) return;
        setAccounts(rows);
        setAccountsError(null);
      })
      .catch((cause: unknown) => {
        if (request === accountsRequest.current) setAccountsError(String(cause));
      });
  };

  const update = (id: number, f: (c: Conversation) => Conversation) =>
    setConversations((all) => all.map((c) => (c.id === id ? f(c) : c)));

  const start = async () => {
    if (starting) return;
    setStarting(true);
    setError(null);
    const channel = new Channel<ConversationEvent>();
    let id: number | null = null;
    const pending: EventRef[] = [];
    channel.onmessage = ({ conversation, event }) => {
      if (id === null) {
        pending.push(event);
        return;
      }
      append(conversation, event);
    };
    try {
      id = await invoke<number>("start_conversation", { account, workspaceRoot, channel });
      setConversations((all) => [
        ...all,
        { id: id!, account, workspaceRoot, lines: [], exited: false, hasSession: false },
      ]);
      for (const event of pending) append(id, event);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setStarting(false);
      // On a refusal too: the account's directory may have been made before it.
      refreshAccounts();
    }
  };

  const append = (id: number, event: EventRef) => {
    if (event.kind === "exited") refreshAccounts();
    update(id, (c) => ({
      ...c,
      lines: merge(c.lines, event),
      exited: event.kind === "exited" ? true : event.kind === "session_opened" ? false : c.exited,
      hasSession: c.hasSession || event.kind === "session_opened",
    }));
  };

  const call = async (command: string, args: Record<string, unknown>) => {
    setError(null);
    try {
      await invoke(command, args);
      return true;
    } catch (cause) {
      setError(String(cause));
      return false;
    }
  };

  return (
    <main>
      <header>
        <h1>stanchion</h1>
        <p>core {version ?? "…"}</p>
        {backendError !== null && <p role="alert">Claude Code backend unavailable: {backendError}</p>}
        {error !== null && <p role="alert">{error}</p>}
        {accountsError !== null && <p role="alert">Accounts could not be listed: {accountsError}</p>}
      </header>
      <Accounts accounts={accounts} onPick={setAccount} />
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void start();
        }}
      >
        <input
          placeholder="account (a name of your choosing)"
          value={account}
          onChange={(e) => setAccount(e.target.value)}
        />
        <input
          placeholder="workspace root (absolute path)"
          value={workspaceRoot}
          onChange={(e) => setWorkspaceRoot(e.target.value)}
        />
        <button type="submit" disabled={backendError !== null || starting || !account || !workspaceRoot}>
          Start conversation
        </button>
      </form>
      <section className="conversations">
        {conversations.map((c) => (
          <ConversationView key={c.id} conversation={c} call={call} onResumed={refreshAccounts} />
        ))}
      </section>
    </main>
  );
}

/** Every account, and for each which backend it is on and who owns its credential (#45). */
function Accounts({ accounts, onPick }: { accounts: AccountRef[]; onPick: (id: string) => void }) {
  if (accounts.length === 0) return null;
  return (
    <div className="accounts">
      <table>
        <caption>Accounts</caption>
        <thead>
          <tr>
            <th scope="col">Account</th>
            <th scope="col">Backend</th>
            <th scope="col">Credential owned by</th>
            <th scope="col">Open runs</th>
            <th scope="col" />
          </tr>
        </thead>
        <tbody>
          {accounts.map((a) => (
            <tr key={`${a.backend}/${a.id}`}>
              <th scope="row">{a.id}</th>
              <td>{a.backend}</td>
              <td>{a.credential_owner === "cli" ? `the ${a.backend} CLI, not stanchion` : "stanchion"}</td>
              <td>{a.open_runs}</td>
              <td>
                <button type="button" onClick={() => onPick(a.id)} aria-label={`Use account ${a.id}`}>
                  Use
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * A message's partial deltas are one line that grows, and the complete message replaces
 * it where it stands — the message's tool calls arrive between the two. Every other event
 * is a line of its own.
 */
function merge(lines: Line[], event: EventRef): Line[] {
  if (event.kind === "message_partial" || (event.kind === "message_complete" && event.message.role === "assistant")) {
    let at = lines.length - 1;
    for (; at >= 0; at--) {
      const e = lines[at].event;
      if ((e.kind === "message_partial" || e.kind === "message_complete") && e.turn === event.turn) break;
    }
    const open = at >= 0 ? lines[at] : undefined;
    if (open?.event.kind === "message_partial") {
      const merged: EventRef =
        event.kind === "message_partial" ? { ...event, text: open.event.text + event.text } : event;
      return lines.map((l, i) => (i === at ? { key: l.key, event: merged } : l));
    }
  }
  return [...lines, { key: nextKey++, event }];
}

function ConversationView({
  conversation: c,
  call,
  onResumed,
}: {
  conversation: Conversation;
  call: (command: string, args: Record<string, unknown>) => Promise<boolean>;
  onResumed: () => void;
}) {
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  return (
    <article>
      <h2>
        #{c.id} · {c.account}
      </h2>
      <p className="path">{c.workspaceRoot}</p>
      <ol className="transcript">
        {c.lines.map((l) => (
          <li key={l.key} className={l.event.kind}>
            {describe(l.event)}
          </li>
        ))}
      </ol>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!text || sending) return;
          // Cleared only once the core took it: a `Busy` refusal keeps the draft.
          setSending(true);
          void call("send_input", { conversation: c.id, text }).then((sent) => {
            setSending(false);
            if (sent) setText((current) => (current === text ? "" : current));
          });
        }}
      >
        <input value={text} onChange={(e) => setText(e.target.value)} disabled={c.exited} placeholder="say something" />
        <button type="submit" disabled={c.exited || sending}>
          Send
        </button>
        <button type="button" onClick={() => void call("interrupt_conversation", { conversation: c.id })} disabled={c.exited}>
          Interrupt
        </button>
        <button type="button" onClick={() => void call("terminate_conversation", { conversation: c.id })} disabled={c.exited}>
          Terminate
        </button>
        <button
          type="button"
          onClick={() => void call("resume_conversation", { conversation: c.id }).then(onResumed)}
          disabled={!c.exited || !c.hasSession}
        >
          Resume
        </button>
      </form>
    </article>
  );
}
