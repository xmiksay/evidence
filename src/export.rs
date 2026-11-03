//! Exports: device list as CSV, labels as a ZIP (SVG/HTML + PNG for label printers) and as a
//! PDF rendered by an external [mdcast](https://github.com/xmiksay/mdcast) server.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

use mdcast_client::{AssetBundle, Client, request};
use resvg::{tiny_skia, usvg};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::labels::{FORMAT_SVG, Rendered};
use crate::params::ParamDef;
use crate::service::devices::DeviceDto;

/// Upper bound of devices in one CSV export.
pub const MAX_CSV_ROWS: u64 = 50_000;

// --- CSV ----------------------------------------------------------------------

/// Device list as CSV. `excel` = semicolon separated with a UTF-8 BOM, which is what Excel
/// with a Czech locale opens correctly; otherwise plain comma separated UTF-8.
///
/// Parameter columns follow the schemas of the exported types (`types` in schema order),
/// a key shared by several types is one column.
pub fn devices_csv(devices: &[DeviceDto], types: &[(Uuid, Vec<ParamDef>)], excel: bool) -> AppResult<Vec<u8>> {
    let mut keys: Vec<String> = Vec::new();
    for (type_id, defs) in types {
        if !devices.iter().any(|d| d.device_type.id == *type_id) {
            continue;
        }
        for p in defs {
            if !keys.contains(&p.key) {
                keys.push(p.key.clone());
            }
        }
    }

    let mut out = Vec::new();
    if excel {
        out.extend_from_slice("\u{feff}".as_bytes());
    }
    let mut w = csv::WriterBuilder::new()
        .delimiter(if excel { b';' } else { b',' })
        .from_writer(out);
    let mut header: Vec<String> = [
        "number",
        "type_code",
        "type_name",
        "description",
        "customer_code",
        "customer_name",
        "parent_number",
        "tags",
        "created_at",
        "created_by",
        "updated_at",
        "updated_by",
    ]
    .map(String::from)
    .to_vec();
    header.extend(keys.iter().map(|k| format!("param.{k}")));
    w.write_record(&header).map_err(csv_err)?;

    for d in devices {
        let mut row = vec![
            d.number.clone(),
            d.device_type.code.clone(),
            d.device_type.name.clone(),
            d.description.clone(),
            d.customer.as_ref().map(|c| c.code.clone()).unwrap_or_default(),
            d.customer.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
            d.parent.as_ref().map(|p| p.number.clone()).unwrap_or_default(),
            d.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "),
            d.created_at.clone(),
            d.created_by.clone(),
            d.updated_at.clone(),
            d.updated_by.clone(),
        ];
        row.extend(keys.iter().map(|k| cell(d.params.get(k))));
        w.write_record(&row).map_err(csv_err)?;
    }
    w.into_inner()
        .map_err(|e| AppError::Internal(anyhow::anyhow!("csv: {e}")))
}

fn cell(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

fn csv_err(e: csv::Error) -> AppError {
    AppError::Internal(anyhow::anyhow!("csv: {e}"))
}

// --- PNG ----------------------------------------------------------------------

/// Resolution of common thermal label printers (Niimbot D/B series, Brother QL, Zebra): 8 dots/mm.
pub const DEFAULT_DPI: u32 = 203;

fn fontdb() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

/// Parses a label SVG; physical units (`mm`) map to pixels at `dpi`.
fn parse_svg(svg: &str, dpi: f32) -> AppResult<usvg::Tree> {
    let opts = usvg::Options {
        dpi,
        fontdb: fontdb(),
        ..Default::default()
    };
    usvg::Tree::from_str(svg, &opts).map_err(|e| AppError::validation(format!("štítek není platné SVG: {e}")))
}

/// Physical size of a label in mm: the template's size, else the SVG's own size.
pub fn label_size_mm(r: &Rendered) -> AppResult<(f64, f64)> {
    if let (Some(w), Some(h)) = (r.width_mm, r.height_mm) {
        return Ok((w, h));
    }
    let size = parse_svg(&r.body, 96.0)?.size();
    let mm = |px: f32| f64::from(px) * 25.4 / 96.0;
    Ok((
        r.width_mm.unwrap_or(mm(size.width())),
        r.height_mm.unwrap_or(mm(size.height())),
    ))
}

/// Rasterizes an SVG label to a black & white PNG at `dpi` (thermal printers have no grey,
/// a hard threshold keeps QR codes and text crisp instead of dithered).
pub fn label_png(r: &Rendered, dpi: u32) -> AppResult<Vec<u8>> {
    let tree = parse_svg(&r.body, dpi as f32)?;
    let size = tree.size();
    let px = |mm: f64| (mm / 25.4 * f64::from(dpi)).round() as f32;
    // the template's size wins over the SVG's own (e.g. one with only a viewBox)
    let (w, h) = match (r.width_mm, r.height_mm) {
        (Some(w), Some(h)) => (px(w), px(h)),
        (Some(w), None) => (px(w), px(w) * size.height() / size.width()),
        (None, Some(h)) => (px(h) * size.width() / size.height(), px(h)),
        (None, None) => (size.width().round(), size.height().round()),
    };
    let (w, h) = (w.max(1.0) as u32, h.max(1.0) as u32);
    if w > 10_000 || h > 10_000 {
        return Err(AppError::validation("štítek je pro rastrový export příliš velký"));
    }
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| AppError::validation("štítek má nulovou velikost"))?;
    pixmap.fill(tiny_skia::Color::WHITE);
    let transform = tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    for px in pixmap.data_mut().as_chunks_mut::<4>().0 {
        // premultiplied on an opaque white background, alpha is always 255
        let luma = (u32::from(px[0]) * 299 + u32::from(px[1]) * 587 + u32::from(px[2]) * 114) / 1000;
        let v = if luma < 128 { 0 } else { 255 };
        px[..3].fill(v);
    }
    pixmap
        .encode_png()
        .map_err(|e| AppError::Internal(anyhow::anyhow!("png: {e}")))
}

