//! Raster images in vector plots: their pixels are written to PDF and SVG where the drawing puts
//! them, cut to their clip boundary and with their display settings.

use std::sync::Arc;

use forja_doc::{Common, Drawing, EntityKind, Image, Raster, Space, Transparency};
use forja_geom::{Bounds2, Vec2, Vec3};
use forja_io::svg;
use serde_json::{Value, json};

#[path = "support/pdf_read.rs"]
mod pdf_read;

const PT: f64 = 72.0 / 25.4;
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// A 10 x 10 unit image of two by two pixels, its lower-left corner at (3, 4).
fn image() -> Image {
    Image {
        insert: Vec3::new(3.0, 4.0, 0.0),
        u: Vec3::new(5.0, 0.0, 0.0),
        v: Vec3::new(0.0, 5.0, 0.0),
        size: Vec2::new(2.0, 2.0),
        path: "map.png".into(),
        ..Image::default()
    }
}

fn with(common: Common, i: Image, raster: Raster) -> Drawing {
    let mut d = Drawing::new_metric();
    d.add(&Space::Model, common, EntityKind::Image(i)).unwrap();
    d.rasters.insert("map.png", Arc::new(raster));
    d
}

fn drawing(i: Image) -> Drawing {
    with(Common::default(), i, Raster::new(2, 2, [RED, GREEN, BLUE, WHITE].concat()).unwrap())
}

/// A raster whose pixel (x, y) is the colour (x, y, 7).
fn chart(w: u32, h: u32) -> Raster {
    Raster::new(w, h, (0..h).flat_map(|y| (0..w).flat_map(move |x| [x as u8, y as u8, 7, 255])).collect()).unwrap()
}

/// A drawing of a 200 x 100 pixel chart, one unit a pixel, its top-left corner at (`x`, `y`).
fn big(x: f64, y: f64) -> Drawing {
    let i = Image {
        insert: Vec3::new(x, y - 100.0, 0.0),
        u: Vec3::new(1.0, 0.0, 0.0),
        v: Vec3::new(0.0, 1.0, 0.0),
        size: Vec2::new(200.0, 100.0),
        path: "map.png".into(),
        ..Image::default()
    };
    with(Common::default(), i, chart(200, 100))
}

#[track_caller]
fn near(got: &[f64], want: &[f64], tol: f64) {
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() <= tol), "{got:?} is not {want:?}");
}

fn pdf(d: &Drawing, opts: Value) -> pdf_read::Page {
    pdf_read::read(&forja_io::plot(d, &Space::Model, &opts).unwrap()).pages.remove(0)
}

/// Where the page's only image goes, in points: its top-left corner, the way along its top row
/// and the way down its first column.
#[track_caller]
fn placed(page: &pdf_read::Page) -> [[f64; 2]; 3] {
    let all = pdf_read::painted(&page.content);
    assert_eq!(all.len(), 1, "one image is painted");
    let m = all[0].1;
    [[m[2] + m[4], m[3] + m[5]], [m[0], m[1]], [-m[2], -m[3]]]
}

// ---- PDF ----

