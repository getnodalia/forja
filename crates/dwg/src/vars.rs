// SPDX-License-Identifier: MIT OR Apache-2.0
//! Named values: the header variables and those of its dimension styles.
//! Both are long runs of fields in a fixed order, so they are read from tables of names.

use std::collections::BTreeMap;

use crate::bits::Bits;
use crate::error::Result;
use crate::version::Version;

/// A variable's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// An integer, a flag (0 or 1) or a colour index.
    Int(i64),
    /// A real number. Angles are in radians, times in days (dates as Julian days).
    Real(f64),
    /// A true colour (0xRRGGBB), where the variable is one instead of an index.
    Rgb(u32),
    /// Text.
    Text(String),
    /// A point or direction; two-dimensional ones have z 0.
    Point([f64; 3]),
    /// The handle of the record or object the variable names; `None` when it names none.
    Handle(Option<u64>),
}

/// Values by variable name, without the `$` DXF writes before it.
pub type Vars = BTreeMap<&'static str, Value>;

/// The start of a run of fields every version has.
const ALL: (F, &str) = (F::Since(Version::R2000), "");
/// The start of a run of fields only later versions have.
const R2004: (F, &str) = (F::Since(Version::R2004), "");
const R2007: (F, &str) = (F::Since(Version::R2007), "");
const R2010: (F, &str) = (F::Since(Version::R2010), "");
const R2013: (F, &str) = (F::Since(Version::R2013), "");

/// How a field is stored.
#[derive(Clone, Copy)]
enum F {
    /// One bit.
    B,
    /// A bit-short (signed).
    S,
    /// A bit-long.
    L,
    /// A bit-double.
    D,
    /// Three bit-doubles.
    P,
    /// Two raw doubles.
    P2,
    /// Text.
    T,
    /// A handle.
    H,
    /// The next free handle, which is always with the data.
    Seed,
    /// Days and milliseconds, two bit-longs.
    Days,
    /// A colour.
    C,
    /// A raw byte.
    Byte,
    /// A bit-long-long.
    Wide,
    /// Not a field: those after it are only in files of this version or later.
    Since(Version),
    /// Not a field: those after it are only in files older than this version.
    Before(Version),
}

fn field(f: &mut Bits<'_>, kind: F) -> Result<Value> {
    Ok(match kind {
        F::B => Value::Int(i64::from(f.bit()?)),
        F::S => Value::Int(i64::from(f.bs()? as i16)),
        F::L => Value::Int(i64::from(f.bl()? as i32)),
        F::D => Value::Real(f.bd()?),
        F::P => Value::Point(f.bd3()?),
        F::P2 => {
            let [x, y] = f.rd2()?;
            Value::Point([x, y, 0.0])
        }
        F::T => Value::Text(f.string()?),
        F::H => Value::Handle(Some(f.link()?).filter(|h| *h != 0)),
        F::Seed => Value::Handle(Some(f.handle()?.1).filter(|h| *h != 0)),
        F::Days => Value::Real(f64::from(f.bl()?) + f64::from(f.bl()?) / 86_400_000.0),
        F::C => {
            let c = f.cmc()?;
            c.rgb.map_or(Value::Int(i64::from(c.index as i16)), Value::Rgb)
        }
        F::Byte => Value::Int(i64::from(f.rc()?)),
        F::Wide => Value::Int(f.bll()? as i64),
        F::Since(_) | F::Before(_) => Value::Int(0),
    })
}

fn run(f: &mut Bits<'_>, fields: &[(F, &'static str)], out: &mut Vars) -> Result<()> {
    let mut there = true;
    for (kind, name) in fields {
        match kind {
            F::Since(v) => there = f.since(*v),
            F::Before(v) => there = !f.since(*v),
            _ => {}
        }
        if !there || matches!(kind, F::Since(_) | F::Before(_)) {
            continue;
        }
        let v = field(f, *kind)?;
        if !name.is_empty() {
            out.insert(name, v);
        }
    }
    Ok(())
}

