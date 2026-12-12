<p align="center">
  <img src="assets/icons/app/linux/exports/hicolor/256x256/apps/io.github.tonym4119.purecad.png" width="96" height="96" alt="PureCAD" />
</p>

<h1 align="center">PureCAD</h1>

<p align="center">
  <strong>An open-source parametric 3D CAD application built in pure Rust.</strong><br />
  Sketch, constrain and build solids on a parametric timeline, with a workflow that feels familiar
  if you come from Fusion: the view cube, a Fusion-style browser and ribbon, inches by default.
</p>

<p align="center">
  <a href="https://github.com/TonyM4119/PureCAD/releases">Releases</a> ·
  <a href="https://github.com/TonyM4119/PureCAD/issues">Issues</a> ·
  Based on <a href="https://github.com/tangency-labs/solidcraft">SolidCraft</a>
</p>

## Download

**[Get the latest release](https://github.com/TonyM4119/PureCAD/releases/latest)**: a Windows
installer (`.msi`) or portable `.zip`, and a Linux AppImage, `.deb` or `.rpm`. PureCAD is a preview:
expect rough edges, and please [report them](https://github.com/TonyM4119/PureCAD/issues).

The Windows installer isn't code-signed yet, so Windows may say "Windows protected your PC": click
**More info**, then **Run anyway**. PureCAD checks for new versions itself. macOS builds aren't
available yet; you can [build from source](#build-from-source).

## About

PureCAD is a modified version of [SolidCraft](https://github.com/tangency-labs/solidcraft), the
open-source Rust CAD application by the SolidCraft contributors (MIT OR Apache-2.0). PureCAD keeps
SolidCraft's modelling engine, sketch solver and file support, and changes how the app looks and
works:

- **Its own identity:** name, logo, colours, icons, settings folders and app ID, so it installs
  and runs beside SolidCraft without touching it.
- **Fusion-style layout:** the view cube by default; the ribbon's Model, Surface, Sheet Metal and
  Weldments tabs each end with Assemble, Configure, Construct, Inspect, Insert and Select; the
  browser has its eyes on the left.
- **New…** asks what to create (a design in the units you choose, a drawing or an import).
- **Inches by default**, and designs save as `.pcad` (SolidCraft's `.sc` and `.solidcraft` files
  still open).
- **A white drafting area**, an origin marker that is always shown, and red X and green Y axes.

## What PureCAD adds

- **Opens Fusion 360 designs (`.f3d`)** with their timeline: sketches, user parameters,
  extrudes, revolves, fillets, chamfers, shells, holes, mirrors, patterns and
  construction planes and axes come in as features you can edit. Each rebuilt design is checked
  against the file's own solids; when PureCAD can't rebuild one yet (sweeps, lofts and components,
  for now), it opens the solids instead and says why.
- **A Fusion-style ribbon** (Solid, Surface, Mesh, Sheet Metal, Plastic, Weldments) and
  **Arrange**, which lays bodies out flat on sheets for cutting.
- **CAM for milling:** adaptive clearing, pocket, contour, face, drilling, rest
  machining, raster, waterline and Z-level toolpaths, stock simulation, and
  post-processors for Grbl, LinuxCNC, Mach3/4, Carvera, Techno and RepRap. The goal is CAM as
  capable as Fusion's, free and open; turning comes next.

## What works

Everything SolidCraft does, including:

- **Sketches and constraints:** lines, arcs, splines, text and more, with parameter-driven
  dimensions.
- **Features:** extrude, revolve, sweep, loft, fillet, chamfer, shell, draft, holes, threads,
  patterns, mirror, split and combine on an editable parametric timeline.
- **Parameters and configurations** with unit-aware expressions.
- **Assemblies** with joints, motion studies, contact sets, interference and mass properties.
- **Sheet metal** and **weldments**.
- **Files:** STEP, IGES, 3MF, STL, OBJ and glTF in and out where supported, URDF export, `.pcad`
  designs.
- **Desktop app, browser app, headless CLI and MCP server**, all running the same commands.

## Build from source

```sh
cargo run -p purecad                              # the desktop app (quicker to rebuild)
cargo run --release -p purecad                    # optimised, as the installers build it
cargo run -p purecad-cli -- commands              # the command registry
cargo run -p purecad-cli -- run examples/bracket.json --out bracket.step
```

More commands, the Windows cross-build and the browser build are in
[docs/building.md](docs/building.md).

## AI agents (MCP)

`purecad-cli mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server. Headless it
runs its own design session, or with `--connect` it drives the running app so you can watch.
Claude Code: `claude mcp add purecad -- purecad-cli mcp`. Tools, access rules and an example
session: [docs/mcp.md](docs/mcp.md).

## Updating from SolidCraft

PureCAD follows SolidCraft's development: its changes are merged in, and
[`scripts/rebrand.sh`](scripts/rebrand.sh) reapplies PureCAD's name and identity afterwards. See
[docs/upstream.md](docs/upstream.md).

## Licence

MIT OR Apache-2.0, at your option, like SolidCraft. [NOTICE](NOTICE) credits SolidCraft and lists
what PureCAD changed; third-party code and assets keep their documented licences
([ATTRIBUTION.md](ATTRIBUTION.md)).

The PureCAD name, logo and app icon are under the
[PureCAD Brand Licence](LICENSE-BRAND-PURECAD). The interface icons are MIT OR Apache-2.0: those
SolidCraft published before its brand licence took effect, and PureCAD's own drawings.

PureCAD is independent and not affiliated with, sponsored by or endorsed by the SolidCraft
maintainers, Autodesk, Dassault Systèmes, PTC, Siemens or any other CAD vendor. Fusion, AutoCAD,
Inventor, SolidWorks, Onshape, Creo, Blender and Tinkercad are trademarks of their respective
owners, named only to describe compatibility (see [NOTICE](NOTICE)).