// --- ZIP ----------------------------------------------------------------------

/// File name stem for a device number (numbers may contain `/` and the like).
fn file_stem(number: &str) -> String {
    let s: String = number
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_matches('.').to_string();
    if s.is_empty() { "stitek".into() } else { s }
}

/// ZIP with every label as rendered (`.svg` / `.html`) and, for SVG labels, a printer-ready
/// `.png` at `dpi`.
pub fn labels_zip(items: &[(String, Rendered)], dpi: u32) -> AppResult<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    for (number, r) in items {
        let mut stem = file_stem(number);
        let n = used.entry(stem.clone()).or_default();
        *n += 1;
        if *n > 1 {
            stem = format!("{stem}_{n}");
        }
        let zerr = |e: zip::result::ZipError| AppError::Internal(anyhow::anyhow!("zip: {e}"));
        let ext = if r.format == FORMAT_SVG { "svg" } else { "html" };
        zip.start_file(format!("{stem}.{ext}"), opts).map_err(zerr)?;
        zip.write_all(r.document().as_bytes())
            .map_err(|e| AppError::Internal(e.into()))?;
        if r.format == FORMAT_SVG {
            let png = label_png(r, dpi).map_err(|e| with_number(e, number))?;
            zip.start_file(
                format!("png/{stem}.png"),
                opts.compression_method(zip::CompressionMethod::Stored),
            )
            .map_err(zerr)?;
            zip.write_all(&png).map_err(|e| AppError::Internal(e.into()))?;
        }
    }
    let out = zip
        .finish()
        .map_err(|e| AppError::Internal(anyhow::anyhow!("zip: {e}")))?;
    Ok(out.into_inner())
}

fn with_number(e: AppError, number: &str) -> AppError {
    match e {
        AppError::Validation { message, fields } => AppError::Validation {
            message: format!("{number}: {message}"),
            fields,
        },
        e => e,
    }
}

// --- PDF (mdcast) -------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PdfLayout {
    /// A4 pages with labels as boxes (with cut lines) next to each other.
    #[default]
    Sheet,
    /// One label per page, page size = label size (label printers with a driver).
    Labels,
}

/// Typst template placing the label SVGs from `/data.json`.
const PDF_TEMPLATE: &str = r#"#let d = json("/data.json")
#let label(l) = image(l.file, width: l.w * 1mm, height: l.h * 1mm, fit: "contain")
#if d.layout == "labels" {
  for l in d.labels {
    page(width: l.w * 1mm, height: l.h * 1mm, margin: 0pt, label(l))
  }
} else {
  set page(paper: "a4", margin: 8mm)
  set par(leading: 2mm, spacing: 2mm)
  for l in d.labels {
    box(stroke: (paint: luma(190), thickness: 0.3pt, dash: "dashed"), label(l))
    h(2mm)
  }
}
"#;

pub struct Mdcast(Client);

impl Mdcast {
    /// `None` without a URL (PDF export disabled).
    pub fn from_config(url: Option<&str>, token: Option<&str>) -> anyhow::Result<Option<Self>> {
        let Some(url) = url.map(str::trim).filter(|u| !u.is_empty()) else {
            return Ok(None);
        };
        let mut b = Client::builder(url.trim_end_matches('/'));
        if let Some(t) = token.map(str::trim).filter(|t| !t.is_empty()) {
            b = b.token(t);
        }
        Ok(Some(Self(b.build()?)))
    }