/// The dimension variables, in the order the header and DIMSTYLE records share, up to the handles.
const DIM: &[(F, &str)] = &[
    (F::T, "DIMPOST"),
    (F::T, "DIMAPOST"),
    (F::D, "DIMSCALE"),
    (F::D, "DIMASZ"),
    (F::D, "DIMEXO"),
    (F::D, "DIMDLI"),
    (F::D, "DIMEXE"),
    (F::D, "DIMRND"),
    (F::D, "DIMDLE"),
    (F::D, "DIMTP"),
    (F::D, "DIMTM"),
    R2007,
    (F::D, "DIMFXL"),
    (F::D, "DIMJOGANG"),
    (F::S, "DIMTFILL"),
    (F::C, "DIMTFILLCLR"),
    ALL,
    (F::B, "DIMTOL"),
    (F::B, "DIMLIM"),
    (F::B, "DIMTIH"),
    (F::B, "DIMTOH"),
    (F::B, "DIMSE1"),
    (F::B, "DIMSE2"),
    (F::S, "DIMTAD"),
    (F::S, "DIMZIN"),
    (F::S, "DIMAZIN"),
    R2007,
    (F::S, "DIMARCSYM"),
    ALL,
    (F::D, "DIMTXT"),
    (F::D, "DIMCEN"),
    (F::D, "DIMTSZ"),
    (F::D, "DIMALTF"),
    (F::D, "DIMLFAC"),
    (F::D, "DIMTVP"),
    (F::D, "DIMTFAC"),
    (F::D, "DIMGAP"),
    (F::D, "DIMALTRND"),
    (F::B, "DIMALT"),
    (F::S, "DIMALTD"),
    (F::B, "DIMTOFL"),
    (F::B, "DIMSAH"),
    (F::B, "DIMTIX"),
    (F::B, "DIMSOXD"),
    (F::C, "DIMCLRD"),
    (F::C, "DIMCLRE"),
    (F::C, "DIMCLRT"),
    (F::S, "DIMADEC"),
    (F::S, "DIMDEC"),
    (F::S, "DIMTDEC"),
    (F::S, "DIMALTU"),
    (F::S, "DIMALTTD"),
    (F::S, "DIMAUNIT"),
    (F::S, "DIMFRAC"),
    (F::S, "DIMLUNIT"),
    (F::S, "DIMDSEP"),
    (F::S, "DIMTMOVE"),
    (F::S, "DIMJUST"),
    (F::B, "DIMSD1"),
    (F::B, "DIMSD2"),
    (F::S, "DIMTOLJ"),
    (F::S, "DIMTZIN"),
    (F::S, "DIMALTZ"),
    (F::S, "DIMALTTZ"),
    (F::B, "DIMUPT"),
    (F::S, "DIMATFIT"),
    R2007,
    (F::B, "DIMFXLON"),
    R2010,
    (F::B, "DIMTXTDIRECTION"),
    (F::D, "DIMALTMZF"),
    (F::T, "DIMALTMZS"),
    (F::D, "DIMMZF"),
    (F::T, "DIMMZS"),
];

/// The handles of a dimension style, in order; the last three since 2007.
const DIM_HANDLES: [&str; 8] = ["DIMTXSTY", "DIMLDRBLK", "DIMBLK", "DIMBLK1", "DIMBLK2", "DIMLTYPE", "DIMLTEX1", "DIMLTEX2"];

/// The handles of a dimension style that files of this version have.
pub(crate) fn dim_handles(version: Version) -> &'static [&'static str] {
    if version >= Version::R2007 { &DIM_HANDLES } else { DIM_HANDLES.get(..5).unwrap_or_default() }
}

const DIM_WEIGHTS: &[(F, &str)] = &[(F::S, "DIMLWD"), (F::S, "DIMLWE")];

