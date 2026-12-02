//! `sui/1` — the declarative UI documents extension plugins hand to
//! `swimble.ui` (see `include/sui-1.md` for the author-facing schema).
//!
//! This module owns:
//! * the canonical list of UI slots ([`UiSlot`]),
//! * the validator ([`validate_document`], [`validate_patch`]) that enforces
//!   size/depth/node caps and per-node required fields, while tolerating
//!   unknown node types and unknown fields (forward compatibility),
//! * the typed serde model ([`Document`], [`Node`]) Swift-facing code and tests
//!   can use, and
//! * [`apply_patch`], so the host keeps the current tree per slot and always
//!   forwards complete, validated trees to Swift.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fmt;

/// Version tag every document and patch carries in `"v"`.
pub const SUI_VERSION: &str = "sui/1";
/// Maximum JSON size of a document or patch.
pub const MAX_TREE_BYTES: usize = 256 * 1024;
/// Maximum nesting depth of nodes (root = 1).
pub const MAX_DEPTH: usize = 32;
/// Maximum number of nodes in one document.
pub const MAX_NODES: usize = 4096;
/// Maximum length of any single string value.
pub const MAX_STRING: usize = 64 * 1024;
/// Maximum number of operations in one patch.
pub const MAX_PATCH_OPS: usize = 256;

// ---------------------------------------------------------------------------
// Slots
// ---------------------------------------------------------------------------

/// Where a tree is rendered.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum UiSlot {
    /// The plugin's page in Settings › Plugins.
    Settings,
    /// A plugin window (`window:<id>`, id `[A-Za-z0-9_.-]{1,64}`).
    Window(String),
    /// Floating voice HUD of a server window.
    Hud(i32),
    /// Items appended to the user context menu (context: conn, session).
    UserMenu,
    /// Items appended to the channel context menu (context: conn, channel).
    ChannelMenu,
    /// The app-wide Plugins menu.
    AppMenu,
    /// Side panel in a server window.
    Inspector(i32),
    /// Area above the chat of a server window.
    Stage(i32),
    /// Badges/icons next to channels in the tree (per-channel trees keyed by `"for"`).
    ChannelDecoration,
    /// Badges/icons next to users in the tree.
    UserDecoration,
    /// Toolbar items of a server window.
    Toolbar(i32),
    /// MenuBarExtra items.
    Menubar,
    /// Window status chips.
    Status,
    /// Floating speaker overlay contribution.
    Overlay,
}

impl UiSlot {
    /// Parse a slot name such as `"hud:0"` or `"window:main"`.
    pub fn parse(s: &str) -> Option<UiSlot> {
        let conn = |rest: &str| -> Option<i32> {
            if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            rest.parse().ok()
        };
        Some(match s.split_once(':') {
            None => match s {
                "settings" => UiSlot::Settings,
                "user_menu" => UiSlot::UserMenu,
                "channel_menu" => UiSlot::ChannelMenu,
                "app_menu" => UiSlot::AppMenu,
                "channel_decoration" => UiSlot::ChannelDecoration,
                "user_decoration" => UiSlot::UserDecoration,
                "menubar" => UiSlot::Menubar,
                "status" => UiSlot::Status,
                "overlay" => UiSlot::Overlay,
                _ => return None,
            },
            Some(("window", id)) if is_valid_window_id(id) => UiSlot::Window(id.to_string()),
            Some(("hud", c)) => UiSlot::Hud(conn(c)?),
            Some(("inspector", c)) => UiSlot::Inspector(conn(c)?),
            Some(("stage", c)) => UiSlot::Stage(conn(c)?),
            Some(("toolbar", c)) => UiSlot::Toolbar(conn(c)?),
            _ => return None,
        })
    }

    /// The connection a per-window slot belongs to.
    pub fn connection(&self) -> Option<i32> {
        match self {
            UiSlot::Hud(c) | UiSlot::Inspector(c) | UiSlot::Stage(c) | UiSlot::Toolbar(c) => {
                Some(*c)
            }
            _ => None,
        }
    }

    /// True for slots rendered as menus (only `button`, `toggle`, `menu`,
    /// `divider`, `label` nodes are meaningful there).
    pub fn is_menu(&self) -> bool {
        matches!(
            self,
            UiSlot::UserMenu | UiSlot::ChannelMenu | UiSlot::AppMenu | UiSlot::Menubar
        )
    }
}

