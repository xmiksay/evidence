//! Label templates: MiniJinja rendering to SVG or HTML with `qr` and `mermaid` filters.
//!
//! ```jinja
//! <svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="25mm" viewBox="0 0 50 25">
//!   {{ device.number | qr(size=20, x=1, y=2.5) }}
//!   <text x="23" y="8" font-size="4">{{ device.number }}</text>
//!   <text x="23" y="14" font-size="3">{{ device.params.voltage }} V</text>
//! </svg>
//! ```

use minijinja::value::{Kwargs, Value};
use minijinja::{AutoEscape, Environment, Error, ErrorKind};
use qrcode::{EcLevel, QrCode};
use serde_json::json;

use crate::entity::namespace;
use crate::error::{AppError, AppResult};
use crate::service::customers::CustomerDto;
use crate::service::devices::DeviceDto;

pub const FORMAT_SVG: &str = "svg";
pub const FORMAT_HTML: &str = "html";

pub struct Rendered {
    pub format: String,
    pub body: String,
    pub width_mm: Option<f64>,
    pub height_mm: Option<f64>,
}

impl Rendered {
    pub fn content_type(&self) -> &'static str {
        if self.format == FORMAT_SVG {
            "image/svg+xml"
        } else {
            "text/html; charset=utf-8"
        }
    }

    /// Standalone document (HTML fragments get a minimal page around them).
    pub fn document(&self) -> String {
        if self.format == FORMAT_HTML && !self.body.to_ascii_lowercase().contains("<html") {
            format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><style>body{{margin:0}}</style></head><body>{}</body></html>",
                self.body
            )
        } else {
            self.body.clone()
        }
    }
}

pub fn check_format(format: &str) -> AppResult<()> {
    if format == FORMAT_SVG || format == FORMAT_HTML {
        Ok(())
    } else {
        Err(AppError::field("format", "povolené hodnoty: svg, html"))
    }
}

fn environment() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    env.set_undefined_behavior(minijinja::UndefinedBehavior::Chainable);
    env.add_filter("qr", qr_filter);
    env.add_filter("mermaid", mermaid_filter);
    env
}

pub fn compile_check(body: &str) -> Result<(), String> {
    let env = environment();
    env.template_from_str(body).map(|_| ()).map_err(|e| describe(&e))
}

fn describe(e: &Error) -> String {
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        msg.push_str(&format!(": {s}"));
        src = s.source();
    }
    msg
}

/// What a label template is rendered with.
pub struct LabelData<'a> {
    pub ns: &'a namespace::Model,
    pub device: &'a DeviceDto,
    pub customer: Option<&'a CustomerDto>,
    /// Mermaid source of the device tree (`device_graph()`).
    pub graph: &'a str,
}

pub fn render(
    format: &str,
    body: &str,
    data: &LabelData,
    width_mm: Option<f64>,
    height_mm: Option<f64>,
) -> AppResult<Rendered> {
    let LabelData {
        ns,
        device,
        customer,
        graph,
    } = data;
    let mut env = environment();
    let graph = graph.to_string();
    env.add_function("device_graph", move || graph.clone());
    let tpl = env
        .template_from_str(body)
        .map_err(|e| AppError::field("body", describe(&e)))?;
    let ctx = json!({
        "device": device,
        "customer": customer,
        "namespace": { "slug": ns.slug, "name": ns.name },
        "now": chrono::Local::now().to_rfc3339(),
        "width_mm": width_mm,
        "height_mm": height_mm,
    });
    let out = tpl.render(ctx).map_err(|e| AppError::field("body", describe(&e)))?;
    Ok(Rendered {
        format: format.to_string(),
        body: out,
        width_mm,
        height_mm,
    })
}

/// Places an `<svg>` element: strips the XML prolog and sets position/size attributes given as
/// keyword args (`x`, `y`, `size` or `width`/`height`; numbers or strings such as "20mm").
fn place(svg: &str, kwargs: &Kwargs) -> Result<String, Error> {
    let svg = svg.trim();
    let start = svg
        .find("<svg")
        .ok_or_else(|| Error::new(ErrorKind::InvalidOperation, "výstup není SVG"))?;
    let svg = &svg[start..];
    let tag_end = svg.find('>').unwrap_or(svg.len());
    let (open, rest) = svg.split_at(tag_end);

    let attr =
        |name: &str| -> Result<Option<String>, Error> { Ok(kwargs.get::<Option<Value>>(name)?.map(|v| v.to_string())) };
    let size = attr("size")?;
    let mut set = Vec::new();
    for (name, val) in [
        ("x", attr("x")?),
        ("y", attr("y")?),
        ("width", attr("width")?.or(size.clone())),
        ("height", attr("height")?.or(size)),
    ] {
        if let Some(v) = val {
            set.push((name, v));
        }
    }
    kwargs.assert_all_used()?;

    let mut open = open.to_string();
    for (name, _) in &set {
        open = remove_attr(&open, name);
    }
    for (name, v) in set {
        open.push_str(&format!(" {name}=\"{}\"", v.replace('"', "&quot;")));
    }
    Ok(format!("{open}{rest}"))
}