/// The variables of a DIMSTYLE record; its handles are elsewhere.
pub(crate) fn dim_style(f: &mut Bits<'_>) -> Result<Vars> {
    let mut out = Vars::new();
    run(f, DIM, &mut out)?;
    run(f, DIM_WEIGHTS, &mut out)?;
    Ok(out)
}

/// The header variables before the dimension ones. Fields without a name are not variables.
const HEAD: &[(F, &str)] = &[
    R2013,
    (F::Wide, "REQUIREDVERSIONS"),
    ALL,
    (F::D, ""),
    (F::D, ""),
    (F::D, ""),
    (F::D, ""),
    (F::T, ""),
    (F::T, ""),
    (F::T, ""),
    (F::T, ""),
    (F::L, ""),
    (F::L, ""),
    (F::Before(Version::R2004), ""),
    (F::H, ""), // the current viewport's entity header
    ALL,
    (F::B, "DIMASO"),
    (F::B, "DIMSHO"),
    (F::B, "PLINEGEN"),
    (F::B, "ORTHOMODE"),
    (F::B, "REGENMODE"),
    (F::B, "FILLMODE"),
    (F::B, "QTEXTMODE"),
    (F::B, "PSLTSCALE"),
    (F::B, "LIMCHECK"),
    R2004,
    (F::B, ""),
    ALL,
    (F::B, "USRTIMER"),
    (F::B, "SKPOLY"),
    (F::B, "ANGDIR"),
    (F::B, "SPLFRAME"),
    (F::B, "MIRRTEXT"),
    (F::B, "WORLDVIEW"),
    (F::B, "TILEMODE"),
    (F::B, "PLIMCHECK"),
    (F::B, "VISRETAIN"),
    (F::B, "DISPSILH"),
    (F::B, "PELLIPSE"),
    (F::S, "PROXYGRAPHICS"),
    (F::S, "TREEDEPTH"),
    (F::S, "LUNITS"),
    (F::S, "LUPREC"),
    (F::S, "AUNITS"),
    (F::S, "AUPREC"),
    (F::S, "ATTMODE"),
    (F::S, "PDMODE"),
    R2004,
    (F::L, ""),
    (F::L, ""),
    (F::L, ""),
    ALL,
    (F::S, "USERI1"),
    (F::S, "USERI2"),
    (F::S, "USERI3"),
    (F::S, "USERI4"),
    (F::S, "USERI5"),
    (F::S, "SPLINESEGS"),
    (F::S, "SURFU"),
    (F::S, "SURFV"),
    (F::S, "SURFTYPE"),
    (F::S, "SURFTAB1"),
    (F::S, "SURFTAB2"),
    (F::S, "SPLINETYPE"),
    (F::S, "SHADEDGE"),
    (F::S, "SHADEDIF"),
    (F::S, "UNITMODE"),
    (F::S, "MAXACTVP"),
    (F::S, "ISOLINES"),
    (F::S, "CMLJUST"),
    (F::S, "TEXTQLTY"),
    (F::D, "LTSCALE"),
    (F::D, "TEXTSIZE"),
    (F::D, "TRACEWID"),
    (F::D, "SKETCHINC"),
    (F::D, "FILLETRAD"),
    (F::D, "THICKNESS"),
    (F::D, "ANGBASE"),
    (F::D, "PDSIZE"),
    (F::D, "PLINEWID"),
    (F::D, "USERR1"),
    (F::D, "USERR2"),
    (F::D, "USERR3"),
    (F::D, "USERR4"),
    (F::D, "USERR5"),
    (F::D, "CHAMFERA"),
    (F::D, "CHAMFERB"),
    (F::D, "CHAMFERC"),
    (F::D, "CHAMFERD"),
    (F::D, "FACETRES"),
    (F::D, "CMLSCALE"),
    (F::D, "CELTSCALE"),
    (F::T, "MENU"),
    (F::Days, "TDCREATE"),
    (F::Days, "TDUPDATE"),
    R2004,
    (F::L, ""),
    (F::L, ""),
    (F::L, ""),
    ALL,
    (F::Days, "TDINDWG"),
    (F::Days, "TDUSRTIMER"),
    (F::C, "CECOLOR"),
    (F::Seed, "HANDSEED"),
    (F::H, "CLAYER"),
    (F::H, "TEXTSTYLE"),
    (F::H, "CELTYPE"),
    R2007,
    (F::H, "CMATERIAL"),
    ALL,
    (F::H, "DIMSTYLE"),
    (F::H, "CMLSTYLE"),
    (F::D, "PSVPSCALE"),
    (F::P, "PINSBASE"),
    (F::P, "PEXTMIN"),
    (F::P, "PEXTMAX"),
    (F::P2, "PLIMMIN"),
    (F::P2, "PLIMMAX"),
    (F::D, "PELEVATION"),
    (F::P, "PUCSORG"),
    (F::P, "PUCSXDIR"),
    (F::P, "PUCSYDIR"),
    (F::H, "PUCSNAME"),
    (F::H, "PUCSORTHOREF"),
    (F::S, "PUCSORTHOVIEW"),
    (F::H, "PUCSBASE"),
    (F::P, "PUCSORGTOP"),
    (F::P, "PUCSORGBOTTOM"),
    (F::P, "PUCSORGLEFT"),
    (F::P, "PUCSORGRIGHT"),
    (F::P, "PUCSORGFRONT"),
    (F::P, "PUCSORGBACK"),
    (F::P, "INSBASE"),
    (F::P, "EXTMIN"),
    (F::P, "EXTMAX"),
    (F::P2, "LIMMIN"),
    (F::P2, "LIMMAX"),
    (F::D, "ELEVATION"),
    (F::P, "UCSORG"),
    (F::P, "UCSXDIR"),
    (F::P, "UCSYDIR"),
    (F::H, "UCSNAME"),
    (F::H, "UCSORTHOREF"),
    (F::S, "UCSORTHOVIEW"),
    (F::H, "UCSBASE"),
    (F::P, "UCSORGTOP"),
    (F::P, "UCSORGBOTTOM"),
    (F::P, "UCSORGLEFT"),
    (F::P, "UCSORGRIGHT"),
    (F::P, "UCSORGFRONT"),
    (F::P, "UCSORGBACK"),
];

