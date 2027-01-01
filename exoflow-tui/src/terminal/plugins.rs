//! Local marketplace. Listing a manifest never executes a package or opens a connection.
use super::*;
use crate::prompts::context::read_bounded;
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) description: String,
    pub(super) url: String,
}
pub(super) enum Pending {
    Enable(String, String),
    Probe(String, String, String),
    Install(Entry),
    Remove(String),
    Skill(String),
    Delete(String),
}
pub(super) fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}
fn catalog(raw: &str) -> Result<Vec<Entry>, String> {
    let list: Vec<Entry> = serde_json::from_str(raw).map_err(|_| "Invalid plugins/catalog.json")?;
    let mut seen = std::collections::HashSet::new();
    if list.len() > 200 {
        return Err("Catalog exceeds 200 entries".into());
    }
    for e in &list {
        if !valid_name(&e.name)
            || e.name.eq_ignore_ascii_case("exomotion")
            || !seen.insert(e.name.to_ascii_lowercase())
            || !valid_name(&e.version)
            || e.description.len() > 256
            || e.description.chars().any(char::is_control)
            || e.url.len() > 512
            || e.url.chars().any(char::is_control)
        {
            return Err("Invalid, duplicate or reserved catalog entry".into());
        }
        exoflow_sdk::providers::validated_endpoint(&e.url).map_err(|e| e.to_string())?;
    }
    Ok(list)
}

pub(super) fn with_builtin(settings: &mut Value) {
    if !settings["mcpServers"].is_object() {
        settings["mcpServers"] = json!({})
    }
    let slot = &mut settings["mcpServers"]["exomotion"];
    if slot.is_null() || slot["builtin"] == true {
        let startup = if slot["startup"] == "off" {
            "off"
        } else {
            "optional"
        };
        *slot = json!({"url":exoflow_sdk::mcp::exomotion::URL,"builtin":true,"version":"local","startup":startup});
    }
}
pub(super) fn shortlist(mut items: Vec<Value>, prompt: &str) -> Vec<Value> {
    let lower = prompt.to_ascii_lowercase();
    let terms = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| s.len() > 2)
        .take(120)
        .collect::<std::collections::HashSet<_>>();
    let priority = [
        "home_get",
        "project_get",
        "project_create",
        "editor_get",
        "skill_read",
        "media_list",
        "layer_list",
        "layer_add",
        "layer_update",
        "timeline_review",
        "timeline_set_playhead",
        "effect_list",
        "effect_get",
        "layer_effect_add",
        "project_preview",
    ];
    items.sort_by_cached_key(|item| {
        let name = item["name"].as_str().unwrap_or("");
        let matched = name.split('_').filter(|s| terms.contains(s)).count();
        let core = item["server"] == "exomotion" && priority.contains(&name);
        std::cmp::Reverse((lower.contains(name), core, matched))
    });
    let mut budget = 40 * 1024;
    items
        .into_iter()
        .filter(|t| {
            let bytes = exoflow_sdk::usage::json_bytes(t);
            if bytes > budget {
                return false;
            }
            budget -= bytes;
            true
        })
        .take(28)
        .collect()
}

pub(super) fn scope(settings: &mut Value, prompt: &str) {
    let mentions: Vec<String> = prompt
        .split_whitespace()
        .filter_map(|word| word.trim_start_matches(['(', '[']).strip_prefix('@'))
        .map(|word| word.trim_end_matches([',', ':', ';', ')', ']', '!', '?', '.']))
        .filter(|s| valid_name(s))
        .map(str::to_ascii_lowercase)
        .take(16)
        .collect();
    if let Some(servers) = settings
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
    {
        servers.retain(|name, _| mentions.contains(&name.to_ascii_lowercase()));
    }
    settings["activeMentions"] = json!(mentions);
}
const TABS: [PickerKind; 4] = [
    PickerKind::Plugins,
    PickerKind::Market,
    PickerKind::Mcp,
    PickerKind::Skills,
];

pub(super) fn tab(kind: PickerKind) -> Option<usize> {
    TABS.iter().position(|v| *v == kind)
}

#[derive(Clone)]
pub(super) enum Item {
    Server(String),
    Skill {
        name: String,
        project: bool,
        managed: bool,
    },
    Listing(Entry),
    AddServer,
    InstallSkill,
    CatalogHelp,
}

fn catalog_path() -> PathBuf {
    config_dir().join("plugins/catalog.json")
}

