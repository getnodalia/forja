//! The header variables Forja holds but doesn't model: written back with the group code the
//! DXF Reference gives each, when the version being written has the variable.

use std::collections::HashSet;

use super::{HVal, W};

/// How a variable's value is written.
#[derive(Clone, Copy)]
enum Shape {
    /// One value under the group code.
    Scalar,
    /// A 2D point (`10`, `20`).
    P2,
    /// A 3D point (`10`, `20`, `30`).
    P3,
}
use Shape::{P2, P3, Scalar as S};

/// Name without `$`, group code, shape, first DXF version (`$ACADVER` code) that has it.
/// Variables that hold handles (`$CMATERIAL`…) are left out on purpose: handles are renumbered
/// on save, so a stored one would point at a different object. `$DIMDSEP` and `$DIMJOGANG` are
/// held in another unit than they are written in, and come from the dimension style.
const EXTRA_VARS: &[(&str, i32, Shape, &str)] = &[
    ("3DDWFPREC", 40, S, "AC1021"),
    ("ACADMAINTVER", 70, S, "AC1015"),
    ("ANGBASE", 50, S, "AC1009"),
    ("ANGDIR", 70, S, "AC1009"),
    ("ATTDIA", 70, S, "AC1009"),
    ("ATTMODE", 70, S, "AC1009"),
    ("ATTREQ", 70, S, "AC1009"),
    ("AUNITS", 70, S, "AC1009"),
    ("AUPREC", 70, S, "AC1009"),
    ("CAMERADISPLAY", 290, S, "AC1021"),
    ("CAMERAHEIGHT", 40, S, "AC1021"),
    ("CECOLOR", 62, S, "AC1009"),
    ("CELTSCALE", 40, S, "AC1015"),
    ("CELTYPE", 6, S, "AC1009"),
    ("CELWEIGHT", 370, S, "AC1015"),
    ("CEPSNTYPE", 380, S, "AC1015"),
    ("CHAMFERA", 40, S, "AC1009"),
    ("CHAMFERB", 40, S, "AC1009"),
    ("CHAMFERC", 40, S, "AC1015"),
    ("CHAMFERD", 40, S, "AC1015"),
    ("CLAYER", 8, S, "AC1009"),
    ("CMLJUST", 70, S, "AC1015"),
    ("CMLSCALE", 40, S, "AC1015"),
    ("CMLSTYLE", 2, S, "AC1015"),
    ("COORDS", 70, S, "AC1009"),
    ("CSHADOW", 280, S, "AC1021"),
    ("DGNFRAME", 280, S, "AC1021"),
    ("DIMADEC", 70, S, "AC1015"),
    ("DIMALT", 70, S, "AC1009"),
    ("DIMALTD", 70, S, "AC1009"),
    ("DIMALTF", 40, S, "AC1009"),
    ("DIMALTRND", 40, S, "AC1015"),
    ("DIMALTTD", 70, S, "AC1015"),
    ("DIMALTTZ", 70, S, "AC1015"),
    ("DIMALTU", 70, S, "AC1015"),
    ("DIMALTZ", 70, S, "AC1015"),
    ("DIMAPOST", 1, S, "AC1009"),
    ("DIMARCSYM", 70, S, "AC1021"),
    ("DIMASO", 70, S, "AC1009"),
    ("DIMASSOC", 280, S, "AC1018"),
    ("DIMASZ", 40, S, "AC1009"),
    ("DIMATFIT", 70, S, "AC1015"),
    ("DIMAUNIT", 70, S, "AC1015"),
    ("DIMAZIN", 70, S, "AC1015"),
    ("DIMBLK", 1, S, "AC1009"),
    ("DIMBLK1", 1, S, "AC1009"),
    ("DIMBLK2", 1, S, "AC1009"),
    ("DIMCEN", 40, S, "AC1009"),
    ("DIMCLRD", 70, S, "AC1009"),
    ("DIMCLRE", 70, S, "AC1009"),
    ("DIMCLRT", 70, S, "AC1009"),
    ("DIMDEC", 70, S, "AC1015"),
    ("DIMDLE", 40, S, "AC1009"),
    ("DIMDLI", 40, S, "AC1009"),
    ("DIMEXE", 40, S, "AC1009"),
    ("DIMEXO", 40, S, "AC1009"),
    ("DIMFRAC", 70, S, "AC1015"),
    ("DIMFXL", 40, S, "AC1021"),
    ("DIMFXLON", 70, S, "AC1021"),
    ("DIMGAP", 40, S, "AC1009"),
    ("DIMJUST", 70, S, "AC1015"),
    ("DIMLDRBLK", 1, S, "AC1015"),
    ("DIMLFAC", 40, S, "AC1009"),
    ("DIMLIM", 70, S, "AC1009"),
    ("DIMLTEX1", 6, S, "AC1021"),
    ("DIMLTEX2", 6, S, "AC1021"),
    ("DIMLTYPE", 6, S, "AC1021"),
    ("DIMLUNIT", 70, S, "AC1015"),
    ("DIMLWD", 70, S, "AC1015"),
    ("DIMLWE", 70, S, "AC1015"),
    ("DIMPOST", 1, S, "AC1009"),
    ("DIMRND", 40, S, "AC1009"),
    ("DIMSAH", 70, S, "AC1009"),
    ("DIMSCALE", 40, S, "AC1009"),
    ("DIMSD1", 70, S, "AC1015"),
    ("DIMSD2", 70, S, "AC1015"),
    ("DIMSE1", 70, S, "AC1009"),
    ("DIMSE2", 70, S, "AC1009"),
    ("DIMSHO", 70, S, "AC1009"),
    ("DIMSOXD", 70, S, "AC1009"),
    ("DIMSTYLE", 2, S, "AC1009"),
    ("DIMTAD", 70, S, "AC1009"),
    ("DIMTDEC", 70, S, "AC1015"),
    ("DIMTFAC", 40, S, "AC1009"),
    ("DIMTFILL", 70, S, "AC1021"),
    ("DIMTFILLCLR", 70, S, "AC1021"),
    ("DIMTIH", 70, S, "AC1009"),
    ("DIMTIX", 70, S, "AC1009"),
    ("DIMTM", 40, S, "AC1009"),
    ("DIMTMOVE", 70, S, "AC1015"),
    ("DIMTOFL", 70, S, "AC1009"),
    ("DIMTOH", 70, S, "AC1009"),
    ("DIMTOL", 70, S, "AC1009"),
    ("DIMTOLJ", 70, S, "AC1015"),
    ("DIMTP", 40, S, "AC1009"),
    ("DIMTSZ", 40, S, "AC1009"),
    ("DIMTVP", 40, S, "AC1009"),
    ("DIMTXSTY", 7, S, "AC1015"),
    ("DIMTXT", 40, S, "AC1009"),
    ("DIMTXTDIRECTION", 70, S, "AC1024"),
    ("DIMTZIN", 70, S, "AC1015"),
    ("DIMUPT", 70, S, "AC1015"),
    ("DIMZIN", 70, S, "AC1009"),
    ("DISPSILH", 70, S, "AC1015"),
    ("DRAGMODE", 70, S, "AC1009"),
    ("DWFFRAME", 280, S, "AC1021"),
    ("ELEVATION", 40, S, "AC1009"),
    ("ENDCAPS", 280, S, "AC1015"),
    ("EXTNAMES", 290, S, "AC1015"),
    ("FILLETRAD", 40, S, "AC1009"),
    ("FILLMODE", 70, S, "AC1009"),
    ("FINGERPRINTGUID", 2, S, "AC1015"),
    ("HALOGAP", 280, S, "AC1018"),
    ("HANDLING", 70, S, "AC1009"),
    ("HIDETEXT", 280, S, "AC1018"),
    ("HYPERLINKBASE", 1, S, "AC1015"),
    ("INDEXCTL", 280, S, "AC1018"),
    ("INSBASE", 10, P3, "AC1009"),
    ("INSUNITS", 70, S, "AC1015"),
    ("INTERFERECOLOR", 62, S, "AC1021"),
    ("INTERSECTIONCOLOR", 70, S, "AC1018"),
    ("INTERSECTIONDISPLAY", 280, S, "AC1018"),
    ("JOINSTYLE", 280, S, "AC1015"),
    ("LASTSAVEDBY", 1, S, "AC1018"),
    ("LATITUDE", 40, S, "AC1021"),
    ("LENSLENGTH", 40, S, "AC1021"),
    ("LIGHTGLYPHDISPLAY", 280, S, "AC1021"),
    ("LIMCHECK", 70, S, "AC1009"),
    ("LIMMAX", 10, P2, "AC1009"),
    ("LIMMIN", 10, P2, "AC1009"),
    ("LOFTANG1", 40, S, "AC1021"),
    ("LOFTANG2", 40, S, "AC1021"),
    ("LOFTMAG1", 40, S, "AC1021"),
    ("LOFTMAG2", 40, S, "AC1021"),
    ("LOFTNORMALS", 280, S, "AC1021"),
    ("LOFTPARAM", 70, S, "AC1021"),
    ("LONGITUDE", 40, S, "AC1021"),
    ("LTSCALE", 40, S, "AC1009"),
    ("LUNITS", 70, S, "AC1009"),
    ("LUPREC", 70, S, "AC1009"),
    ("LWDISPLAY", 290, S, "AC1015"),
    ("MAXACTVP", 70, S, "AC1009"),
    ("MEASUREMENT", 70, S, "AC1015"),
    ("MENU", 1, S, "AC1009"),
    ("MIRRTEXT", 70, S, "AC1009"),
    ("NORTHDIRECTION", 40, S, "AC1021"),
    ("OBSCOLOR", 70, S, "AC1018"),
    ("OBSLTYPE", 280, S, "AC1018"),
    ("OLESTARTUP", 290, S, "AC1015"),
    ("ORTHOMODE", 70, S, "AC1009"),
    ("OSMODE", 70, S, "AC1009"),
    ("PDMODE", 70, S, "AC1009"),
    ("PDSIZE", 40, S, "AC1009"),
    ("PELEVATION", 40, S, "AC1009"),
    ("PEXTMAX", 10, P3, "AC1009"),
    ("PEXTMIN", 10, P3, "AC1009"),
    ("PINSBASE", 10, P3, "AC1015"),
    ("PLIMCHECK", 70, S, "AC1009"),
    ("PLIMMAX", 10, P2, "AC1009"),
    ("PLIMMIN", 10, P2, "AC1009"),
    ("PLINEGEN", 70, S, "AC1009"),
    ("PLINEWID", 40, S, "AC1009"),
    ("PROJECTNAME", 1, S, "AC1018"),
    ("PROXYGRAPHICS", 70, S, "AC1015"),
    ("PSLTSCALE", 70, S, "AC1009"),
    ("PSOLHEIGHT", 40, S, "AC1021"),
    ("PSOLWIDTH", 40, S, "AC1021"),
    ("PSTYLEMODE", 290, S, "AC1015"),
    ("PSVPSCALE", 40, S, "AC1015"),
    ("PUCSBASE", 2, S, "AC1015"),
    ("PUCSNAME", 2, S, "AC1009"),
    ("PUCSORG", 10, P3, "AC1009"),
    ("PUCSORGBACK", 10, P3, "AC1015"),
    ("PUCSORGBOTTOM", 10, P3, "AC1015"),
    ("PUCSORGFRONT", 10, P3, "AC1015"),
    ("PUCSORGLEFT", 10, P3, "AC1015"),
    ("PUCSORGRIGHT", 10, P3, "AC1015"),
    ("PUCSORGTOP", 10, P3, "AC1015"),
    ("PUCSORTHOREF", 2, S, "AC1015"),
    ("PUCSORTHOVIEW", 70, S, "AC1015"),
    ("PUCSXDIR", 10, P3, "AC1009"),
    ("PUCSYDIR", 10, P3, "AC1009"),
    ("QTEXTMODE", 70, S, "AC1009"),
    ("REALWORLDSCALE", 290, S, "AC1021"),
    ("REGENMODE", 70, S, "AC1009"),
    ("REQUIREDVERSIONS", 160, S, "AC1027"),
    ("SHADEDGE", 70, S, "AC1009"),
    ("SHADEDIF", 70, S, "AC1009"),
    ("SHADOWPLANELOCATION", 40, S, "AC1021"),
    ("SHOWHIST", 280, S, "AC1021"),
    ("SKETCHINC", 40, S, "AC1009"),
    ("SKPOLY", 70, S, "AC1009"),
    ("SOLIDHIST", 280, S, "AC1021"),
    ("SORTENTS", 280, S, "AC1018"),
    ("SPLFRAME", 70, S, "AC1009"),
    ("SPLINESEGS", 70, S, "AC1009"),
    ("SPLINETYPE", 70, S, "AC1009"),
    ("STEPSIZE", 40, S, "AC1021"),
    ("STEPSPERSEC", 40, S, "AC1021"),
    ("STYLESHEET", 1, S, "AC1015"),
    ("SURFTAB1", 70, S, "AC1009"),
    ("SURFTAB2", 70, S, "AC1009"),
    ("SURFTYPE", 70, S, "AC1009"),
    ("SURFU", 70, S, "AC1009"),
    ("SURFV", 70, S, "AC1009"),
    ("TDCREATE", 40, S, "AC1009"),
    ("TDINDWG", 40, S, "AC1009"),
    ("TDUCREATE", 40, S, "AC1015"),
    ("TDUPDATE", 40, S, "AC1009"),
    ("TDUSRTIMER", 40, S, "AC1009"),
    ("TDUUPDATE", 40, S, "AC1015"),
    ("TEXTSIZE", 40, S, "AC1009"),
    ("TEXTSTYLE", 7, S, "AC1009"),
    ("THICKNESS", 40, S, "AC1009"),
    ("TILEMODE", 70, S, "AC1009"),
    ("TILEMODELIGHTSYNCH", 280, S, "AC1021"),
    ("TIMEZONE", 70, S, "AC1021"),
    ("TRACEWID", 40, S, "AC1009"),
    ("TREEDEPTH", 70, S, "AC1015"),
    ("UCSBASE", 2, S, "AC1015"),
    ("UCSNAME", 2, S, "AC1009"),
    ("UCSORG", 10, P3, "AC1009"),
    ("UCSORGBACK", 10, P3, "AC1015"),
    ("UCSORGBOTTOM", 10, P3, "AC1015"),
    ("UCSORGFRONT", 10, P3, "AC1015"),
    ("UCSORGLEFT", 10, P3, "AC1015"),
    ("UCSORGRIGHT", 10, P3, "AC1015"),
    ("UCSORGTOP", 10, P3, "AC1015"),
    ("UCSORTHOREF", 2, S, "AC1015"),
    ("UCSORTHOVIEW", 70, S, "AC1015"),
    ("UCSXDIR", 10, P3, "AC1009"),
    ("UCSYDIR", 10, P3, "AC1009"),
    ("UNITMODE", 70, S, "AC1009"),
    ("USERI1", 70, S, "AC1009"),
    ("USERI2", 70, S, "AC1009"),
    ("USERI3", 70, S, "AC1009"),
    ("USERI4", 70, S, "AC1009"),
    ("USERI5", 70, S, "AC1009"),
    ("USERR1", 40, S, "AC1009"),
    ("USERR2", 40, S, "AC1009"),
    ("USERR3", 40, S, "AC1009"),
    ("USERR4", 40, S, "AC1009"),
    ("USERR5", 40, S, "AC1009"),
    ("USRTIMER", 70, S, "AC1009"),
    ("VERSIONGUID", 2, S, "AC1015"),
    ("VISRETAIN", 70, S, "AC1009"),
    ("WORLDVIEW", 70, S, "AC1009"),
    ("XCLIPFRAME", 280, S, "AC1018"),
    ("XEDIT", 290, S, "AC1015"),
];