/// The header variables after the dimension ones: first the control objects of the tables (the
/// viewport header's went away) and three dictionaries.
const TAIL: &[(F, &str)] = &[
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::Before(Version::R2004), ""),
    (F::H, ""),
    ALL,
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::S, "TSTACKALIGN"),
    (F::S, "TSTACKSIZE"),
    (F::T, "HYPERLINKBASE"),
    (F::T, "STYLESHEET"),
    (F::H, ""), // layouts, plot settings and plot styles
    (F::H, ""),
    (F::H, ""),
    R2004,
    (F::H, ""), // materials and colours
    (F::H, ""),
    R2007,
    (F::H, ""), // visual styles
    R2013,
    (F::H, ""),
];

/// The variables after the version's identifier.
const LAST: &[(F, &str)] = &[
    R2004,
    (F::Byte, "SORTENTS"),
    (F::Byte, "INDEXCTL"),
    (F::Byte, "HIDETEXT"),
    (F::Byte, "XCLIPFRAME"),
    (F::Byte, "DIMASSOC"),
    (F::Byte, "HALOGAP"),
    (F::S, "OBSCOLOR"),
    (F::S, "INTERSECTIONCOLOR"),
    (F::Byte, "OBSLTYPE"),
    (F::Byte, "INTERSECTIONDISPLAY"),
    (F::T, "PROJECTNAME"),
    (F::H, ""), // the blocks of paper and model space
    (F::H, ""),
    (F::H, ""), // the line types by layer, by block and continuous
    (F::H, ""),
    (F::H, ""),
    R2007,
    (F::B, "CAMERADISPLAY"),
    (F::L, ""),
    (F::L, ""),
    (F::D, ""),
    (F::D, "STEPSPERSEC"),
    (F::D, "STEPSIZE"),
    (F::D, "3DDWFPREC"),
    (F::D, "LENSLENGTH"),
    (F::D, "CAMERAHEIGHT"),
    (F::Byte, "SOLIDHIST"),
    (F::Byte, "SHOWHIST"),
    (F::D, "PSOLWIDTH"),
    (F::D, "PSOLHEIGHT"),
    (F::D, "LOFTANG1"),
    (F::D, "LOFTANG2"),
    (F::D, "LOFTMAG1"),
    (F::D, "LOFTMAG2"),
    (F::S, "LOFTPARAM"),
    (F::Byte, "LOFTNORMALS"),
    (F::D, "LATITUDE"),
    (F::D, "LONGITUDE"),
    (F::D, "NORTHDIRECTION"),
    (F::L, "TIMEZONE"),
    (F::Byte, "LIGHTGLYPHDISPLAY"),
    (F::Byte, "TILEMODELIGHTSYNCH"),
    (F::Byte, "DWFFRAME"),
    (F::Byte, "DGNFRAME"),
    (F::B, "REALWORLDSCALE"),
    (F::C, "INTERFERECOLOR"),
    (F::H, "INTERFEREOBJVS"),
    (F::H, "INTERFEREVPVS"),
    (F::H, "DRAGVS"),
    (F::Byte, "CSHADOW"),
    (F::D, "SHADOWPLANELOCATION"),
];

