# Updating PureCAD from SolidCraft

PureCAD is a fork of [SolidCraft](https://github.com/tangency-labs/solidcraft). SolidCraft's fixes
and features can be merged in; PureCAD's changes are kept small so that merges stay manageable.

## What PureCAD changes, and where

| Change | Where | After a merge |
|---|---|---|
| Name and version in the interface | `crates/ui-text/src/lib.rs` (`BRAND_NAME`, `BRAND_VERSION`, `UPSTREAM_NAME`); the message catalogs are branded when built (`crates/ui-egui/build.rs`, `brand_text`) | Nothing: new SolidCraft messages are branded automatically. |
| Messages written in the code | ordinary commits | New SolidCraft strings in code say SolidCraft until changed; see the check below. |
| App ID, folders, links | `crates/io/src/legacy_dir.rs`, `crates/ui-egui/src/update.rs`, `issue_report.rs`, `policy.rs` | Resolve conflicts keeping PureCAD's values. |
| Programs `purecad`, `purecad-cli` | `apps/solidcraft/Cargo.toml`, `apps/solidcraft-cli/Cargo.toml`, `xtask/src/layers.rs` (`short_name`) | Keep PureCAD's package names; new `-p solidcraft` in scripts: run the rebrand script. |
| Installers, platform files, release workflows | rewritten by `scripts/rebrand.py` | Run the script. |
| Theme, defaults, layout | `crates/look/themes/purecad.json`, `crates/ui-egui/src/prefs/fields/*.rs`, `prefs.rs` (`apply_purecad_defaults`), `workspace.rs` (ribbon) | Resolve conflicts keeping PureCAD's choices. |
| Icons | `crates/look/icons/design/svg` | New SolidCraft icons are under its brand licence: don't take them; draw PureCAD's own (see below). |
| Brand files | `assets/branding`, `assets/icons/app`, `LICENSE-BRAND-PURECAD` | Don't take SolidCraft's logo, app icon or `LICENSE-BRAND` back. |

## Steps

```sh
git remote add upstream https://github.com/tangency-labs/solidcraft.git   # once
git fetch upstream
git checkout release-0.1.0
git merge upstream/main
# resolve conflicts, keeping PureCAD's side for the changes above
python3 scripts/rebrand.py           # rename what the merge brought into the packaging
python3 scripts/rebrand.py --check   # nothing left to change
cargo run -p purecad                 # build and look
```

## Checks after a merge

- **Brand material:** SolidCraft may add files under its brand licence. List them with
  `grep "LICENSE-BRAND)" ATTRIBUTION.md`; each one needs a PureCAD replacement (or leaving out)
  before release. New icon masters drawn by SolidCraft after 2026-11-10 are brand licensed.
- **New messages in code:** `git grep -n '"[^"]*SolidCraft' -- apps crates` lists strings that
  still say SolidCraft. Keep translation keys (`tr_label("…SolidCraft…")`) as they are: the
  catalog branding shows them as PureCAD.
- **Licences:** keep `LICENSE-MIT`, `LICENSE-APACHE` and SolidCraft's copyright in `NOTICE`.
