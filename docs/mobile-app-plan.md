# Monorepo Restructure & Mobile App Plan

> Detailed implementation plan for converting this repo into a monorepo housing both the existing `openhuman-copilot` Rust adapter and a new `openhuman-pi-chat` Expo mobile app that drives the adapter over Tailscale.
>
> **Status**: Designed (this session) — ready to execute next session.
> **Prior reading**: `~/.copilot/session-state/d59e1f6c-ca70-490a-a2da-374d8392a157/plan.md` (adapter design log), `~/.copilot/session-state/9b4b4c22-2db8-4cb7-803b-a7800e2faa91/research/https-ai-sdk-dev-docs-getting-started-expo-and-tel.md` (Expo + AI SDK research report).

---

## 1. Context

The OpenHuman + Copilot adapter is running on the Pi at `https://pi4.tailebbd07.ts.net/llm/` (Tailscale-only). Streaming OpenAI Chat Completions SSE is verified. Tailscale `serve` mounts:

| Path | Target |
|---|---|
| `/` | `127.0.0.1:7788` (openhuman-core RPC) |
| `/llm/*` | `127.0.0.1:9000` (adapter `/v1/*`, `/health`) |
| `/chat` | static `/home/chasehelton/.openhuman/web/index.html` (existing minimal web UI) |

**Goal of this plan**: native iOS/iPadOS/macOS app installable to your devices, driving the same adapter over the tailnet. Built with Expo + Vercel AI SDK.

---

## 2. Architecture Decisions (locked)

| Decision | Choice | Rationale |
|---|---|---|
| Client ↔ Pi shape | **Direct `streamText` in RN, no `useChat`, no API route** | The Pi adapter already speaks OpenAI SSE; `@ai-sdk/openai-compatible` consumes it natively. `useChat` requires the AI SDK's proprietary "UI message stream" format which our adapter does not emit. Adding an Expo Router API route just to translate would mean deploying another server for zero functional gain. |
| Repo shape | **Structured monorepo** with `services/adapter/` + `apps/mobile/` | Polyglot setup: `services/` = backend, `apps/` = clients. Room for future `apps/web/`, `packages/<shared-ts>/`. |
| JS package manager | **pnpm** | Best workspace story; what AI SDK Expo docs assume. |
| Build orchestration | **Lightweight root `package.json` proxy scripts** | No Turborepo yet; one JS app + one Rust crate doesn't benefit from build-graph caching. Promote later if 3+ JS packages emerge. |
| Expo template | **Default (Expo Router)** | Future screens slot in easily; AI SDK docs ecosystem matches. |
| Navigation | **Drawer (`@react-navigation/drawer`)** replacing the default tabs | Matches ChatGPT/Claude mobile UX. Chat is the home; conversation list and settings live in the drawer. |
| Persistence | **`expo-sqlite` with `conversations` + `messages` tables** | Real schema beats a JSON blob; future search/indexes free; SQLite ships with Expo Go. |
| Conversation titling | **First user message, truncated (~40 chars)** | Standard pattern; computed at render time (no separate title column required). |
| Model selection | **Per-conversation, switchable on the fly** via a header picker | Matches modern AI chat UX. List from `GET /llm/v1/models` cached at app start, falls back to hardcoded list. |
| Markdown | **`react-native-markdown-display` + `react-native-syntax-highlighter`** | Code blocks rendered + syntax highlighted; closest to ChatGPT/Claude look. |
| Theme | **System default + manual toggle in Settings** | iOS-native feel; manual override for preference. |
| Streaming UX | **Auto-scroll while streaming + Stop button + Copy on assistant messages** | The three highest-leverage features. Regenerate / edit deferred. |
| Server URL | **Configurable in Settings, default `https://pi4.tailebbd07.ts.net/llm/v1`** | Enables local testing (`http://localhost:9000/v1`) without rebuild; Settings has a "Test connection" health-check button. |
| Auth (client → adapter) | **None — Tailnet membership is the trust boundary** | Adapter stays in `OPENHUMAN_COPILOT_AUTH=disabled` mode for openhuman-core compatibility. |
| Distribution (this scope) | **Expo Go on phone for dev** | TestFlight build deferred to a separate session; bundle ID picked up front (`com.chasehelton.openhumanpichat`) to avoid migration. |
| Polyfills | `@ungap/structured-clone`, `@stardazed/streams-text-encoding` | Required for AI SDK streams parser; from the official Expo guide. `expo/fetch` ships in Expo Go on SDK 52+ — no custom dev client. |