/// Read the header variables, given the data of their section.
pub(crate) fn read_header(data: &[u8], format: crate::object::Format, out: &mut Vars) -> Result<()> {
    let mut f = Bits::new(data).with_codepage(format.codepage).with_version(format.version);
    if format.version >= Version::R2007 {
        // How many bits the data takes, the texts at its end included; the handles follow.
        let size = f.rl()? as usize;
        f.split_handles(size);
        f.split_strings(size)?;
    }
    header(&mut f, out)
}

/// Read the header variables into `out`. What was read before an error stays there.
pub(crate) fn header(f: &mut Bits<'_>, out: &mut Vars) -> Result<()> {
    run(f, HEAD, out)?;
    run(f, DIM, out)?;
    for name in dim_handles(f.version()) {
        out.insert(name, field(f, F::H)?);
    }
    run(f, DIM_WEIGHTS, out)?;
    run(f, TAIL, out)?;
    let flags = i64::from(f.bl()?);
    let bit = |mask: i64| i64::from(flags & mask != 0);
    out.insert("CELWEIGHT", Value::Int(i64::from(lineweight((flags & 0x1F) as u8))));
    out.insert("ENDCAPS", Value::Int((flags >> 5) & 3));
    out.insert("JOINSTYLE", Value::Int((flags >> 7) & 3));
    // Two of the flags are stored the other way round.
    out.insert("LWDISPLAY", Value::Int(1 - bit(0x200)));
    out.insert("XEDIT", Value::Int(1 - bit(0x400)));
    out.insert("EXTNAMES", Value::Int(bit(0x800)));
    out.insert("PSTYLEMODE", Value::Int(bit(0x2000)));
    out.insert("OLESTARTUP", Value::Int(bit(0x4000)));
    run(f, &[(F::S, "INSUNITS"), (F::S, "CEPSNTYPE")], out)?;
    if out.get("CEPSNTYPE") == Some(&Value::Int(3)) {
        run(f, &[(F::H, "CEPSNID")], out)?;
    }
    run(f, &[(F::T, "FINGERPRINTGUID"), (F::T, "VERSIONGUID")], out)?;
    run(f, LAST, out)
}

/// A line weight code as DXF has it: hundredths of a millimetre, -1 by layer, -2 by block,
/// -3 default.
pub fn lineweight(code: u8) -> i16 {
    const WEIGHTS: [i16; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];
    match code {
        29 => -1,
        30 => -2,
        31 => -3,
        c => WEIGHTS.get(usize::from(c)).copied().unwrap_or(-3),
    }
}
