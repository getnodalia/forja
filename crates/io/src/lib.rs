//! Forja file formats: DXF/DWG read, SVG and SVGZ import, SVG/PNG/PDF export (plotting).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

/// What a DXF file holds that Forja doesn't model, kept and written back (#528).
mod dxf_raw;

/// Opening a DWG with Nodalia's own reader.
mod dwg_own;
/// XCLIP boundaries as SPATIAL_FILTER objects.
mod dxf_clip;
mod dxf_ext;
mod dxf_image;
mod dxf_mleader;
mod dxf_read;
mod dxf_table;
mod dxf_write;
mod dxf_xref;
mod gis;
mod hpgl;
pub mod pdf;
mod placed_image;
pub mod plotter;
/// Raster image files (PNG, JPEG, BMP, TIFF) decoded to pixels.
pub mod raster;
/// Open → save → reopen comparison and the real-file corpus harness (gaps FF1, FF5).
pub mod roundtrip;
pub mod svg;
mod svg_read;

/// Multilines and their styles (MLINE, MLINESTYLE).
mod dxf_mline;

use forja_doc::{Drawing, Space};
use forja_geom::Bounds2;
use std::path::{Path, PathBuf};

pub use dwg_own::DwgReader;
pub use dxf_read::entity_from_groups;
pub use dxf_write::entity_groups;
pub use forja_doc::Format;
pub use nodalia_dxf::Version;
pub use pdf::{PdfOptions, pdf, plot};

/// How a drawing is saved as DXF or DWG.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveOptions {
    /// The file version; `None` saves in the drawing's own version ([`save_version`]).
    pub version: Option<Version>,
    /// Binary instead of ASCII DXF (DXF only; DWG is always binary).
    pub binary: bool,
}

/// The version a drawing is saved in when none is asked for: the version of the file it was
/// read from (`$ACADVER`, the nearest one Forja writes), and 2018 for a new drawing.
pub fn save_version(d: &Drawing) -> Version {
    d.header.get("ACADVER").and_then(forja_doc::HVal::as_str).and_then(Version::for_acadver).unwrap_or_default()
}