#[test]
fn a_pdf_has_the_pixels_where_the_drawing_puts_them() {
    let page = pdf(&drawing(image()), json!({"fit": false, "scale": 1.0}));
    let [pic] = &page.images[..] else { panic!("{} images", page.images.len()) };
    assert_eq!((pic.width, pic.height), (2, 2));
    assert_eq!(pic.rgb, [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
    assert!(pic.alpha.is_none(), "opaque pixels need no mask");
    let [at, right, down] = placed(&page);
    near(&right, &[10.0 * PT, 0.0], 1e-3);
    near(&down, &[0.0, -10.0 * PT], 1e-3);
    // The frame around the picture is drawn too, on its corners.
    let frame: Vec<Vec2> =
        pdf_read::drawn(&page.content).iter().filter(|o| o.op == "m" || o.op == "l").map(|o| Vec2::new(o.nums[0], o.nums[1])).collect();
    let b = Bounds2::from_points(frame);
    near(&at, &[b.min.x, b.max.y], 1e-2);
    near(&[b.width(), b.height()], &[10.0 * PT, 10.0 * PT], 1e-2);
}

#[test]
fn a_pdf_image_turns_and_mirrors_with_its_axes() {
    // Turned, and mirrored: `v` is on the right of `u`.
    let i = Image { u: Vec3::new(3.0, 4.0, 0.0), v: Vec3::new(4.0, -3.0, 0.0), ..image() };
    let page = pdf(&drawing(i), json!({"fit": false, "scale": 2.0}));
    let [_, right, down] = placed(&page);
    near(&right, &[12.0 * PT, 16.0 * PT], 1e-3);
    near(&down, &[-16.0 * PT, 12.0 * PT], 1e-3);
}

#[test]
fn a_pdf_image_keeps_its_brightness_and_see_through_pixels() {
    let page = pdf(&drawing(Image { brightness: 0, ..image() }), json!({}));
    assert_eq!(page.images[0].rgb, [0; 12]);
    let glass = Raster::new(2, 1, vec![10, 20, 30, 0, 40, 50, 60, 200]).unwrap();
    let see_through = Image { display: image().display | Image::TRANSPARENT, ..image() };
    let page = pdf(&with(Common::default(), see_through, glass.clone()), json!({}));
    assert_eq!(page.images[0].alpha.as_deref(), Some(&[0, 200][..]));
    // With its transparency off they are white paper.
    let page = pdf(&with(Common::default(), image(), glass), json!({}));
    assert_eq!((page.images[0].alpha.is_none(), &page.images[0].rgb[..3]), (true, &[255; 3][..]));
}

#[test]
fn a_faded_or_transparent_image_is_written_with_its_opacity() {
    assert!(pdf(&drawing(image()), json!({})).alphas.iter().all(|(_, fill)| *fill == 1.0));
    let page = pdf(&drawing(Image { fade: 40, ..image() }), json!({}));
    assert!(page.alphas.iter().any(|(_, fill)| (fill - 0.6).abs() < 0.01), "{:?}", page.alphas);
    let half = Common { transparency: Transparency::Percent(50), ..Common::default() };
    let page = pdf(&with(half, Image { fade: 40, ..image() }, chart(2, 2)), json!({"plotTransparency": true}));
    assert!(page.alphas.iter().any(|(_, fill)| (fill - 0.3).abs() < 0.01), "{:?}", page.alphas);
}

/// The page-space points of the paths that become clips by the even-odd rule.
fn clips(content: &str) -> Vec<Vec<Vec2>> {
    let all = pdf_read::page_ops(content);
    let mut out = Vec::new();
    let mut path = Vec::new();
    for o in all {
        match o.op.as_str() {
            "m" | "l" => path.push(Vec2::new(o.nums[0], o.nums[1])),
            "h" => {}
            "W*" => out.push(std::mem::take(&mut path)),
            _ => path.clear(),
        }
    }
    out
}

#[test]
fn a_pdf_image_is_cut_to_its_clip_boundary() {
    // The left half: pixel columns 0..1.
    let i = Image { clip: vec![Vec2::new(-0.5, -0.5), Vec2::new(0.5, 1.5)], clipping: true, ..image() };
    let page = pdf(&drawing(i.clone()), json!({"fit": false, "scale": 1.0}));
    let [at, ..] = placed(&page);
    let cut = clips(&page.content);
    assert_eq!(cut.len(), 1, "one clip path");
    let b = Bounds2::from_points(cut[0].iter().copied());
    near(&[b.min.x, b.max.y, b.width(), b.height()], &[at[0], at[1], 5.0 * PT, 10.0 * PT], 1e-2);
    // Inverted, the outline goes around the picture as well.
    let page = pdf(&drawing(Image { clip_inverted: true, ..i.clone() }), json!({"fit": false, "scale": 1.0}));
    let cut = clips(&page.content);
    let b = Bounds2::from_points(cut[0].iter().copied());
    assert!(b.width() >= 10.0 * PT - 1e-2, "{b:?}");
    // Its clipping turned off, nothing is cut.
    assert!(clips(&pdf(&drawing(Image { clipping: false, ..i }), json!({})).content).is_empty());
}

#[test]
fn a_pdf_of_part_of_an_image_carries_only_the_pixels_it_shows() {
    // Around the middle of pixel (55, 35), 20 mm a pixel; also far from the origin, where `f32`
    // has no decimals left.
    for (x, y) in [(0.0, 0.0), (4_500_000.0, 6_200_000.0)] {
        let window = json!({"window": [[x + 50.5, y - 40.5], [x + 60.5, y - 30.5]], "fit": false, "scale": 20.0});
        let page = pdf(&big(x, y), window);
        let sheet = pdf_read::clip_rect(&page.content).unwrap();
        let pixel = 20.0 * PT;
        let pic = &page.images[0];
        let room = |from: f64, to: f64| ((to - from) / pixel) as u32 + 5;
        assert!(pic.width <= room(sheet[0], sheet[2]) && pic.height <= room(sheet[1], sheet[3]), "{} x {}", pic.width, pic.height);
        // The first pixel says which column and row of the picture it is.
        let (col, row) = (f64::from(pic.rgb[0]), f64::from(pic.rgb[1]));
        let [at, right, down] = placed(&page);
        near(&right, &[f64::from(pic.width) * pixel, 0.0], 1e-2);
        near(&down, &[0.0, -f64::from(pic.height) * pixel], 1e-2);
        // The pixels cover the sheet and the window's centre is on the sheet's.
        assert!(at[0] <= sheet[0] && at[0] + right[0] >= sheet[2] && at[1] >= sheet[3] && at[1] + down[1] <= sheet[1]);
        let centre = [(sheet[0] + sheet[2]) / 2.0, (sheet[1] + sheet[3]) / 2.0];
        near(&[at[0] + (55.5 - col) * pixel, at[1] - (35.5 - row) * pixel], &centre, 2e-2);
    }
}

#[test]
fn an_image_outside_the_window_or_without_area_is_left_out() {
    let away = json!({"window": [[-50.0, -50.0], [-20.0, -20.0]]});
    assert!(pdf(&big(0.0, 0.0), away).images.is_empty());
    let flat = Image { v: Vec3::ZERO, ..image() };
    assert!(pdf(&drawing(flat.clone()), json!({})).images.is_empty());
    assert!(!svg::export(&drawing(flat), &Space::Model).contains("<image"));
    let huge = Image { u: Vec3::new(1e300, 0.0, 0.0), v: Vec3::new(0.0, 1e300, 0.0), ..image() };
    let _ = forja_io::plot(&drawing(huge.clone()), &Space::Model, &json!({}));
    let _ = svg::export(&drawing(huge), &Space::Model);
}

// ---- SVG ----

/// The attributes of the first element with this name.
fn attr(svg: &str, element: &str, name: &str) -> Option<String> {
    let start = svg.find(&format!("<{element} "))?;
    let tag = &svg[start..start + svg[start..].find('>')?];
    let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(tag[from..from + tag[from..].find('"')?].to_string())
}

fn numbers(s: &str) -> Vec<f64> {
    s.split(|c: char| !(c.is_ascii_digit() || "+-.e".contains(c))).filter_map(|n| n.parse().ok()).collect()
}

/// The pixels in an SVG's image.
fn svg_pixels(svg: &str) -> image::RgbaImage {
    let data = attr(svg, "image", "href").unwrap();
    let png = nodalia_mime::base64::STANDARD.decode(data.strip_prefix("data:image/png;base64,").unwrap()).unwrap();
    image::load_from_memory(&png).unwrap().to_rgba8()
}

#[test]
fn an_svg_has_the_pixels_where_the_drawing_puts_them() {
    let window = Bounds2::new(Vec2::new(0.0, 0.0), Vec2::new(20.0, 20.0));
    let s = svg::export_window(&drawing(image()), &Space::Model, Some(window));
    assert_eq!(svg_pixels(&s).into_raw(), [RED, GREEN, BLUE, WHITE].concat());
    assert_eq!((attr(&s, "image", "width").as_deref(), attr(&s, "image", "height").as_deref()), (Some("2"), Some("2")));
    // y runs down from the window's top: the picture's top is at 20 - 14.
    near(&numbers(&attr(&s, "image", "transform").unwrap()), &[5.0, 0.0, 0.0, 5.0, 3.0, 6.0], 1e-6);
    assert_eq!(attr(&s, "image", "opacity"), None);
    assert!(!s.contains("clipPath"));

    let turned = Image { u: Vec3::new(3.0, 4.0, 0.0), v: Vec3::new(-4.0, 3.0, 0.0), fade: 25, ..image() };
    let s = svg::export_window(&drawing(turned), &Space::Model, Some(window));
    // Its top left is (3, 4) + 2 v = (-5, 10).
    near(&numbers(&attr(&s, "image", "transform").unwrap()), &[3.0, -4.0, 4.0, 3.0, -5.0, 10.0], 1e-6);
    assert_eq!(attr(&s, "image", "opacity").as_deref(), Some("0.75"));
}

#[test]
fn an_svg_image_is_cut_to_its_clip_boundary() {
    let window = Bounds2::new(Vec2::new(0.0, 0.0), Vec2::new(20.0, 20.0));
    let i = Image { clip: vec![Vec2::new(-0.5, -0.5), Vec2::new(0.5, 1.5)], clipping: true, ..image() };
    let s = svg::export_window(&drawing(i), &Space::Model, Some(window));
    let id = attr(&s, "clipPath", "id").unwrap();
    assert!(s.contains(&format!("clip-path=\"url(#{id})\"")), "{s}");
    let cut = s[s.find("<clipPath").unwrap()..].to_string();
    assert_eq!(attr(&cut, "path", "clip-rule").as_deref(), Some("evenodd"));
    let xy = numbers(&attr(&cut, "path", "d").unwrap().replace(['M', 'L', 'Z'], " "));
    let b = Bounds2::from_points(xy.chunks(2).map(|p| Vec2::new(p[0], p[1])));
    near(&[b.min.x, b.min.y, b.max.x, b.max.y], &[3.0, 6.0, 8.0, 16.0], 1e-6);
}

#[test]
fn a_draft_quality_drawing_shows_its_pixels_as_blocks_in_svg() {
    let mut d = drawing(image());
    assert_eq!(attr(&svg::export(&d, &Space::Model), "image", "image-rendering"), None);
    d.header.set_i64(forja_render::IMAGE_QUALITY, 0);
    assert_eq!(attr(&svg::export(&d, &Space::Model), "image", "image-rendering").as_deref(), Some("pixelated"));
}

#[test]
fn a_windowed_svg_carries_only_the_pixels_it_shows() {
    let (x, y) = (4_500_000.0, 6_200_000.0);
    let window = Bounds2::new(Vec2::new(x + 50.0, y - 40.0), Vec2::new(x + 60.0, y - 30.0));
    let s = svg::export_window(&big(x, y), &Space::Model, Some(window));
    let px = svg_pixels(&s);
    assert!(px.width() <= 14 && px.height() <= 14, "{:?}", px.dimensions());
    let first = px.get_pixel(0, 0).0;
    near(&numbers(&attr(&s, "image", "transform").unwrap()), &[1.0, 0.0, 0.0, 1.0, f64::from(first[0]) - 50.0, f64::from(first[1]) - 30.0], 1e-6);
}