fn remove_attr(tag: &str, name: &str) -> String {
    let needle = format!(" {name}=\"");
    match tag.find(&needle) {
        Some(i) => match tag[i + needle.len()..].find('"') {
            Some(j) => format!("{}{}", &tag[..i], &tag[i + needle.len() + j + 1..]),
            None => tag.to_string(),
        },
        None => tag.to_string(),
    }
}

pub fn qr_svg(data: &str, ec: EcLevel) -> Result<String, Error> {
    let code = QrCode::with_error_correction_level(data.as_bytes(), ec)
        .map_err(|e| Error::new(ErrorKind::InvalidOperation, format!("QR: {e}")))?;
    let n = code.width();
    let quiet = 1;
    let colors = code.to_colors();
    let mut path = String::new();
    // one rectangle per horizontal run of dark modules
    for (y, row) in colors.chunks(n).enumerate() {
        let mut x = 0;
        while x < n {
            if row[x] != qrcode::Color::Dark {
                x += 1;
                continue;
            }
            let start = x;
            while x < n && row[x] == qrcode::Color::Dark {
                x += 1;
            }
            let len = x - start;
            path.push_str(&format!("M{} {}h{len}v1h-{len}z", start + quiet, y + quiet));
        }
    }
    let dim = n + 2 * quiet;
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {dim} {dim}\" shape-rendering=\"crispEdges\">\
         <rect width=\"{dim}\" height=\"{dim}\" fill=\"#fff\"/><path d=\"{path}\" fill=\"#000\"/></svg>"
    ))
}

fn qr_filter(value: Value, kwargs: Kwargs) -> Result<Value, Error> {
    let ec = match kwargs.get::<Option<String>>("ec")?.as_deref() {
        None | Some("M") => EcLevel::M,
        Some("L") => EcLevel::L,
        Some("Q") => EcLevel::Q,
        Some("H") => EcLevel::H,
        Some(o) => {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!("neznámá úroveň korekce {o}"),
            ));
        }
    };
    let data = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
    Ok(Value::from_safe_string(place(&qr_svg(&data, ec)?, &kwargs)?))
}

fn mermaid_filter(value: Value, kwargs: Kwargs) -> Result<Value, Error> {
    let src = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
    let svg =
        mermaid_svg::render(&src).map_err(|e| Error::new(ErrorKind::InvalidOperation, format!("mermaid: {e}")))?;
    Ok(Value::from_safe_string(place(&svg, &kwargs)?))
}

/// Renders mermaid source to a standalone SVG document.
pub fn mermaid_to_svg(src: &str) -> AppResult<String> {
    mermaid_svg::render(src).map_err(|e| AppError::Internal(anyhow::anyhow!("mermaid: {e}")))
}

/// Printable HTML page with many labels.
pub fn sheet(items: &[Rendered]) -> String {
    let mut out = String::from(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Štítky</title><style>\
         body{margin:5mm;font-family:sans-serif}\
         .labels{display:flex;flex-wrap:wrap;gap:2mm}\
         .label{break-inside:avoid;overflow:hidden;outline:1px dashed #ccc}\
         .label>svg{display:block}\
         @media print{body{margin:0}.label{outline:none}}\
         </style></head><body><div class=\"labels\">",
    );
    for r in items {
        let mut style = String::new();
        if let Some(w) = r.width_mm {
            style.push_str(&format!("width:{w}mm;"));
        }
        if let Some(h) = r.height_mm {
            style.push_str(&format!("height:{h}mm;"));
        }
        let body = r.body.trim();
        let body = body
            .find("<svg")
            .filter(|_| r.format == FORMAT_SVG)
            .map_or(body, |i| &body[i..]);
        out.push_str(&format!("<div class=\"label\" style=\"{style}\">{body}</div>"));
    }
    out.push_str("</div></body></html>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_is_placed() {
        let env = environment();
        let out = env.render_str("{{ 'A001' | qr(size='20mm', x=1) }}", ()).unwrap();
        assert!(out.starts_with("<svg"), "{out}");
        assert!(out.contains(" width=\"20mm\"") && out.contains(" x=\"1\""), "{out}");
    }

    #[test]
    fn mermaid_renders() {
        let env = environment();
        let out = env
            .render_str("{{ 'flowchart TD\\n  a[\"A001\"] --> b' | mermaid(width=200) }}", ())
            .unwrap();
        assert!(out.starts_with("<svg") && out.contains("A001"), "{out}");
    }

    #[test]
    fn escapes_values() {
        let env = environment();
        let out = env.render_str("{{ x }}", minijinja::context! { x => "<b>" }).unwrap();
        assert_eq!(out, "&lt;b&gt;");
    }
}