---

## 3. Target Repo Layout (end of this work)

```
openhuman-copilot/                          ← repo root, same name
├── package.json                            ← root proxy scripts; "private": true
├── pnpm-workspace.yaml
├── .gitignore                              ← updated for node_modules, .expo, etc.
├── README.md                               ← updated to describe the monorepo
├── docs/
│   └── mobile-app-plan.md                  ← THIS DOCUMENT
├── services/
│   └── adapter/                            ← entire current Rust crate, relocated
│       ├── Cargo.toml
│       ├── Cargo.lock
│       ├── rust-toolchain.toml
│       ├── src/
│       ├── tests/
│       ├── examples/
│       ├── spike/
│       ├── scripts/
│       ├── deploy/
│       ├── target/                         ← gitignored
│       └── README.md                       ← existing adapter README
└── apps/
    └── mobile/                             ← new Expo app
        ├── package.json
        ├── tsconfig.json
        ├── app.json
        ├── eas.json                        ← stub; full setup deferred
        ├── babel.config.js
        ├── metro.config.js
        ├── polyfills.ts
        ├── app/
        │   ├── _layout.tsx                 ← root layout, drawer navigator
        │   ├── index.tsx                   ← chat screen (default route)
        │   └── settings.tsx
        ├── components/
        │   ├── MessageBubble.tsx
        │   ├── ModelPicker.tsx
        │   ├── Composer.tsx
        │   ├── DrawerContent.tsx
        │   └── MarkdownView.tsx
        ├── lib/
        │   ├── llm.ts                      ← provider factory
        │   ├── db.ts                       ← SQLite open + migrations
        │   ├── repo.ts                     ← conversation/message queries
        │   ├── settings.ts                 ← AsyncStorage-backed settings store
        │   └── theme.ts                    ← palette + useTheme()
        └── README.md
```

**Key invariant**: the deployed binary at `/opt/openhuman-copilot/openhuman-copilot` does NOT change. Only the source path changes. The systemd unit, env file, and Tailscale config are unaffected.

---

## 4. Implementation Phases

### Phase A — Repo Restructure (~30 min)

**Prereqs**: working tree clean, `main` at known commit, both services healthy.

1. From `~/Repos/openhuman-copilot`:
   ```bash
   git checkout -b restructure-monorepo
   ```
2. Move the Rust crate into `services/adapter/`:
   ```bash
   mkdir -p services/adapter
   git mv Cargo.toml Cargo.lock rust-toolchain.toml services/adapter/
   git mv src tests examples spike scripts deploy services/adapter/
   git mv README.md services/adapter/README.md
   git mv LICENSE services/adapter/LICENSE   # or keep at root — decide
   ```
   (Note: `target/` is gitignored already; the on-disk dir will rebuild in its new location on next `cargo build`.)
3. Remove stale `target/` symlinks if any and confirm `cargo build` works inside `services/adapter/`:
   ```bash
   (cd services/adapter && cargo build --release)
   ls services/adapter/target/release/openhuman-copilot
   ```
4. Re-deploy the binary to keep the live service current (no behavior change expected):
   ```bash
   sudo cp services/adapter/target/release/openhuman-copilot /opt/openhuman-copilot/openhuman-copilot
   sudo systemctl restart openhuman-copilot
   curl -fsS http://127.0.0.1:9000/health
   ```
5. Set up pnpm workspace at the new root:
   ```bash
   cat > pnpm-workspace.yaml <<'EOF'
   packages:
     - "apps/*"
     - "packages/*"
   EOF

   cat > package.json <<'EOF'
   {
     "name": "openhuman-copilot",
     "private": true,
     "version": "0.0.0",
     "scripts": {
       "dev:mobile": "pnpm --filter mobile start",
       "ios:mobile": "pnpm --filter mobile ios",
       "build:adapter": "cargo build --release --manifest-path services/adapter/Cargo.toml",
       "test:adapter": "cargo test --manifest-path services/adapter/Cargo.toml",
       "typecheck:mobile": "pnpm --filter mobile typecheck",
       "lint:mobile": "pnpm --filter mobile lint"
     },
     "engines": {
       "node": ">=20"
     }
   }
   EOF
   ```
