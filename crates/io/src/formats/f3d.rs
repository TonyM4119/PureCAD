//! PureCAD: Fusion 360 designs, read natively (crates/f3d, Mitcad's MIT reader) and restated as
//! STEP whichever reader is chosen; pure Rust, so the browser build reads them too. Its own line
//! in the Open dialog.

use super::{BREP_IMPORT, BrepRead, FormatReader, FormatSpec, ImportSpec, ImportTarget, Imported, ReadOptions, Role, SourceFile};
use crate::{IoError, Result};

pub static FORMAT: FormatSpec = FormatSpec {
    id: "f3d",
    label: "Fusion 360 design",
    extensions: &["f3d"],
    role: Role::Artifact,
    writes: &[],
    import: Some(ImportSpec {
        target: ImportTarget::Brep,
        options: BREP_IMPORT,
        native_only: false,
        also_as: &[],
        also_takes: &[],
        reader: Some(&Reader),
    }),
    export: None,
};

struct Reader;

impl FormatReader for Reader {
    fn read(&self, file: &mut SourceFile<'_>, _want: ImportTarget, options: &ReadOptions) -> Result<Imported> {
        let read = solidcraft_f3d::read(file.bytes, file.path).map_err(IoError::Invalid)?;
        let feature = crate::restated_import_feature(read.step, read.warnings, file.bytes, file.path, options.names, None)?;
        Ok(Imported::Brep(Box::new(BrepRead { feature, y_up: None })))
    }
}
