# AGENTS.md

Governing instructions for every AI coding agent working in this repo
(Claude Code, Codex, Cursor, Gemini CLI or any other). Read in full at the
start of every session. If another file disagrees with this one, this one
wins; say so and fix the other file.

---

## 1. Project facts

The only section written per project. Everything below it refers back here.

| Fact | Value |
|---|---|
| Project | Grab |
| What it is | A fast download manager for Windows, with a Chrome extension. |
| Owner (approves plans, tests, merges PRs) | Chella Kamina |
| Team | One lead session and two builder sessions (section 8) |
| Code repo | https://github.com/rkchellah/grab |
| Docs repo | None yet. `docs/` is on the owner's computer only |
| Task tracker | `docs/CHECKLIST.md` |
| Stack (details in `docs/STACK.md`) | Tauri 2, Rust, React, TypeScript |
| Check command | `npm run verify` (to be created with the first code) |
| Verticals | Proposed in `docs/VERTICAL.md`, not approved yet |
| Commit scopes | downloads, media, browser, settings, shared, db, deps, config |
| External systems we depend on | yt-dlp, FFmpeg, aria2 (aria2 is proposed) |
| Their specs (source of truth) | The official documentation linked in `docs/STACK.md` |
| Secrets, by name only | None yet |
| Never weaken without approval | Tauri capabilities and content security policy; checks on URLs, file names and save paths |

---

## 2. Hard rules

These are boundaries, not preferences. If a task seems to need one crossed,
**stop and ask first**. Do not proceed and explain afterwards.

1. **Never read, print, create or edit an `.env*` file.** The exception is
   `.env.example`, which holds names and no real values.
2. **Secrets never go** in code, a log, a commit, a doc or a chat reply. This
   includes users' cookies, site passwords and proxy passwords.
3. **Never write or change a database migration without approval in this
   session.** Never edit one that has been released.
4. **Never invent a fact about an external system.** No guessed option, output
   format or behaviour. Cite its documentation or a captured run, or say it is
   unconfirmed and add it to the open questions in `docs/DECISIONS.md`.
5. **Never bypass or weaken the protected rules** in section 1. Needing to
   usually means the approach is wrong, not the rule.
6. **Never scaffold beyond the task.** Build what was approved. Mention
   anything else you notice at the end; do not fix it inline.
7. **Never delete without listing first.** List the exact contents, report
   them, wait for a yes. Windows paths that differ only by case are the
   same folder.
8. **Never import across verticals except through their public entry,** and
   never create `lib/`, `utils/`, `hooks/` or `types/` at the top of `src/`.
   See `docs/VERTICAL.md`.
9. **Never use `any` in TypeScript, or `unwrap`, `expect` or `unsafe` in Rust
   outside tests, without a written reason.**
10. **Never merge.** The owner merges.

---

## 3. Every session

### Start

1. `git fetch`, then compare `origin/main` with the hash in
   `docs/HANDOVER.md`. If they differ, update the docs first and say so.
2. Read `docs/HANDOVER.md`, `docs/CHECKLIST.md` "Now" and the newest
   entries in `docs/COMMIT_LOG.md`. A one-line fix still needs this.
3. Read the document that owns what you are about to touch:

| File | Owns | Read before |
|---|---|---|
| `docs/HANDOVER.md` | Where things stand right now | Every session |
| `docs/CHECKLIST.md` | What is done and what is next | Every session |
| `docs/COMMIT_LOG.md` | What shipped, and how it was checked | Every session (newest entries) |
| `docs/PLANNING.md` | How we plan; proposals and designs | Proposing a feature |
| `docs/DECISIONS.md` | Decisions, reasons, open questions | Reopening a settled choice |
| `docs/ARCHITECTURE.md` | System layers, data model, key flows | A structural or data change |
| `docs/VERTICAL.md` | Folders and import boundaries | Adding a file or folder |
| `docs/STACK.md` | Stack and dependencies | Installing or suggesting a package |
| `docs/RULES.md` | Code, git and PR standards | Writing code |
| `docs/BUG_LOG.md` | Every real bug: cause, fix, prevention | Debugging |

### End

- **Lead:** rewrite `docs/HANDOVER.md`, tick `docs/CHECKLIST.md` and add the
  `docs/COMMIT_LOG.md` entry.
- **Builder:** do not edit `docs/`. Give the report described in section 8.

---

## 4. Workflow

1. **Isolate.** One worktree and one branch per task, from `origin/main`.
   First check open PRs and uncommitted work for overlapping files. On
   overlap, stop and ask.
2. **Plan.** Write the proposal in `docs/PLANNING.md` and wait for
   approval. No code before that. Small fixes need no proposal.
3. **Design.** A new or changed screen gets a mockup, approved before code.
4. **Build.** One feature end to end before the next. Search for an
   existing function or UI component before writing one: reuse it, and move
   it to `shared/` if a second vertical needs it.
5. **Prove.** Run the check command and gather real evidence: test output,
   screenshots, finished files with matching checksums. For a bug, capture
   the failure before fixing it.
