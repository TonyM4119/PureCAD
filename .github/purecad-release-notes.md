PureCAD is free, open-source parametric 3D CAD and CAM in pure Rust, with a workflow that feels
familiar if you come from Fusion. This is a **preview**: it is ready to try, and there will be
rough edges. Please report what you find on the
[issues page](https://github.com/TonyM4119/PureCAD/issues).

## New in {version}

- **Opens Fusion 360 designs (.f3d)** with their timeline: sketches, extrudes, revolves, fillets,
  chamfers, shells, holes, mirrors, patterns and construction planes and axes come in as features
  you can edit. A design using features PureCAD can't rebuild yet still opens, as its solid
  bodies, and says why.
- **A Fusion-style ribbon**: Solid, Surface, Mesh, Sheet Metal, Plastic and Weldments tabs, in
  Fusion's order, with the tools in the groups you'd look for them in.
- **Arrange**: lays bodies out flat on one or more sheets for cutting, with copies, quantities,
  rotations, priorities, spacing and a frame, and draws the sheets in the view.
- **A start-up splash screen** with the version and loading progress.
- **CAM for milling**: adaptive clearing, pocket, contour, face, drilling, rest machining, raster,
  waterline and Z-level toolpaths, stock simulation and posts for Grbl, LinuxCNC, Mach3/4,
  Carvera, Techno and RepRap. Turning is coming in a later release.
- Everything from SolidCraft up to v0.62.0, which PureCAD is based on.

## Download

| System | File |
|---|---|
| Windows 10/11 (installer) | `purecad-windows-x64.msi` |
| Windows (no install) | `purecad-windows-x64-portable.zip` |
| Linux (any distribution) | `purecad-linux-x86_64.AppImage` |
| Debian, Ubuntu, Mint | `purecad-linux-x86_64.deb` |
| Fedora, openSUSE | `purecad-linux-x86_64.rpm` |

**Windows says "Windows protected your PC"?** The installer is not code-signed yet. Click
**More info**, then **Run anyway**.

macOS builds are not available yet. PureCAD checks for updates itself and offers new versions
from this page. `SHA256SUMS.txt` lists every file's checksum.
