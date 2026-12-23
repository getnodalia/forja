//! The tools as a model reads them: what each does, and what it takes.

use nodalia_assistant::ToolSpec;
use serde_json::{Value, json};

use crate::draw::MAX_ITEMS;

fn tool(name: &str, description: &str, schema: Value, read_only: bool, visual: bool) -> ToolSpec {
    ToolSpec { name: name.into(), description: description.into(), schema, read_only, visual }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn words(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn one_of(values: &[&str], description: &str) -> Value {
    json!({"type": "string", "enum": values, "description": description})
}

fn area(description: &str) -> Value {
    json!({"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "number"}}, "description": description})
}

fn layer() -> Value {
    object(
        json!({
            "name": {"type": "string"},
            "color": {"description": "A name (red, yellow, green, cyan, blue, magenta, white), an index from 1 to 255 or \"r,g,b\". White prints black."},
            "linetype": words("Continuous, CENTER, HIDDEN, DASHED, DASHDOT, PHANTOM, DOT…; loaded for you"),
            "lineweight": {"type": "number", "description": "Millimetres: 0.5 for cut outlines, 0.35 visible edges, 0.25 thin lines, 0.18 hatch and dimensions"},
            "plot": {"type": "boolean", "description": "false: seen on screen, not on paper"},
            "description": {"type": "string"},
        }),
        &["name"],
    )
}

const DRAW: &str = concat!(
    "Draw many objects in one call, each on its layer, as one undo step: if one item is wrong nothing is drawn and you are told which. This is how to draw. Each item is {type, …} in drawing units and degrees. Types:\n",
    "line {points: [[x,y],…]}; polyline {vertices: [[x,y] | {p: [x,y], bulge}], closed}; rectangle {p1, p2, fillet?}; circle {center, radius}; arc {p1, p2, p3} or {center, radius, start, end}; ellipse {center, major: [dx,dy], ratio}; polygon {sides, center, radius}; spline {fit: [[x,y],…]};\n",
    "text {at, text, height?, rotation?, justify?: L|C|R|MC|TL|…}; note {at, text, width} (paragraphs, \\n for a new line); leader {points: [[arrow],[landing]], text};\n",
    "dimension {p1, p2, at} (horizontal or vertical); aligned_dimension {p1, p2, at}; radius or diameter {handle: \"@id\", at}; angle {vertex, p1, p2, at}; center_mark {handle: \"@id\"};\n",
    "hatch {handles: [\"@id\"] or points: [[x,y] inside], pattern: SOLID|ANSI31|ANSI32|ANSI37|AR-CONC|…, scale?, angle?}; table {at, cols, rows, header: […], cells: [[…]], colWidth, rowHeight, title}; block {name, at, scale?, rotation?, attribs?};\n",
    "wall {path: [[x,y],…] (back to the first point for a ring), thickness, height}; door {wall: \"@id\", offset or at, width, hinge: start|end, swing: left|right} and window {wall: \"@id\", offset or at, width, height, sill}; column {at, width, depth}; beam {from, to}; slab {boundary}.\n",
    "Any other command id works as a type with its own parameters (list_commands). Give an item an `id` to use it later in the same call as \"@id\"."
);

/// The tools that are Forja's own; the command registry's come after them.
pub fn own() -> Vec<ToolSpec> {
    vec![
        tool(
            "read_objects",
            "Read what is drawn. `objects` gives geometry and handles; `texts` every readable text; `shapes` the area, perimeter and centroid of closed outlines. Narrow it with a type, a layer or an area.",
            object(
                json!({
                    "what": one_of(&["objects", "texts", "shapes"], "Default objects"),
                    "type": words("Line, Circle, Arc, Polyline, Text, MText, Dimension, Hatch, Block Reference…"),
                    "layer": words("Only this layer"),
                    "window": area("Only objects touching this area"),
                    "contains": words("With `texts`: the text to look for"),
                    "selected": {"type": "boolean", "description": "Only what the person has selected"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200},
                    "offset": {"type": "integer", "minimum": 0},
                }),
                &[],
            ),
            true,
            false,
        ),
        tool(
            "view_drawing",
            "Look at the drawing as it prints, dark on white. Without parameters it shows all of model space; `window` zooms in on an area and `sheet` shows a layout. Use it after drawing, and zoom in where it is dense.",
            object(
                json!({
                    "window": area("Two opposite corners of the area to see, in drawing units (paper units with `sheet`)"),
                    "sheet": words("A layout's name"),
                    "size": {"type": "integer", "minimum": 200, "maximum": 2000, "description": "Longest side in pixels, 1400 by default"},
                }),
                &[],
            ),
            true,
            true,
        ),
        tool(
            "review_drawing",
            "Check the drawing for what a careful drafter would send back: errors in the drawing, objects drawn twice, outlines that do not close, texts over one another or too small to read, dimensions whose text is not the measure, linetypes whose dashes do not show, and everything on layer 0.",
            object(json!({}), &[]),
            true,
            false,
        ),
        tool(
            "new_drawing",
            "Start a blank drawing in front of the others, which stay open. Use it when the person asks for something new and the open drawing is not blank.",
            object(json!({"units": one_of(&["mm", "cm", "m", "in", "ft"], "Metric unless in or ft")}), &[]),
            false,
            false,
        ),
        tool(
            "set_up_drawing",
            "Do this before drawing: set the units and the scale the drawing will be printed at, which fixes the size of text, dimensions and linetypes, and make the layers. Answers with the text heights to use. Drawing is always at real size; the scale only sizes the annotation.",
            object(
                json!({
                    "units": one_of(&["mm", "cm", "m", "in", "ft"], "What one drawing unit is: mm for mechanical parts, m or mm for buildings, m for sites"),
                    "scale": words("The print scale: \"1:50\" for a plan, \"1:1\" or \"2:1\" for a part"),
                    "dimension_ends": one_of(&["arrows", "ticks"], "ticks for buildings, arrows for the rest"),
                    "decimals": {"type": "integer", "minimum": 0, "maximum": 8, "description": "Decimals in dimensions; by default what suits the units"},
                    "layers": {"type": "array", "maxItems": 100, "items": layer()},
                }),
                &[],
            ),
            false,
            false,
        ),
        tool(
            "draw",
            DRAW,
            object(
                json!({
                    "layer": words("The layer for items that name none"),
                    "items": {"type": "array", "minItems": 1, "maxItems": MAX_ITEMS, "items": {
                        "type": "object",
                        "properties": {
                            "type": {"type": "string"},
                            "id": {"type": "string", "description": "A name for \"@id\" later in this call"},
                            "layer": {"type": "string"},
                            "color": {"description": "Only to differ from the layer"},
                            "linetype": {"type": "string"},
                        },
                        "required": ["type"],
                        "additionalProperties": true,
                    }},
                }),
                &["items"],
            ),
            false,
            false,
        ),
        tool(
            "make_sheet",
            "Make a sheet ready to print: page, frame, title block and one or more views of the drawing at true scale, each in a locked viewport with its title. Without `views` it shows the whole drawing; without `scale` it takes the largest usual one that fits. Do this last.",
            object(
                json!({
                    "name": words("The sheet's tab: \"Ground floor\""),
                    "paper": words("A4, A3, A2, A1, A0, Letter, ANSI B…; A3 by default"),
                    "landscape": {"type": "boolean", "description": "Default true"},
                    "scale": words("\"1:50\", for the views that name none"),
                    "views": {"type": "array", "maxItems": 12, "items": object(json!({
                        "title": words("Written under the view with its scale"),
                        "window": area("The part of the drawing it shows; all of it by default"),
                        "scale": {"type": "string"},
                    }), &[])},
                    "title_block": object(json!({
                        "project": {"type": "string"}, "title": {"type": "string"}, "number": words("\"A-01\", \"1/3\""),
                        "author": {"type": "string"}, "checked_by": {"type": "string"}, "date": {"type": "string"},
                    }), &[]),
                    "language": one_of(&["en", "es"], "The language of the title block's labels: the person's"),
                }),
                &["name"],
            ),
            false,
            false,
        ),
    ]
}