impl fmt::Display for UiSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UiSlot::Settings => f.write_str("settings"),
            UiSlot::Window(id) => write!(f, "window:{id}"),
            UiSlot::Hud(c) => write!(f, "hud:{c}"),
            UiSlot::UserMenu => f.write_str("user_menu"),
            UiSlot::ChannelMenu => f.write_str("channel_menu"),
            UiSlot::AppMenu => f.write_str("app_menu"),
            UiSlot::Inspector(c) => write!(f, "inspector:{c}"),
            UiSlot::Stage(c) => write!(f, "stage:{c}"),
            UiSlot::ChannelDecoration => f.write_str("channel_decoration"),
            UiSlot::UserDecoration => f.write_str("user_decoration"),
            UiSlot::Toolbar(c) => write!(f, "toolbar:{c}"),
            UiSlot::Menubar => f.write_str("menubar"),
            UiSlot::Status => f.write_str("status"),
            UiSlot::Overlay => f.write_str("overlay"),
        }
    }
}

/// `[A-Za-z0-9_.-]{1,64}`.
pub fn is_valid_window_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

// ---------------------------------------------------------------------------
// Typed model
// ---------------------------------------------------------------------------

/// A complete `sui/1` document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub v: String,
    pub root: Node,
}

/// One option of a `picker`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickerOption {
    pub value: Value,
    pub label: String,
}

/// A node. Unknown `type`s deserialize to [`Node::Unknown`] and render as
/// nothing; unknown fields are ignored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    Vstack {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        spacing: Option<f64>,
        #[serde(default)]
        children: Vec<Node>,
    },
    Hstack {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        spacing: Option<f64>,
        #[serde(default)]
        children: Vec<Node>,
    },
    Zstack {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        children: Vec<Node>,
    },
    Scroll {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        children: Vec<Node>,
    },
    Section {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        footer: Option<String>,
        #[serde(default)]
        children: Vec<Node>,
    },
    Form {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        children: Vec<Node>,
    },
    List {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        children: Vec<Node>,
    },
    Menu {
        #[serde(default)]
        id: Option<String>,
        label: String,
        #[serde(default)]
        symbol: Option<String>,
        #[serde(default)]
        children: Vec<Node>,
    },
    Label {
        #[serde(default)]
        id: Option<String>,
        text: String,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        symbol: Option<String>,
        #[serde(default)]
        color: Option<String>,
    },
    Markdown {
        #[serde(default)]
        id: Option<String>,
        text: String,
    },
    Image {
        #[serde(default)]
        id: Option<String>,
        symbol: String,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        size: Option<f64>,
    },
    Spacer {
        #[serde(default)]
        min: Option<f64>,
    },
    Divider {},
    Toggle {
        id: String,
        label: String,
        #[serde(default)]
        value: bool,
        #[serde(default)]
        disabled: bool,
    },
    Picker {
        id: String,
        #[serde(default)]
        label: Option<String>,
        options: Vec<PickerOption>,
        #[serde(default)]
        value: Option<Value>,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        disabled: bool,
    },
    Slider {
        id: String,
        #[serde(default)]
        label: Option<String>,
        min: f64,
        max: f64,
        #[serde(default)]
        step: Option<f64>,
        value: f64,
        #[serde(default)]
        disabled: bool,
    },
    Stepper {
        id: String,
        label: String,
        min: f64,
        max: f64,
        #[serde(default)]
        step: Option<f64>,
        value: f64,
        #[serde(default)]
        disabled: bool,
    },
    TextField {
        id: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        placeholder: Option<String>,
        #[serde(default)]
        value: String,
        #[serde(default)]
        disabled: bool,
    },
    SecureField {
        id: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        placeholder: Option<String>,
        #[serde(default)]
        disabled: bool,
    },
    Button {
        id: String,
        label: String,
        #[serde(default)]
        symbol: Option<String>,
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        disabled: bool,
    },
    Link {
        #[serde(default)]
        id: Option<String>,
        label: String,
        url: String,
    },
    Badge {
        #[serde(default)]
        id: Option<String>,
        text: String,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        symbol: Option<String>,
    },
    Progress {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        value: Option<f64>,
        #[serde(default)]
        total: Option<f64>,
        #[serde(default)]
        label: Option<String>,
    },
    Video {
        #[serde(default)]
        id: Option<String>,
        surface_id: u64,
        #[serde(default)]
        aspect: Option<f64>,
        #[serde(default)]
        fit: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// Why a document or patch was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiTreeError {
    /// Exceeds a cap (`SWIMBLE_TOO_LARGE`).
    TooLarge(String),
    /// Malformed (`SWIMBLE_INVALID_ARG`).
    Invalid(String),
}