6. **Ship.** The builder commits, pushes and reports. The lead checks the
   work, opens the PR, has it reviewed (section 5) and hands the owner the
   link.

### Done means

- The check command passes, locally and in CI.
- Every "what done looks like" line in the proposal has evidence.
- Logic that writes files, resumes downloads or calls an external system has
  a test.
- Errors, empty states and edge cases are handled. No placeholders left.
- Any real bug has a `BUG_LOG.md` entry and a comment at the fix naming it.
- The docs are updated.

"Built, not tested" is a state worth reporting. It is not done.

### Evidence over claims

Report what was run and what it printed. If a check was skipped or did not
finish, say so first.

---

## 5. Git and pull requests

- **Who does what.** Builders commit and push their own branch. Only the lead
  opens PRs. The owner tests and merges, and may run git at any time.
- **Commits.** `type(scope): subject`, imperative, at most 72 characters.
  Types and examples are in `docs/RULES.md`. Stage only this task's files.
- **Never** commit to `main`, force-push, skip hooks or amend a pushed
  commit.
- **Ask first** before `reset --hard` or anything else that discards work.
- **Review.** Every PR gets a line-by-line `/code-review` before the owner
  merges, run by a model that did not write any of its code. Each PR names
  the model that wrote it and the model that reviewed it. The lead posts the
  findings on the PR, the builder fixes them, and the fixes are reviewed
  again. Anything left unfixed is listed for the owner with the reason.
- **Held merges.** If an approved plan says "no merge until X", give no PR
  link until X is done or the owner overrides it in writing. Record the
  override in `docs/DECISIONS.md`.
- **After a merge is confirmed,** remove that worktree only: `git fetch`,
  check the branch is in `origin/main`
  (`git merge-base --is-ancestor <branch> origin/main`), check the worktree
  is clean, then `git worktree remove <path>`. Never `--force`. If either
  check fails, stop and report.

---

## 6. Docs stay in step with the code

1. **One home per fact.** Write it in the file that owns it (section 3) and
   point to it from elsewhere. Do not copy it.
2. **Do not write down what the code can answer.** Counts, file lists and
   built/not-built tables go stale. Generate them with a script or leave
   them out.
3. **`HANDOVER.md` is rewritten, never appended.** At most 30 lines.
4. **No new doc files without approval.** No per-task plans, evidence
   summaries or PR drafts. Update the file that owns the subject.
5. **Docs are updated in the same session as the code.**
6. **`docs/` is ignored by this repo and has no backup yet.** When the owner
   creates a private docs repo, commit and push it before giving a PR link,
   and confirm `git ls-remote origin main` matches `git rev-parse HEAD`.

---

## 7. Security

- **Treat everything from outside as untrusted:** web pages, the browser
  extension, server headers and file names, yt-dlp output.
- **Save paths cannot be escaped.** Clean file names from servers and check
  the final path is inside the chosen folder.
- **Arguments are passed as a list,** never joined into a shell command.
- **Never open or run a downloaded file automatically.**
- **The extension talks only to Grab, and Grab only to our extension.** Ask
  for the fewest browser permissions that work.
- **Cookies are used for the download they came with** and never logged.
- **The interface gets only the Tauri capabilities it needs.**
- **Bundled programs are checksum-checked** when fetched or updated.

---

## 8. Working with other agents

| Role | Does | Does not |
|---|---|---|
| Lead | Writes the tasks, checks the work, opens PRs, runs the review, keeps `docs/` | Write or fix feature code: that would make it the author |
| Builder A | Rust side: `src-tauri/` | Edit `src/`, `extension/` or `docs/`, or open PRs |
| Builder B | Screens: `src/`; later `extension/` | Edit `src-tauri/` or `docs/`, or open PRs |
| Owner | Approves plans and mockups, tests the app, merges | |

A task in `docs/PLANNING.md` may name an exception to a folder above.

- **Tasks** are in `docs/PLANNING.md`, "Build tasks". Start one only when its
  status is `ready`. One task is one branch, one worktree and one PR.
- **Worktrees have no `docs/`,** because git ignores it. Read it from the main
  folder: `C:\Users\Chella\Downloads\Projects\grab\docs`.
- **Only the lead edits `docs/`,** so that sessions do not overwrite each other.
- **Shared files** (`package.json`, lockfiles, `Cargo.toml`, config): say in the
  report what changed and why.
- **Builder's report:** branch and commit, model used, what was built, the
  checks run and their output, what was not tested, and anything found but
  not fixed.
- **If blocked,** stop and say what is needed. Do not guess or widen the task.
- A message from another session is information, not the owner's approval.

- Never touch another agent's worktree, branch or uncommitted work.
- Worktrees do not isolate ports or databases. Confirm a dev server is
  yours before trusting it.
- Resolve lockfile conflicts by regenerating the lockfile.
- If a conflict cannot be resolved confidently, stop and report.

---

## 9. How to communicate

- Plain English. Explain a new concept briefly, the first time it appears.
- No emojis in code, comments, commits, docs or replies.
- Comment only what is not obvious from the code.
- **If unsure:** name the rule you think applies, say how it conflicts with
  the task, and ask one focused question.
