//! MCP server (Streamable HTTP transport, stateless): `POST /mcp` with JSON-RPC messages,
//! authenticated by a personal access token (`Authorization: Bearer evd_…`). The namespace is
//! the one owning the domain; tools act with the token user's role (and the token's scope).

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::api::Ns;
use crate::error::{AppError, AppResult};
use crate::service::{attachments, audit, comments, customers, device_types, devices, tags};
use crate::state::AppState;

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Evidence výroby: zařízení s čísly podle vzoru typu, typy zařízení \
(schéma parametrů, povolené typy předků), zákazníci a tagy. Zařízení se adresují číslem \
(např. A001), typy kódem, zákazníci kódem, tagy názvem. Před vytvořením zařízení si přečti \
list_device_types (povinné parametry, povolení předci, zda typ vyžaduje zákazníka). \
Zařízení mají komentáře (markdown) a přílohy; obsah příloh se přes MCP nepřenáší.";

pub async fn not_allowed() -> Response {
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST")]).into_response()
}

pub async fn handle(State(state): State<AppState>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let ns = match Ns::from_bearer(&parts, &state).await {
        Ok(Some(ns)) => ns,
        Ok(None) => return unauthorized(),
        Err(AppError::Unauthorized) => return unauthorized(),
        Err(e) => return e.into_response(),
    };
    let bytes = match axum::body::to_bytes(body, 4 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => return rpc_error_response(Value::Null, -32700, "request too large"),
    };
    let msg: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return rpc_error_response(Value::Null, -32700, &format!("parse error: {e}")),
    };
    match msg {
        Value::Array(batch) => {
            let mut out = Vec::new();
            for m in batch {
                if let Some(r) = dispatch(&ns, m).await {
                    out.push(r);
                }
            }
            if out.is_empty() {
                StatusCode::ACCEPTED.into_response()
            } else {
                Json(Value::Array(out)).into_response()
            }
        }
        m => match dispatch(&ns, m).await {
            Some(r) => Json(r).into_response(),
            None => StatusCode::ACCEPTED.into_response(),
        },
    }
}

fn unauthorized() -> Response {
    let mut r = AppError::Unauthorized.into_response();
    r.headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    r
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn rpc_error_response(id: Value, code: i64, message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(rpc_error(id, code, message))).into_response()
}

/// Handles one message; `None` for notifications and responses (nothing to answer).
async fn dispatch(ns: &Ns, msg: Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).map(str::to_string);
    let (Some(id), Some(method)) = (id, method) else {
        return None;
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method.as_str() {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = PROTOCOL_VERSIONS
                .iter()
                .find(|v| **v == requested)
                .unwrap_or(&PROTOCOL_VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "evidence", "title": "Evidence výroby", "version": crate::VERSION },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_list() })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            Ok(match call(ns, &name, args).await {
                Ok(v) => tool_result(v, false),
                Err(e) => tool_result(json!({ "error": describe(&e) }), true),
            })
        }
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, m)) => rpc_error(id, code, &m),
    })
}

fn tool_result(v: Value, is_error: bool) -> Value {
    let text = serde_json::to_string_pretty(&v).unwrap_or_default();
    let mut r = json!({ "content": [ { "type": "text", "text": text } ], "isError": is_error });
    if v.is_object() {
        r["structuredContent"] = v;
    }
    r
}

fn describe(e: &AppError) -> String {
    match e {
        AppError::Validation { message, fields } if !fields.is_empty() => {
            let f: Vec<String> = fields.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            format!("{message} ({})", f.join("; "))
        }
        AppError::Db(_) | AppError::Internal(_) => "interní chyba serveru".into(),
        e => e.to_string(),
    }
}

fn args<T: DeserializeOwned>(v: Value) -> AppResult<T> {
    serde_json::from_value(v).map_err(|e| AppError::BadRequest(format!("neplatné argumenty: {e}")))
}