6. Update root `.gitignore` to add JS-side entries: `node_modules`, `.expo`, `dist`, `.expo-shared`, `*.log`, `.DS_Store`, `.env.local`, `apps/*/ios`, `apps/*/android` (prebuilt iOS/Android dirs only created on bare/prebuild — Expo Go doesn't need them, but ignore proactively).
7. Replace the root `README.md` with a short monorepo overview pointing into `services/adapter/README.md` and `apps/mobile/README.md`.
8. Commit, push, open PR (or merge straight to `main` since you're solo):
   ```bash
   git add -A
   git commit -m "Restructure repo into pnpm monorepo (services/adapter + apps/mobile)"
   git push origin restructure-monorepo
   ```

**Done when**: `pnpm test:adapter` (running `cargo test`) passes from repo root, both services on the Pi remain healthy.

---

### Phase B — Scaffold Mobile App (~20 min)

From `~/Repos/openhuman-copilot/`:

1. Create the Expo app inside `apps/`:
   ```bash
   cd apps
   pnpm create expo-app@latest mobile --template default
   cd mobile
   ```
2. Add Expo Router drawer support + AI SDK + storage + markdown + polyfills:
   ```bash
   pnpm add ai @ai-sdk/openai-compatible \
     @ungap/structured-clone @stardazed/streams-text-encoding \
     expo-sqlite expo-constants @react-native-async-storage/async-storage \
     @react-navigation/drawer react-native-gesture-handler react-native-reanimated \
     react-native-markdown-display react-native-syntax-highlighter
   pnpm add -D typescript @types/react
   ```
3. Configure `app.json`:
   - `expo.name`: "OpenHuman Pi"
   - `expo.slug`: "openhuman-pi-chat"
   - `expo.scheme`: "openhuman-pi-chat"
   - `expo.ios.bundleIdentifier`: `com.chasehelton.openhumanpichat`
   - `expo.newArchEnabled`: `true` (Expo SDK 52+ default)
   - `expo.jsEngine`: `hermes` (default)
4. Add `polyfills.ts` at the app root (verbatim from research report § Polyfills).
5. In `app/_layout.tsx`, ensure `import "@/polyfills";` is the very first line.
6. Add `pnpm` scripts to `apps/mobile/package.json`:
   ```json
   {
     "scripts": {
       "start": "expo start",
       "ios": "expo start --ios",
       "typecheck": "tsc --noEmit",
       "lint": "expo lint"
     }
   }
   ```
7. Verify Expo Go boot:
   ```bash
   pnpm dev:mobile          # from repo root
   # Scan QR with Expo Go on iPhone (Tailscale connected). Default screen loads.
   ```

**Done when**: a blank Expo Router default screen loads on iPhone via Expo Go.

---

### Phase C — Data Layer (~45 min)

1. **`apps/mobile/lib/db.ts`** — open the SQLite database, run migrations:
   ```ts
   import * as SQLite from 'expo-sqlite';

   export const openDB = async () => {
     const db = await SQLite.openDatabaseAsync('openhuman.db');
     await db.execAsync(`
       PRAGMA journal_mode = WAL;
       CREATE TABLE IF NOT EXISTS conversations (
         id TEXT PRIMARY KEY,
         model TEXT NOT NULL,
         created_at INTEGER NOT NULL,
         updated_at INTEGER NOT NULL
       );
       CREATE TABLE IF NOT EXISTS messages (
         id TEXT PRIMARY KEY,
         conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
         role TEXT NOT NULL CHECK (role IN ('user','assistant','system')),
         content TEXT NOT NULL,
         created_at INTEGER NOT NULL
       );
       CREATE INDEX IF NOT EXISTS idx_messages_conv_created
         ON messages(conversation_id, created_at);
       CREATE INDEX IF NOT EXISTS idx_conv_updated
         ON conversations(updated_at DESC);
     `);
     return db;
   };
   ```
2. **`apps/mobile/lib/repo.ts`** — typed query helpers:
   - `listConversations(): Promise<Conversation[]>` (sorted by `updated_at desc`)
   - `getConversation(id): Promise<Conversation | null>`
   - `listMessages(conversationId): Promise<Message[]>` (sorted by `created_at asc`)
   - `createConversation(model: string): Promise<Conversation>` (generates UUID, returns inserted row)
   - `appendMessage(conversationId, role, content): Promise<Message>` (also bumps `conversations.updated_at`)
   - `updateMessageContent(id, content)` (used during streaming to grow the assistant message)
   - `updateConversationModel(id, model)`
   - `deleteConversation(id)`
   - `deleteAllConversations()`
3. **`apps/mobile/lib/settings.ts`** — AsyncStorage-backed settings store with TS types:
   ```ts
   type Settings = {
     theme: 'system' | 'light' | 'dark';
     serverUrl: string;
   };
   ```
   - Default `theme: 'system'`, `serverUrl: 'https://pi4.tailebbd07.ts.net/llm/v1'`.
   - Use `@react-native-async-storage/async-storage`. Provide `loadSettings()`, `saveSettings(partial)`, and a React context + provider for live reactivity.

**Done when**: `repo.createConversation('claude-sonnet-4.5')` then `repo.listConversations()` returns the row in a dev console / test.

---

### Phase D — Navigation Shell (~30 min)

1. Replace the default tabs scaffold with drawer navigation:
   - `app/_layout.tsx`: `<Drawer>` with `drawerContent={(p) => <DrawerContent {...p} />}`.
   - `app/index.tsx`: chat screen (default route — the one that opens on launch).
   - `app/settings.tsx`: settings screen.
2. **`components/DrawerContent.tsx`**:
   - Top: "+ New chat" button (creates a new conversation in DB, sets it as current, closes drawer).
   - Middle: scrollable conversation list. Each row shows truncated first message + relative time. Tap → set as current + close drawer. Long-press → "Delete conversation" action sheet.
   - Bottom: "Settings" entry (navigates to `/settings`).
3. **Current conversation state**: a top-level React context (`ConversationProvider`) holds `currentConversationId`, `setCurrentConversationId`, and a `refresh()` hook to re-fetch the conversation list when needed. The chat screen reads this; the drawer mutates it.

**Done when**: drawer opens, shows "+ New chat", tapping it creates a row in DB and lands you on a fresh empty chat screen; tapping past rows switches between them.

---

### Phase E — Chat Screen & Streaming (~60 min)

This is the meat. Reference: research report § "Recommended Path Option C" code block.

1. **`lib/llm.ts`** — provider factory parameterized by server URL:
   ```ts
   import { createOpenAICompatible } from '@ai-sdk/openai-compatible';

   export const makeProvider = (baseURL: string) =>
     createOpenAICompatible({ name: 'openhuman-pi', baseURL });
   ```
2. **`components/Composer.tsx`** — auto-growing TextInput + Send button (or Stop while streaming).
3. **`components/MessageBubble.tsx`** — renders one message:
   - role label ("you" / model name)
   - body wrapped in `<MarkdownView>` (assistant only; users render plain)
   - copy button on assistant messages (uses `expo-clipboard`)
4. **`components/MarkdownView.tsx`** — wraps `react-native-markdown-display`, themed for dark/light, with custom `code_block` and `fence` renderers that route through `react-native-syntax-highlighter` (use `prism-async-light` style; pick one or two themes for dark/light).
5. **`app/index.tsx`** (chat screen):
   - Header: drawer-toggle hamburger (left), model picker chip (center/right). Tap picker → modal/action sheet with model list.
   - On mount: if `currentConversationId` is null, create a default conversation. Load its messages from `repo.listMessages`.
   - Body: FlatList (or ScrollView for simplicity in v1) of `<MessageBubble>`s. Auto-scroll to bottom on new message or while streaming.
   - Composer at bottom.
   - On send:
     1. `repo.appendMessage(convId, 'user', text)` → re-set local state.
     2. Insert assistant placeholder row via `repo.appendMessage(convId, 'assistant', '')`.
     3. Call `streamText({ model: provider(model), messages: [...history] })` with an `AbortController`.
     4. `for await (const delta of result.textStream) { setLocal(...); repo.updateMessageContent(assistantId, accumulated); }`
     5. On error: write `[error] ${msg}` into the assistant message; surface a toast.
     6. On stop button: call `abortController.abort()`; mark message as truncated.
6. **Model list fetch**: on first app open (or when serverUrl changes), `GET ${serverUrl}/models`, cache the array in AsyncStorage. Fallback list: `['claude-sonnet-4.5', 'claude-opus-4.7', 'gpt-5', 'gpt-5-mini', 'claude-haiku-4.5']`. Model picker reads from cache.

**Done when**: typing a message in Expo Go on iPhone produces token-by-token streamed output from the Pi, with markdown + code blocks rendering, and the assistant message is persisted (re-opens correctly on app restart).

---

### Phase F — Settings Screen (~30 min)

`app/settings.tsx` contains:

1. **Theme selector** — segmented control: System / Light / Dark. Bound to `settings.theme`. `lib/theme.ts` exposes `useTheme()` which reads `useColorScheme()` blended with the manual override.
2. **Server URL** — TextInput preloaded with current value. "Test connection" button: pings `${url.replace('/v1','')}/health` (or `${url}/models`) and reports OK/error. "Save" button persists to AsyncStorage and re-creates the provider in `lib/llm.ts`.
3. **Clear all conversations** — destructive button with confirmation alert (`Alert.alert`). Calls `repo.deleteAllConversations()`, navigates to drawer + new chat.
4. **About** — app version (from `expo-constants`), short note about Tailscale prerequisite.

---

### Phase G — Theme Application (~20 min)

1. **`lib/theme.ts`** exposes:
   ```ts
   type Palette = { bg, panel, panel2, border, text, muted, accent, user, assistant, err };
   export const dark: Palette = { ... };
   export const light: Palette = { ... };
   export const useTheme = () => Palette;   // reads settings.theme + useColorScheme()
   ```
2. Every component reads colors from `useTheme()` rather than hardcoded constants.
3. Status bar adapts via `<StatusBar style={isDark ? 'light' : 'dark'} />` from `expo-status-bar`.

---

### Phase H — Polish & Verify (~30 min)

1. Keyboard handling — `KeyboardAvoidingView` around composer.
2. Empty states — "No conversations yet" in the drawer; "Send a message to start" in the chat body.
3. Long-press copy on user messages too (not just assistant).
4. Test the full path on a real iPhone:
   - Confirm Tailscale active.
   - Open Expo Go, scan QR.
   - Create new conversation. Pick model. Send message. Watch stream.
   - Background app, return — conversation persists.
   - Switch model mid-conversation. Send another message. Confirm new model takes effect.
   - Hit Stop mid-stream. Confirm message is truncated cleanly.
   - Copy an assistant message. Paste somewhere. Confirm markdown stays raw (not rendered) in the clipboard.
   - Toggle theme to Light / Dark / System. Confirm rerender.
   - Settings → bogus URL → Test connection → see error. Restore default URL.

**Done when**: every item above behaves correctly on a real iPhone via Expo Go.

---

## 5. Acceptance Criteria

A reviewer (or you in two months) should be able to:

1. Pull this repo, run `pnpm install` at the root, then `pnpm dev:mobile` and scan the QR with Expo Go on an iPhone that has Tailscale active.
2. Within 10 seconds see a chat UI with a drawer.
3. Create a new chat, send a message, and see streaming tokens come back from `claude-sonnet-4.5` via the Pi.
4. Switch to a different model mid-conversation; next message goes to the new model.
5. Background the app for hours, return, find every prior conversation intact.
6. Change the Server URL to `http://<laptop-lan-ip>:9000/v1` (with a local dev adapter running on the Mac) for local debugging, verify it routes there.
7. Cleanly tear down with "Clear all conversations" in Settings.

Additionally, on the adapter side:
- `cd services/adapter && cargo test` passes.
- `sudo systemctl status openhuman-copilot openhuman-core` both show `active (running)`.
- `curl -fsS http://127.0.0.1:9000/health` returns `{"status":"ok"}`.

---

## 6. Open Risks & Deferred Items

| Item | Status | Notes |
|---|---|---|
| Phase 6 adapter hardening | **Deferred** | Crash-loop protection, structured per-request logging, request-size caps, README troubleshooting section. Tracked separately. |
| Phase 7 native tool bridge | **Blocked / deferred** | Only revisit if prompt-guided tool calling proves unreliable. |
| TestFlight build via EAS | **Deferred** | Bundle ID set up front (`com.chasehelton.openhumanpichat`); actual `eas build` + Apple Developer cert pipeline is a separate session. |
| iOS background SSE drop | **Known limitation** | iOS may suspend → kill the SSE stream when app backgrounds. v1 mitigation: stop button + retry. Future: detect partial responses and offer "continue from here". |
| CI (GitHub Actions) | **Deferred** | Suggested first jobs: `cargo test` for adapter, `pnpm typecheck` for mobile. |
| Regenerate-last-response / edit-last-user-message | **Deferred** | ~20 LOC each; revisit after dogfooding. |
| Adapter auth re-enable | **Deferred** | Currently `OPENHUMAN_COPILOT_AUTH=disabled` for openhuman-core compatibility. Tailnet membership is the trust boundary. If the adapter is ever exposed via Funnel (public Internet), MUST re-enable auth and configure openhuman-core to send a bearer. |
| LLM-generated conversation titles | **Deferred** | Out of v1; currently using first user message truncated. Easy follow-up. |
| Cross-device sync of conversations | **Out of scope** | Each device has its own SQLite. Shared state = the model itself, not history. iCloud sync is a possible future feature. |
| Voice input, image attachments, push notifications | **Out of scope for v1** | None planned. |
| Tool/function calling from mobile | **Out of scope for v1** | Adapter exposes tools, but mobile UI v1 doesn't drive them. |
| Web target | **Not built** | If desired later, `expo export --platform web` from `apps/mobile/`. The existing `/chat` static page on the Pi covers the web use case for now. |

---

## 7. Reference Material

- **Vercel AI SDK Expo guide**: <https://ai-sdk.dev/docs/getting-started/expo>
- **`@ai-sdk/openai-compatible` provider**: <https://ai-sdk.dev/providers/openai-compatible-providers>
- **Expo `expo/fetch` API**: <https://docs.expo.dev/versions/latest/sdk/expo/#expofetch-api>
- **Expo SDK 52 changelog (intro of `expo/fetch`)**: <https://expo.dev/changelog/2024/11-12-sdk-52>
- **`expo-sqlite`**: <https://docs.expo.dev/versions/latest/sdk/sqlite/>
- **`react-native-markdown-display`**: <https://github.com/iamacup/react-native-markdown-display>
- **`react-native-syntax-highlighter`**: <https://github.com/conorhastings/react-native-syntax-highlighter>
- **Drawer navigator**: <https://reactnavigation.org/docs/drawer-navigator>
- **Tailscale Serve**: <https://tailscale.com/kb/1242/tailscale-serve>
- **Tailscale HTTPS (LE certs)**: <https://tailscale.com/kb/1153/enabling-https>
- **Adapter research report (this session)**: `~/.copilot/session-state/9b4b4c22-2db8-4cb7-803b-a7800e2faa91/research/https-ai-sdk-dev-docs-getting-started-expo-and-tel.md`

---

## 8. Quick-Start Checklist (next session)

When you sit down to do this work:

- [ ] `cd ~/Repos/openhuman-copilot && git pull && git checkout -b restructure-monorepo`
- [ ] Phase A: move Rust crate into `services/adapter/`, set up `pnpm-workspace.yaml` and root `package.json`
- [ ] Redeploy adapter binary to `/opt/openhuman-copilot/`, restart service, verify `/health`
- [ ] Phase B: `cd apps && pnpm create expo-app@latest mobile --template default`
- [ ] Phase B: install all the deps listed in §4 Phase B
- [ ] Phase B: configure `app.json` (bundle ID, scheme, new arch)
- [ ] Phase B: drop in `polyfills.ts`, wire `app/_layout.tsx`
- [ ] Phase C: implement `lib/db.ts`, `lib/repo.ts`, `lib/settings.ts`
- [ ] Phase D: drawer navigator + `DrawerContent`
- [ ] Phase E: chat screen, composer, message bubble, markdown view, streaming
- [ ] Phase F: settings screen (theme, server URL with health check, clear data)
- [ ] Phase G: theme palette + `useTheme()` everywhere
- [ ] Phase H: verify on real iPhone via Expo Go
- [ ] Commit each phase as its own commit; squash-merge or just push to `main` at the end