#[derive(Debug, thiserror::Error)]
pub enum IoError {
    #[error("{0}")]
    Format(String),
    #[error("unsupported file type `{0}`")]
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, IoError>;

/// Restore Forja's public diagnostics after the shared byte bridge supplies generic wording.
fn forja_dwg_message(message: &str) -> String {
    message
        .replace("accepted by this bridge", "Forja opens")
        .replace("types this bridge can't preserve", "types Forja doesn't keep")
        .replace("this bridge writes", "Forja writes")
        .replace("accepted for DWG conversion", "Forja converts to DWG")
        // The shared reader's wording, put in Forja's
        .replace(" CADCraft reads (set CADCRAFT_MAX_DXF_TAGS ", " Forja reads (set FORJA_MAX_DXF_TAGS ")
        .replace(" Forja reads (set CADCRAFT_MAX_DXF_TAGS ", " Forja reads (set FORJA_MAX_DXF_TAGS ")
}

/// The variable that overrides how many DXF group codes Forja reads from one file. The shared
/// DXF reader's own variable still works when this one is unset.
pub const MAX_DXF_TAGS_ENV: &str = "FORJA_MAX_DXF_TAGS";

/// The group-code limit in effect: [`MAX_DXF_TAGS_ENV`] when set to a positive integer, else the
/// shared reader's own limit.
pub(crate) fn max_dxf_tags() -> usize {
    std::env::var(MAX_DXF_TAGS_ENV)
        .ok()
        .and_then(|s| s.trim().replace('_', "").parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(nodalia_dxf::max_tags)
}

/// Parse a DXF with Forja's group-code limit, in Forja's words.
pub(crate) fn parse_dxf(bytes: &[u8]) -> Result<Vec<nodalia_dxf::Tag>> {
    nodalia_dxf::parse_with_limit(bytes, max_dxf_tags()).map_err(|e| IoError::Format(forja_dwg_message(&e.to_string())))
}

fn dwg_error(message: String) -> IoError {
    IoError::Format(forja_dwg_message(&message))
}

/// How a program runs the DWG reader and writer in a child process (`nodalia_dwg::worker`).
pub mod dwg_worker {
    pub use nodalia_dwg::{WORKER_ARG, serve_if_asked, use_own_worker};
    #[cfg(all(not(target_arch = "wasm32"), not(all(target_os = "freebsd", target_arch = "aarch64"))))]
    pub use nodalia_dwg::{crash_worker_for_test, use_worker};
}

fn ext(name: impl AsRef<Path>) -> String {
    name.as_ref().extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// [`read`] for a DWG, also saying which reader opened it: Nodalia's own when it reads all the
/// bridge would, the bridge otherwise.
pub fn read_dwg(bytes: &[u8]) -> Result<(Drawing, DwgReader)> {
    open_dwg(bytes).map(|(d, reader, _)| (d, reader))
}

/// The DXF rendition of a DWG, as either reader gives it.
enum Rendition {
    Own(Box<forja_dwg::Drawing>),
    Bridge(Vec<u8>),
}

fn open_dwg(bytes: &[u8]) -> Result<(Drawing, DwgReader, Rendition)> {
    let why = match dwg_own::read(bytes) {
        Ok(own) => match read_own(&own) {
            Ok(d) => return Ok((d, DwgReader::Own, Rendition::Own(Box::new(own)))),
            Err(e) => e.to_string(),
        },
        Err(why) => why,
    };
    read_bridge(bytes).map(|(d, dxf)| (d, DwgReader::Bridge(why), Rendition::Bridge(dxf)))
}

/// The drawing Nodalia's own DWG reader read.
fn read_own(own: &forja_dwg::Drawing) -> Result<Drawing> {
    let mut d = dxf_read::read_tags(&dwg_own::tags(own), forja_doc::Handle(own.last_handle))?;
    d.read_notes.extend(dwg_own::left_out(own));
    Ok(d)
}

/// Read a DWG through the DXF the bridge makes of it, and that DXF.
fn read_bridge(bytes: &[u8]) -> Result<(Drawing, Vec<u8>)> {
    let (dxf, notes) = nodalia_dwg::decode(bytes, nodalia_dwg::Limits::DEFAULT).map_err(dwg_error)?;
    let mut d = dxf_read::read(&dxf).map_err(|e| IoError::Format(format!("{e} (in the DXF converted from this DWG)")))?;
    d.read_notes = notes.into_iter().map(|note| forja_dwg_message(&note)).collect();
    Ok((d, dxf))
}

/// Read a drawing; the format comes from the content (DXF ASCII/binary, DWG) or the name
/// (SVG and gzip-compressed SVGZ).
pub fn read(bytes: &[u8], name: impl AsRef<Path>) -> Result<Drawing> {
    if nodalia_dwg::is_dwg(bytes) {
        return read_dwg(bytes).map(|(d, _)| d);
    }
    read_source(bytes, name.as_ref()).map(|(d, _)| d)
}

/// [`read`], also returning the DXF rendition a DWG was read through (`None` for other files),
/// which the round-trip harness counts.
pub(crate) fn read_source(bytes: &[u8], name: &Path) -> Result<(Drawing, Option<Vec<u8>>)> {
    if nodalia_dwg::is_dwg(bytes) {
        let (d, _, rendition) = open_dwg(bytes)?;
        let dxf = match rendition {
            Rendition::Own(own) => nodalia_dxf::write_ascii_as(&dwg_own::tags(&own), true).into_bytes(),
            Rendition::Bridge(dxf) => dxf,
        };
        return Ok((d, Some(dxf)));
    }
    let d = match (Format::from_path(name), ext(name).as_str()) {
        (Some(Format::Svg | Format::Svgz), _) => svg_read::read(bytes),
        (Some(Format::Dxf), _) => dxf_read::read(bytes),
        (Some(Format::GeoJson), _) => gis::read_geojson(bytes),
        (Some(Format::Shapefile), _) => gis::read_shapefile(bytes),
        (Some(Format::Hpgl), _) => hpgl::read(bytes),
        (_, e) if bytes.len() > 4 => dxf_read::read(bytes).map_err(|_| IoError::Unsupported(e.to_string())),
        (_, e) => Err(IoError::Unsupported(e.to_string())),
    }?;
    Ok((d, None))
}

/// Write a drawing in the format chosen by the name's extension. Images (PNG, SVG, PDF) show
/// model space fitted to its extents. DXF and DWG are written in the drawing's version
/// ([`save_version`]), DXF as ASCII.
pub fn write(d: &Drawing, name: impl AsRef<Path>) -> Result<Vec<u8>> {
    write_framed(d, name, None)
}

/// Like [`write`], with the DXF/DWG version and binary DXF chosen by `opts`. Binary applies to
/// DXF only; asking for it with another format is an error.
pub fn write_with(d: &Drawing, name: impl AsRef<Path>, opts: &SaveOptions) -> Result<Vec<u8>> {
    let name = name.as_ref();
    let version = opts.version.unwrap_or_else(|| save_version(d));
    match Format::from_path(name) {
        Some(Format::Dxf) => {
            let tags = dxf_write::tags(d, version);
            // Before 2007 the text is in the code page the header declares.
            let code_page = dxf_write::code_page(d, version);
            Ok(match (opts.binary, version.utf8()) {
                (true, true) => nodalia_dxf::write_binary(&tags, true),
                (true, false) => nodalia_dxf::write_binary_in(&tags, &code_page),
                (false, true) => nodalia_dxf::write_ascii_as(&tags, true).into_bytes(),
                (false, false) => nodalia_dxf::write_ascii_in(&tags, &code_page),
            })
        }
        // The DWG bridge reads the source-version DXF and writes the DWG at the version asked for. Without
        // one, at least 2004: R2000 DWG has no true colours, transparency, table styles or
        // gradients, so a drawing from an R2000 DXF doesn't lose them by default.
        Some(Format::Dwg) if !opts.binary => write_dwg(d, opts.version.unwrap_or_else(|| version.max(Version::R2004))).map(|(dwg, _)| dwg),
        _ if opts.binary => Err(IoError::Format(format!("binary output is for DXF files, not `{}`", ext(name)))),
        _ => write_framed(d, name, None),
    }
}

/// [`write_with`], also returning what the file leaves out of the drawing: for a DWG, how many
/// records of each DXF type the DWG writer can't write (other programs' custom entities and
/// objects); for other formats, nothing.
pub fn write_noted(d: &Drawing, name: impl AsRef<Path>, opts: &SaveOptions) -> Result<(Vec<u8>, nodalia_dwg::Unwritten)> {
    let name = name.as_ref();
    if matches!(Format::from_path(name), Some(Format::Dwg)) && !opts.binary {
        return write_dwg(d, opts.version.unwrap_or_else(|| save_version(d).max(Version::R2004)));
    }
    write_with(d, name, opts).map(|b| (b, nodalia_dwg::Unwritten::new()))
}

/// The DWG bridge reads our R2000 DXF and writes the DWG at `version`, in the DWG worker when
/// there is one. The objects Forja keeps without modelling them are still in the groups of the
/// file they came from (`Foreign::version`, not `$ACADVER`, which SAVEAS changes), and the bridge
/// reads them as that version.
fn write_dwg(d: &Drawing, version: Version) -> Result<(Vec<u8>, nodalia_dwg::Unwritten)> {
    let bridge = dxf_write::dwg_bridge(d, version);
    let kept = d.foreign.version.as_deref();
    match nodalia_dwg::encode_kept_noted(bridge.as_bytes(), version.code(), kept) {
        Ok(done) => Ok(done),
        // A data table with a column type the DWG writer doesn't know stops the whole save; the
        // drawing is worth more than that table, so it is left out and counted.
        Err(e) if DWG_UNSTABLE.iter().any(|name| e.contains(name)) => {
            let skip: Vec<&str> = DWG_UNSTABLE.iter().copied().filter(|name| e.contains(name)).collect();
            let bridge = dxf_write::dwg_bridge_without(d, version, &skip);
            let (dwg, mut unwritten) = nodalia_dwg::encode_kept_noted(bridge.as_bytes(), version.code(), kept).map_err(|_| dwg_error(e.clone()))?;
            for name in skip {
                *unwritten.entry(name.to_string()).or_default() += 1;
            }
            Ok((dwg, unwritten))
        }
        Err(e) => Err(dwg_error(e)),
    }
}

/// Foreign object types whose DWG conversion can fail outright (the error names the type); a
/// save that fails on one is retried without it.
const DWG_UNSTABLE: &[&str] = &["DATATABLE"];

/// Like [`write`], but image formats (PNG, SVG, PDF) show `window` (a model-space rectangle in
/// drawing units, centred and scaled to fit the image without distortion) instead of the
/// extents. Formats that are not images (DXF, DWG) ignore the window. The window is checked with
/// [`check_window`].
pub fn write_framed(d: &Drawing, name: impl AsRef<Path>, window: Option<Bounds2>) -> Result<Vec<u8>> {
    let name = name.as_ref();
    // A drawing template (.dwt) is DWG content.
    let format = Format::from_path(name);
    if format == Some(Format::Dwt) {
        let mut dwg = name.as_os_str().to_owned();
        dwg.push(".dwg");
        return write_framed(d, PathBuf::from(dwg), None);
    }
    if let Some(w) = &window
        && is_image(name)
    {
        check_window(w)?;
    }
    match format {
        Some(Format::Dxf | Format::Dwg) => write_with(d, name, &SaveOptions::default()),
        Some(Format::Svg) => Ok(svg::export_window(d, &Space::Model, window).into_bytes()),
        Some(Format::Png) => png_framed(d, &Space::Model, 2400, 1600, window),
        Some(Format::Pdf) => pdf::pdf(d, &Space::Model, &PdfOptions { compress: true, window, ..PdfOptions::default() }),
        _ => Err(IoError::Unsupported(ext(name))),
    }
}

/// Whether `name` is written as an image (PNG, SVG, PDF), i.e. whether framing applies to it.
pub fn is_image(name: impl AsRef<Path>) -> bool {
    Format::from_path(name).is_some_and(Format::is_image)
}

/// Largest coordinate magnitude accepted in an export window.
pub const MAX_WINDOW_COORD: f64 = 1.0e12;

/// Validate an export window: finite corners within ±[`MAX_WINDOW_COORD`], and a width and height
/// that are positive and not vanishingly small next to the coordinates (at least 1e-9 of the
/// largest coordinate magnitude, and at least 1e-9 drawing units).
pub fn check_window(w: &Bounds2) -> Result<()> {
    let coords = [w.min.x, w.min.y, w.max.x, w.max.y];
    if coords.iter().any(|c| !c.is_finite()) {
        return Err(IoError::Format("export window: coordinates must be finite numbers".into()));
    }
    let mag = coords.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
    if mag > MAX_WINDOW_COORD {
        return Err(IoError::Format(format!("export window: coordinates must lie within ±{MAX_WINDOW_COORD:e}")));
    }
    let min_side = mag.max(1.0) * 1e-9;
    let (width, height) = (w.max.x - w.min.x, w.max.y - w.min.y);
    if !(width >= min_side && height >= min_side) {
        return Err(IoError::Format(format!("export window: width and height must be positive (got {width} x {height})")));
    }
    Ok(())
}

/// Render a space to PNG, fitted to its extents.
pub fn png(d: &Drawing, space: &Space, width: u32, height: u32) -> Result<Vec<u8>> {
    png_framed(d, space, width, height, None)
}

/// Render a space to PNG showing `window` (centred, fitted without margin), or fitted to its
/// extents (5% margin) when `window` is `None`. Objects are drawn with their transparency, as on
/// screen.
pub fn png_framed(d: &Drawing, space: &Space, width: u32, height: u32, window: Option<Bounds2>) -> Result<Vec<u8>> {
    let list = forja_render::build(d, space, &forja_render::Options { transparency: true, ..forja_render::Options::default() });
    let view = png_view(&list.bounds, width, height, window);
    forja_render::raster::render_png(&list, &view, &forja_render::raster::RasterOptions::default())
        .ok_or_else(|| IoError::Format("render failed".into()))
}

/// The raster view a PNG export uses.
pub fn png_view(extents: &Bounds2, width: u32, height: u32, window: Option<Bounds2>) -> forja_render::raster::View {
    match window {
        Some(w) => forja_render::raster::View::fit(&w, width, height, 0.0),
        None => forja_render::raster::View::fit(extents, width, height, 0.05),
    }
}

pub fn read_dxf(bytes: &[u8]) -> Result<Drawing> {
    dxf_read::read(bytes)
}
/// The drawing as R2000 ASCII DXF, whatever its own version ([`write_with`] chooses one).
pub fn write_dxf(d: &Drawing) -> String {
    dxf_write::write(d)
}

/// Regions, written as closed polylines.
mod dxf_region;

#[cfg(test)]
mod tests;
