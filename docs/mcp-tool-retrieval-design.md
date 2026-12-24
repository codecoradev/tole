# MCP tool retrieval by meaning (shared seam with skills) — design note

Status: **phase 1 is built, opt-in and off by default**
(`TOLE_TOOL_DEF_INDEX=local`); what the code does, and where it differs from
the proposal, is in "Implementation status" at the end. Phases 2 and 3 are
proposals (#875). Split out of #601 and #750 (owner
decision, 2026-11-16): everything else in those issues is built — the
external-wrapper sandbox for third-party stdio servers, opt-in lazy
start, unattended-run rules. Part of the
integration/plugin track (scope order decided 2026-11-11: **own
integrations first, third-party second**). Related:
[skills-registry-design.md](skills-registry-design.md) (the sibling
seam, `SkillIndex`, #590/#591),
[sandbox-design.md](sandbox-design.md) §9.1.2 (lazy start),
[third-party-plugins-design.md](third-party-plugins-design.md) (the
plugin lock #599).

## 1. Problem

Every configured server's tool descriptions ride in one shared context,
on every turn, whether or not the turn touches them:

- **Token cost:** `register_tools` (`crates/tole-core/src/mcp.rs`) puts
  up to 64 tools per server into the registry, each with its full
  server-supplied description and schema. Cost grows linearly with the
  number of servers, not with what the task needs — the same disease
  the `SkillIndex` seam (#590) removed for skills.
- **Cross-server shadowing:** the Invariant Labs finding in
  [third-party-plugins-design.md](third-party-plugins-design.md) §2 —
  one server's *description* can rewrite how the model uses another
  server's tool without the malicious tool ever being called. Having
  every description always resident maximises this surface.
- **Lazy start defers the process, not the descriptions:**
  `[sandbox] lazy_start` (#750, sandbox-design.md §9.1.2) registers
  tools from the stored snapshot and starts nothing — so the snapshot's
  descriptions still all enter the context. Retrieval is the missing
  half.

The idea (Tool Search style): put tool *definitions* in context only
when they are relevant to the turn, retrieved by meaning — through the
**same seam as skills**, so one retrieval serves both.

## 2. Evidence

Carried over from
[skills-registry-design.md](skills-registry-design.md) §3, where the
numbers live; summarised here because the same conclusion applies:

- **Anthropic Tool Search Tool (2025):** deferring definitions and
  searching on demand cut context use **85%** (~77K → ~8.7K tokens) and
  *raised* MCP-eval accuracy (Opus 4: 49% → 74%; Opus 4.5: 79.5% →
  88.1%). Their guidance: keep the **3–5 most-used always loaded**,
  defer the rest; worthwhile beyond ~10 items or ~10K tokens. This is
  direct evidence for MCP tools, not an analogy from skills.
- **SkillsBench** and the token-matched memory-module study: retrieval
  helps, but *irrelevant retrieved items are not free* — a similarity
  floor and "fewer, or zero, is fine" are part of the design.
- **SkillJack / Agent Skills in the Wild / postmark-mcp:** descriptions
  are an attack surface (tool poisoning, rug pull, shadowing). The
  mitigations already built — the plugin lock, tool-manifest hash,
  rug-pull guard, sandbox — must not be weakened by retrieval. §4.2 is
  about exactly that.

**Conclusion:** retrieval for MCP tool definitions is strongly
supported by the evidence and matches the owner's direction already
recorded for skills ("recall only the top 5–10 by meaning"). The risk
to manage is not quality, it is trust: the index must never become a
bypass of the lock.

## 3. Design

### 3.1 The shared seam

Reuse the `SkillIndex` *shape* (`crates/tole-core/src/skills/index.rs`,
#590) as a general **retrieval seam**, not by embedding tool text in
the skill index. A separate trait, same idiom:

```
trait ToolDefIndex: Send + Sync {
    fn label(&self) -> &'static str;
    /// Up to k candidates for query, best first, filtered (floor, tier).
    fn search(&self, query: &str, filter: &ToolFilter, k: usize)
        -> Result<Vec<ToolCandidate>, String>;
    /// Create/update the entry for one tool, keyed by (server, tool).
    fn upsert(&self, entry: &ToolIndexEntry) -> Result<(), String>;
}
```

- `ToolCandidate` is **only** `(server, tool_name, score)` — no text.
  The index returns *ids*, never descriptions or schemas. This mirrors
  the skill seam's rule (§4.2 of the sibling design: "the index only
  *finds* names") and is the security linchpin of §4.2 below.
- One retrieval module, two frontends: the skill selector and the tool
  selector both call their index with the same query discipline
  (owner-written brief + profile role, never tool output — a web page
  must not steer which definitions load). Where the owner wants one
  source of truth (uteke), the *same* uteke instance answers both
  searches under different tags/tables; tole keeps the two traits so
  the adapters, filters and lifecycles stay independently evolvable.

### 3.2 What is indexed

`upsert` runs **at registration**, from the locked manifest only (see
§4.2): the entry text is the tool's name + description + parameter
names from the manifest tool. The index is a cache derived from the
lock; it is never authoritative and can be dropped and rebuilt from
the lock at any time (and is, on any hash mismatch).

### 3.3 What is in context when

```
per task (session start / each delegation / discussion participant):
  always loaded  pinned tools: the 3–5 most-used per server
                 (owner-chosen "pinned" list in config; default
                 empty in phase 1 → see Open decisions)
  roster stubs   every registered tool as a one-line stub:
                 `server.tool — one-line description` (the manifest
                 description truncated to its first line / ~100 chars)
  retrieved top-K by meaning, K = 5 default, max 10, above a floor
  on demand  `search_tools(query)` tool, ReadOnly (the skill_search
             pattern; the model escalates from stub to definition)
```

- **Full schema + description enter the context only for pinned and
  retrieved tools.** Everything else stays a stub, so the model knows
  the tool exists (needed: the roster and approval UX still name
  tools) without paying for it or being steered by long text. This is
  the shadowing mitigation: a hostile full description is only in
  context after retrieval judged it relevant — and even then it is the
  *locked* bytes.
- **Trigger: per task, not per turn** — the same cadence as skill
  selection, for the same prompt-cache reason (the list is fixed at
  task start; mid-task additions arrive as a one-time note in the next
  message, never a system-prompt rewrite). `search_tools` covers
  mid-task shifts.
- **Fallback when retrieval returns nothing** (below the floor, index
  unavailable, uteke not installed): stubs only, and a one-line note
  "MCP tools not retrieved this task; use search_tools". Failures are
  warnings, never errors — startup-degrading, same contract as the
  uteke probe. Zero retrieval must never make a session unusable.
- **Measured** by the existing `usage_report` (index tokens, cache
  hits), the same adoption-gate discipline as the skills doc.

## 4. Answers to the four open questions

### 4.1 Retrieval source

**Decision: phased. Lexical first, uteke-backed semantic later; tole
never embeds locally.**

| Phase | Source | Why / why not |
|---|---|---|
| 1 | `LocalIndex` idiom from the skill seam: lexical (token-set) match over the descriptions from the lock, in-process, zero new deps | A lexical index over ~dozens of tools is fully adequate (tool names and descriptions are keyword-dense: "send email", "create issue"). No binary-size cost, no embedding model, no cloud, ships behind a flag immediately. |
| 2 | `UtekeToolDefIndex` (`uteke doc` adapter, tag `tool_def`), same pattern as `UtekeDocIndex` for skills | Semantics matter once descriptions are vague or multilingual; uteke already has the OSS embedding backends (local ONNX default), the parent tree and hybrid search. Recall runs once per task, so a CLI/server call is affordable. |
| never | tole-local embeddings | The sibling design already rejected embedding `uteke-core` (binary size, coupling — the cora precedent). A *second* local embedder in tole would duplicate that surface with none of the maintenance. |

**Rationale:** the Anthropic -85% evidence is about *deferring*, not
about which similarity function found the tool; the cheap mechanism
captures most of the win and the risk-free part of it. The seam trait
means phase 2 is a new adapter, not a redesign — exactly how the skill
seam went local-first then uteke.

**Alternatives considered:** the `uteke skill` registry (Cloud-only,
no push; tool descriptions are not skills — wrong entity); one shared
index for skills *and* tools in a single uteke namespace (rejected:
filters and lifecycles differ, and a retired skill must not retire a
tool; keep one retrieval discipline, two index frontends).

### 4.2 Interaction with the plugin lock and the tool-manifest hash

**Decision: the index returns ids; only the LOCKED manifest supplies
bytes. The index is never a load path.**

Exact flow (the security-critical part):

```
1. approve (as today, #599): owner approves the manifest;
   the lock entry stores tools + description/schema hashes
   and the entry's manifest_hash.
2. registration: the host runs the lock's pre-start decision
   (refuse_unseen) exactly as today — an unapproved, revoked or
   moved server registers nothing, with or without retrieval.
3. index: for each tool registered from the LOCKED entry
   (eager manifest or the #750 snapshot), `upsert` a
   (server, tool) entry whose text is that manifest's
   name + description + parameter names. The entry records
   the manifest_hash it was built from.
4. retrieval: `search` returns candidates as ids + score only
   — never description or schema text. (If a future adapter
   returns text, tole discards it.)
5. load: the definition the model sees (stub expansion, schema,
   `search_tools` result) is read from the LOCKED entry's stored
   tool, and only after re-hashing it against the recorded
   description/schema hash — the same per-item check the lazy
   snapshot already does (`lazy_tools`, mcp/lazy.rs).
   An id the index returns that has no matching locked tool is
   dropped silently-plus-ledger-line, like a skill name with no
   local file.
6. rug-pull guard unchanged: on every live connect, the manifest
   hash is checked as today; a mismatch refuses the server and,
   with lazy start, refuses every later call. Retrieval adds no
   new check and removes none.
```

Invariants, stated:
- **The index is downstream of the lock**, never parallel to it. Any
  mismatch between the index's recorded `manifest_hash` and the lock
  entry's discards the index entry (rebuilt from the lock), so a
  stale or tampered index can at worst *hide* a tool, never *show*
  unapproved bytes.
- Descriptions served to the model are **the locked bytes**, so a
  poisoned description that somehow got past approval is at least the
  *auditable* one (`tole plugin diff` shows it), never a fresh
  injection point introduced by retrieval.
- The index lives under `$CODECORA_HOME/tole`, same trust zone as the
  lock and skill approvals.

**Alternative considered:** index the *live* descriptions on each
connect — rejected outright: it makes the index a second, unchecked
manifest and re-opens the rug-pull window the lock closed.

### 4.3 Interaction with lazy start

**Decision: start-on-demand at selection — the already-built lazy path
— plus an explicit note when the server is dormant.**

Retrieved-or-pinned tools of a `lazy_start` server keep exactly the
#750 behaviour (sandbox-design.md §9.1.2): the tool is registered from
the snapshot, the first *call* runs pre-start, the sandboxed launch,
and the live-manifest admit, in that order. Retrieval changes nothing
about the call path — it only changes which definitions are in
context. So:

- A retrieved tool whose server is dormant is usable immediately: the
  first call starts the server inside the sandbox (the normal launch
  path, `max_servers`, one startup line). No new code path.
- **Selection itself never starts anything** (no start on
  retrieval/pinning, only on call) — keeps the cost profile of lazy
  start and keeps `max_servers` meaningful.
- **Note:** the roster stub for a dormant server's tools says
  "server not running; starts on first call". Resources, prompts and
  `/mcp:` listings stay unoffered while dormant, as in §9.1.2.

**Alternatives considered:** defer the start to the next turn
(rejected: a refusal must not be laundered into a silent no-op, and
per-call start is already correct); start on selection (rejected:
defeats lazy start's purpose for retrieval hits the model never
calls).

### 4.4 Approval and risk classification

**Decision: nothing changes. Retrieval sits strictly BEFORE the
approval gate and decides only WHICH definitions are in context.**

- Every MCP tool stays **`Risk::Write`** (`McpTool::risk`,
  crates/tole-core/src/mcp.rs — trust model: never trust server
  metadata with the risk tier). Retrieval cannot lower a tier, and
  stubs, retrieved tools and pinned tools all go through the identical
  per-call approval gate.
- `action_summary` stays as it is (#1041): the kind, effect and target
  come from the configured server name and the wire tool name, never
  from the description — so what retrieval put in context cannot
  influence what the approval line *says*.
- `search_tools` itself is **ReadOnly** and, like `skill_search`,
  returns data, not instructions; its results are treated as candidate
  ids resolved through the locked manifest (§4.2), not as text the
  model should obey.

Invariant: **retrieval answers "which definitions does the model see",
never "which calls are allowed".** The gate, the ledger and the
sandbox are untouched by this feature.

## 5. Phases

Following the owner's scope order (own integrations first, third-party
second) and the flag discipline of #750/#590:

- **Phase 1 (minimal, own integrations first):** the `ToolDefIndex`
  seam + a `LocalIndex` (lexical) adapter; per-task top-K selection
  with floor; stubs for the rest; `search_tools` (ReadOnly); everything
  behind `TOLE_TOOL_DEF_INDEX=local` (env var, opt-in, default off —
  the `TOLE_SKILL_INDEX` precedent; env, not config, so a cloned repo
  cannot turn it on). First-party servers (cora, uteke, laya, nginjen)
  only: third-party lock entries are simply not indexed in phase 1,
  so the most hostile descriptions stay always-full-load (visible,
  auditable) until the owner widens scope.
- **Phase 2:** the `UtekeToolDefIndex` adapter (`uteke doc`, tag
  `tool_def`; `TOLE_TOOL_DEF_INDEX=uteke`), pinned tools, notes on
  mid-task additions, `tole doctor` line, and the adoption gate
  (evals Tier 2: all-loaded vs stubs+top-K on success and tokens,
  token-matched baseline).
- **Phase 3 (owner decision):** extend to third-party lock entries;
  consider a server-level "retrieval-only" admission mode where
  nothing from a server is resident unless retrieved.

## 6. Open decisions left for the owner

1. **Pinned tools:** is there an owner-chosen always-loaded set
   (config `pinned = [...]` per server), or is the stub-only roster
   enough for phase 1? (Anthropic guidance says 3–5 pinned; but with
   stubs present, pinning may be unnecessary until K misbehaves.)
2. **Embedding provider / cloud dependency for phase 2:** local ONNX
   via uteke, or an API embedder? Tool descriptions leave the machine
   under an API embedder — the sibling design's hygiene rules apply;
   this is a policy call, not made here.
3. **When third-party servers join** (phase 3), and whether the
   index-under-lock discipline alone is enough or third-party tools
   should additionally cap K per server.
4. **K default** (proposed 5, max 10) and the similarity floor value
   for the lexical phase (a lexical "floor" is a score threshold,
   calibrated like `TOLE_SKILL_FLOOR` was: a starting value, checked
   on a real roster, not a calibrated one).
5. Whether `search_tools` should also search skills (one tool, both
   indexes) or stay separate from `skill_search`.

## 7. References

Issues: #875 (this), #601, #750, #594 (sandbox/mcp track), #599
(plugin lock, tool-manifest hash), #590 (`SkillIndex` seam), #591
(skill approval). Documents:
[skills-registry-design.md](skills-registry-design.md) (sibling seam,
evidence, phases), [sandbox-design.md](sandbox-design.md) §9.1.2 (lazy
start), [third-party-plugins-design.md](third-party-plugins-design.md)
(lock, tiers, Risk::Write). Code anchors (current, for the
implementer): `crates/tole-core/src/skills/index.rs` (seam shape),
`crates/tole-core/src/plugin_lock.rs` (`manifest_hash`,
`snapshot`, `LockEntry`), `crates/tole-core/src/mcp.rs`
(`register_tools`, `McpTool::risk`, `action_summary`),
`crates/tole-core/src/mcp/lazy.rs` (`lazy_tools`, `LazyServer::ensure`).

## Implementation status (phase 1)

What the code does with `TOLE_TOOL_DEF_INDEX=local` (#875, #1553, #1554).
With the variable unset (the default) none of this runs and the request is
byte for byte what it was. Where this section and the design above differ,
this section describes the code.

**Seam.** `tole-core::tools_def_index`: the `ToolDefIndex` trait and the
lexical `LocalToolDefIndex`. A candidate is `(server, tool, manifest_hash,
score)`; the index never supplies text.

**What is deferred.** At the end of the roster build
(`tool_def_recall::defer_tools`, so every face) the registered MCP tools of
first-party servers that have a tool list in their lock entry are indexed and
marked deferred. It starts from what registered: a refused, revoked or
filtered-out tool cannot be suggested. Not deferred, and sent as before:

- third-party servers, and entries whose lock holds only a hash;
- `mcp_cora_cora_review_prepare` and `mcp_cora_cora_review_finalize`: the
  system prompt and the review gate name them;
- the connected tools a discussion's owner allowed its helpers;
- everything, when filling the index fails.

**Requests.** A deferred tool is left out of the `tools` array and named in the
description of `search_tools`: names only, not the one-line stubs of §3.3, and
at most 1,024 bytes, so names past that are counted ("and N more").
There is no automatic top-K at task start and no `pinned` setting; the model
searches (default 5 results, at most 10; every exact name in the query is
returned, even past the limit). The result carries each match's definition and is also the
selection: `provider::tool_specs` reads it from the transcript and appends
those tools, in selection order, from the next request of the same turn. A
deferred tool called by name without a search is selected too. When a search
fails because of the index, the result selects every deferred tool.

**Definitions.** A selected tool is sent with the input schema its server
declared, from the admitted manifest (eager) or the locked snapshot (lazy
start, nothing is started), nested under `arguments`, the shape the call has.
The schema is at most 8 KiB and 16 levels deep, its descriptions, titles
and comments are cleaned and cut at 400 characters, a `default` or `examples`
value that cleaning would change is left out, and `$defs` move to the root so
references resolve. A schema that is larger, deeper, not an object, refers
outside itself or to a missing definition, or has a name or value that cleaning would change is replaced
by the generic object. The tool description is still the approval-line text,
cut at 200 characters. Tools sent without a selection keep the generic object.

**Trust.** A deferred tool stays registered, so lookup, risk (`Write`), allow
and deny patterns, the approval text and the lock checks are the same code on
the same data. Only a result of `search_tools` or a call by name selects, and
a selection can only show a definition the owner approved.

**Resume and compaction.** Nothing is stored: the selection is computed from
the transcript, so a resumed session sends the same list. Compaction drops the
summarized part from the request, and with it selections made only there; the
model searches again.

**Prompt cache.** The `tools` array comes before the messages in the prefix a
provider caches. Until something is selected the prefix is as stable as before.
A selection appends to the array, so the tool definitions before it are
unchanged, but everything after the array (system prompt, conversation) is at a
new position: the next request reads it uncached, once per search that selects
something new. With a long conversation that can cost more than the definitions
saved, so searching early and for several tools at once is cheaper. The retry
of an unexpected cache miss (#1474) does not fire for this one.

**Size.** `crates/tole-cli/tests/tool_def_deferral.rs` measures the serialized
`tools` array, built-in tools included, for one server with 33 tools: 20,918
bytes with the index off, 9,360 with it on. The `search_tools` definition costs
several hundred bytes plus the names, so with a few tools it can be larger than
what it replaces.

Still open: the uteke/remote adapter, third-party servers, pinned tools and
top-K at task start, a longer description for selected tools, and the K and
floor calibration on a real roster.