impl UiTreeError {
    /// `swimble_status_t` for this error.
    pub fn status(&self) -> i32 {
        match self {
            UiTreeError::TooLarge(_) => super::abi::SWIMBLE_TOO_LARGE,
            UiTreeError::Invalid(_) => super::abi::SWIMBLE_INVALID_ARG,
        }
    }
}

impl fmt::Display for UiTreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UiTreeError::TooLarge(m) => write!(f, "sui tree too large: {m}"),
            UiTreeError::Invalid(m) => write!(f, "invalid sui tree: {m}"),
        }
    }
}

impl std::error::Error for UiTreeError {}

fn invalid(m: impl Into<String>) -> UiTreeError {
    UiTreeError::Invalid(m.into())
}

/// Known interactive node types: they must carry a unique string `id`.
const INTERACTIVE: &[&str] = &[
    "toggle",
    "picker",
    "slider",
    "stepper",
    "text_field",
    "secure_field",
    "button",
];

struct Walker {
    nodes: usize,
    ids: HashSet<String>,
}

impl Walker {
    fn new() -> Self {
        Self {
            nodes: 0,
            ids: HashSet::new(),
        }
    }

    fn node(&mut self, v: &Value, depth: usize) -> Result<(), UiTreeError> {
        if depth > MAX_DEPTH {
            return Err(UiTreeError::TooLarge(format!("depth exceeds {MAX_DEPTH}")));
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(UiTreeError::TooLarge(format!(
                "more than {MAX_NODES} nodes"
            )));
        }
        let obj = v
            .as_object()
            .ok_or_else(|| invalid("node is not an object"))?;
        let ty = obj
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("node without string \"type\""))?;
        check_strings(obj)?;

        match obj.get("id") {
            None | Some(Value::Null) => {
                if INTERACTIVE.contains(&ty) {
                    return Err(invalid(format!("{ty} needs an \"id\"")));
                }
            }
            Some(Value::String(id)) if !id.is_empty() && id.len() <= 128 => {
                if !self.ids.insert(id.clone()) {
                    return Err(invalid(format!("duplicate id {id:?}")));
                }
            }
            Some(_) => {
                return Err(invalid(
                    "\"id\" must be a non-empty string of at most 128 bytes",
                ))
            }
        }

        let need_str = |k: &str| -> Result<(), UiTreeError> {
            obj.get(k)
                .and_then(Value::as_str)
                .map(|_| ())
                .ok_or_else(|| invalid(format!("{ty} needs string \"{k}\"")))
        };
        let need_num = |k: &str| -> Result<(), UiTreeError> {
            obj.get(k)
                .and_then(Value::as_f64)
                .filter(|f| f.is_finite())
                .map(|_| ())
                .ok_or_else(|| invalid(format!("{ty} needs finite number \"{k}\"")))
        };
        match ty {
            "label" | "markdown" | "badge" => need_str("text")?,
            "image" => need_str("symbol")?,
            "toggle" | "button" | "stepper" | "menu" => need_str("label")?,
            "link" => {
                need_str("label")?;
                need_str("url")?;
                let url = obj.get("url").and_then(Value::as_str).unwrap_or_default();
                if !is_allowed_url(url) {
                    return Err(invalid("link url must be http(s) or mailto"));
                }
            }
            "picker" => {
                let opts = obj
                    .get("options")
                    .and_then(Value::as_array)
                    .ok_or_else(|| invalid("picker needs \"options\" array"))?;
                for o in opts {
                    if o.get("label").and_then(Value::as_str).is_none() || o.get("value").is_none()
                    {
                        return Err(invalid(
                            "picker option needs \"value\" and string \"label\"",
                        ));
                    }
                }
            }
            "video" => {
                obj.get("surface_id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| invalid("video needs integer \"surface_id\""))?;
            }
            _ => {}
        }
        if matches!(ty, "slider" | "stepper") {
            need_num("min")?;
            need_num("max")?;
            need_num("value")?;
        }

        match obj.get("children") {
            None | Some(Value::Null) => Ok(()),
            Some(Value::Array(children)) => {
                children.iter().try_for_each(|c| self.node(c, depth + 1))
            }
            Some(_) => Err(invalid("\"children\" must be an array")),
        }
    }
}

