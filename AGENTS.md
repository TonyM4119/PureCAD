# PureCAD: instructions for agents

PureCAD: Rust parametric CAD to replace Fusion, forked from SolidCraft (MIT/Apache-2.0). Owner: TonyM4119. Rules and skill router; skills keep SolidCraft's names, and where they disagree, this file wins.

## Goal
Close Fusion, open PureCAD, keep working: Fusion's workflows, dialogs and field names; its files open.

## Legal rules (never break)
- Keep SolidCraft's and vendored projects' licences and credits (LICENSE-MIT, LICENSE-APACHE, ATTRIBUTION.md, `vendor/`). PureCAD's brand: LICENSE-BRAND-PURECAD.
- No GPL/LGPL/AGPL code, not even reading it (OpenCASCADE, FreeCAD, SolveSpace, CadQuery, LibreCAD, QCAD, BrazenWorks): `cargo xtask licences --check`.
- Never copy Autodesk's (or other vendors') code, icons, artwork, fonts, help text, tooltips, templates or post processors (.cps). Screenshots of Fusion are references only, never committed.
- Assets are original or openly licensed, each with an ATTRIBUTION.md row: `cargo xtask assets`, `cargo xtask icons`; read `assets/AGENTS.md` first.
- Reading Fusion files (.f3d, its CAM XML) is allowed, for interoperability: formats may be learned from the owner's own files. Never commit Fusion-made files or data taken from them; test fixtures are made by hand.

## Code rules (what enforces each)
- Never crash: no unwrap/expect/panic/unsafe outside tests; errors use `Result`; input is hostile: clippy `-D warnings`, `hostile_params_never_panic`.
- Model decisions use exact geometry; meshes for display, export, previews, mesh bodies, and CAM's 3D toolpaths and stock comparison within a tolerance (`crates/engine/src/cmd/cam_surface.rs` only): `cargo xtask mesh-decisions`.
- Everything is a command; programmatic calls never open dialogs: `.agents/skills/solidcraft-commands/SKILL.md`.
- All geometry maths goes in `solidcore/`; only `crates/kernel` uses truck: `cargo xtask layers`/`app-geometry`, `solidcore/docs/layers.md`.
- One outer UI container, one camera path (`navigation::handle`), colours from theme tokens: `cargo xtask ui-containers`. CAM dialogs follow Fusion's look (title "KIND : NAME", icon tabs, OK before Cancel); others keep PureCAD's.
- Rust-only app code; builds for wasm: `cargo xtask wasm`.
- Sorted catalogs, `mod` lines and languages; new UI strings in `assets/locales/pending/<slug>.json`: `cargo xtask lists`. No edits to generated files (`docs/features.md`, `THIRD-PARTY-LICENSES.txt`).
- One new file per design-format change in `crates/doc/src/format/pending/`: `scripts/test-format-pending.sh`.
- Commands need I/O schemas (`crates/engine/src/schema/unconverted.txt` only shrinks): `.agents/skills/solidcraft-commands/SKILL.md`.
- ATTRIBUTION rows go in `attribution/pending/<slug>.md`: `cargo xtask lists`.
- Features no one has proven on a machine carry the CAM "Untested" tag until the owner marks them proven.
- Regression tests in existing area files; test expectations change only with a reason.
- Names: product PureCAD; crates, binaries and ids keep `solidcraft-*`.

## Working with the owner
- Branch per topic; never force-push; ask before merging into main or publishing a release.
- Commits as TonyM4119 (`99081986+TonyM4119@users.noreply.github.com`).
- Before pushing: `cargo xtask ci`, or say which checks ran and which the owner should run.
- SolidCraft's team process (claims, maintainer approvals, PR templates, maintainer talks before default changes) does not apply; ask the owner instead.

## Skills: read the one for your task
Dev: `.agents/skills/` (`.claude/skills` symlink; Windows: Developer Mode, `git config core.symlinks true`). MCP: `skills/`.

| Skill | When |
|---|---|
| `.agents/skills/solidcraft-contributing/SKILL.md` | a feature, a fork, a claim, every PR's rules |
| `.agents/skills/solidcraft-file-pr/SKILL.md` | opening a PR |
| `.agents/skills/solidcraft-babysit-pr/SKILL.md` | after a push: CI, review |
| `.agents/skills/solidcraft-full-stop/SKILL.md` | a change end to end |
| `.agents/skills/solidcraft-takeover/SKILL.md` | finishing someone else's PR |
| `.agents/skills/solidcraft-modernize/SKILL.md` | an old PR |
| `.agents/skills/solidcraft-ground-rules/SKILL.md` | licences, assets, the name |
| `.agents/skills/solidcraft-crash-safety/SKILL.md` | non-test Rust, crashes |
| `.agents/skills/solidcraft-commands/SKILL.md` | a command, a crate boundary |
| `.agents/skills/solidcraft-layers/SKILL.md` | SolidCraft or solidcore |
| `.agents/skills/solidcraft-kernel-rules/SKILL.md` | geometry, test expectations |
| `.agents/skills/solidcraft-ui/SKILL.md` | a dialog, panel, camera, icon, colour |
| `.agents/skills/solidcraft-shared-controls/SKILL.md` | selection, keys, tool options |
| `.agents/skills/solidcraft-repro-first/SKILL.md` | behaviour, OS, graphics, updater |
| `skills/solidcraft-sheetmetal/SKILL.md` | sheet metal |
| `.agents/skills/solidcraft-ui-text/SKILL.md` | labels, messages, translations |
| `.agents/skills/solidcraft-file-formats/SKILL.md` | design saving, import, export |
| `.agents/skills/solidcraft-preferences/SKILL.md` | a changed default, a new option |
| `.agents/skills/solidcraft-tests/SKILL.md` | writing or running tests |
| `.agents/skills/solidcraft-performance/SKILL.md` | slow work, the window thread, wasm |
| `.agents/skills/solidcraft-packaging/SKILL.md` | releases, installers, packages |
| `.agents/skills/solidcraft-agent-tools/SKILL.md` | running the app, MCP |
| `skills/solidcraft-modeling/SKILL.md` | building a part over MCP |
| `skills/solidcraft-editing/SKILL.md` | changing an existing design |
| `skills/solidcraft-plugins/SKILL.md` | plugins |
| `skills/solidcraft-reporting/SKILL.md` | a bug report |
| `skills/solidcraft-checking/SKILL.md` | checking, porting, designs in git |
| `skills/solidcraft-mechanisms/SKILL.md` | assemblies, joints, motion |