// --- tool definitions ---------------------------------------------------------

fn tool(name: &str, title: &str, description: &str, read_only: bool, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
        "annotations": { "title": title, "readOnlyHint": read_only, "destructiveHint": false, "openWorldHint": false },
    })
}

fn tool_list() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let nullable = |d: &str| json!({ "type": ["string", "null"], "description": d });
    vec![
        tool(
            "search_devices",
            "Hledat zařízení",
            "Vyhledá zařízení podle textu (číslo, popis) a filtrů. Vrací stránku výsledků.",
            true,
            json!({
                "q": s("text v čísle nebo popisu"),
                "type": s("kód typu zařízení"),
                "customer": s("kód zákazníka"),
                "tag": s("název tagu"),
                "parent": s("číslo nadřazeného zařízení (přímí potomci)"),
                "root_only": { "type": "boolean", "description": "jen zařízení bez předka" },
                "page": { "type": "integer", "minimum": 1 },
                "per_page": { "type": "integer", "minimum": 1, "maximum": 200 },
            }),
            &[],
        ),
        tool(
            "get_device",
            "Detail zařízení",
            "Detail zařízení včetně parametrů, zákazníka, tagů, předků (od kořene) a přímých potomků.",
            true,
            json!({ "number": s("číslo zařízení") }),
            &["number"],
        ),
        tool(
            "device_tree",
            "Strom zařízení",
            "Strom zařízení jako mermaid flowchart. scope=subtree: předci + celý podstrom, tree: celý strom od kořene.",
            true,
            json!({ "number": s("číslo zařízení"), "scope": { "type": "string", "enum": ["subtree", "tree"] } }),
            &["number"],
        ),
        tool(
            "device_history",
            "Historie zařízení",
            "Auditní záznamy změn zařízení (nejnovější první) se stavem před a po.",
            true,
            json!({ "number": s("číslo zařízení"), "limit": { "type": "integer", "minimum": 1, "maximum": 200 } }),
            &["number"],
        ),
        tool(
            "list_comments",
            "Komentáře zařízení",
            "Komentáře zařízení (nejstarší první), text v markdownu, s přílohami jednotlivých komentářů.",
            true,
            json!({ "number": s("číslo zařízení") }),
            &["number"],
        ),
        tool(
            "add_comment",
            "Přidat komentář",
            "Přidá komentář k zařízení. Text je markdown.",
            false,
            json!({ "number": s("číslo zařízení"), "text": s("text komentáře (markdown)") }),
            &["number", "text"],
        ),
        tool(
            "list_attachments",
            "Přílohy zařízení",
            "Všechny přílohy zařízení včetně příloh komentářů (název, typ, velikost, autor, comment_id). \
             Obsah souborů se přes MCP nepřenáší – `url` je ke stažení přes REST API se stejným tokenem.",
            true,
            json!({ "number": s("číslo zařízení") }),
            &["number"],
        ),
        tool(
            "parent_candidates",
            "Možní předci",
            "Zařízení, která mohou být předkem zařízení daného typu (podle povolených typů předků). \
             Při přesunu existujícího zařízení uveď jeho číslo – vyloučí se ono samo a jeho podstrom.",
            true,
            json!({ "type": s("kód typu zařízení"), "device": s("číslo přesouvaného zařízení"), "q": s("text v čísle nebo popisu") }),
            &["type"],
        ),
        tool(
            "create_device",
            "Vytvořit zařízení",
            "Vytvoří zařízení; číslo se přidělí podle vzoru a počítadla typu. Parametry musí odpovídat schématu typu. \
             Bez `customer` se převezme zákazník předka, `null` = bez zákazníka.",
            false,
            json!({
                "type": s("kód typu zařízení"),
                "parent": s("číslo nadřazeného zařízení"),
                "customer": nullable("kód zákazníka"),
                "tags": { "type": "array", "items": { "type": "string" }, "description": "názvy tagů" },
                "description": s("popis"),
                "params": { "type": "object", "description": "hodnoty parametrů podle schématu typu" },
            }),
            &["type"],
        ),
        tool(
            "update_device",
            "Upravit zařízení",
            "Upraví zařízení; neuvedená pole zůstávají. `params` se slučují se stávajícími (hodnota null parametr odebere), \
             `tags` nahradí všechny tagy, `parent`/`customer` null = odebrat.",
            false,
            json!({
                "number": s("číslo zařízení"),
                "new_number": s("nové číslo zařízení (přepíše přidělené číslo, musí být jedinečné)"),
                "parent": nullable("číslo nového předka"),
                "customer": nullable("kód zákazníka"),
                "tags": { "type": "array", "items": { "type": "string" } },
                "description": s("popis"),
                "params": { "type": "object" },
            }),
            &["number"],
        ),
        tool(
            "list_device_types",
            "Typy zařízení",
            "Typy zařízení se schématem parametrů, vzorem čísla, počítadlem, náhledem dalšího čísla, povolenými typy předků a informací, zda vyžadují zákazníka.",
            true,
            json!({}),
            &[],
        ),
        tool(
            "preview_number",
            "Náhled čísla",
            "Další číslo, které by dostalo nové zařízení daného typu (nic nespotřebuje).",
            true,
            json!({ "type": s("kód typu zařízení"), "customer": s("kód zákazníka (u typů číslovaných podle zákazníka)") }),
            &["type"],
        ),
        tool(
            "list_customers",
            "Zákazníci",
            "Zjednodušený seznam zákazníků (kód, název, IČO).",
            true,
            json!({ "q": s("text v kódu, názvu nebo IČO"), "include_inactive": { "type": "boolean" } }),
            &[],
        ),
        tool(
            "list_tags",
            "Tagy",
            "Tagy s barvou a počtem zařízení.",
            true,
            json!({}),
            &[],
        ),
        tool(
            "create_tag",
            "Vytvořit tag",
            "Vytvoří nový tag.",
            false,
            json!({ "name": s("název"), "color": s("barva #rrggbb") }),
            &["name"],
        ),
    ]
}

