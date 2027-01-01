# Project brief: Grab

What to say when someone asks what this is, why it is built this way, or
which files matter. It explains; it does not rule. `AGENTS.md` holds the
rules and `docs/HANDOVER.md` the current status.

**Owner:** Chella Kamina

---

## 1. The product in one sentence

A fast download manager for Windows, with a Chrome extension.

- **Who it is for:** [fill: a specific kind of person]
- **What hurts today:** Video downloaders such as Parabolic do not handle
  ordinary files or catch browser downloads. [fill: what else bothers you]
- **What they pay for:** [fill: the outcome, or "it is free"]
- **What it is not:** not a Mac or Linux app; not an extension for browsers
  other than Chrome; not a way around DRM or paid access.

## 2. How it works

```
Chrome extension or pasted link
  -> Grab (React screens, Rust core)
  -> ordinary file: aria2 (proposed)
  -> video or audio page: yt-dlp, then FFmpeg
  -> your chosen folder
```

| Choice | Why |
|---|---|
| Rust and Tauri | A smaller, faster-starting app than a bundled browser |
| React for the screens | The owner's experience is in React |
| yt-dlp for video | It supports hundreds of sites and updates often |
| New code, not a copy of Parabolic | Own design; Parabolic is a reference only |

## 3. Facts to know by heart

- Several connections help only when a server limits each connection. They
  cannot exceed the user's internet speed.
- Resuming needs the server to support range requests (HTTP 206).
- Bundled programs are most of the size. FFmpeg is far larger than the app.
- Parabolic is MIT licensed. Any code copied from it keeps its notice.

## 4. Questions people ask

**Why not just use Internet Download Manager or Parabolic?**
[fill: your reason in one or two sentences]

**What are we deliberately not building yet?**
See "Not doing" in `docs/CHECKLIST.md`.