fn check_strings(obj: &Map<String, Value>) -> Result<(), UiTreeError> {
    for (k, v) in obj {
        if k == "children" {
            continue;
        }
        if let Value::String(s) = v {
            if s.len() > MAX_STRING {
                return Err(UiTreeError::TooLarge(format!(
                    "string field {k:?} exceeds {MAX_STRING} bytes"
                )));
            }
        }
    }
    Ok(())
}

/// http, https or mailto.
pub fn is_allowed_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

fn parse_versioned(json: &str) -> Result<Map<String, Value>, UiTreeError> {
    if json.len() > MAX_TREE_BYTES {
        return Err(UiTreeError::TooLarge(format!(
            "JSON exceeds {MAX_TREE_BYTES} bytes"
        )));
    }
    let v: Value = serde_json::from_str(json).map_err(|e| invalid(e.to_string()))?;
    let Value::Object(obj) = v else {
        return Err(invalid("top level must be an object"));
    };
    match obj.get("v").and_then(Value::as_str) {
        Some(SUI_VERSION) => Ok(obj),
        Some(other) => Err(invalid(format!("unsupported version {other:?}"))),
        None => Err(invalid("missing \"v\": \"sui/1\"")),
    }
}

/// Validate a document JSON string and return its root node as a `Value`
/// (the canonical form the host stores and forwards).
pub fn validate_document(json: &str) -> Result<Value, UiTreeError> {
    let obj = parse_versioned(json)?;
    let root = obj.get("root").ok_or_else(|| invalid("missing \"root\""))?;
    Walker::new().node(root, 1)?;
    Ok(Value::Object(obj))
}

/// Validate and parse into the typed model.
pub fn parse_document(json: &str) -> Result<Document, UiTreeError> {
    let v = validate_document(json)?;
    serde_json::from_value(v).map_err(|e| invalid(e.to_string()))
}

/// One patch operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PatchOp {
    /// Replace the node with `id` (and its subtree).
    Replace { id: String, node: Value },
    /// Merge `props` into the node with `id` (`children`/`type` not allowed).
    Update {
        id: String,
        props: Map<String, Value>,
    },
    /// Remove the node with `id`.
    Remove { id: String },
    /// Insert `node` into the children of `parent` at `index` (default: end).
    Insert {
        parent: String,
        #[serde(default)]
        index: Option<usize>,
        node: Value,
    },
}

/// Validate a patch JSON string (structure and every embedded node).
pub fn validate_patch(json: &str) -> Result<Vec<PatchOp>, UiTreeError> {
    let obj = parse_versioned(json)?;
    let ops = obj
        .get("ops")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("missing \"ops\" array"))?;
    if ops.len() > MAX_PATCH_OPS {
        return Err(UiTreeError::TooLarge(format!(
            "more than {MAX_PATCH_OPS} ops"
        )));
    }
    ops.iter()
        .map(|op| {
            let op: PatchOp =
                serde_json::from_value(op.clone()).map_err(|e| invalid(e.to_string()))?;
            match &op {
                PatchOp::Replace { node, .. } | PatchOp::Insert { node, .. } => {
                    Walker::new().node(node, 1)?
                }
                PatchOp::Update { props, .. } => {
                    if props.contains_key("children") || props.contains_key("type") {
                        return Err(invalid("update may not change \"type\" or \"children\""));
                    }
                    check_strings(props)?;
                }
                PatchOp::Remove { .. } => {}
            }
            Ok(op)
        })
        .collect()
}

