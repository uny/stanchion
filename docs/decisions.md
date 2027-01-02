# Decisions

Why the project is shaped the way it is. Each entry records what was chosen, what it rules
out, and what was rejected — so a later session, or a later machine, does not silently
re-litigate a settled question or retry a known dead end.

Add to this file when a decision would otherwise survive only in someone's memory.

## Build an agentic coding client, not a chat client

Chat clients for custom gateways are a solved and crowded space: LibreChat, Cherry Studio,
Witsy, 5ire and Open WebUI are all free, mature, and point at a custom base URL. There is no
defensible reason to add another.

The gap is one layer up — though not where this entry originally put it. "Agentic coding
clients are tuned for a single vendor's model family" was re-checked and is false as a
description of the field: Goose, OpenCode and Continue are all provider-agnostic, and some
already authenticate without a static key for the providers they implement first-hand. What
none of them offers is that credential lifecycle against a *generic* OpenAI-compatible
endpoint, and that is the actual gap. Prompts, tool schemas and malformed-output recovery do
still differ by family and one harness still has to absorb that — but that is how this client
is built, not why it exists. See `README.md`.

**Rules out:** competing on chat UX, conversation features, or breadth of provider support —
and equally, resting the case for this project on model-agnosticism, which is table stakes.

**Amended 2026-09-18: the vendor CLIs become first-class, and the positioning is a hypothesis
again.** The entry above located the gap in a credential lifecycle against a generic gateway.
The project now also drives the user's own Claude Code and Codex sign-ins, through those
binaries, as run backends (see "Run backends" below). That puts it in the same shape as Orca,
Conductor, Maestro and Vibe Kanban — GUIs over vendor CLI processes, some multi-account —
and Orca already runs Claude and Codex workers in one orchestration with an inbox between
them, so a client that messages between runs of different vendors is not new either. What
this project has that those do not is the native backend's credential lifecycle against a
generic endpoint, and a stated, per-backend account of what the core enforces. Whether either
is a reason to prefer it is untested. The first entry in this file is therefore a hypothesis
with a user attached, not a claim about the field, and it stays that way until something is
measured.

**Rules out, additionally:** describing inter-run messaging as a differentiator.

## Tauri 2 rather than a custom-drawn, native or JVM desktop toolkit

The reason is the platform's text-editing contract, not rendering.

This application is mostly a long editable transcript, and on macOS an editable field is
expected to honour a long tail of behaviour: Cmd+Delete, Option+Delete, Ctrl+A/E/K,
dictionary lookup, spell check, the emoji picker, Services. No single feature request covers
that tail, but users feel every gap in it. A system WebView inherits the whole contract. A
toolkit that draws its own text widgets reimplements it one key at a time.

That was read out of the source rather than assumed. In `iced_widget` 0.14.0-0.14.2
(`widget/src/text_editor.rs` upstream; `iced_widget/src/text_editor.rs` in the crates.io
layout), line 1211 maps `Key::Named(Backspace)` without consulting modifiers, so Cmd+Delete
and Option+Delete both collapse into deleting a single character. Seventeen lines below, at
1228-1242, the arrow keys *do* branch on `macos_command()` and `jump()` — so the gap is
missing work rather than a design stance, and the extent of what else is missing is not
knowable without auditing the whole widget. The line numbers are identical in all three
published 0.14.x releases; 0.14.2 is the latest.

**What that evidence does and does not cover.** It covers toolkits that draw their own text
widgets: `iced` renders through `wgpu`/`tiny-skia` and never touches `NSTextView`. It says
nothing about a native-widget toolkit — AppKit and SwiftUI inherit the same editing contract
a WebView does, and for the same reason. The measurement is also macOS-only; no equivalent
was taken on Windows or Linux.

**The constraint that closes that gap: stanchion is cross-platform by default.** macOS may
lead where leading costs nothing, but a frontend that cannot follow to Windows and Linux is
out. That, not the measurement above, is what rules out an AppKit/SwiftUI frontend: it
inherits the macOS editing contract as well as a WebView does, and inherits nothing anywhere
else. The macOS-only measurement is still enough, but because of the constraint rather than
anything measured about WebViews elsewhere: a frontend that fails the editing contract on
any one required platform is disqualified, so one platform suffices to disqualify. What a
system WebView inherits on Windows and Linux was not measured here.

Secondary, and untested: selection that runs in one pass across heterogeneous content —
prose, code and diff hunks in the same transcript. Recorded as a hypothesis, not a reason.

Compose Multiplatform was evaluated and rejected: the JVM has no built-in web engine, the
de-facto embedding library's CEF backend has had maintenance discontinued, and an official
WebView component remains an open feature request. Those three grounds are all about
embedding a web engine, which this entry no longer treats as the deciding factor, and
they are unpinned — no library named, no dates, no link — and were not re-checked here.
**So Compose's rejection currently rests on nothing this entry still uses.** What does
apply is the cross-platform constraint above, which Compose satisfies; the editing-contract
argument does *not* transfer to it. Compose Desktop draws its own text widgets through
Skia, but its macOS key mapping handles the case `iced` misses:
`compose-multiplatform-core`, `KeyMapping.skiko.kt:62-73`, maps `Key.Backspace` with `Meta`
to `DELETE_FROM_LINE_START` and with `Alt` to `DELETE_PREV_WORD`. **Anyone reopening Compose
should start there: the recorded grounds are stale, not the toolkit.**

**Rejected as reasons — these were believed, then re-examined, and do not support the
decision:**

- *Markdown, syntax highlighting and diff review are solved by the web and unsolved
  elsewhere.* All three are wrong about the underlying work: `pulldown-cmark`, `syntect`,
  `tree-sitter` and `similar` cover parsing, highlighting and diffing natively. They do not
  supply the review *interface* built on top of them — that cost is real, but it is ordinary
  UI work rather than something only a web stack can do.
- *Sandboxed HTML preview requires a WebView frontend.* It requires one window that can reach
  neither the core nor the network. An emptied Tauri capability does **not** supply the first
  half. It did not when this was written, because with no application permission manifest the
  ACL was skipped for application commands altogether, so an emptied capability scoped only
  the Tauri-provided ones and a locally-served window could still invoke every command the
  core registers (AGENTS.md section 5; a preview served from a non-local origin is still
  rejected). The ACL has since been switched on, and it still does not close this:
  `plugin:__TAURI_CHANNEL__|fetch` is exempt from the check unconditionally, and it drains an
  application-wide map keyed by a global counter without checking which window is asking, so a
  second window can steal a payload queued for the first by guessing a sequential id. What
  this project does about it is the #25 entry below: the preview stays outside Tauri's IPC.
  Capabilities also do not stop model-generated HTML fetching remote resources, which takes a
  restrictive CSP; `src-tauri/tauri.conf.json` does set one, but it is global rather than a
  policy for an isolated preview window. Both halves are needed and neither is in place for
  such a window. A fully native macOS application could host that one window in a
  `WKWebView`; the Windows and Linux equivalents were not investigated.
- *Long-form CJK input is a weak area outside a system WebView.* Tested against `iced` only,
  and false there: it composes inline, puts the candidate window under the caret, allows
  clause movement and resizing, and holds state over long input. The claim being retired
  was originally made about Compose Multiplatform, which was **not** re-tested — nor were
  GTK or Qt, nor any OS or IME other than the one used. So this is not a reason to choose a
  WebView, and equally not evidence that another toolkit is fine. The decision does not
  rest on it either way; a reproduction against a specific toolkit is still worth filing.

**Rules out:** sharing UI code with a mobile target, and any frontend toolkit that exists on
only one desktop platform.

## Not evaluated: Electron

Electron is the obvious alternative to Tauri, and this record has never mentioned it. That is
an omission rather than a rejection: **nothing written here rules Electron out.**

The reason the entry above gives does not distinguish it. Electron bundles Chromium, which
inherits the platform's text-editing contract for the same reason a system WebView does, and
it satisfies the cross-platform constraint as well. Neither of the two arguments this project
actually relies on separates Tauri from Electron.

Whoever closes this should measure rather than argue. The candidate discriminators, none of
them tested here:

- **Where the privileged side lives.** Tauri's is Rust, reachable from the WebView only
  through named IPC commands. Electron's is Node in the main process. Whether that is a
  material difference for a design in which credentials never leave the core, or only a
  difference of language, has not been examined.
- **Who patches the engine.** Electron ships a Chromium this project would then have to keep
  current; a system WebView is patched by the OS vendor, and in exchange varies by OS version.
- **Distribution size and memory.** The usual grounds, and the least interesting.

## The WebView is the risk; the IPC boundary is what contains it

Embedding a browser engine to get the editing contract means rendering model-produced text
inside a full browser engine. That is the cost of choosing Tauri 2 for the text-editing
contract, not a benefit of it, and the boundary is what pays it down.

The frontend is untrusted. It holds no credential, opens no socket to the gateway, and
touches no files. Every capability it has is a named IPC command the core can refuse.

**Rules out:** convenience shortcuts that let the frontend call the gateway or the
filesystem directly. Any change that widens this must say so in its pull request.

## A webview that can reach the IPC hosts only the application's own frontend (#25)