impl Item {
    pub(super) fn name(&self) -> &str {
        match self {
            Self::Server(name) | Self::Skill { name, .. } => name,
            Self::Listing(e) => &e.name,
            Self::AddServer => "Add MCP server",
            Self::InstallSkill => "Install or update skill",
            Self::CatalogHelp => "Set up local catalog",
        }
    }
    fn matches(&self, kind: PickerKind, query: &str, settings: &Value) -> bool {
        let matches_tab = match self {
            Self::Server(_) => matches!(kind, PickerKind::Plugins | PickerKind::Mcp),
            Self::Skill { .. } => matches!(kind, PickerKind::Plugins | PickerKind::Skills),
            Self::Listing(_) | Self::CatalogHelp => kind == PickerKind::Market,
            Self::AddServer => kind == PickerKind::Mcp,
            Self::InstallSkill => kind == PickerKind::Skills,
        };
        if !matches_tab {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        let description = match self {
            Self::Listing(e) => &e.description,
            Self::Server(name) => server_description(&settings["mcpServers"][name]),
            Self::Skill { .. } => "Markdown skill",
            _ => return false,
        };
        self.name().to_lowercase().contains(query) || description.to_lowercase().contains(query)
    }
    fn disabled_key(&self) -> Option<&'static str> {
        match self {
            Self::Server(_) => Some("disabledMcp"),
            Self::Skill { .. } => Some("disabledSkills"),
            _ => None,
        }
    }
    pub(super) fn enabled(&self, settings: &Value) -> Option<bool> {
        let key = self.disabled_key()?;
        Some(
            !settings[key]
                .as_array()
                .is_some_and(|v| v.iter().any(|n| n == self.name())),
        )
    }
}