/// Writes every variable of the drawing's header that nothing else wrote, in the table above.
pub(super) fn write_extra(w: &mut W, d: &super::Drawing, version: &str) {
    let written: HashSet<String> = w.t.iter().filter(|t| t.code == 9).map(|t| t.str().trim_start_matches('$').to_ascii_uppercase()).collect();
    for (name, code, shape, since) in EXTRA_VARS {
        if written.contains(*name) || version < *since {
            continue;
        }
        let Some(v) = d.header.get(name) else { continue };
        match (shape, v) {
            (P2 | P3, HVal::Point(p)) if p.x.is_finite() && p.y.is_finite() && p.z.is_finite() => {
                w.s(9, format!("${name}"));
                w.f(10, p.x);
                w.f(20, p.y);
                if matches!(shape, P3) {
                    w.f(30, p.z);
                }
            }
            (S, v) => match *code {
                1 | 2 | 3 | 6 | 7 | 8 => {
                    let Some(t) = v.as_str() else { continue };
                    if t.trim().is_empty() && matches!(*code, 7 | 8) {
                        continue;
                    }
                    w.s(9, format!("${name}"));
                    w.s(*code, t);
                }
                40 | 50 => {
                    let Some(f) = v.as_f64().filter(|f| f.is_finite()) else { continue };
                    w.s(9, format!("${name}"));
                    w.f(*code, f);
                }
                _ => {
                    let Some(i) = v.as_i64() else { continue };
                    w.s(9, format!("${name}"));
                    w.i(*code, i);
                }
            },
            _ => {}
        }
    }
}
