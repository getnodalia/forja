// SPDX-License-Identifier: MIT OR Apache-2.0
//! Proxy objects and entities as DXF groups.

use forja_dwg::Drawing;
use forja_dwg::proxy::{Proxy, ProxyEntity};
use forja_dwg::version::Version;

use super::groups::Groups;

/// A proxy object's groups, after those every object has.
pub(super) fn object(g: &mut Groups, d: &Drawing, p: &Proxy) {
    head(g, d, p, "AcDbProxyObject", 499);
    data(g, d, p);
}

/// A proxy entity's groups, after those every entity has.
pub(super) fn entity(g: &mut Groups, d: &Drawing, e: &ProxyEntity) {
    head(g, d, &e.proxy, "AcDbProxyEntity", 498);
    if !e.graphics.is_empty() {
        g.i(if d.version >= Version::R2010 { 160 } else { 92 }, i64::try_from(e.graphics.len()).unwrap_or(0));
        super::binary(g, 310, &e.graphics);
    }
    data(g, d, &e.proxy);
}

fn head(g: &mut Groups, d: &Drawing, p: &Proxy, class: &str, kind: i64) {
    g.class(class);
    g.i(90, kind);
    g.i(91, p.class);
    let format = p.format.unwrap_or_else(|| u32::from(d.maintenance) << 16 | release(d.version));
    if d.version >= Version::R2018 {
        g.i(71, format & 0xFFFF);
        g.i(97, format >> 16);
    } else {
        g.i(95, format);
    }
    g.b(70, p.from_dxf);
}

/// The data, the texts after it, and what it refers to.
fn data(g: &mut Groups, d: &Drawing, p: &Proxy) {
    // Data in a format older than 2007 has its texts in it: a text stream the file keeps beside
    // it is not part of the data.
    let apart = p.format.is_none_or(|f| f & 0xFFFF >= release(Version::R2007));
    if d.version >= Version::R2010 {
        if apart {
            g.i(162, p.text.bits);
        }
        g.i(161, p.data.bits);
    } else {
        if d.version >= Version::R2007 && apart {
            g.i(96, p.text.bits);
        }
        g.i(93, p.data.bits);
    }
    let text = if apart { p.text.bytes.as_slice() } else { &[] };
    let bytes: Vec<u8> = p.data.bytes.iter().chain(text).copied().collect();
    super::binary(g, 310, &bytes);
    for (code, h) in &p.references {
        let code = match code {
            2 => 350,
            3 => 360,
            5 => 340,
            _ => 330,
        };
        g.h(code, Some(*h));
    }
    g.i(94, 0);
}

/// The number AutoCAD gives the release a format is of.
fn release(v: Version) -> u32 {
    match v {
        Version::R2000 => 23,
        Version::R2004 => 25,
        Version::R2007 => 27,
        Version::R2010 => 29,
        Version::R2013 => 31,
        Version::R2018 => 33,
    }
}