pub(super) fn server_description(cfg: &Value) -> &str {
    if cfg["builtin"] == true {
        "Local video editor · layers, effects and timeline"
    } else {
        cfg["description"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("MCP server")
    }
}

pub(super) fn server_source(cfg: &Value) -> &str {
    match cfg["url"].as_str() {
        Some(url) if exoflow_sdk::providers::validated_endpoint(url).is_ok() => url,
        Some(_) => "Invalid endpoint",
        None => cfg["command"].as_str().unwrap_or("Unconfigured"),
    }
}

/// Keep an inventory while the browser is open. Neither keystrokes nor redraws
/// should scan directories, read the catalog or launch a configured tool.
#[derive(Default)]
pub(super) struct Browser {
    items: Vec<Item>,
    visible: Vec<usize>,
    pub(super) counts: [usize; 4],
    pub(super) back: Option<Picker>,
}

impl Browser {
    fn load(app: &mut App) -> Self {
        let mut items = Vec::new();
        if let Some(map) = app.settings["mcpServers"].as_object() {
            items.extend(map.keys().cloned().map(Item::Server));
        }
        let servers = items.len();
        let directory = project_skills(&app.cwd);
        for (name, _, project) in app.skill_files() {
            let managed =
                project && fs::symlink_metadata(directory.join(&name)).is_ok_and(|m| m.is_file());
            items.push(Item::Skill {
                name,
                project,
                managed,
            });
        }
        let installed = items.len();
        let raw = read_bounded(&catalog_path(), 256 * 1024);
        if !raw.is_empty() {
            match catalog(&raw) {
                Ok(entries) => items.extend(entries.into_iter().map(Item::Listing)),
                Err(error) => app.push_error(error),
            }
        }
        let listings = items.len() - installed;
        if listings == 0 {
            items.push(Item::CatalogHelp)
        }
        items.extend([Item::AddServer, Item::InstallSkill]);
        Self {
            items,
            counts: [installed, listings, servers, installed - servers],
            ..Default::default()
        }
    }

    pub(super) fn filter(&mut self, picker: &mut Picker, settings: &Value) {
        picker.selected = 0;
        picker.options.clear();
        self.visible.clear();
        let query = picker.query.trim().to_lowercase();
        for (index, item) in self.items.iter().enumerate() {
            if item.matches(picker.kind, &query, settings) {
                self.visible.push(index);
                picker.options.push(item.name().into());
            }
        }
    }
    pub(super) fn item(&self, index: usize) -> Option<&Item> {
        self.items.get(*self.visible.get(index)?)
    }
}

impl App {
    pub(super) fn plugins_command(&mut self, argument: &str) {
        let (section, filter) = argument
            .split_once(char::is_whitespace)
            .unwrap_or((argument, ""));
        let filter = filter.trim();
        match section {
            "startup" | "retry" | "tools" | "health" => self.plugin_health_command(section, filter),
            "market" | "marketplace" => self.plugin_menu(PickerKind::Market, filter),
            "skills" => self.handle_skills_command(filter),
            "mcp" => {
                let (op, name) = filter
                    .split_once(char::is_whitespace)
                    .unwrap_or((filter, ""));
                match op {
                    "remove" | "delete" | "rm" if name.trim().is_empty() => {
                        self.push_error("Use /plugins mcp remove <server-name>".into())
                    }
                    "remove" | "delete" | "rm" => {
                        self.confirm_plugin(Pending::Remove(name.trim().into()))
                    }
                    "add" => self.add_server(),
                    _ => self.plugin_menu(PickerKind::Mcp, filter),
                }
            }
            "installed" | "search" | "" => self.plugin_menu(PickerKind::Plugins, filter),
            _ => self.plugin_menu(PickerKind::Plugins, argument),
        }
    }
    pub(super) fn plugin_menu(&mut self, kind: PickerKind, filter: &str) {
        self.pending_plugin = None;
        self.plugin_browser = Browser::load(self);
        self.open_picker(kind, "Plugins", Vec::new(), false);
        if let Some(picker) = &mut self.picker {
            picker.query = filter
                .chars()
                .filter(|ch| !ch.is_control())
                .take(96)
                .collect();
            self.plugin_browser.filter(picker, &self.settings);
        }
    }
    pub(super) fn plugin_key(
        &mut self,
        picker: &mut Picker,
        key: KeyEvent,
    ) -> Option<PickerAction> {
        use KeyCode::*;
        if picker.kind == PickerKind::PluginAction && key.code == Esc {
            self.picker = self.plugin_browser.back.take();
            return Some(PickerAction::Close);
        }
        if picker.kind == PickerKind::PluginConfirm && matches!(key.code, PageUp | PageDown) {
            let offset = picker.query.parse::<u16>().unwrap_or(0);
            picker.query = if key.code == PageUp {
                offset.saturating_sub(1)
            } else {
                offset.saturating_add(1)
            }
            .to_string();
            return Some(PickerAction::Keep);
        }
        let index = tab(picker.kind)?;
        match key.code {
            Esc => {
                self.plugin_browser = Default::default();
                return Some(PickerAction::Close);
            }
            Right | Left | BackTab => {
                picker.kind = TABS[(index + if key.code == Right { 1 } else { 3 }) % TABS.len()];
            }
            Tab => {
                return Some(self.toggle_plugin(picker));
            }
            Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => picker.query.clear(),
            Backspace => {
                picker.query.pop();
            }
            Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                    && !c.is_control()
                    && picker.query.chars().count() < 96 =>
            {
                picker.query.push(c)
            }
            Home | End | PageUp | PageDown => {
                let last = picker.options.len().saturating_sub(1);
                picker.selected = match key.code {
                    Home => 0,
                    End => last,
                    PageUp => picker.selected.saturating_sub(6),
                    _ => (picker.selected + 6).min(last),
                };
                return Some(PickerAction::Keep);
            }
            _ => return None,
        }
        self.plugin_browser.filter(picker, &self.settings);
        Some(PickerAction::Keep)
    }

    fn toggle_plugin(&mut self, picker: &Picker) -> PickerAction {
        let Some(item) = self.plugin_browser.item(picker.selected) else {
            return PickerAction::Keep;
        };
        let Some(key) = item.disabled_key() else {
            return PickerAction::Keep;
        };
        let name = item.name();
        let cfg = &self.settings["mcpServers"][name];
        if item.enabled(&self.settings) == Some(false)
            && matches!(item, Item::Server(_))
            && matches!(cfg["startup"].as_str(), Some("required" | "optional"))
        {
            self.confirm_plugin(Pending::Enable(name.to_owned(), server_source(cfg).into()));
            return PickerAction::Close;
        }
        self.change_enabled(
            key,
            name.to_owned(),
            item.enabled(&self.settings) == Some(false),
        );
        PickerAction::Keep
    }
    fn change_enabled(&mut self, key: &str, name: String, enabled: bool) {
        let mut disabled = self.settings[key].as_array().cloned().unwrap_or_default();
        disabled.retain(|n| n != &name);
        if !enabled {
            disabled.push(Value::String(name));
        }
        self.set_setting(key, Value::Array(disabled));
    }
    fn add_server(&mut self) {
        self.mcp_prompt = Some(McpPrompt::ServerName);
        self.status = "Enter a name for the custom MCP server, then press Enter".into();
    }
    pub(super) fn plugin_select(&mut self, picker: Picker) {
        let Some(item) = self.plugin_browser.item(picker.selected) else {
            return;
        };
        match item {
            Item::AddServer => self.add_server(),
            Item::InstallSkill => {
                self.clear_input_state();
                self.insert_text("/plugins skills install ", false);
                self.status = "Supply a Markdown path or HTTPS URL".into();
            }
            Item::CatalogHelp => self.push_info(format!(
                "No marketplace entries. Add reviewed HTTP services to {}. See docs/new/PLUGINS.md.",
                catalog_path().display()
            )),
            Item::Listing(entry) => self.confirm_plugin(Pending::Install(entry.clone())),
            Item::Server(_) | Item::Skill {..} => {
                let enabled = item.enabled(&self.settings) == Some(true);
                let mut actions = vec![if enabled {"Disable"} else {"Enable"}.to_owned()];
                if let Item::Server(name) = item {
                    if enabled {
                        actions.extend(["Check connection", "Show tools"].map(str::to_owned));
                    }
                    if self.settings["mcpServers"][name]["builtin"] != true {
                        actions.push("Uninstall".into());
                    }
                } else if matches!(item, Item::Skill {managed:true, ..}) {
                    actions.push("Uninstall".into());
                }
                let title = item.name().to_owned();
                self.plugin_browser.back = Some(picker);
                self.open_picker(PickerKind::PluginAction, title, actions, false);
            }
        }
    }
    pub(super) fn plugin_action(&mut self, selected: &str) {
        let Some(previous) = self.plugin_browser.back.take() else {
            return;
        };
        let Some(item) = self.plugin_browser.item(previous.selected) else {
            return;
        };
        let name = item.name().to_owned();
        match selected {
            "Enable" | "Disable" => {
                if matches!(self.toggle_plugin(&previous), PickerAction::Keep) {
                    self.picker = Some(previous);
                }
            }
            "Check connection" => self.plugin_health_command("retry", &name),
            "Show tools" => self.plugin_health_command("tools", &name),
            "Uninstall" if matches!(item, Item::Server(_)) => {
                self.confirm_plugin(Pending::Remove(name))
            }
            "Uninstall" => self.confirm_plugin(Pending::Delete(name)),
            _ => {}
        }
    }
    pub(super) fn confirm_plugin(&mut self, action: Pending) {
        let details = match &action {
            Pending::Enable(name, source) => format!(
                "Enable @{name} from {source}?\nChecks on future launches may connect to the server or start its local program."
            ),
            Pending::Probe(name, policy, source) => format!(
                "Check @{name} · {policy} · {source}\nA check connects to the server or launches its configured local process and requests its tool list. Startup settings apply on each launch."
            ),
            Pending::Install(e) => format!(
                "{} {} · {}\nSource {}\nStreamable HTTP · shares tool arguments only after approval. Existing configuration for this name will be replaced.",
                e.name, e.version, e.description, e.url
            ),
            Pending::Remove(name) => format!("Remove MCP configuration for {name}?"),
            Pending::Skill(path) => format!(
                "Source {path}\nWrite or replace a Markdown file in private workspace storage. The model can read it when mentioned."
            ),
            Pending::Delete(name) => format!("Permanently remove project skill {name}?"),
        };
        if self.plan_mode && matches!(action, Pending::Skill(_) | Pending::Delete(_)) {
            self.push_error("Switch to Agent mode to change project skills.".into());
            return;
        }
        self.pending_plugin = Some(action);
        self.open_picker(
            PickerKind::PluginConfirm,
            details,
            vec!["Cancel".into(), "Confirm".into()],
            false,
        );
    }
    pub(super) fn apply_plugin(&mut self, selected: &str) {
        let Some(action) = self.pending_plugin.take() else {
            return;
        };
        if selected != "Confirm" {
            return;
        }
        match action {
            Pending::Enable(name, _) => self.change_enabled("disabledMcp", name, true),
            Pending::Probe(name, policy, _) => {
                if policy != "once" {
                    let mut servers = self.settings["mcpServers"].clone();
                    servers[&name]["startup"] = json!(policy);
                    self.set_setting("mcpServers", servers);
                }
                if policy != "off" {
                    self.check_plugin(&name, policy == "required")
                }
            }
            Pending::Remove(name) => self.remove_mcp(&name),
            Pending::Install(e) => {
                let mut next = self.settings.clone();
                if !next["mcpServers"].is_object() {
                    next["mcpServers"] = json!({});
                }
                next["mcpServers"][&e.name] =
                    json!({"url":e.url,"version":e.version,"description":e.description});
                match settings::save(&next) {
                    Ok(()) => {
                        self.settings = next;
                        self.refresh_counts();
                        self.push_info(format!("Registered @{} · {}", e.name, e.version));
                    }
                    Err(e) => self.push_error(e.to_string()),
                }
            }
            Pending::Skill(source) => self.install_skill(&source),
            Pending::Delete(name) => self.delete_skill(&name),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_editor_selection_is_bounded_and_preserves_custom_configs() {
        let mut config = json!({});
        with_builtin(&mut config);
        assert_eq!(
            config["mcpServers"]["exomotion"]["url"],
            exoflow_sdk::mcp::exomotion::URL
        );
        let mut tools = (0..100)
            .map(|n| json!({"name":format!("other_{n}"),"server":"exomotion"}))
            .collect::<Vec<_>>();
        for name in ["layer_add", "project_preview", "camera_move"] {
            tools.push(json!({"name":name,"server":"exomotion"}))
        }
        let result = shortlist(tools, "@exomotion camera move");
        assert!(
            result.len() <= 28
                && ["layer_add", "camera_move", "project_preview"]
                    .iter()
                    .all(|name| result.iter().any(|v| v["name"] == *name))
        );
        let mut custom = json!({"mcpServers":{"exomotion":{"command":"my-local-tool"}}});
        with_builtin(&mut custom);
        assert_eq!(
            custom["mcpServers"]["exomotion"]["command"],
            "my-local-tool"
        );
    }
    #[test]
    fn only_exact_mentions() {
        let mut settings = json!({"mcpServers":{"code":{},"codex":{},"other":{}}});
        scope(&mut settings, "a@other.org @Code, read data");
        assert_eq!(settings["mcpServers"], json!({"code":{}}));
    }
    #[test]
    fn marketplace_rejects_code_and_unsafe_remote_urls() {
        let entry = json!({"name":"motion","description":"editor","version":"1.0","url":"http://localhost:1177/mcp"});
        assert!(catalog(&json!([entry]).to_string()).is_ok());
        assert!(catalog(&json!([entry, entry]).to_string()).is_err());
        for (field, value) in [
            ("command", "sh"),
            ("url", "http://example.org"),
            ("url", "https://u:p@example.org"),
            ("name", "ExoMotion"),
        ] {
            let mut invalid = entry.clone();
            invalid[field] = json!(value);
            assert!(catalog(&json!([invalid]).to_string()).is_err());
        }
    }
    #[test]
    fn server_commands_only_use_plugin_namespace() {
        assert!(matches!(dispatch_slash("/mcp"), SlashResult::Unknown(_)));
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.settings["mcpServers"] =
            json!({"sample":{"url":"http://localhost:1107/mcp", "description":"Live editor"}});
        app.submit("/plugins search editor".into());
        assert_eq!(app.picker.as_ref().unwrap().options, ["sample"]);
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        let picker = app.picker.as_ref().unwrap();
        assert_eq!(picker.kind, PickerKind::Mcp);
        assert_eq!(picker.query, "editor");
        assert_eq!(picker.options, ["sample"]);
        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(app.picker.as_ref().unwrap().options.is_empty());
        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(app.picker.as_ref().unwrap().options.len(), 2);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.submit("/plugins mcp rm sample".into());
        assert!(matches!(app.pending_plugin, Some(Pending::Remove(_))));
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.pending_plugin.is_none());
        assert!(app.settings["mcpServers"].get("sample").is_some());
    }

    #[test]
    fn skill_confirmation_and_plugin_tabs() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.submit("/plugins".into());
        assert_eq!(app.picker.as_ref().unwrap().kind, PickerKind::Plugins);
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(app.picker.as_ref().unwrap().kind, PickerKind::Market);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.submit("/skills install sample.md".into());
        assert!(app.pending_plugin.is_some());
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.pending_plugin.is_none());
    }
}
