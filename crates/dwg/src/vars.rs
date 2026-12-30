// SPDX-License-Identifier: MIT OR Apache-2.0
//! Named values: the header variables of a 2000-format file and those of its dimension styles.
//! Both are long runs of fields in a fixed order, so they are read from tables of names.

use std::collections::BTreeMap;

use crate::bits::Bits;
use crate::error::Result;

/// A variable's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// An integer, a flag (0 or 1) or a colour index.
    Int(i64),
    /// A real number. Angles are in radians, times in days (dates as Julian days).
    Real(f64),
    /// Text.
    Text(String),
    /// A point or direction; two-dimensional ones have z 0.
    Point([f64; 3]),
    /// The handle of the record or object the variable names; `None` when it names none.
    Handle(Option<u64>),
}

/// Values by variable name, without the `$` DXF writes before it.
pub type Vars = BTreeMap<&'static str, Value>;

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
    /// Days and milliseconds, two bit-longs.
    Days,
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
        F::H => Value::Handle(Some(f.handle()?.1).filter(|h| *h != 0)),
        F::Days => Value::Real(f64::from(f.bl()?) + f64::from(f.bl()?) / 86_400_000.0),
    })
}

fn run(f: &mut Bits<'_>, fields: &[(F, &'static str)], out: &mut Vars) -> Result<()> {
    for (kind, name) in fields {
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
    (F::B, "DIMTOL"),
    (F::B, "DIMLIM"),
    (F::B, "DIMTIH"),
    (F::B, "DIMTOH"),
    (F::B, "DIMSE1"),
    (F::B, "DIMSE2"),
    (F::S, "DIMTAD"),
    (F::S, "DIMZIN"),
    (F::S, "DIMAZIN"),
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
    (F::S, "DIMCLRD"),
    (F::S, "DIMCLRE"),
    (F::S, "DIMCLRT"),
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
];

/// The handles of a dimension style, in order.
pub(crate) const DIM_HANDLES: [&str; 5] = ["DIMTXSTY", "DIMLDRBLK", "DIMBLK", "DIMBLK1", "DIMBLK2"];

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
    (F::H, ""), // the current viewport's entity header
    (F::B, "DIMASO"),
    (F::B, "DIMSHO"),
    (F::B, "PLINEGEN"),
    (F::B, "ORTHOMODE"),
    (F::B, "REGENMODE"),
    (F::B, "FILLMODE"),
    (F::B, "QTEXTMODE"),
    (F::B, "PSLTSCALE"),
    (F::B, "LIMCHECK"),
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
    (F::Days, "TDINDWG"),
    (F::Days, "TDUSRTIMER"),
    (F::S, "CECOLOR"),
    (F::H, "HANDSEED"),
    (F::H, "CLAYER"),
    (F::H, "TEXTSTYLE"),
    (F::H, "CELTYPE"),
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

/// The header variables after the dimension ones: first the control objects of the ten tables and
/// three dictionaries.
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
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
    (F::S, "TSTACKALIGN"),
    (F::S, "TSTACKSIZE"),
    (F::T, "HYPERLINKBASE"),
    (F::T, "STYLESHEET"),
    (F::H, ""),
    (F::H, ""),
    (F::H, ""),
];

/// Read the header variables into `out`. What was read before an error stays there.
pub(crate) fn header(f: &mut Bits<'_>, out: &mut Vars) -> Result<()> {
    run(f, HEAD, out)?;
    run(f, DIM, out)?;
    for name in DIM_HANDLES {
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
    run(f, &[(F::T, "FINGERPRINTGUID"), (F::T, "VERSIONGUID")], out)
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