    pub async fn labels_pdf(&self, items: &[(String, Rendered)], layout: PdfLayout) -> AppResult<Vec<u8>> {
        let mut bundle = AssetBundle::new();
        let mut labels = Vec::with_capacity(items.len());
        for (i, (number, r)) in items.iter().enumerate() {
            if r.format != FORMAT_SVG {
                return Err(AppError::validation(format!(
                    "{number}: PDF umí jen SVG šablony, HTML štítky tiskněte z prohlížeče"
                )));
            }
            let (w, h) = label_size_mm(r).map_err(|e| with_number(e, number))?;
            let file = format!("l/{i}.svg");
            bundle.insert(file.clone(), r.body.clone().into_bytes());
            labels.push(json!({ "file": file, "number": number, "w": w, "h": h }));
        }
        let data = json!({ "layout": layout, "labels": labels }).to_string();
        let artifact = self
            .0
            .render_template(request::template(PDF_TEMPLATE, data), &bundle)
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "mdcast render failed");
                AppError::Internal(anyhow::anyhow!("generování PDF selhalo: {e}"))
            })?;
        Ok(artifact.bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg_label() -> Rendered {
        Rendered {
            format: FORMAT_SVG.into(),
            body: r#"<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="25mm" viewBox="0 0 50 25"><rect x="0" y="0" width="10" height="10" fill="black"/></svg>"#.into(),
            width_mm: None,
            height_mm: None,
        }
    }

    #[test]
    fn png_has_printer_resolution() {
        let png = label_png(&svg_label(), 203).unwrap();
        let img = tiny_skia::Pixmap::decode_png(&png).unwrap();
        // 50 mm × 25 mm at 8 dots/mm
        assert_eq!((img.width(), img.height()), (400, 200));
        // black square top left, white elsewhere, nothing grey
        assert_eq!(img.pixel(5, 5).unwrap().red(), 0);
        assert_eq!(img.pixel(300, 150).unwrap().red(), 255);
    }

    #[test]
    fn size_from_svg_or_template() {
        let mut r = svg_label();
        let (w, h) = label_size_mm(&r).unwrap();
        assert!((w - 50.0).abs() < 0.01 && (h - 25.0).abs() < 0.01, "{w}x{h}");
        r.width_mm = Some(60.0);
        r.height_mm = Some(30.0);
        assert_eq!(label_size_mm(&r).unwrap(), (60.0, 30.0));
    }

    #[test]
    fn zip_names_are_safe_and_unique() {
        let items = vec![("A/1".to_string(), svg_label()), ("A/1".to_string(), svg_label())];
        let bytes = labels_zip(&items, 203).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let names: Vec<String> = (0..z.len())
            .map(|i| z.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        assert_eq!(names, ["A_1.svg", "png/A_1.png", "A_1_2.svg", "png/A_1_2.png"]);
    }

    #[test]
    fn csv_has_param_columns() {
        let d: DeviceDto = DeviceDto {
            id: Uuid::from_u128(1),
            number: "A001".into(),
            device_type: crate::service::devices::TypeRef {
                id: Uuid::from_u128(7),
                code: "PLC".into(),
                name: "Řídicí jednotka".into(),
            },
            parent: None,
            description: "x, \"y\"".into(),
            params: json!({ "voltage": 230, "note": "ok" }),
            customer: None,
            tags: vec![],
            ancestors: None,
            children: None,
            created_at: "2026-11-02T10:00:00+00:00".into(),
            updated_at: "2026-11-02T10:00:00+00:00".into(),
            created_by: "jan".into(),
            updated_by: "jan".into(),
        };
        let defs: Vec<ParamDef> =
            serde_json::from_value(json!([{ "key": "voltage", "type": "number" }, { "key": "note", "type": "text" }]))
                .unwrap();
        let out = String::from_utf8(
            devices_csv(std::slice::from_ref(&d), &[(Uuid::from_u128(7), defs.clone())], false).unwrap(),
        )
        .unwrap();
        let mut lines = out.lines();
        assert!(lines.next().unwrap().ends_with(",param.voltage,param.note"));
        assert!(
            lines
                .next()
                .unwrap()
                .starts_with("A001,PLC,Řídicí jednotka,\"x, \"\"y\"\"\""),
            "{out}"
        );

        let excel = String::from_utf8(devices_csv(&[d], &[(Uuid::from_u128(7), defs)], true).unwrap()).unwrap();
        assert!(excel.starts_with("\u{feff}number;type_code;"));
    }
}
