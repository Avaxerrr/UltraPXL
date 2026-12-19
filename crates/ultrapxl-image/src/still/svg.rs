//! Static vector previews at the document's intrinsic size, with no resource loading.
use super::{Image, Request};
use resvg::{tiny_skia, usvg};
use std::io::Read;

const MAX_INPUT: u64 = 4 * 1024 * 1024;
const MAX_AREA: u64 = 16 * 1024 * 1024;

pub(super) fn decode(
    reader: impl Read,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Image, String> {
    let mut xml = String::new();
    reader
        .take(MAX_INPUT + 1)
        .read_to_string(&mut xml)
        .map_err(|_| "SVG must be valid UTF-8.")?;
    if xml.len() as u64 > MAX_INPUT {
        return Err("SVG preview exceeds 4 MiB.".into());
    }
    request.check()?;
    let tree = parse(&xml)?;
    let size = tree.size().to_int_size();
    let (w, h) = (size.width(), size.height());
    if u64::from(w) * u64::from(h) > MAX_AREA {
        return Err("SVG canvas exceeds 16,777,216 pixels.".into());
    }
    // Limit nested offscreen layers before rasterization.
    check_layers(tree.root(), 4)?;
    let mut frame = request.allocate(w, h)?;
    request.check()?;
    let mut canvas =
        tiny_skia::PixmapMut::from_bytes(&mut frame.pixels, w, h).ok_or("Invalid SVG canvas.")?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut canvas);
    request.check()?;
    // tiny-skia already premultiplies alpha.
    for pixel in frame.pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(frame)
}

fn parse(xml: &str) -> Result<usvg::Tree, String> {
    use usvg::roxmltree::{Document, ParsingOptions};
    let document = Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 65_536,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    if !document
        .root_element()
        .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    {
        return Err("Expected an SVG document.".into());
    }
    // Explicitly reject unsupported content to avoid displaying partial images.
    for node in document.descendants().filter(|n| n.is_element()) {
        match node.tag_name().name() {
            "text" | "tspan" | "textPath" => {
                return Err("Convert SVG text to paths for preview.".into());
            }
            "image" | "feImage" | "script" | "foreignObject" | "animate" | "animateMotion"
            | "animateTransform" | "set" | "filter" | "pattern" | "mask" => {
                return Err(format!(
                    "Unsupported SVG preview element: {}.",
                    node.tag_name().name()
                ));
            }
            _ => {}
        }
    }
    let options = usvg::Options {
        max_depth: 48,
        ..Default::default()
    };
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    usvg::Tree::from_xmltree(&document, &options, &resolvers).map_err(|e| e.to_string())
}

fn check_layers(group: &usvg::Group, budget: u8) -> Result<(), String> {
    let remaining = budget
        .checked_sub(u8::from(group.should_isolate()))
        .ok_or("SVG uses too many nested layers.")?;
    for node in group.children() {
        if let usvg::Node::Group(child) = node {
            check_layers(child, remaining)?;
        }
    }
    Ok(())
}
