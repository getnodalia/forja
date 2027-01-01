// SPDX-License-Identifier: MIT OR Apache-2.0
//! A multileader (specification, 20.4.48 and 20.4.86), which is an entity but is read as the
//! groups a DXF file has for it: the context data with its leaders inside, then the entity's own.

use super::{Reader, UNKNOWN};
use crate::bits::Bits;
use crate::error::Result;
use crate::object::Handles;
use crate::objects::XValue;
use crate::version::Version;

/// The groups from the `AcDbMLeader` marker on, or `None` when the data is not laid out as this
/// reader knows.
pub(crate) fn multileader(f: &mut Bits<'_>, handles: &mut Handles<'_>) -> Option<Vec<(u16, XValue)>> {
    let mut r = Reader { f, handles, out: Vec::new() };
    let fields = entity(&mut r);
    let groups = std::mem::take(&mut r.out);
    (fields.is_ok() && r.f.remaining() == 0 && r.f.no_more_texts()).then_some(groups)
}

fn entity(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let late = r.since(Version::R2010);
    r.class("AcDbMLeader");
    if late && r.bs(270)? != 2 {
        return Err(UNKNOWN); // another version of the entity
    }
    context(r)?;
    r.h(340)?;
    r.bl(90)?;
    r.bs(170)?;
    r.long_color(91)?;
    r.h(341)?;
    r.bl(171)?;
    r.b(290)?;
    r.b(291)?;
    r.bd(41)?;
    r.link(342)?;
    r.bd(42)?;
    r.bs(172)?;
    r.link(343)?;
    for code in [173, 95, 174, 175] {
        r.bs(code)?;
    }
    r.long_color(92)?;
    r.b(292)?;
    r.link(344)?;
    r.long_color(93)?;
    r.point(10)?;
    r.bd(43)?;
    let attach = r.out.len();
    r.bs(176)?;
    r.b(293)?;
    if !late {
        arrow_heads(r)?;
    }
    block_labels(r)?;
    r.b(294)?;
    r.bs(178)?;
    r.bs(179)?;
    let scale = r.out.len();
    r.bd(45)?;
    // DXF has the scale before the attachment.
    if let Some(tail) = r.out.get_mut(attach..)
        && scale > attach
    {
        tail.rotate_right(1);
    }
    if late {
        let directions = r.out.len();
        for code in [271, 273, 272] {
            r.bs(code)?;
        }
        r.reorder(directions, &[271, 272, 273]);
    }
    if r.since(Version::R2013) {
        r.b(295)?;
    }
    Ok(())
}

/// The arrow heads of their own, before 2010.
fn arrow_heads(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 1, "arrow heads")? {
        r.b(94)?;
        r.h(345)?;
    }
    Ok(())
}

/// The values of a content block's attributes. The specification has them in older versions
/// only; the files have them in all.
fn block_labels(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 6, "block labels")? {
        r.h(330)?;
        r.tv(302)?;
        r.bs(177)?;
        r.bd(44)?;
    }
    Ok(())
}

/// The context data, written with its leader roots first, which DXF has last.
fn context(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.text(300, "CONTEXT_DATA{");
    let start = r.out.len();
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 20, "leader roots")? {
        root(r)?;
    }
    let roots = r.out.split_off(start);
    r.bd(40)?;
    r.point(10)?;
    r.bd(41)?;
    r.bd(140)?;
    r.bd(145)?;
    for code in [174, 175, 176, 177] {
        r.bs(code)?;
    }
    if r.b(290)? {
        text_content(r)?;
        r.put(296, false);
    } else if r.b(296)? {
        block_content(r)?;
    }
    for code in [110, 111, 112] {
        r.point(code)?;
    }
    r.b(297)?;
    r.out.extend(roots);
    if r.since(Version::R2010) {
        let from = r.out.len();
        r.bs(273)?;
        r.bs(272)?;
        r.reorder(from, &[272, 273]);
    }
    r.text(301, "}");
    Ok(())
}

fn text_content(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.tv(304)?;
    r.point(11)?;
    r.h(340)?;
    r.point(12)?;
    r.point(13)?;
    r.reals([42, 43, 44, 45])?;
    r.bs(170)?;
    r.long_color(90)?;
    r.bs(171)?;
    r.bs(172)?;
    r.long_color(91)?;
    r.bd(141)?;
    r.bl(92)?;
    r.b(291)?;
    r.b(292)?;
    r.bs(173)?;
    r.b(293)?;
    r.reals([142, 143])?;
    r.b(294)?;
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 2, "column sizes")? {
        r.bd(144)?;
    }
    r.b(295)?;
    r.f.bit()?; // unknown
    Ok(())
}

fn block_content(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.h(341)?;
    r.point(14)?;
    r.point(15)?;
    r.point(16)?;
    r.bd(46)?;
    r.long_color(93)?;
    for _ in 0..16 {
        r.bd(47)?;
    }
    Ok(())
}

fn root(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.text(302, "LEADER{");
    r.b(290)?;
    r.b(291)?;
    r.point(10)?;
    r.point(11)?;
    breaks(r, 12, 13)?;
    r.bl(90)?;
    r.bd(40)?;
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 8, "leader lines")? {
        line(r)?;
    }
    if r.since(Version::R2010) {
        r.bs(271)?;
    }
    r.text(303, "}");
    Ok(())
}

/// The gaps in a leader, each a start and an end.
fn breaks(r: &mut Reader<'_, '_, '_>, start: u16, end: u16) -> Result<()> {
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 12, "leader breaks")? {
        r.point(start)?;
        r.point(end)?;
    }
    Ok(())
}

fn line(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.text(304, "LEADER_LINE{");
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 6, "leader points")? {
        r.point(10)?;
    }
    let n = r.f.bl()?;
    for _ in 0..r.f.count(n, 4, "leader break groups")? {
        r.bl(90)?;
        breaks(r, 11, 12)?;
    }
    r.bl(91)?;
    if r.since(Version::R2010) {
        r.bs(170)?;
        r.long_color(92)?;
        r.h(340)?;
        r.bl(171)?;
        r.bd(40)?;
        r.h(341)?;
        r.bl(93)?;
    }
    r.text(305, "}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_multileader_that_is_not_laid_out_as_known_is_not_read() {
        for version in [Version::R2000, Version::R2007, Version::R2018] {
            let read = |data: &[u8]| multileader(&mut Bits::new(data).with_version(version), &mut Handles::none());
            for byte in [0x00, 0x55, 0xAA, 0xFF] {
                assert_eq!(read(&[byte; 4096]), None, "{byte:02X} {version:?}");
                assert_eq!(read(&[byte; 7]), None, "{byte:02X} {version:?}");
            }
            assert_eq!(read(&[]), None, "{version:?}");
        }
        // The version, 2, then four thousand million leader roots.
        let data = [0x40, 0x8F, 0xFF, 0xFF, 0xFF, 0xF0];
        assert_eq!(multileader(&mut Bits::new(&data).with_version(Version::R2010), &mut Handles::none()), None);
    }
}
