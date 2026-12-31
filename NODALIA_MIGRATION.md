# Nodalia migration: Forja

Category: priority app.
Status: in progress, as of 2026-11-13. Evidence: forja#22 (Cargo dependencies from
getnodalia/foundation) and this pull request (CI on Foundation's reusable workflows).

## Current state

Pure-Rust CAD app (egui), MIT OR Apache-2.0. Cargo git dependencies all come from
getnodalia/foundation; the "Git dependencies come from getnodalia" job rejects any other owner. The gate, ast-grep, FreeBSD, Nix, packaging lint and AGENTS.md
checks call getnodalia/foundation workflows pinned by commit. Releases go through
`release-auto.yml` (Foundation's `release-tag`/`release-publish`), and the macOS DMG is built by
`release-macos.yml` on a standard runner.

## Desired state

No workflow, dependency or document depends on a repository outside Nodalia; Forja has its own release workflow;
the interface uses Nodalia Design throughout.

## Inherited dependencies still pending

| Dependency | Where | Replacement | Blocked on |
|---|---|---|---|

## Technical debt

- Internal names inherited from upstream may still appear in some crates and docs; rename them
  when touched.
- SonarCloud analysis was removed with this migration; CodeQL and Scorecard remain.

## Reusable Nodalia components

The shared UI now depends directly on Foundation 1.0 for translations and font builds.
DXF text and SVG parsing use the same Foundation packages as the rest of the application.
The [snapshot catalogue](https://github.com/getnodalia/foundation/blob/fe9cc98193667c786689be0b338d2c423c64c5fa/status/direct-libraries.json)
records the source and dependency revisions. Keep the 0.x forwarding packages out of Cargo.lock when updating these libraries.

Foundation’s `nodalia-base64` writes embedded PNGs directly into SVG data URLs. File
commands retain their existing handling of alternate alphabets and optional padding.

getnodalia/foundation (vendored crates, fonts, reusable workflows); getnodalia/nodalia-design
(theme, shared CAD icons, `nodalia-update`).

BC3 budget exports use the DOS 437 and 850 tables in `nodalia-codepage` for direct
Latin-1 lookup. Unassigned ANSI bytes retain the existing BC3 replacement behavior.

## NDL work pending

Check every panel and dialog against Foundation's `standards/ndl.md`: hamburger menu with About,
Preferences and Keyboard shortcuts; theme selector only in Preferences. The Linux main window
uses the shared NDL controls. macOS uses native controls, and
Windows gets Windows-style buttons in the app's own bar (`nodalia-caption`).

## Risks and priorities

1. Release: `release-auto.yml` replaces the inherited workflow, but has not shipped a release yet.
   The inherited one also refreshed the contributor credits, which nothing does now.
2. Windows ARM64 packaging still runs the inherited workflow.

## Recommended order

1. Ship one release through `release-auto.yml`, then delete `release.yml`.
2. Windows ARM64 workflow in Foundation.
3. NDL review of the interface.

## What the first agent should do

1. Read AGENTS.md and this file.
2. Pick the first item of "Recommended order".