One IPC command is outside the ACL altogether. In `tauri 2.11.5` the rejection branch in
`tauri/src/webview/mod.rs` skips `plugin:__TAURI_CHANNEL__|fetch` whatever the capabilities
say and whether or not the caller's origin is local (`// TODO: Remove this special check in
v3`). A channel payload too large to be evaluated straight into the receiving webview — JSON
of 8192 bytes or more, raw bytes of 1024 or more (`tauri/src/ipc/channel.rs`) — is parked in
one application-wide map under an id from a global sequential counter, and `fetch` removes and
returns whatever sits under the id it is handed, without asking which webview is calling. The
receiver learns the id from script Tauri evaluates in it and fetches a moment later; a caller
that guesses the id first gets the payload instead.

Every `ConversationEvent` travels on such a channel (`src-tauri/src/events.rs`), and the
large ones — tool output, an approval request carrying the command or content it asks about —
are the parked ones. A theft is two things. It discloses the payload. And it stalls the
conversation: the JavaScript `Channel` in `@tauri-apps/api` delivers strictly in index order,
so once one index never arrives, every later event of that conversation, small ones included,
waits behind it for good. It is not consent forgery: an approval is answered on the native
presenter, and nothing that authorises execution crosses the IPC (*Consent is a native dialog
the core owns* below), so what the WebView loses is its record of a decision, not the
decision.

Today nothing but the intended receiver can make that call. The configuration declares one
window, `main`; no code builds another window or webview; and the main webview renders events
as text, with no link, `innerHTML`, markdown rendering or iframe through which it could
navigate or host foreign content. Script running in it already sees every event, so the
exemption grants it nothing new.

**Decision.** The property is IPC reachability, not process or window count. A webview reaches
`fetch` when Tauri's initialisation script runs in it and its configuration carries Tauri's
`ipc` scheme handler; a view Tauri does not manage has neither. So:

- **A second Tauri-managed webview** — another window, or a child webview — is a security
  change (AGENTS.md section 5) and may carry only this application's own frontend code.
  Content the core did not write — model-generated HTML, a page from the network — never
  goes into one, however empty its capability, because the ACL does not cover this command.
  Even with trusted content it is a second place where an injection drains the whole map,
  and its pull request says so. The webview a `window.open` or `target=_blank` opens counts:
  an `on_new_window` handler answering `Allow` has wry build it from a copy of the opener's
  configuration, IPC included, and one answering `Create` supplies a Tauri webview. The
  application sets no such handler, and with none wry denies the request on macOS.
- **The main webview never leaves the local origin.** Nothing in it can navigate today, but
  nothing stops a navigation either: Tauri's default handler asks plugins only, the
  application sets none, and the CSP does not govern a top-level navigation. A foreign page
  loaded there is handed even the small payloads directly, which is worse than #25. The first
  change that renders links or markup in the main webview — a markdown renderer is the likely
  one — adds a navigation handler refusing non-local origins in the same pull request.
- **No capability names a remote origin.** The exemption also skips the check that otherwise
  rejects a non-local caller, so `remote.urls` stays absent from every capability.
- **An iframe is not a sandbox for foreign content here.** Tauri injects its scripts into the
  main frame only on macOS but into subframes on Windows, and a same-origin frame reaches its
  parent's globals on any platform. Whether a frame with an opaque origin is enough has not
  been measured.
- **The sandboxed HTML preview lives outside Tauri's IPC** — a separate process, or a view
  Tauri does not manage (a plain `WKWebView` on macOS) with no script message handler or
  scheme handler that forwards into the core — in addition to the network restriction the
  Tauri entry above requires of it.

A native window or a native text view is outside the rule: #68's host window for a sheet,
and #50's presenter if it is a text view rather than a webview.

**Rejected: keeping sensitive payloads off channels while a second window exists.** What
would stay is bookkeeping — turn starts, usage counts — while messages, tool calls and their
results, and approval requests carry the user's code, a tool's arguments or its output, so
keeping those off channels means moving the conversation itself off them. And the size that
decides whether a payload is parked is an upstream constant, not a boundary this project
draws.

**Rejected: keeping every payload under the threshold** — chunking, or delivering by
evaluation through `tauri::Builder::channel_interceptor`. Chunking holds only as long as two
upstream constants do. The interceptor runs before the size check, so it does not depend on
them, but it covers only channels the frontend passed in: outside macOS ordinary command
responses may take the same parking path through `Channel::from_callback_fn`
(`tauri/src/ipc/protocol.rs`), which never consults it, and neither measure touches that.

**Rejected: carrying a patch.** A fork of Tauri's IPC to rebase on every update, for an
exposure the rule above keeps unreachable. The upstream TODO is neither a fix nor a date.

**What holds this, and what does not.** `src-tauri/src/acl.rs` asserts that the
configuration declares exactly the `main` window, so a second window added to
`tauri.conf.json` fails a test. A window or webview built in code or opened by a new-window
handler, a navigation, and the exemption itself are checked by nothing; they rest on review
under AGENTS.md section 5. Re-read the exemption and the channel's queue on any update of
`tauri`, `tauri-runtime-wry`, `wry` or `@tauri-apps/api`, which the root `Cargo.lock` and
`pnpm-lock.yaml` pin.

**Rules out:** model-generated or network content in any webview Tauri injects its IPC into;
the main webview navigating to a non-local origin; a remote-origin capability; an iframe as
the isolation boundary for foreign content; treating an emptied capability or a second window
as isolation.

## Credentials are providers with a lifecycle, not strings in a settings field

See `auth.md`. This is the single feature most responsible for the project existing.

**Rejected: reusing an existing gateway SDK's OAuth2/JWT auto-refresh.** At least one
OpenAI-compatible gateway ships exactly this, but as an SDK feature that injects headers
into its own calls. It does not act as a local proxy in front of an upstream protected
gateway, so it cannot serve a desktop client. The providers are implemented here.

**Rejected: shipping only a static-key provider and telling users to run a local
token-refreshing sidecar.** That is a real workaround and it works, but it makes the
distinguishing capability someone else's problem and leaves the product indistinguishable
from what already exists.

**Not evaluated: contributing this to an existing agent instead of building a client.** If the
credential lifecycle is the one differentiator, the fair question is why it is not a pull
request against an agent that already exists. Goose is the obvious candidate — Rust, open
source, and advertising work with any LLM across 15+ providers — so a credential provider
could plausibly live there rather than here.

Nothing was filed upstream, no maintainer was asked, and no attempt was made to size what a
provider-with-a-lifecycle would touch in someone else's codebase. One part is checkable from
outside without asking anyone, though, and it narrows the question: Goose already
authenticates some providers without a static key — a device-code flow for GitHub Copilot,
browser OAuth for ChatGPT Codex — so the upstream does model a credential as more than a
string read once at startup, at least for the providers it implements first-hand.

That does not settle it. What separates an additive change from an architectural one is
whether Goose's *generic* OpenAI-compatible provider can be pointed at the same lifecycle or
reads a static key by construction, and whether the maintainers want one that is not tied to
a first-party provider. Neither has been checked. **Still unknown — but the first half is a
morning's work: read that one provider, then ask.**

**Evaluated 2026-09-07: Orca, and the shape of the gap.** Orca is the largest adjacent tool —
an orchestrator that runs any CLI agent, each in its own git worktree. It does not call model
APIs itself; the wrapped CLI does, and each brings its own credential. For a gateway that
issues a *static* key Orca is already a substitute, reached through a custom provider on the
wrapped CLI — that last step is asserted here, not tested. What Orca's own surface has no
notion of is a credential with a lifecycle: its provider-account panel accepts vendor
subscription logins only, and first-class custom endpoints are an open request
(`stablyai/orca` #9239, filed 2026-07-17) whose stated workaround is a base URL plus a static
token pasted into a wrapper command — the same shape as the sidecar turned down above under
*"Rejected: shipping only a static-key provider"*.

**What that issue does and does not show.** It shows the static-token workaround is what
people reach for in practice. It does **not** show anyone feeling a credential-*lifecycle*
gap: the filer reports the workaround works, asks for in-panel switching and usage tracking,
and reaches Anthropic-compatible endpoints through `ANTHROPIC_BASE_URL` — a wire protocol
`architecture.md` puts outside this core. One issue carrying one comment is not evidence of
scale either; the tool's popularity is not the workaround's. So the gap this project aims at
is *adjacent to* a real complaint rather than demonstrated by it, and it is a gap in
credential lifecycle rather than in orchestration.

Both major agent CLIs already accept a credential *command* re-run on an interval: Claude
Code's `apiKeyHelper`, and Codex's `[model_providers.<id>.auth]` carrying `command` and
`refresh_interval_ms` (`codex-rs/model-provider/src/auth.rs`). This project's own `command`
provider consumes that shape; the entry below produces it.

## The credential lifecycle gets a command-line surface, but not before it exists

`crates/core` does not depend on the frontend, so a command that prints a live token for a
configured profile is a third consumer of the same core rather than a second product. Because
both agent CLIs above accept exactly that shape, the surface reaches tools this project
otherwise has no contact with — the orchestrator above included, which makes it a host rather
than a competitor. How much of the distinguishing capability actually travels that far is the
subject of the next three paragraphs, and the answer is: less than the shape suggests.

**It ships behind a provider that actually refreshes; the milestone is the consequence, not
the rule.** Until such a provider exists the command could only print a stored static key,
which is the sidecar arrangement this file rejects — except shipped by us rather than
suggested to the user. That places it in the authentication milestone, but "is it in M2?" is
not the check, because the `static` provider is M1 and a command exercised only against it
would satisfy the label while being exactly the thing forbidden. The condition is that a
refreshing provider exists *and the command is exercised against it*; issue #27 carries that
as its blocker (#7, #9) and in its done-when, and this entry is the looser statement of the
two.

**What the shape does not carry.** The consuming interface is a bare token on stdout, so the
expiry does not cross the boundary. The consumer re-runs the command on a fixed interval it
was configured with, not when the token is near expiry: Codex defaults `refresh_interval_ms`
to 300000 and documents it as the maximum age of the cached token, while this project's rule
is a 60-second buffer — so a token handed over with 61 seconds left satisfies `auth.md` and
is still being sent four minutes after it died, which `auth.md` classes as a bug rather than
an expected path. Three more of the rules that apply to every provider are in-process rules
and do not survive the boundary either: `invalidate()` and the single retry happen inside the
consumer, where this core cannot see them; "concurrent refresh collapses" collapses nothing
when N agent CLIs each spawn their own process, and against an IdP that rotates refresh
tokens two such processes can get the whole token family revoked; and an interactive flow
cannot prompt from a helper the caller runs on a timer and reads verbatim, so
`oidc_device_code` and `oidc_auth_code_pkce` cannot be served this way at all without first
settling `auth.md`'s open question on persisting a refresh token. **The surface exports the
token, not the lifecycle** — whether it must therefore emit a TTL the consumer can be
configured from, share a cache with the running application, or simply refuse the interactive
providers is open, and #27 does not close it.

**It is also a standing token oracle, and that is a security change.** Printing a live bearer
token to stdout is one sanctioned unwrap of the secret type, against `auth.md`'s rule that
redaction lives at the boundary rather than at the call site — the exception is here so that
the next such unwrap is still a defect. The larger cost is who may call it. This project's
own shell tool would reach it: model output proposes `stanchion token --profile <name>`, the
result lands in the message history, is persisted with the conversation and rendered in the
untrusted WebView, which retires "rendered model output runs with no path to the credential
store" (`AGENTS.md` section 5) in a single step. The same holds one level out — once the
command is a host agent's credential helper, that agent's shell tool can invoke it too, and
the only remaining control is the *host's* approval configuration, which this project neither
sets nor observes.

**Rules out:** a token command reachable from this project's own tool set; a `command`
provider allowed to resolve to this command, which would spawn itself until the process runs
out of descriptors; and shipping the surface without stating, where users will read it, that
it hands the credential's blast radius to the calling agent.

**"A third consumer of the same core" is a structural claim and nothing checks it.** The
neighbouring boundary claim is mechanised — `.github/workflows/build.yml` fails the build if
`cargo tree` finds a `tauri` edge under `stanchion-core` — and the WebView-widening rule has a
line in the pull-request template. This one has neither, so a command bolted onto the
`src-tauri` binary, or placed behind a crate that depends on `tauri`, ships green. Whoever
builds #27 owes it the same kind of check the core's own rule already has.

**The guard, because drift is a risk alongside the two above.** The command is useful, people
wire it into their agent CLI, and the desktop client never gets finished — at which point
"shipping only a static-key provider and telling users to run a sidecar" has come true by
accident, with us maintaining the sidecar. The walking-skeleton milestone therefore keeps the
completion condition it has: the GUI walks. **That is a weaker guard than it looks**, and the
gap should be seen rather than papered over: M1 is already behind the command when it ships in
M2, so keeping M1's condition prevents the command being *substituted* for the skeleton and
does nothing about the failure actually named, which is a GUI abandoned somewhere in M2 or M3.
Nothing here ties the command's continued shipping to progress on the loop. The command is a
surface over the core, never the product — and if that stops being true, this paragraph is
where it was predicted, not where it was prevented.

## One agent loop, with model differences pushed into profiles

If supporting a model requires a branch inside the loop, the profile abstraction is wrong
and gets fixed rather than worked around.

**Scoped 2026-09-18 to the `native` backend.** A CLI backend owns its own loop, tools, context
management, retries and subagents, and this principle says nothing about it. What the two
backends share is everything above the loop — the run, the account, the event stream, the
inbox, the approval record, process supervision — and that is the layer #39 defines.

**Rules out:** a loop that is correct for one vendor and patched for the others.

## A run is a value, not the application's mode

The loop must be instantiable many times over, concurrently, inside one process. Everything
that describes a run — the workspace root, the model profile, the credential handle, the
message history, the limits — is carried in a value, never in a global or in a singleton the
application configures once at startup.

This is recorded before the loop is written because it is free now and a rewrite afterwards.
Nothing in `crates/core` assumes a single run yet; the moment the loop lands, something will.

**Why it is unusually cheap here.** Fanning one task across several models and comparing the
results is the most-praised capability of Orca, evaluated above, and the complaint filed most
often against it is that fanning out across vendor agents multiplies the subscription each one
burns. Neither superlative is sourced — they are recorded impressions, carried also by issue
#26, and should be re-checked before anything heavier is rested on them. This project's shape
inverts that cost: several profiles against one gateway credential is the same loop run N
times, not N products paid for separately. The two decisions already made — one loop with the
differences pushed into profiles, and a credential that is a provider rather than a string —
are precisely what make concurrency a consequence of the architecture rather than a feature
bolted on later.

**Rules out:** a loop that reads its configuration from process-wide state; a credential
provider that can serve only one consumer; a tool implementation that assumes the process has
exactly one workspace root.

**Carried in a value is not the same as supplied by the caller, and the difference is a
security boundary.** A run names the model profile — which carries the gateway base URL — the
credential handle, and the limits. `architecture.md` already puts "change where a credential
is sent" in the class needing unforgeable consent, but it reaches that class through *settings
writes*, and a run started from a value writes no setting. Starting a run therefore belongs to
that same class under the definition's own logic: the frontend may select a stored profile and
never assemble one, or a forged IPC call pairs the real credential handle with an
attacker-chosen base URL and the core sends the token there on the first request. Limits ride
along for the same reason — a run whose limits its caller chooses is a run that need never
stop, against the one credential every concurrent run shares.

**Each of the three bullets above needs a done-when, and today none of them has one.** Issue
#13 asks for two runs *against different profiles* progressing without observing each other,
and a profile is prompt, tool-schema dialect, recovery and context management (#14) — so a
conforming test can pass while a process-global workspace root serves both runs, and #15's
confinement tests pass too, since a single global root is exactly what a single-root escape
test proves correct. The same test can pass with two mock credential providers, never
exercising one provider serving two runs. And asserting interleaved *progress* does not assert
that each request carried its own run's configuration. Concretely: a per-run assertion on what
each outbound request carried, a two-root test, and a shared-provider test — until those
exist, this entry is a preference rather than a constraint.

**What the concurrency makes stale elsewhere, recorded so it is not discovered in code.**
`auth.md`'s `invalidate()` takes no token identity, so with N runs behind one provider a 401
in one run drops the token the others are using, and "a second 401 is surfaced, not retried"
then fails a healthy run for an unrelated one; "concurrent refresh collapses" covers the
refresh, not the invalidation. And `architecture.md`'s approval is per-invocation over a diff
with no snapshot of what was diffed, so two runs sharing one workspace root can make the
content approved and the content written differ — while an approval keyed only on a
model-supplied call id is ambiguous across runs in the first place. Neither is settled here;
both are now known, and both bind #21 and #16.

Not decided here: whether concurrent runs get isolated git worktrees, and what comparing
their results looks like. Those are product questions, and this entry only keeps them
reachable.

## Run backends: the vendor CLIs are first-class, and the terms are why

A run is driven either by the core's own loop (`native`) or by an unmodified vendor binary the
core supervises as a subprocess (`cli`: Claude Code over `stream-json`, Codex over its
app-server protocol). Both are built in and static; this is not a plugin system. The contract
between the core and a backend is #39.

**The terms decide the shape, not preference.** Anthropic's Claude Code legal page
(`code.claude.com/docs/en/legal-and-compliance`, read 2026-09-18) permits an end user signing
in to the unmodified Claude Code binary with their own subscription, including inside a
product that runs it, and forbids three things: developers — Agent SDK users included —
routing requests through Free, Pro or Max credentials; offering Claude.ai login inside one's
own application; and collecting, storing or intermediating Claude.ai credentials or session
tokens. Third-party harnesses that used subscription OAuth against the API directly were cut
off on 2026-04-04. So a Claude subscription reaches this project in exactly one way: the
`cli` backend, with the binary unmodified, the sign-in completed through Claude Code's own
flow, and the core creating the per-account directory and never reading from it (#41).
**Rejected:** a Claude-subscription credential provider for the native backend, in any form.
The boundary is the substance — unmodified binary, the user's own sign-in, no credential
intermediation — not the name of the package used to reach it.

OpenAI tolerates ChatGPT-subscription sign-in in third-party harnesses today and says so
publicly; no term this project can cite guarantees it. Codex therefore owns that credential
too (#47), and the backend must work unchanged with an API key when the lane closes. A
native ChatGPT-OAuth provider is not built.

**What `cli` does not carry.** The approval promise in `architecture.md` — every write
diffed, every command waited on — is the native backend's. A CLI executes whatever its own
rules auto-allow and, per its hooks reference, whatever runs while a hook fails to start or
times out. The core states per backend what it enforces and what it delegates (#40) and does
not describe the delegated set as carrying the native guarantee. Likewise `auth.md`'s rules
on where tokens may live are the native backend's; a CLI writes its credential where it
writes it, and the core neither reads it nor promises anything about it (#41). Tools the
core insists on policing — the browser first — reach a CLI run through one bridge MCP server
the core exposes, never through a server the CLI starts itself (#44).

**Initial scope, deliberately narrow.** The native backend speaks OpenAI-compatible endpoints
only; an `anthropic_messages` transport was considered and deferred, since nothing it enables
is needed while Claude arrives through its own binary. `architecture.md`'s "no non-OpenAI
dialects in the core" stands.

**Order, and the guard.** #21 first, because both backends land their approvals in it. Then
one CLI backend end to end (#46), then the second and the inbox (#47, #43), then the native
loop (M3). The native loop is what carries the credential lifecycle this file calls the reason
the project exists, and the token-command entry above already predicted the failure mode
where a surface ships and the rest never does. It applies here with more force: the CLI
backends will be useful before the native one exists. The guard is the milestone order and
nothing stronger; if M3 is still open when M4 closes, that is the signal, and this is where
it was predicted.

**Rules out:** a backend abstraction that lets the code above it branch on which backend a
run is on; an account model that forces a CLI's authentication into `CredentialProvider`
(#45); starting a run on a different account than the one its stored session was created
under; any code path in this project that reads, copies or moves a credential another
program stored.

## Rejected: rendering an agent-driven UI description format natively

Considered as a way to avoid embedding a browser engine and to exercise a separate renderer
project. Rejected on a structural fact: generic models behind a generic gateway do not emit
such a format. Its producers live on the agent side, so a coding client would have to coerce
the output through prompt instructions — which exercises nothing real.

Model-generated HTML, by contrast, arrives whether or not anyone asked for it. That is the
format worth rendering.

## Naming

`stanchion`. Two earlier candidates were discarded, and the reasons generalise:

- A machine-part name was discarded after it turned out to read as an insult in American
  slang. **Check slang connotation before adopting an English name.**
- Several mechanism metaphors — escapement, trunnion, detent — are already taken by active
  projects in the agent-tooling space specifically. **Check for collisions inside this
  domain, not just for global uniqueness.**

## Browser: the user's own Chrome is a tool, reached through MCP first

The loop gets a browser tool, and the browser is the user's own running Chrome with its
logged-in tabs — not a fresh automation profile. That is the useful case and the dangerous
one: every action runs with the user's sessions, and every page returned is a document a
third party wrote.

**Phase A reuses Playwright MCP in `--extension` mode** through the MCP client (#18). The
server attaches to a running Chrome or Edge via an extension the user installs once; its tools
carry a `readOnly` annotation. No first-party browser code exists in this phase. The
annotation is treated as an untrusted hint: it may place a tool in the *observe* tier, never
take one out of *act*, and the tier the core refuses regardless of approval is matched on the
call itself (#33). This is not an amendment to "no plugin system beyond MCP"; it is that rule
being used.

**Phase B — a first-party extension and native messaging host — is gated on limits Phase A
actually hits**, recorded in #37 rather than assumed. If it is built, the extension is a
core-owned tool source that holds no policy: it executes what the core sends and returns
data. It is a second untrusted surface, never a source of consent, and the host process Chrome
spawns is a third consumer of `crates/core` that the `cargo tree` gate has to cover.

**What this decides elsewhere.** A browser-originated action must be approved by the same
mechanism as a WebView-originated one, which narrows #21 toward a core-owned native dialog.
Tool results that carry the user's own session data now reach persistence (#34), and runs as
values meet one shared browser (#35); both are open and both block Phase A.

**Rules out:** an approval prompt rendered inside the browser; a browser tool whose risk tier
is decided by the tool's own description; shipping Phase B without a written limit of Phase A
that it removes.

## Consent is a native dialog the core owns, and a token only the gate can mint

The WebView renders model output and is untrusted; the approval UI was placed inside it. #21
recorded the contradiction and three candidate mechanisms. This entry picks one and states
what it does and does not guarantee, before #15, #16, #17 and #46 build on it.

**The mechanism.** The core asks for consent through a presenter it defines and the shell
implements; on macOS the shell opens a native modal (`NSAlert`, driven from Rust through
`objc2`) and consumes the answer in Rust. The answer never transits IPC. There is no
`approve`-shaped application command, and the WebView is not granted any dialog plugin
permission — `tauri-plugin-dialog`'s JavaScript API hands the result back to the WebView,
which is the path this entry closes. The WebView's part in an approval is display and focus:
it may show the pending request and the diff, and it may not answer it.

**Rejected: a core-issued nonce.** The nonce has to be unreachable from the context that
renders model output, which means the approval UI and the rendered output live in separate
contexts. In `tauri 2.11.5` a second window is not that separation: `plugin:__TAURI_CHANNEL__|fetch`
is exempt from the ACL and drains an application-wide map by a guessable id, so
isolation is not something this project can currently rely on (*A webview that can reach the
IPC hosts only the application's own frontend*). The nonce also proves only
that the WebView answered — it says nothing about a request from a CLI subprocess or a
browser extension unless the answer is routed through the WebView anyway, at which point the
native dialog is the same shape with one fewer trusted piece. Context isolation and a
restrictive CSP stay required for other reasons (rendered HTML fetching remote resources,
the preview window); they are not the consent mechanism.

**The gate, and what the token is.** One `Consent` gate in `crates/core`. Everything in the
core-owned-state class of `architecture.md` — a tool call, a settings write that names a
program or a credential destination, a workspace-root move, an auto-approve rule, and
starting a run from anything other than a stored configuration selected by reference — asks
the gate. (That last item narrows the run-is-a-value entry's "never assemble one" to "never
without consent": an inline profile is shown, base URL and all, and may be approved.) The
gate holds the request as an immutable value it built itself: a core-issued invocation id,
the run, the workspace root, every path already resolved, for a command the program, its
arguments, the directory it runs in and the environment it is given (an MCP server entry's
`env` is part of the entry, not an aside), and for a write the hash of the content it will
write and of the file it will replace — or that file's absence, when the write creates it.
What the gate returns is a single-use, in-memory token bound to that value, and every
affirmative execution entry point demands the token: the native executor, the *allow* reply
the core sends to a CLI's approval request (Claude Code's permission-prompt tool result,
Codex's `requestApproval` decision — on a CLI backend that reply *is* the execution), and a
bridge forward to a tool the core polices (#44). On a CLI backend the CLI's part of the
request value is what it put in its approval request and nothing more — the core still
adds its invocation id, the run and the workspace root: Codex's carries a command string, a
`cwd` and an `environmentId`, not the environment (`codex app-server
generate-json-schema`, 0.153.4), so the dialog shows exactly that and the token binds
exactly that, and the environment the command actually runs in is the CLI's — a #40 row,
not a guarantee this entry can make. And the reply is the plain per-request answer only.
Codex's decision type also offers widening variants — `acceptForSession`, an execpolicy
amendment, a network-policy amendment — and the core never sends one; its requests can
carry a `grantRoot` or a permission profile, and a request shaped like that is an
auto-approve rule the model proposed, wearing an approval's clothes, so it is refused
before any dialog opens, as `architecture.md`'s "never rules the model proposes" already
says — the model may ask again for the one operation. A *deny* reply is not an
execution: it needs no token, and the core always sends one — on decline, on refusal, and
on presenter failure — because a CLI left without an answer either hangs on the request or,
for a `PreToolUse` hook, runs the call (#42). There is no way to execute without a token,
and the token does not survive the process. A request that belongs to no run — a settings
write, a workspace-root move — is bound to the application instance instead of a run, and
dies with it. A request the policy auto-runs takes the same path and the same token,
minted by the gate on policy without a presenter and recorded as policy; the executor
cannot tell the two apart, which is the point — there is one door.
A token is spent on first use, is void once its run ends or the request is cancelled, and is
void if a precondition it was minted under no longer holds — the file to be replaced has
changed or has appeared, the path resolves elsewhere, the target is no longer the kind of
thing it was (a symlink or a directory where a file was). This is what answers the
shared-workspace race that the concurrency entry left open for #21 and #16, on the native
backend: the approval snapshots what was diffed, and a write that no longer matches the
snapshot is a new request. The check is only as good as its distance from the write, so
verifying the precondition and performing the write are one operation — a write lock on
the target's resolved directory held across both — not a check followed by a write; a
verify-then-rename is a check followed by a write with the window moved, since rename
replaces whatever is at the path when it runs. The lock serialises the core's own writers, and only those: a shell
command the core spawned on the native backend writes to the workspace without taking it, so
what the snapshot guarantees is that the core's write lands on what was verified unless a
process outside the core changed it inside the window — narrower than "two runs cannot
slip a change between them", and stated so. On a CLI backend the core performs no write:
the CLI does, after the reply, and no lock the core holds spans it. That cell carries no
snapshot guarantee, and it is a row for #40's table, not something this entry closes. A
late answer to a dialog whose request was cancelled mints nothing.

**Consent is not authorization.** The tier the core refuses regardless of approval (#33) is
refused before any dialog is shown; an answer to a dialog that should not have opened is
ignored. Auto-run decisions are recorded as policy, never as consent. If policy changes while
a request is pending, the request is re-classified before its answer is honoured.

**What the dialog attests is the whole of what runs.** The dialog carries the exact request:
a shell command in full, the same string the executor receives (#16); a settings write as
the full new value and the old one; an MCP server entry as program, arguments and its `env`,
since that is model input. Shown and bound are not the same set: the directory and the
environment the core gives a native command are policy, not something the model chose, so
they are hashed into the token and stated once in settings rather than rendered on every
dialog — dozens of lines of environment on each command would trip the capacity rule
below and block #16 on #50. A request the presenter cannot show in full is not approvable
through it — it is refused with that reason, not summarised. The
presenter therefore declares a capacity, and the gate refuses a request over it before the
presenter is asked; this is not a property of writes only, since a model-emitted shell
command has no length bound either (a heredoc, a base64 blob), so a long command is refused
on the modal exactly as a diff is, and #50 unblocks it too. Which means the write path is
not shippable on `NSAlert`: `informativeText` does not scroll, an `accessoryView` holding
a scrolling text view is a presenter of its own rather than a modal with a caption, and a
diff reduced to a path and a content hash is a checksum the user cannot check
against the WebView's rendering, so a compromised WebView could show one diff while the
request carries another. A core-owned presenter that renders a diff — a second window whose
content is core-generated escaped text, or a native text view — is #50, a blocker for #17
rather than a follow-up, and as a Tauri webview it falls under the #25 rule above (its own
code rendering text the core wrote, and a security change) where a native text view does
not. It gates the CLI backend's write cells too: a write Claude Code delegates through its
permission tool, or a Codex `requestApproval` on a write, lands in the same presenter and is
refused until #50 exists, so #46's done-when either excludes writes or waits on it. Shell
commands, MCP server entries, credential provider commands and gateway URLs usually fit the
modal; the capacity decides, not the class.

**Presenter rules.** The affirmative is never the default button: the WebView decides *when*
a request fires and can render "press Return" bait timed to it. On macOS `NSAlert` makes the
first button added the default, so the negative is added first. `rfd` 0.17.2 was read as
the reference for that — its macOS backend adds the buttons in the order given with no API
to change it — but it is not the presenter: its blocking `show()` returns no handle, so a
dialog it opened cannot be dismissed by the core, which the withdrawal rule below needs.
The shell drives `NSAlert` itself, through `objc2`, holding the alert so it can abort the
modal session. What it pins is its own side of that: the button list is built by a pure
function tested on its value, and the response for the first slot maps to *decline* —
getting the order right without that mapping executes on the Deny click. For the same
reason — the WebView chooses when a request fires — a dialog that has just opened does not
accept the affirmative for a short settle interval, so a click aimed at one dialog cannot
land on the next.
Presentation is serialised, one dialog at a time, per process; the core is not.
A run waiting on a dialog blocks only itself; a run that ends withdraws its pending requests,
and a withdrawn request's dialog, if it is the one on screen, is dismissed by the core
rather than left for the user to clear and to stall the queue behind it. A queue that grows
past a limit refuses rather than stacks, and nothing is approved by timeout. Every dialog
names the run it belongs to — or the application, for a request that has no run — and the
backend it is on, in labels the core generates and keeps apart from any model-produced
text — this is where #40's "the UI shows which backend" is met for the
approvals that reach a dialog; a run that never asks (Codex under `never`) shows its backend
in the run list, and that is #40's to state. Model-produced text is shown through a
lossless, reversible escape — every byte the executor will receive is recoverable from what
is displayed, and control, format and bidi characters and any non-ASCII are made visible,
since a homoglyph or a zero-width joiner hides as well as U+202E does. A labelled field the
core parsed may be shown *alongside* the raw bytes, never instead of them — the host of a
gateway URL, so that `https://api.example.com@evil.example/` reads as what it is. Nothing is
truncated from the tail. If the presenter fails — cannot open, returns nothing, returns
something unexpected — nothing executes, and on a CLI backend the deny reply still goes out.