fn find_mut<'a>(node: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if node.get("id").and_then(Value::as_str) == Some(id) {
        return Some(node);
    }
    node.get_mut("children")?
        .as_array_mut()?
        .iter_mut()
        .find_map(|c| find_mut(c, id))
}

fn remove_by_id(node: &mut Value, id: &str) -> bool {
    let Some(children) = node.get_mut("children").and_then(Value::as_array_mut) else {
        return false;
    };
    if let Some(i) = children
        .iter()
        .position(|c| c.get("id").and_then(Value::as_str) == Some(id))
    {
        children.remove(i);
        return true;
    }
    children.iter_mut().any(|c| remove_by_id(c, id))
}

/// Apply validated `ops` to a stored document (as returned by
/// [`validate_document`]) and re-validate the result. On error the document
/// is left unchanged.
pub fn apply_patch(doc: &Value, ops: &[PatchOp]) -> Result<Value, UiTreeError> {
    let mut next = doc.clone();
    let root = next
        .get_mut("root")
        .ok_or_else(|| invalid("document without root"))?;
    for op in ops {
        match op {
            PatchOp::Replace { id, node } => {
                *find_mut(root, id).ok_or_else(|| invalid(format!("no node {id:?}")))? =
                    node.clone();
            }
            PatchOp::Update { id, props } => {
                let target = find_mut(root, id)
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| invalid(format!("no node {id:?}")))?;
                for (k, v) in props {
                    target.insert(k.clone(), v.clone());
                }
            }
            PatchOp::Remove { id } => {
                if root.get("id").and_then(Value::as_str) == Some(id.as_str()) {
                    return Err(invalid("cannot remove the root"));
                }
                if !remove_by_id(root, id) {
                    return Err(invalid(format!("no node {id:?}")));
                }
            }
            PatchOp::Insert {
                parent,
                index,
                node,
            } => {
                let p = find_mut(root, parent)
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| invalid(format!("no node {parent:?}")))?;
                let children = p
                    .entry("children")
                    .or_insert_with(|| Value::Array(vec![]))
                    .as_array_mut()
                    .ok_or_else(|| invalid("\"children\" must be an array"))?;
                let at = index.unwrap_or(children.len()).min(children.len());
                children.insert(at, node.clone());
            }
        }
    }
    let text = serde_json::to_string(&next).map_err(|e| invalid(e.to_string()))?;
    validate_document(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(root: Value) -> String {
        json!({"v": "sui/1", "root": root}).to_string()
    }

    #[test]
    fn slots_roundtrip() {
        for s in [
            "settings",
            "window:main-1",
            "hud:0",
            "user_menu",
            "channel_menu",
            "app_menu",
            "inspector:3",
            "stage:12",
            "channel_decoration",
            "user_decoration",
            "toolbar:1",
            "menubar",
            "status",
            "overlay",
        ] {
            let slot = UiSlot::parse(s).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(slot.to_string(), s);
        }
        for bad in [
            "",
            "hud:",
            "hud:-1",
            "hud:x",
            "window:",
            "window:a b",
            "nope",
            "settings:1",
        ] {
            assert!(UiSlot::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(UiSlot::parse("stage:4").unwrap().connection(), Some(4));
        assert!(UiSlot::UserMenu.is_menu());
    }

    #[test]
    fn valid_document_parses_into_typed_model() {
        let j = doc(json!({"type":"vstack","children":[
            {"type":"label","text":"Hi","style":"headline"},
            {"type":"toggle","id":"t","label":"On","value":true},
            {"type":"picker","id":"p","options":[{"value":1,"label":"One"}],"value":1},
            {"type":"slider","id":"s","min":0,"max":1,"value":0.5},
            {"type":"video","surface_id":7},
            {"type":"hologram","beam":3},
            {"type":"button","id":"b","label":"Go","future_field":{"x":1}}
        ]}));
        let d = parse_document(&j).unwrap();
        let Node::Vstack { children, .. } = d.root else {
            panic!()
        };
        assert_eq!(children.len(), 7);
        assert!(matches!(children[4], Node::Video { surface_id: 7, .. }));
        assert_eq!(children[5], Node::Unknown);
    }

    #[test]
    fn rejects_bad_documents() {
        let cases = [
            json!({"type":"button","label":"x"}).to_string(),
            json!({"type":"label"}).to_string(),
            json!({"type":"video","surface_id":"7"}).to_string(),
            json!({"type":"link","label":"x","url":"file:///etc/passwd"}).to_string(),
            json!({"type":"vstack","children":{}}).to_string(),
            json!({"type":"vstack","children":[{"type":"button","id":"a","label":"1"},{"type":"button","id":"a","label":"2"}]}).to_string(),
            json!({"type":"slider","id":"s","min":0,"max":1}).to_string(),
            json!({"nottype":1}).to_string(),
        ];
        for c in cases {
            let j = format!(r#"{{"v":"sui/1","root":{c}}}"#);
            assert!(
                matches!(validate_document(&j), Err(UiTreeError::Invalid(_))),
                "{c}"
            );
        }
        assert!(matches!(
            validate_document(r#"{"root":{"type":"divider"}}"#),
            Err(UiTreeError::Invalid(_))
        ));
        assert!(matches!(
            validate_document(r#"{"v":"sui/2","root":{"type":"divider"}}"#),
            Err(UiTreeError::Invalid(_))
        ));
        assert!(validate_document("[]").is_err());
    }

    #[test]
    fn caps_are_enforced() {
        let mut node = json!({"type":"divider"});
        for _ in 0..MAX_DEPTH {
            node = json!({"type":"vstack","children":[node]});
        }
        let e = validate_document(&doc(node)).unwrap_err();
        assert!(matches!(e, UiTreeError::TooLarge(_)));
        assert_eq!(e.status(), crate::plugin_host::ext::abi::SWIMBLE_TOO_LARGE);

        let many: Vec<Value> = (0..MAX_NODES).map(|_| json!({"type":"divider"})).collect();
        let e = validate_document(&doc(json!({"type":"vstack","children":many}))).unwrap_err();
        assert!(matches!(e, UiTreeError::TooLarge(_)));

        let huge = "x".repeat(MAX_TREE_BYTES);
        let e = validate_document(&doc(json!({"type":"label","text":huge}))).unwrap_err();
        assert!(matches!(e, UiTreeError::TooLarge(_)));
    }

    #[test]
    fn patch_roundtrip() {
        let d = validate_document(&doc(json!({"type":"vstack","id":"root","children":[
            {"type":"label","id":"l","text":"a"},
            {"type":"button","id":"b","label":"x"}
        ]})))
        .unwrap();
        let ops = validate_patch(
            &json!({"v":"sui/1","ops":[
                {"op":"update","id":"l","props":{"text":"b"}},
                {"op":"remove","id":"b"},
                {"op":"insert","parent":"root","index":0,"node":{"type":"divider"}},
                {"op":"replace","id":"l","node":{"type":"badge","id":"l","text":"new"}}
            ]})
            .to_string(),
        )
        .unwrap();
        let next = apply_patch(&d, &ops).unwrap();
        let children = next["root"]["children"].as_array().unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(children[0]["type"], "divider");
        assert_eq!(children[1]["text"], "new");
    }

    #[test]
    fn patch_errors_leave_document_untouched() {
        let d =
            validate_document(&doc(json!({"type":"vstack","id":"root","children":[]}))).unwrap();
        for ops in [
            json!([{"op":"remove","id":"missing"}]),
            json!([{"op":"remove","id":"root"}]),
            json!([{"op":"insert","parent":"root","node":{"type":"button","label":"no id"}}]),
        ] {
            let p = json!({"v":"sui/1","ops":ops}).to_string();
            if let Ok(ops) = validate_patch(&p) {
                assert!(apply_patch(&d, &ops).is_err());
            }
        }
        assert!(validate_patch(
            &json!({"v":"sui/1","ops":[{"op":"update","id":"root","props":{"children":[]}}]})
                .to_string()
        )
        .is_err());
        // Insert that creates a duplicate id is caught by re-validation.
        let d2 = validate_document(&doc(json!({"type":"vstack","id":"root","children":[{"type":"button","id":"b","label":"x"}]}))).unwrap();
        let ops = validate_patch(&json!({"v":"sui/1","ops":[{"op":"insert","parent":"root","node":{"type":"button","id":"b","label":"y"}}]}).to_string()).unwrap();
        assert!(apply_patch(&d2, &ops).is_err());
    }
}