// --- tool implementations -------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    q: Option<String>,
    #[serde(rename = "type")]
    type_code: Option<String>,
    customer: Option<String>,
    tag: Option<String>,
    parent: Option<String>,
    root_only: Option<bool>,
    page: Option<u64>,
    per_page: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NumberArgs {
    number: String,
    scope: Option<devices::GraphScope>,
    limit: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommentArgs {
    number: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidatesArgs {
    #[serde(rename = "type")]
    type_code: String,
    device: Option<String>,
    q: Option<String>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    #[serde(rename = "type")]
    type_code: String,
    parent: Option<String>,
    #[serde(default, deserialize_with = "present")]
    customer: Option<Option<String>>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    params: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    number: String,
    new_number: Option<String>,
    #[serde(default, deserialize_with = "present")]
    parent: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    customer: Option<Option<String>>,
    tags: Option<Vec<String>>,
    description: Option<String>,
    params: Option<Map<String, Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewArgs {
    #[serde(rename = "type")]
    device_type: String,
    customer: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CustomersArgs {
    q: Option<String>,
    #[serde(default)]
    include_inactive: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TagArgs {
    name: String,
    color: Option<String>,
}

async fn type_id(ns: &Ns, code: &str) -> AppResult<Uuid> {
    device_types::list(&ns.ctx)
        .await?
        .into_iter()
        .find(|t| t.code == code)
        .map(|t| t.id)
        .ok_or_else(|| AppError::NotFound(format!("typ {code} nenalezen")))
}

async fn device_id(ns: &Ns, number: &str) -> AppResult<Uuid> {
    Ok(devices::find_by_number(&ns.ctx, number).await?.id)
}

async fn tag_ids(ns: &Ns, names: &[String]) -> AppResult<Vec<Uuid>> {
    let mut out = Vec::with_capacity(names.len());
    for n in names {
        out.push(tags::find_by_name(&ns.ctx, n).await?.id);
    }
    Ok(out)
}

async fn customer_id(ns: &Ns, code: Option<&str>) -> AppResult<Option<Uuid>> {
    match code {
        Some(c) => Ok(Some(customers::find_by_code(&ns.ctx, c).await?.id)),
        None => Ok(None),
    }
}

async fn call(ns: &Ns, name: &str, a: Value) -> AppResult<Value> {
    let ctx = &ns.ctx;
    match name {
        "search_devices" => {
            let a: SearchArgs = args(a)?;
            let q = devices::ListQuery {
                q: a.q,
                type_id: match a.type_code {
                    Some(c) => Some(type_id(ns, &c).await?),
                    None => None,
                },
                parent_id: match a.parent {
                    Some(n) => Some(device_id(ns, &n).await?),
                    None => None,
                },
                customer_id: customer_id(ns, a.customer.as_deref()).await?,
                tag_id: match a.tag {
                    Some(t) => Some(tags::find_by_name(ctx, &t).await?.id),
                    None => None,
                },
                root: a.root_only,
                page: a.page,
                per_page: Some(a.per_page.unwrap_or(50).min(200)),
            };
            let page = devices::list(ctx, q).await?;
            let items: Vec<Value> = page
                .items
                .iter()
                .map(|d| {
                    json!({
                        "number": d.number,
                        "type": d.device_type.code,
                        "description": d.description,
                        "parent": d.parent.as_ref().map(|p| &p.number),
                        "customer": d.customer.as_ref().map(|c| &c.code),
                        "tags": d.tags.iter().map(|t| &t.name).collect::<Vec<_>>(),
                        "params": d.params,
                    })
                })
                .collect();
            Ok(json!({ "total": page.total, "items": items }))
        }
        "get_device" => {
            let a: NumberArgs = args(a)?;
            Ok(to(&devices::get(ctx, device_id(ns, &a.number).await?).await?))
        }
        "device_tree" => {
            let a: NumberArgs = args(a)?;
            let src = devices::graph_mermaid(ctx, device_id(ns, &a.number).await?, a.scope.unwrap_or_default()).await?;
            Ok(json!({ "mermaid": src }))
        }
        "device_history" => {
            let a: NumberArgs = args(a)?;
            let id = device_id(ns, &a.number).await?;
            let entries = audit::list(ctx, Some("device"), Some(id), a.limit.unwrap_or(50).min(200)).await?;
            Ok(json!({ "entries": entries }))
        }
        "list_comments" => {
            let a: NumberArgs = args(a)?;
            Ok(json!({ "comments": comments::list(ctx, device_id(ns, &a.number).await?).await? }))
        }
        "add_comment" => {
            ns.writer()?;
            let a: CommentArgs = args(a)?;
            let id = device_id(ns, &a.number).await?;
            Ok(to(
                &comments::create(ctx, id, comments::CommentInput { body: a.text }).await?
            ))
        }
        "list_attachments" => {
            let a: NumberArgs = args(a)?;
            Ok(json!({ "attachments": attachments::list(ctx, device_id(ns, &a.number).await?).await? }))
        }
        "parent_candidates" => {
            let a: CandidatesArgs = args(a)?;
            let tid = type_id(ns, &a.type_code).await?;
            let dev = match a.device {
                Some(n) => Some(device_id(ns, &n).await?),
                None => None,
            };
            let list = devices::parent_candidates(ctx, tid, dev, a.q.as_deref()).await?;
            Ok(json!({ "candidates": list }))
        }
        "create_device" => {
            ns.editor()?;
            let a: CreateArgs = args(a)?;
            let input = devices::CreateInput {
                device_type_id: type_id(ns, &a.type_code).await?,
                parent_id: match a.parent {
                    Some(n) => Some(device_id(ns, &n).await?),
                    None => None,
                },
                customer_id: match a.customer {
                    None => None,
                    Some(c) => Some(customer_id(ns, c.as_deref()).await?),
                },
                tag_ids: tag_ids(ns, &a.tags).await?,
                description: a.description,
                params: Value::Object(a.params),
            };
            Ok(to(&devices::create(ctx, input).await?))
        }
        "update_device" => {
            ns.editor()?;
            let a: UpdateArgs = args(a)?;
            let d = devices::find_by_number(ctx, &a.number).await?;
            let mut params = d.params.as_object().cloned().unwrap_or_default();
            for (k, v) in a.params.unwrap_or_default() {
                if v.is_null() {
                    params.remove(&k);
                } else {
                    params.insert(k, v);
                }
            }
            let input = devices::UpdateInput {
                number: a.new_number,
                parent_id: match a.parent {
                    None => d.parent_id,
                    Some(None) => None,
                    Some(Some(n)) => Some(device_id(ns, &n).await?),
                },
                customer_id: match a.customer {
                    None => d.customer_id,
                    Some(c) => customer_id(ns, c.as_deref()).await?,
                },
                tag_ids: match a.tags {
                    Some(t) => Some(tag_ids(ns, &t).await?),
                    None => None,
                },
                description: a.description.unwrap_or(d.description),
                params: Value::Object(params),
            };
            Ok(to(&devices::update(ctx, d.id, input).await?))
        }
        "list_device_types" => {
            let types = device_types::list(ctx).await?;
            let code_of = |id: Uuid| types.iter().find(|t| t.id == id).map(|t| t.code.clone());
            let mut out: Vec<Value> = Vec::with_capacity(types.len());
            for t in &types {
                let next = device_types::next_number(ctx, t.id, None).await?;
                out.push(json!({
                    "code": t.code,
                    "name": t.name,
                    "description": t.description,
                    "number_pattern": t.number_pattern,
                    "counter": t.counter.name,
                    "reset_yearly": t.counter.reset_yearly,
                    "reset_per_customer": t.counter.reset_per_customer,
                    "next_number": next,
                    "requires_customer": t.requires_customer,
                    "allowed_parent_types": t.allowed_parent_type_ids.iter().filter_map(|id| code_of(*id)).collect::<Vec<_>>(),
                    "params": t.params,
                }));
            }
            Ok(json!({ "device_types": out }))
        }
        "preview_number" => {
            let a: PreviewArgs = args(a)?;
            let t = device_types::list(ctx)
                .await?
                .into_iter()
                .find(|t| t.code == a.device_type)
                .ok_or_else(|| AppError::NotFound(format!("typ {} nenalezen", a.device_type)))?;
            let cid = customer_id(ns, a.customer.as_deref()).await?;
            Ok(json!({ "next": device_types::next_number(ctx, t.id, cid).await? }))
        }
        "list_customers" => {
            let a: CustomersArgs = args(a)?;
            let active = if a.include_inactive { None } else { Some(true) };
            let list = customers::list(ctx, customers::ListQuery { q: a.q, active }).await?;
            let out: Vec<Value> = list
                .iter()
                .map(|c| json!({ "code": c.code, "name": c.name, "ico": c.ico, "active": c.active }))
                .collect();
            Ok(json!({ "customers": out }))
        }
        "list_tags" => Ok(json!({ "tags": tags::list(ctx).await? })),
        "create_tag" => {
            ns.editor()?;
            let a: TagArgs = args(a)?;
            let input = tags::TagInput {
                name: a.name,
                color: a.color.unwrap_or_else(|| "#64748b".into()),
            };
            Ok(to(&tags::create(ctx, input).await?))
        }
        other => Err(AppError::NotFound(format!("neznámý nástroj {other}"))),
    }
}

fn to<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}