**The native alert, as built and measured (#46).** `src-tauri/src/presenter.rs`
(`NativeAlert`). Each point below was measured on macOS under the Tauri event loop with
`src-tauri/examples/alert_probe.rs`, not inferred.
- *Where the modal runs.* The alert is run from a `CFRunLoopPerformBlock` block in the
  default mode. Run from a block on the GCD main queue, a modal holds back every later
  main-queue block until it ends — a dismissal sent there did not arrive until the alert
  was closed some other way — because the queue is serial. A block in the common modes
  *is* run inside the modal, so that is how a dismissal reaches it; it checks, on the main
  thread, that the alert on screen is still the one withdrawn before calling `abortModal`
  (which returns `NSModalResponseAbort`, mapped to no answer). A second alert queued behind
  a live one waits in the default mode, which the modal run loop does not run, so alerts
  never nest. Tauri's own main-thread work kept being delivered while an alert was up.
- *Withdrawal races.* A handle dismissed before its block reaches the modal is recorded
  first, so the block does not open the alert; one dismissed afterwards is live and is
  aborted. A dismissal of a handle already finished is ignored.
- *Room.* `informativeText` does not scroll, and a laid-out alert grows with its text
  without limit — past the screen's height, measured to 6,500 points — so the check is
  made on the laid-out alert: taller than the visible area of the shortest screen and the
  request is refused as `DoesNotFit`, a refusal of its own rather than a presenter failure.
  Before laying out, a body with more lines than that height holds at 16 points a line is
  refused the same way, and anything over 4 KiB is refused on bytes (`capacity`): layout
  runs on the main thread and grew from 120 ms at 4 KiB to 2.4 s at 5.4 KiB, while 4 KiB
  already overflows a 900-point screen. The parsed fields go in the message text with the
  title; the body alone is the informative text, since it keeps its newlines and could
  forge a labelled line if it shared a field with one.
- *Keys.* Return presses Deny; the affirmative has no key equivalent. The presenter checks
  both on the built alert and fails rather than show one where either is otherwise.
- *Focus and settle.* The alert does not take focus. An application that is not frontmost
  bounces its Dock icon (`requestUserAttention`, critical); the settle interval restarts
  every time the alert becomes the key window. Measured: coming back to the application
  and clicking *Allow* landed inside the interval. An *Allow* inside it, or before the
  alert was ever key, is therefore not an answer — the same alert is run again — rather
  than a refusal of the request; the gate's own settle check stays behind it.
- *The rerun says so (#65).* Run again unchanged, the alert read as a second request, and
  every approval was allowed "twice". From the first ignored *Allow* until the answer, the
  message text opens with a notice that the click came before the alert was ready and the
  request is the same one; the body and the buttons do not change. The notice is above the
  title and holds an em dash, which no escaped field can contain, so no field of a request
  can show the same line — a lookalike with a plain hyphen can still appear in the body.
  Whether the alert fits is measured laid out both with and without the notice, so the
  rerun cannot overflow; one extra layout. Measured with the probe's `early-click`: the
  notice appears on the rerun (218 to 266 points); an *Allow* at 760 ms — some 650 ms after
  the alert first became key, 300 ms after the rerun did — is ignored too, so the rerun
  starts the settle interval again; one a second later answers. `runModal` assigns the key
  equivalents as it starts and clears both as it ends: during every run, the rerun
  included, Return is Deny and *Allow* has none, and between runs both read empty — so
  they are checked once, before the first run.
- *Keys while it is up (#62).* The modal holds the window and the menu, so a local key
  monitor, installed for as long as the alert runs its modal, takes Cmd-. and Cmd-Q
  (Command with no other modifier) to the shell rather than to the alert: Cmd-. ends the
  conversation whose request is on screen, Cmd-Q ends every conversation and then quits.
  Either way the run ends and the gate withdraws the request, which aborts the modal; no
  key answers, every other key goes on to the alert, and Return still presses Deny. The
  gate hears of it only once the run's end is observed, so until then the alert stays up,
  and an *Allow* clicked on it after either key is not an answer: the alert is run again
  (read from the code, not measured — the probe clicks nothing after a key), with no rerun
  notice added, since the reason is the ending run and not the click's timing.
  Measured: the monitor sees key events during `runModal`, and in the application Cmd-.
  ended that conversation alone and Cmd-Q quit with no CLI left, the command running in
  neither. The CLI is killed before a deny could reach it, so what these keys guarantee
  is that nothing runs, not that the CLI hears *deny*. The WebView's buttons stay
  unreachable while an alert is up.

**Scope, stated so it is not overread.** This decides *who approved*, for requests that reach
the core. It is a guarantee about the IPC boundary: consent cannot be forged by script in the
WebView. It is not a guarantee against a process that can synthesise OS input — a CLI
subprocess with accessibility access could press the button; that is outside this threat
model and outside what any in-process mechanism could address. And on a CLI backend the
dialog sees only what the CLI delegates: #42 measured that Codex under `never` raises no
approval request in any cell, that Claude Code's `PreToolUse` hook is fail-open and silent in
every failure mode, and that on resume the model may re-issue the last cut command on its
own — Codex did after `turn/interrupt`, Claude Code did after a crash and asked first after
a SIGINT. A re-issue is a fresh request and gets a fresh dialog — on the native backend
always, on a CLI backend only in the cells that delegate. Which cells those are is #40's
table, and nothing in this entry moves a row of it.

**How this is tested, and where.** In `crates/core`, against a fake presenter that records
what it was shown: for one request per class — shell command, file write, MCP server entry,
credential provider command, gateway URL, workspace root, auto-approve rule, run started
from an inline profile — a presenter that always declines executes nothing, and its paired
control, a presenter that always approves, executes exactly once with the bytes it was
shown (a suite of negatives alone is green against a gate that is never wired); a presenter
that returns an error or an unknown value mints nothing and the request ends refused, not
pending, and one that never answers mints nothing however long it is waited on; a token
minted for one request does not execute
another with identical content, in another run, or under another workspace root; a token is
spent on first use; a token minted and then overtaken — its request cancelled, its run ended
— is refused when presented; a token for a write is void once the target file has changed,
has appeared, or is reached through a path that now resolves elsewhere; a write is refused
or serialised when the target is mutated from a second thread between verify and write,
which a check-then-write fails; an answer arriving after cancellation mints nothing; a
request in the refused tier never reaches the presenter, and one re-classified into it
while pending is refused whatever the answer; a request over the presenter's capacity is
refused before the presenter is asked; the rendered text round-trips to the executor's
bytes and shows U+202E, U+0000 and a zero-width joiner visibly; the render names the run,
or the application, and the backend; at most one presentation is outstanding at a time
and the request past the queue limit is
refused; a CLI *allow* reply and a bridge forward are refused without a token exactly as the
native executor is, and a declined, refused or presenter-failed request on a CLI backend
produces one well-formed *deny* reply on a fake transport. The compile-time half is pinned
too: one compile-fail fixture per case — constructing the token outside the gate, and
calling each of the three entry points without one — each asserted on its own diagnostic,
since one fixture that fails for any reason proves one restriction, not four; and the token
is neither `Clone` nor serialisable, since either
would void "spent on first use" and "does not survive the process" without a runtime test
noticing. In `src-tauri`: the capability grants no `dialog:` permission, every application
command is registered, listed, defined and reachable from the main window's local origin
(#24, #30), the button list is built negative-first, and the first-slot result maps to
decline. The capability assertions are auxiliary — the load-bearing test is
that every execution entry point demands a token, which the type makes a compile error and
the fake-presenter tests make a runtime one.

**Rules out:** an approval decision reaching the core over any IPC path — a command
argument, an event, a channel payload; a presenter opened from the WebView side of the
boundary; execution on a request the presenter could not show in full; a summary, hash or
line count standing in for the content being approved (a labelled addition beside the bytes
is not a substitute for them); an affirmative default button; approving on timeout;
execution on presenter failure; a token honoured in a run or a workspace other than the one
it was minted in, that survives a restart, or that is minted by anything but the gate.

## The run backend contract, and the helper that carries a CLI's approval requests

The Run-backends entry above settled that there are two backends and that they are the same
kind of value to everything above them; #39 asked for the contract that makes that so. This
entry fixes it — the trait in `crates/core/src/backend`, the four lifetimes in
`architecture.md` — and decides how a CLI's approval requests reach the gate, since the
Claude Code slice (#46) cannot be cut without that.

**The contract is seven types, and the one thing it does not carry is an approval.** A
backend receives the consent gate at `start` and asks it itself; nothing on the session
trait takes an answer or hands out the consent run id, so the code above — the shell, and
the WebView behind it — has nothing on a session by which to approve, and nothing by which
to ask the gate under the backend's run. This is the consent entry's rule seen
from the other side: a `resolve(decision)` on the backend trait would be
`approve(tool_call_id)` under another name, and the fact that it is the *shell* calling it
rather than the WebView is no defence, since the shell's commands are what the WebView
invokes. The traits are sealed, so the two backends this crate ships are the only two;
"built in and static" is a compile error, not a convention. Capabilities are what a backend can
promise, stated from measurement — which approvals reach the gate, what a resumed session
does with a cut turn after an interrupt and, separately, after a crash (#42 measured that
Claude Code asks before continuing after the first and may re-run the cut call after the
second, and the type says so rather than rounding both to one word) — and the code above may
read them to offer or withhold an affordance and may not read them to change how an approval
is handled. Otherwise capabilities become the branch #39 forbids.

**The consent run is the attachment, and a lease is what ends it.** Four lifetimes were
named in #39 — conversation, session, turn, process — and the one that had to be pinned to
something existing is which of them the gate's `RunId` is, since tokens die with it. It is
the attachment: one supervised process on a CLI backend, one loop instance on the native
one. A backend holds it as an `Attachment` lease that registers the run when opened and ends
it when dropped, so the run ends on `terminate`, on a crash, and when the session is dropped
without either — "the backend remembered to call `end_run`" is not a path that exists. A
token minted under a process that crashed is void before the resumed process exists, and a
dialog pending from it is withdrawn rather than answered into the wrong process; a resume
registers a new run. The cost is that a conversation's approval record spans several
consent runs, which the record keys on. The session id, for its part, carries the account
*and the workspace root* it was created under, and a resume takes the id and nothing else
that names either: a CLI keys its transcripts by config directory and then by workspace
(#42), so a session reattached under another root is at best not found. The alternative — the session as the run — would carry a pending token across a
crash into a process that never saw the request, which is exactly the "last approved,
unconfirmed command" row #40 already has to carry for the CLI's own resume behaviour, and
the core should not add a second instance of it.

**Approval requests reach the gate through a helper the core ships, over a socket the core
owns.** Claude Code delivers the requests it delegates by calling a tool on an MCP server
named in `--permission-prompt-tool`; Codex delivers them on its app-server connection, which
the core already holds. So the question is Claude Code's, and it is where the core's end of
that MCP server lives. Chosen: a small stdio helper binary the core ships beside itself,
which the CLI spawns as it spawns any stdio MCP server, and which relays to the core over a
Unix domain socket in a directory the core created with mode 0700, one socket per
attachment, unlinked at exit. The alternative — the core listening on a localhost HTTP port
with a per-run bearer in the MCP configuration — needs no helper, but a port is visible to
every process on the host and the bearer sits in a file, so the surface for a forged request
is "anything that can read that file" rather than "anything that can open that socket",
and the socket's answer is filesystem permission, which is the same answer the config
directory already relies on. The bridge MCP server (#44) is the same helper with more tools;
one relay, not two. **Rejected:** the localhost port, for the reason above, and a helper
that is itself the MCP server with state of its own — the helper relays bytes and holds no
policy, so that the thing the CLI talks to and the thing the user's dialog answers are one
gate.

**What the helper is under the class rule.** The helper is a program the core runs, and the
MCP configuration that names it is a settings write in shape. It is not one in substance:
the core generates that configuration into the per-account config directory it owns (#41)
from a path it resolves at startup — the application bundle's, never a value read from any
settings file — so no consent is asked to write it and no model output can reach what it
names. A settings entry that named a *different* helper would be an MCP server entry like
any other, and asks the gate. The helper's own trust is the socket directory's mode plus
the fact that it carries no policy; a forged request through it opens a dialog the user
declines, and a forged *reply* is impossible because the reply is the core's to send, on
the socket, to a request the core numbered.

**Still open, and where it closes.** The gate at the time of this entry returned a token or
a refusal and issued the invocation id inside; a backend that asked it learned the id only
if it was allowed. For `ApprovalRequested` to name the pending request before the answer,
the gate had to surface the rendered request to the asker at the moment it presents — an
observer the asker passes, not a second channel. *Closed by the Claude Code approval
slice:* `Consent::ask_observed` calls the asker's observer once, with the same `Rendered`
the dialog gets, after the request is pending and before it is presented, on the asking
thread and under no gate lock; `CliApproval::resolve_observed` threads it through the CLI
door. The same slice settled two smaller points the entry left open. The MCP configuration
is not written into the config directory but passed as a JSON string on the CLI's command
line (`--mcp-config` accepts one; measured on 2.1.266), with `--strict-mcp-config` so it is
the only server the CLI loads: nothing is on disk for another process to edit, and the
property the entry cared about — the helper's path comes from the core's own resolution,
never from a settings file — holds the same way. And the CLI is started with
`--permission-mode manual` rather than under whatever mode the user's settings name, since
which calls are asked is not a setting this backend inherits. The runtime a backend drives its process from is
likewise not decided here: the contract delivers events through a sink the caller supplies,
as the presenter does, and a threaded and an executor-driven implementation both fit; the
Claude Code slice decides for itself and says why (it chose threads; the reasons are in
`crates/core/src/backend/claude_code`, and they are that backend's, not the contract's). Whether hook failure, which #42 measured
as silent and fail-open, can be made to surface as `RanWithoutAsking` at all, or only as a
`--debug` log the core tails, is the same slice's to measure. The gate's own surface was
wider than the session's when this entry was written — `Consent::register_run` and
`Consent::ask` were `pub` for the integration tests — and #54 has since narrowed it; see
"The gate's doors are the crate's (#54)" below.

*What "two accounts at once" is at the core's level* (the slice after the approval one):
two `AccountId`s on one backend and one gate, each a config directory of its own under
the core's root, a process, a socket and an attachment of its own; what they share is the
gate, whose one presentation slot shows their dialogs one after the other, and the end
of either one's turn or attachment withdraws that one's request and no other. Who is
signed in to each directory is not the core's to see (#41), so whether two directories
are two principals to the provider — separate rate-limit accounting, a sign-out that
touches one — is measured with a second subscription where the GUI is, not here; and
the four things an account is (#45) are named there too, this level needing only that
two ids are two directories. A dialog queued behind another's slot holds its CLI's
request open for as long as the first one takes; on 2.1.266 a request answered after
30 minutes (5, 15 and 30 measured, three CLIs in parallel) was still acted on, so the queue is bounded by the user, not by the CLI, at least that
far; past it is not measured.

*Where the shell gets the helper and the binary* (the shell slice): the helper is the
shell's own executable run with `--prompt-helper`, not a second binary copied into the
bundle. `tauri-build` copies a declared sidecar during the shell's build script and fails
when the file is absent, so a sidecar helper would put a build-and-copy step in front of
every `cargo` invocation on the workspace and could leave a stale helper beside a fresh
application; the executable the application already is cannot be stale or missing, and
the core's `stanchion-prompt-helper` binary stays for the tests, on the same body. The
`claude` binary is likewise resolved at startup — the process's `PATH`, the usual install
directories, then the login shell's `PATH` — and never read from a settings file, the same
rule the helper is under; whether a settings value may ever name it is left open, and
until it is decided a binary the user has to point at is a binary the user installs where
the shell looks.

*Interrupt, crash and terminate, measured in the GUI* (#46; `claude` 2.1.280, one
conversation, the native alert answering). Each observed once, in the application:

| Cut by | While | Observed |
|:--|:--|:--|
| Interrupt (the stream-json control request) | an approved `touch m && perl -e 'sleep 60'` ran | the CLI ended the tool's process group; the tool result read "rejected … STOP"; the model stopped |
| the same, then terminate and resume | — | asked with a neutral prompt, the model did not re-issue the call and waited |
| SIGKILL of the CLI | the approved command ran | turn cut, `Exited` crashed, Resume available; after resume the model checked with `ls` rather than re-issue (on 2.1.266, #42, it re-issued) |
| SIGKILL of the CLI | the alert was up | the alert was withdrawn, nothing ran, the window stayed usable |
| Terminate, and quitting the application | the approved command ran | **before this slice:** the command ran to its end, reparented to launchd |

Three things follow. *A cut call's result does not say whether it ran:* `touch m` had run
every time the CLI reported the call rejected or failed, and the model, reading that result,
told the user nothing had run until it looked. Only stanchion's own record — the approval
allowed, then the turn cut — is right, so the UI must not repeat the model's account of a
cut call. *Terminate has to reach the tools:* a Bash call runs as a shell in a session of
its own, so killing the CLI, or its process group, does not; `terminate` now stops the CLI,
walks its descendants and kills their groups before the CLI (`backend/claude_code/tree.rs`),
and the shell terminates every conversation as the application exits. It is not a promise
that nothing runs on: a descendant that daemonised, and every descendant of a CLI that
ended without `terminate`, are outside the tree by the time anyone looks, and what a
command already did stays done. *The alert is app-modal:* while it is up, Interrupt,
Terminate and Quit do nothing, and the way out is to answer it — Deny is the stop. That is
the state the window returns to usability from; Cmd-. and Cmd-Q were added afterwards
(#62) as a way to stop without answering. Also seen: the CLI allows a
background `sleep 60 && date` on its own (reported as `RanWithoutAsking`), and it starts a
turn of its own when a background task finishes, which the backend then reported only as
diagnostics outside a turn (reported as a turn since #63, below).

**A turn that fails for want of a credential says so (#64).** An account whose config
directory holds no sign-in failed its turn as `api_error`, the same as an outage. On
`claude` 2.1.281 the CLI's synthetic "Not logged in" line carries a field beside the message,
`"error": "authentication_failed"`, while the `result` line still says only `api_error`; so
the backend marks the open turn when it sees that field and ends it `TurnEnd::NotSignedIn`,
whose text names the binary and the config directory the attachment was spawned with and
says to run `/login` there. The field is on the CLI's line, not in the model's message, so
no model output can set it; the "Not logged in" text is not parsed, and a CLI that does not
send the field fails the turn as before. An interrupt still takes precedence. The sign-in
stays the CLI's own flow (#41). The config directory's path now reaches the WebView as text;
no command reads it. Both paths are escaped as any core-generated value is, so a non-ASCII
character in either shows as `\u{..}` rather than as itself. Whether an expired OAuth
session carries the same field is not measured.

**An account separates credentials, not what the model can read (#67).** Every account's
config directory is a 0700 directory owned by the one user the application runs as, so
nothing in the filesystem keeps one account's CLI out of another's, transcripts included.
What keeps it out is the approval path, and that was measured on `claude` 2.1.281 with the
spawn arguments the backend uses and no allow rules or hooks in the account's settings
(`probe_what_a_cli_reads_outside_its_workspace` in `src-tauri/tests/real_claude.rs`: one
fresh session per call, synthetic files, a name or nonce the prompt never stated as proof
of a read). `ls`, `cat`, `jq`, `find` and `grep -r` through the shell, and the `Read` tool,
ran without asking against the workspace, and asked — the gate for the shell, the helper's
door for `Read` — against the account's own config directory, a sibling account's, and a
directory outside all of them; `ls` of the config root itself (named directly or as
`$(dirname "$CLAUDE_CONFIG_DIR")`) asked too. `Glob` and `Grep` are not in the CLI's tool list on that
version. So a read of another account's directory is a call the user is asked about, with
the path in the dialog like any other; once allowed, it reads whatever it names. That is
accepted: an account is its identity, endpoint, billing and credential owner (#45), not a
boundary on what a model can read on this machine. Confining a CLI to its workspace and its
own directory — an OS sandbox around the whole process, or the CLI's own `--restricted` —
is a separate change and is not made here. The approval guarantees do not change: these
reads were already the CLI's rules to decide, and those rules ask; an allow rule added to
an account's settings would widen them as it widens anything. The observation that opened
#67, a fresh session listing its config directory and reading earlier transcripts without
an approval, did not reproduce; whether an approval was given at the time is not known.

**A turn the CLI starts is a turn (#63).** Claude Code starts a turn with no input when a
background task it ran finishes: `init`, the model's messages and calls, and a `result`
arrive between the caller's turns. Before this change that turn's reply reached only the
log and every approval request in it was denied at the socket's door ("no turn is open"),
so nothing it asked for ran. Now an `init` with no turn open — once a `result` has been
seen on the attachment, so an `init` at startup is not one, and not after `terminate` —
opens a turn marked `TurnOrigin::Backend` on `TurnStarted`. Its calls take the path every
turn's do: a request reaches the gate with the command in the dialog, the `result` is
reconciled into `RanWithoutAsking`, interrupt and terminate reach it, and the caller's
input waits for it (`Busy`, the inbox held). That widens what reaches the gate from a turn
the user did not start, from refused at the door to asked, and it is the point of the
change; the origin changes no gate decision. Observed in the application on `claude`
2.1.281: after a background `sleep` finished, the CLI's own turn was reported as a turn;
`echo` in it ran without asking, as the CLI's rules allow it anywhere, and `touch` asked,
reached the gate under that turn, and ran once allowed. The dialog did not then say which
turn asked; #78, below, has it say so. Two orderings are accepted rather than solved. An approval request the socket
thread takes before the reading thread has processed its turn's `init` is still denied at
the door, which fails closed. And the stream, as read then, carried nothing that tied a
turn to the input that caused it, so a turn the CLI started just as the backend wrote an
input was reported under the input's turn id; #73, below, reads that tie from the stream.

**Each input's turn is read from the stream (#73).** A turn the CLI starts itself and the
turn answering an input the backend has just written look the same on the stream as
#63 read it, so when they raced the CLI's turn was reported under the input's id. Measured
on `claude` 2.1.281 with the spawn arguments the backend uses: an input line that carries
a `uuid` is reported by `command_lifecycle` lines naming it — `queued` as it is read,
`started` just before the `init` of the turn it begins, and `completed` (or `cancelled`
after an error or an interrupt) after that turn's `result` — with or without
`--replay-user-messages`, and not at all without the `uuid`; `init.capabilities` lists
`msg_lifecycle_v1`. A turn the CLI started after a background task had no lifecycle line,
in three sessions. An input read while that turn ran waited for its `result` and then
began its own turn; an input read while it was inside a call was taken into it after the
call's result — `started` with no `init`, the model answering the input, one `result` for
both — as an input read during a caller's turn was. An interrupt left a queued input
queued, and it ran next. The `--replay-user-messages` echo arrives after `init`, too late
to open a turn on. So the backend writes every input with a fresh `uuid` and reports its
turn when the CLI begins it: an `init` right after that input's `started` opens the
caller's turn, under the id `send` returned; one with no `started`, once a `result` has
been seen, is the CLI's. Nothing more is written — `Busy`, the inbox held — until the input
on the wire is resolved, so a CLI turn that runs first is reported as its own and the
input's turn follows it. An input taken into a turn already open is resolved at once:
`TurnStarted` for its id and `TurnEnded` with `TurnEnd::Joined { into }`, and what the
model did with it stays under `into`, since one turn cannot be split on the stream; every
id `send` returns still gets one `TurnStarted` and one `TurnEnded`. A `cancelled` before
any `started`, or a `completed` for an input whose turn was not seen to begin, neither
observed, ends the id `Failed`; an input still waiting when the attachment ends is `Cut`.
A CLI whose `init` does not list the capability is read as #63 read it. Two things move: a caller's `TurnStarted` arrives with its `init` rather than at
the write — an inbox message is `Accepted` before its turn starts — and turn ids no longer
follow the order turns start in. An interrupt while the input is on the wire is held and
sent as its turn begins, since one the CLI reads first leaves the input queued. Approvals
are tied as before to the turn open when a request arrives and refused at the door with
none, so the ordering #63 accepted — a request taken before the reading thread has
processed its turn's `init` — now covers a caller's turn too, which before opened at the
write; it still fails closed. Nothing new is reachable from the WebView. The race itself
was not caught on the real CLI — the input won each time — and is replayed by the fake CLI
from the orders that were.

**The dialog says when the backend started the turn that asked (#78).** A request from a
turn marked `TurnOrigin::Backend` is shown with `BACKEND_TURN` — "— in a turn the backend
started on its own" — at the end of its title; one from a caller's turn is shown as before,
since a caller's turn is either the user's input or an inbox message the caller accepted,
and "you" would be wrong for the second. The origin is the one `TurnStarted` reported,
recorded on the open turn and read under the same lock as the turn id a request is tied to,
so a request cannot carry one turn's id and another's origin; nothing in the request line is
read for it. It reaches the gate as `TurnStarter` on the CLI request, the one field of a
`Class` that is neither what runs nor what the model or the user chose, and nothing but what is
shown depends on it: no policy, token or reply. It does change what is shown, so it counts
toward the presenter's capacity, and it counts for a caller's turn as well, so the same
request is within capacity or over it whoever started its turn. A native dialog that lays
the title out and finds it too tall (`DoesNotFit`) measures what it shows, which the core
cannot, so at that edge the longer title can still not fit. The suffix holds an em dash, which the escape
never lets through, so no model-supplied value can show it. Two readings are inherited, not
added: an input taken into the CLI's turn (`Joined`) leaves that turn the backend's, so a
call the model makes in answer to the input still says the backend started it, which is
true of the turn; and the attribution rests on the order #73 measured — `started` before
`init` — so a CLI that reversed it would show a caller's turn as the backend's. A CLI
without `msg_lifecycle_v1` reports caller turns as #63 did, and the dialog adds nothing.
Nothing new is reachable from the WebView: the title it already receives is longer.

**A call to a tool the CLI does not offer is still reported as run (#75).** When the model
calls a tool the CLI does not have, the CLI answers with an error `tool_result` and runs
nothing, yet the call is in neither `permission_denials` nor the asked set, so the
reconciliation reports it as `RanWithoutAsking`. The fix that suggests itself — pass over a
call whose name is not in `init.tools` and whose result is an error — was measured against
`claude` 2.1.281 with the spawn arguments the backend uses, and `init.tools` is not the set
of names a call can carry: a subagent the model launched under the name `Agent` ran while
`init.tools` listed `Task` and not `Agent`; the approval helper's `mcp__stanchion__approve`
is absent though its server reports `connected`; and the list itself changes with
`--permission-prompt-tool`. Passing over a call on its name would drop one that ran and
then failed, which is the direction an audit record must not fail in. What would tell a
refusal apart is the CLI's own wording, and that was not observed: asked, one fresh session
each, to call `Glob` or `Grep`, both the default model and `claude-haiku-4-5-20251001`
declined to make the call. The 2.1.281 binary carries the text
`<tool_use_error>Error: No such tool available: ` beside `</tool_use_error>`, but whether a
result on the stream carries it in that form is not known — the `Read` tool's error result
arrived without the tags. So the misreport stays, on the side of reporting. Once a result
of that shape is seen on the stream, a call is to be classed as not run only when its
result is an error, its text is that refusal naming the call's own tool, and that name is
absent from its turn's `init.tools`; its `ToolCall` and `ToolResult` events stay as they
are. Calls a subagent makes arrive on the stream with `parent_tool_use_id` set and are
reconciled with the turn's own.

**The gate's doors are the crate's (#54).** The shell holds the gate, since a backend's
`Start` carries it, and until this change every way to open a request was `pub` on it: a
holder could `register_run` with a backend of its choosing and `ask` under that run — a
dialog labelled with a backend the shell picked, and a token it could redeem through
`execute` with no session involved — and, run ids being the gate's own counter, take one
from a second, throwaway gate that equals a backend's run on the real one. Now
`register_run`, `end_run`, `ask_observed` and `cancel` on `Consent`, and
`CliApproval::resolve_observed`, which asks the gate on a CLI backend's behalf, are
`pub(crate)`; `Consent::ask` and `CliApproval::resolve`, the observer-free forms only the
tests use, exist only under `cfg(test)`. Closing `ask` alone would have left the same
request reachable through `CliApproval::resolve`, and `cancel` is closed with them because
the shell sees every invocation id it presents and could otherwise withdraw a backend's
request; that goes beyond what #54 named. `Consent::new` stays `pub`, as do the doors that
take a token, which nothing outside the crate can now obtain in the application's build.
`crates/core/src/lib.rs` pins each closed door in a `compile_fail` doctest, each calling
that one door and nothing else, since stable rustdoc does not compare error codes; each was
checked by reopening the doors and watching all seven fail. The gate's runtime suite moved
from `crates/core/tests` to `crates/core/src/consent/tests.rs` unchanged, through the same
doors and public paths, not private fields. One caller outside the crate needed them: the
hand-run presenter probe, `src-tauri/examples/alert_probe.rs`, which drives the native alert
with no backend. A `probe` feature, off by default and never enabled by the application,
exposes the three it uses through `consent::probe`, and the example requires it; CI lints
the example with the feature on, since `--all-targets` skips an example whose features are
off, and fails if the application's own build enables it — checked with it off, on the
command line, and in the shell's default features. What this narrows is direct use of the
gate. It does not take the shell out of approvals: it is still the presenter that reports a
click, `Session::interrupt` and `terminate` still end a turn or a run, and a `Policy` still
sees each `Request`, its run id included.

**An account is four parts, and the core states only the ones it owns (#45).** Identity,
endpoint, billing and credential owner are defined in `architecture.md`, "Accounts". The
credential owner is a value on `Capabilities`, because it follows from the backend and every
backend has to say it; the other three have no type yet. On a CLI account all three are the
CLI's, and a field for them would hold a guess or nothing; the first account whose endpoint
the core knows is a gateway profile (#6), which is where that type belongs. **Rejected:** one
account struct with four optional strings, which would be empty for every account that exists
today, and a `CredentialProvider` for a CLI's sign-in, which has no token to give.

The account list is the config root's own entries, by name, and not a stored list: the
directory is what makes a Claude Code account exist, and a second record could name one that
is gone or miss one that is there. The cost is that an account exists once a run has been
started under it and not before, and that one mistyped name stays listed until its directory
is removed by hand; adding and removing accounts as acts of their own are not built here. A
backend that could not be built lists nothing, since the root is the backend's. The WebView
gains one command, `list_accounts`, which returns names it supplied itself in an earlier
session, the backend, the credential owner and the number of attached runs; it takes no
argument and changes nothing. The count is the shell's, from the sessions it holds, because the WebView forgets its
conversations on a reload while the runs under them go on.

**Rules out:** any method on a backend or a session that takes an approval decision; a
session id stored without the account and workspace it was created under, or a resume that
names either; a
capability read on the approval path; a backend that reports usage as zero when it has not
reported it; a cost figure shown as a subscription's bill; a helper path or MCP
configuration read from a settings file the model can reach; a second relay for the bridge;
a terminate that ends the CLI and leaves the command it was running; a sign-in failure
decided from the CLI's wording; a statement that an account's config directory is private
to that account's runs; an identity, endpoint or bill shown for a CLI account as if the core
had checked it; an account list that hides how many runs share one account.

## The gateway client runs on its caller's executor, and sends the credential to one place

**The core links an HTTP client, and still starts no executor (#4).** The client is `reqwest`,
on tokio. tokio is in the application already, since Tauri runs on it; `reqwest`, `hyper` and
`rustls` are not, and this brings them in. The reason is that `CredentialProvider` is
asynchronous, so a client that blocks would need a thread per request to wait for a token.
The core starts no runtime: these futures, and the connection tasks `reqwest` starts for
them, run on the tokio runtime of whoever polls them, which in the application is Tauri's.
The core names tokio itself for one timer. The Claude Code backend stays on its two threads.
No `reqwest` type is in the module's interface, so the choice can be changed inside it.

Its `json` and `form` features stay off, because they bring in `serde`, which the core does
not link (`crates/core/src/lib.rs`). Requests and events go through the JSON reader the Claude
Code backend already has.

**Rejected:** `ureq`, which has the smaller dependency tree and blocks; `hyper` used directly,
which leaves proxies, timeouts and connection reuse to be written here.

**A bearer token is sent to the endpoint the user chose, in every case the client can see.**

- *Redirects are not followed.* The address in one comes from the gateway or from whatever
  stands in front of it, and naming where a credential goes is core-owned state
  (`architecture.md`). A gateway that redirects is reported by its status.
- *Cleartext HTTP is refused unless the host is this machine.* The cost is that a gateway on a
  local network has to offer TLS. To be looked at again if #6 finds that such gateways are
  common: the exception would be one the user consents to per profile, not a default.
- *A loopback gateway is reached without the proxy in the environment*, which would otherwise
  be handed the whole request, the credential included.
- *A gateway's error text has the token taken out.* Gateways quote the key they reject.

**What is left open.** `invalidate()` still says nothing about which token was rejected, as the
run-is-a-value entry records. With the `static` provider that is harmless, since it holds
nothing to drop; the first provider that caches has to settle it (#7).

**Rules out:** a retry on anything but a 401, or more than one; a reply collected before it is
yielded; a reply that was cut off and is shown as complete.
