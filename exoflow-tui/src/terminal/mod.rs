mod access;
mod activity;
mod agents;
mod changes;
mod chat;
mod commands;
mod context;
mod effort;
mod events;
mod exo_login;
mod folder;
mod goal;
mod jobs;
pub(crate) mod logger;
mod mentions;
mod model_picker;
mod native_cards;
mod performance;
mod plugin_health;
mod plugin_view;
mod plugins;
mod productivity;
mod providers;
mod recommend;
mod remote;
mod render;
pub(crate) mod runtime;
mod scheduler;
mod session;
mod shared;
mod side;
mod status;
mod subagents;
mod suspend;
mod tasks;
mod thinking;
mod verify;

use std::{
    collections::VecDeque,
    fs,
    io::{self, IsTerminal, Write},
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crossterm::{
    event::{
        self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
    },
    execute,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use exoflow_sdk::{
    McpServerConfig, config::config_dir, config::project_skills, get_models, load_username,
};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::settings;
use crate::terminal::events::ChatEvent;

const MAX_INPUT_BYTES: usize = 64 * 1024;
const MAX_VISIBLE_MESSAGES: usize = 400;
const MAX_SKILL_BYTES: usize = 512 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
    pub category: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashResult {
    Handled,
    Unknown(String),
    NotACommand,
}

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "/update",
        aliases: &[],
        description: "Check or install a signed update",
        category: "settings",
    },
    CommandSpec {
        name: "/remote",
        aliases: &[],
        description: "Manage paired devices and session sharing",
        category: "settings",
    },
    CommandSpec {
        name: "/pause",
        aliases: &[],
        description: "Pause at the next agent step",
        category: "chat",
    },
    CommandSpec {
        name: "/resume",
        aliases: &[],
        description: "Continue a paused agent step",
        category: "chat",
    },
    CommandSpec {
        name: "/retry",
        aliases: &[],
        description: "Restore the last prompt for review",
        category: "chat",
    },
    CommandSpec {
        name: "/raw",
        aliases: &[],
        description: "Redacted plain response",
        category: "info",
    },
    CommandSpec {
        name: "/ide",
        aliases: &[],
        description: "Find editor or open path:line",
        category: "util",
    },
    CommandSpec {
        name: "/goal",
        aliases: &[],
        description: "Objective | criteria, resume or cancel",
        category: "chat",
    },
    CommandSpec {
        name: "/access",
        aliases: &[],
        description: "Configure permissions",
        category: "conf",
    },
    CommandSpec {
        name: "/btw",
        aliases: &[],
        description: "Ask separately without tools or project context",
        category: "chat",
    },
    CommandSpec {
        name: "/chat",
        aliases: &["/stats"],
        description: "Show chat info and stats",
        category: "info",
    },
    CommandSpec {
        name: "/cshell",
        aliases: &[],
        description: "Background processes · start COMMAND, stop ID",
        category: "util",
    },
    CommandSpec {
        name: "/new",
        aliases: &[],
        description: "Start a new chat and keep the current conversation",
        category: "chat",
    },
    CommandSpec {
        name: "/clear",
        aliases: &["/cls"],
        description: "Clear conversation",
        category: "util",
    },
    CommandSpec {
        name: "/thinking",
        aliases: &["/think"],
        description: "Thinking activity and verification profile",
        category: "conf",
    },
    CommandSpec {
        name: "/effort",
        aliases: &[],
        description: "Model effort or behavior profile",
        category: "conf",
    },
    CommandSpec {
        name: "/compact",
        aliases: &[],
        description: "Summarize older turns with a restore point",
        category: "util",
    },
    CommandSpec {
        name: "/context",
        aliases: &[],
        description: "Set context budget",
        category: "conf",
    },
    CommandSpec {
        name: "/convo",
        aliases: &["/session", "/sessions"],
        description: "Switch saved session",
        category: "util",
    },
    CommandSpec {
        name: "/copy",
        aliases: &[],
        description: "Pause updates for native text selection",
        category: "util",
    },
    CommandSpec {
        name: "/help",
        aliases: &["/?"],
        description: "Browse commands",
        category: "info",
    },
    CommandSpec {
        name: "/init",
        aliases: &[],
        description: "Initialize project context",
        category: "util",
    },
    CommandSpec {
        name: "/plugins",
        aliases: &[],
        description: "Installed plugins, marketplace, MCP and skills",
        category: "conf",
    },
    CommandSpec {
        name: "/model",
        aliases: &["/models"],
        description: "Search or switch models",
        category: "mode",
    },
    CommandSpec {
        name: "/queue",
        aliases: &["/q"],
        description: "Review queued messages",
        category: "util",
    },
    CommandSpec {
        name: "/quit",
        aliases: &["/exit"],
        description: "Exit ExoFlow",
        category: "util",
    },
    CommandSpec {
        name: "/reset",
        aliases: &[],
        description: "Reset ExoFlow local state",
        category: "util",
    },
    CommandSpec {
        name: "/settings",
        aliases: &[],
        description: "Configure preferences",
        category: "conf",
    },
    CommandSpec {
        name: "/skills",
        aliases: &["/skill"],
        description: "Manage project skills",
        category: "conf",
    },
    CommandSpec {
        name: "/tasks",
        aliases: &[],
        description: "Track tasks and dependencies",
        category: "util",
    },
    CommandSpec {
        name: "/subagent",
        aliases: &["/subagents"],
        description: "Inspect workers or stop ID",
        category: "conf",
    },
    CommandSpec {
        name: "/theme",
        aliases: &[],
        description: "Pick terminal colors",
        category: "conf",
    },
    CommandSpec {
        name: "/verify",
        aliases: &[],
        description: "Run project checks",
        category: "util",
    },
    CommandSpec {
        name: "/checkpoint",
        aliases: &[],
        description: "Save a conversation checkpoint",
        category: "util",
    },
    CommandSpec {
        name: "/restore",
        aliases: &[],
        description: "Restore a checkpoint in a new conversation",
        category: "util",
    },
    CommandSpec {
        name: "/export",
        aliases: &[],
        description: "Export this conversation as private JSON",
        category: "util",
    },
    CommandSpec {
        name: "/rename",
        aliases: &[],
        description: "Rename this conversation",
        category: "util",
    },
    CommandSpec {
        name: "/search",
        aliases: &[],
        description: "Search stored conversation text",
        category: "util",
    },
    CommandSpec {
        name: "/status",
        aliases: &[],
        description: "Conversation, model and runtime",
        category: "info",
    },
    CommandSpec {
        name: "/health",
        aliases: &[],
        description: "Show performance counters",
        category: "info",
    },
    CommandSpec {
        name: "/doctor",
        aliases: &[],
        description: "Inspect local runtime and storage",
        category: "info",
    },
    CommandSpec {
        name: "/usage",
        aliases: &[],
        description: "View token usage and limits",
        category: "info",
    },
    CommandSpec {
        name: "/mode",
        aliases: &[],
        description: "Switch plan or agent mode",
        category: "info",
    },
    CommandSpec {
        name: "/diff",
        aliases: &[],
        description: "Inspect changes in the current Git workspace",
        category: "util",
    },
];

pub fn dispatch_slash(input: &str) -> SlashResult {
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return SlashResult::NotACommand;
    }

    let token = trimmed.split_whitespace().next().unwrap_or("");
    if token[1..].contains('/') {
        return SlashResult::NotACommand;
    }

    let cmd = &token[1..];
    let normalized = token.to_ascii_lowercase();
    let known = COMMANDS.iter().any(|spec| {
        spec.name == normalized || spec.aliases.iter().any(|alias| *alias == normalized)
    });
    if known {
        SlashResult::Handled
    } else {
        SlashResult::Unknown(cmd.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MessageRole {
    User,
    Assistant,
    Tool,
    Info,
    Error,
}

#[derive(Debug, Clone)]
struct DisplayMessage {
    id: u64,
    revision: u64,
    role: MessageRole,
    label: String,
    text: String,
    expanded: bool,
    tool_command: Option<String>,
    tool_path: Option<String>,
    tool_language: Option<String>,
    phase: Option<thinking::Phase>,
}

impl DisplayMessage {
    fn new(role: MessageRole, label: String, text: String) -> Self {
        Self {
            id: 0,
            revision: 0,
            role,
            label,
            text,
            expanded: false,
            tool_command: None,
            tool_path: None,
            tool_language: None,
            phase: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Chat,
    OnboardingUsername,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PickerKind {
    Commands,
    Status,
    Jobs,
    JobOutput,
    JobStart,
    Agents,
    Tasks,
    TaskAction,
    Inspect,
    Side,
    ModelSource,
    ExoLocation,
    Discovered,
    Models,
    Theme,
    Context,
    Effort,
    Thinking,
    Access,
    FullAccessConfirm,
    Sessions,
    Changes,
    Reset,
    Plugins,
    Market,
    PluginAction,
    Recommend,
    PluginConfirm,
    Mcp,
    Skills,
    Queue,
    Question,
}

enum McpPrompt {
    ServerName,
    ServerConfig { name: String },
}

#[derive(Debug, Clone)]
struct Picker {
    kind: PickerKind,
    title: String,
    options: Vec<String>,
    selected: usize,
    query: String,
    multi_select: bool,
}

enum PickerAction {
    Keep,
    Close,
    Select(String),
}

struct Tui {
    signals: suspend::Signals,
    terminal: ratatui::Terminal<ratatui::backend::CrosstermBackend<io::Stdout>>,
}

impl Tui {
    fn enter(mouse: bool) -> io::Result<Self> {
        let signals = suspend::Signals::new()?;
        let mut stdout = io::stdout();
        suspend::enter(&mut stdout, mouse)?;
        let backend = ratatui::backend::CrosstermBackend::new(stdout);
        let terminal = match ratatui::Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => {
                suspend::restore(&mut io::stdout());
                return Err(error);
            }
        };
        Ok(Self { terminal, signals })
    }

    fn draw(&mut self, render_fn: impl FnOnce(&mut ratatui::Frame<'_>)) -> io::Result<()> {
        let _ = execute!(self.terminal.backend_mut(), BeginSynchronizedUpdate);
        let result = self.terminal.draw(render_fn).map(|_| ());
        let _ = execute!(self.terminal.backend_mut(), EndSynchronizedUpdate);
        result
    }
}

impl Drop for Tui {
    fn drop(&mut self) {
        suspend::restore(self.terminal.backend_mut());
    }
}

struct TermEventReader {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl TermEventReader {
    fn spawn() -> (Self, mpsc::Receiver<io::Result<Event>>) {
        let (tx, rx) = mpsc::channel(128);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            // Some PTYs change the screen dimensions without delivering a usable
            // resize event. Reuse the input thread and only wake the UI on changes.
            let mut size = crossterm::terminal::size().ok();
            let mut sampled = Instant::now();
            let mut idle = false;
            while !stop_flag.load(Ordering::Relaxed) {
                if sampled.elapsed() >= Duration::from_millis(500) {
                    sampled = Instant::now();
                    if let Ok((w, h)) = crossterm::terminal::size()
                        && w > 0
                        && h > 0
                        && size != Some((w, h))
                    {
                        size = Some((w, h));
                        if tx.blocking_send(Ok(Event::Resize(w, h))).is_err() {
                            break;
                        }
                    }
                }
                // The Linux poll backend rounds waits down to milliseconds.
                // Back off after an empty poll to avoid spinning on the last
                // fraction of every timeout. Input wakes either wait at once.
                let timeout_ms = if cfg!(target_os = "linux") && idle {
                    500
                } else {
                    50
                };
                match event::poll(Duration::from_millis(timeout_ms)) {
                    Ok(true) => match event::read() {
                        Ok(ev) => {
                            idle = false;
                            if let Event::Resize(w, h) = ev {
                                size = Some((w, h))
                            }
                            if tx.blocking_send(Ok(ev)).is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            let _ = tx.try_send(Err(err));
                            break;
                        }
                    },
                    Ok(false) => idle = true,
                    Err(err) => {
                        let _ = tx.try_send(Err(err));
                        break;
                    }
                }
            }
        });
        (
            Self {
                stop,
                handle: Some(handle),
            },
            rx,
        )
    }
}

impl Drop for TermEventReader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub async fn start(
    model: Option<String>,
    session_id: Option<String>,
    choose_session: bool,
    allow_all_tools: bool,
    initial_prompt: Option<String>,
    plan_mode: bool,
    remote: Option<std::net::SocketAddr>,
) -> Result<(), Box<dyn std::error::Error>> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("Terminal mode (TTY) not available.").into());
    }
    let config_migration_error = exoflow_sdk::config::migrate_legacy_config_dir().err();
    session::migrate_sessions_to_data_dir();
    let mut app = App::new(
        load_username(),
        model,
        session_id,
        allow_all_tools,
        plan_mode,
    );
    if let Err(err) = session::expire(
        app.settings["retentionDays"].as_u64().unwrap_or(0),
        &app.session_id,
    ) {
        app.push_error(format!("Could not apply retention: {err}"));
    }
    if app.username.is_empty() {
        app.screen = Screen::OnboardingUsername;
        app.choose_after_setup = choose_session;
    } else if choose_session {
        app.open_sessions();
    }
    if let Some(error) = config_migration_error {
        app.push_info(format!(
            "Could not import older ExoFlow settings; they are still available at their old location: {error}"
        ));
    }
    #[cfg(target_os = "android")]
    if session::data_dir() == config_dir() {
        app.status = "Private storage · exoflow --setup-storage for shared history".into();
    }
    if let Some(addr) = remote {
        app.remote.start(addr.to_string(), false)?;
    } else if initial_prompt.is_none() {
        app.remote.restore();
    }
    let mut tui = Tui::enter(app.capture_mouse())?;
    if let Some(prompt) = initial_prompt {
        app.exit_after_turn = true;
        app.queued.push_back(prompt);
    }
    app.run(&mut tui).await?;
    let final_output = if app.exit_after_turn {
        app.messages
            .iter()
            .rev()
            .find(|message| matches!(message.role, MessageRole::Assistant | MessageRole::Error))
            .map(|message| message.text.clone())
    } else {
        None
    };
    let farewell = if app.state_reset || (app.history.is_empty() && app.tasks.is_empty()) {
        None
    } else {
        Some(render::farewell(&app))
    };
    drop(tui);
    if let Some(output) = final_output.filter(|output| !output.trim().is_empty()) {
        println!("\n{output}");
    }
    if let Some(farewell) = farewell {
        println!("{farewell}");
    }
    Ok(())
}

struct App {
    shared: shared::Link,
    remote: remote::Host,
    pause_tx: tokio::sync::watch::Sender<bool>,
    username: String,
    model: String,
    cwd: PathBuf,
    theme_name: String,
    settings: Value,
    session_effort: std::collections::HashMap<String, String>,
    allow_all_tools_override: bool,
    full_access: bool,
    plan_mode: bool,
    next_plan_mode: Option<bool>,
    exit_after_turn: bool,
    context_level: String,
    context_percent: u16,
    active_skill_count: usize,
    mcp_count: usize,
    usage: exoflow_sdk::usage::Usage,
    session_usage: exoflow_sdk::usage::Usage,
    messages: Vec<DisplayMessage>,
    compactions: std::collections::BTreeMap<u64, context::Report>,
    activity: activity::History,
    history: Vec<Value>,
    session_id: String,
    input: String,
    cursor: usize,
    suggestion_selected: usize,
    mention_picker: mentions::Picker,
    input_history: Vec<String>,
    history_index: Option<usize>,
    history_draft: Option<String>,
    queued: VecDeque<String>,
    followups: Arc<AtomicBool>,
    queue_paused: bool,
    queue_edit_index: Option<usize>,
    streaming: String,
    status: String,
    is_loading: bool,
    working_since: Option<Instant>,
    last_run_label: String,
    run_started: Instant,
    session_started: Instant,
    tools_succeeded: usize,
    tools_failed: usize,
    transcript_scroll: usize,
    show_full_outputs: bool,
    focused: bool,
    metrics: performance::Metrics,
    status_panel: Option<Box<status::Panel>>,
    native_cards: bool,
    native_selection: bool,
    permission_allow: bool,
    permission_scroll: u16,
    fox_color_index: u8,
    next_message_id: u64,
    streaming_revision: u64,
    render_cache: render::RenderCache,
    input_selection: Option<(usize, usize)>,
    composer_drag_anchor: Option<usize>,
    last_composer_area: ratatui::layout::Rect,
    last_composer_lines: Vec<render::InputVisualLine>,
    last_composer_scroll: usize,
    transcript_selection: Option<render::TranscriptSelection>,
    transcript_drag_anchor: Option<render::TranscriptPoint>,
    last_transcript_area: ratatui::layout::Rect,
    last_transcript_rows: Vec<render::TranscriptRow>,
    last_transcript_max_scroll: usize,
    home_selection: Option<((u16, u16), (u16, u16))>,
    home_drag_anchor: Option<(u16, u16)>,
    home_links: Vec<(ratatui::layout::Rect, &'static str)>,
    last_home_area: ratatui::layout::Rect,
    home_lines_snapshot: Vec<String>,
    last_left_click: Option<(Instant, u16, u16, u8)>,
    picker: Option<Picker>,
    picker_ignore_enter_until: Option<Instant>,
    theme_scope_session: bool,
    model_label: Option<String>,
    window_lookup: Option<tokio::task::JoinHandle<()>>,
    thinking: Option<bool>,
    theme_before_picker: Option<String>,
    pending_permission: Option<String>,
    permission_preview: Option<Value>,
    workers: VecDeque<agents::Worker>,
    side: side::Side,
    tasks: tasks::Tasks,
    goal: Option<goal::Goal>,
    running_goal: bool,
    jobs: jobs::Jobs,
    plugin_health: plugin_health::Health,
    plugin_browser: plugins::Browser,
    recommendation: Option<(String, String)>,
    dismissed: std::collections::HashSet<String>,
    pending_plugin: Option<plugins::Pending>,
    mcp_prompt: Option<McpPrompt>,
    permission_reply: Option<oneshot::Sender<bool>>,
    pending_question_reply: Option<oneshot::Sender<Value>>,
    question: Option<exoflow_sdk::questions::Question>,
    shell_input: Option<mpsc::Sender<String>>,
    shell_focus: bool,
    shell_sensitive: bool,
    multi_selected: Vec<usize>,
    pasted: Vec<(usize, usize)>,
    ctrl_c_count: u8,
    state_reset: bool,
    session_save_failed: bool,
    choose_after_setup: bool,
    session_title: Option<String>,
    turn: Option<tokio::task::JoinHandle<()>>,
    validation: Option<CancellationToken>,
    exo_login: Option<exo_login::Login>,
    model_rows: Vec<model_picker::Row>,
    pub(crate) screen: Screen,
    cancellation: Option<CancellationToken>,
    events_tx: mpsc::UnboundedSender<ChatEvent>,
    events_rx: mpsc::UnboundedReceiver<ChatEvent>,
    should_quit: bool,
}

impl App {
    fn new(
        username: String,
        model: Option<String>,
        session_id: Option<String>,
        allow_all_tools_override: bool,
        plan_mode: bool,
    ) -> Self {
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let mut settings = settings::load();
        plugins::with_builtin(&mut settings);
        let theme_name = settings
            .get("syntaxTheme")
            .and_then(Value::as_str)
            .unwrap_or("exocore")
            .to_owned();
        let context_level = settings
            .get("contextLimit")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_ascii_lowercase();
        let explicit = model.is_some();
        let default_model = model
            .or_else(|| {
                settings
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .or_else(|| get_models().into_iter().next())
            .unwrap_or_else(|| settings::default_model().into());
        let default_model = if !settings::supported_source(&default_model) {
            String::new()
        } else if !explicit
            && matches!(default_model.as_str(), "chatgpt-free" | "deepseek-free")
            && !get_models().contains(&default_model)
        {
            get_models().into_iter().next().unwrap_or_default()
        } else {
            default_model
        };
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = Self {
            shared: Default::default(),
            remote: Default::default(),
            pause_tx: tokio::sync::watch::channel(false).0,
            username,
            model: default_model,
            cwd,
            theme_name,
            settings,
            session_effort: Default::default(),
            allow_all_tools_override,
            full_access: false,
            plan_mode,
            next_plan_mode: None,
            exit_after_turn: false,
            context_level,
            context_percent: 0,
            active_skill_count: 0,
            mcp_count: 0,
            usage: Default::default(),
            session_usage: Default::default(),
            messages: Vec::new(),
            compactions: Default::default(),
            activity: activity::History::default(),
            history: Vec::new(),
            session_id: session_id.unwrap_or_else(session::create_id),
            input: String::new(),
            cursor: 0,
            suggestion_selected: 0,
            mention_picker: Default::default(),
            input_history: load_input_history(),
            history_index: None,
            history_draft: None,
            queued: VecDeque::new(),
            followups: Default::default(),
            queue_paused: false,
            queue_edit_index: None,
            streaming: String::new(),
            status: String::new(),
            is_loading: false,
            working_since: None,
            last_run_label: String::new(),
            run_started: Instant::now(),
            session_started: Instant::now(),
            tools_succeeded: 0,
            tools_failed: 0,
            transcript_scroll: 0,
            show_full_outputs: false,
            focused: true,
            metrics: performance::Metrics::default(),
            status_panel: None,
            native_cards: false,
            native_selection: false,
            permission_allow: false,
            permission_scroll: 0,
            fox_color_index: 0,
            next_message_id: 1,
            streaming_revision: 0,
            render_cache: render::RenderCache::default(),
            input_selection: None,
            composer_drag_anchor: None,
            last_composer_area: ratatui::layout::Rect::default(),
            last_composer_lines: Vec::new(),
            last_composer_scroll: 0,
            transcript_selection: None,
            transcript_drag_anchor: None,
            last_transcript_area: ratatui::layout::Rect::default(),
            last_transcript_rows: Vec::new(),
            last_transcript_max_scroll: 0,
            home_selection: None,
            home_drag_anchor: None,
            home_links: Vec::new(),
            last_home_area: ratatui::layout::Rect::default(),
            home_lines_snapshot: Vec::new(),
            last_left_click: None,
            picker: None,
            picker_ignore_enter_until: None,
            theme_scope_session: false,
            model_label: None,
            window_lookup: None,
            thinking: None,
            theme_before_picker: None,
            pending_permission: None,
            permission_preview: None,
            workers: VecDeque::new(),
            side: Default::default(),
            tasks: Default::default(),
            goal: None,
            running_goal: false,
            jobs: Default::default(),
            plugin_health: Default::default(),
            plugin_browser: Default::default(),
            recommendation: None,
            dismissed: Default::default(),
            pending_plugin: None,
            mcp_prompt: None,
            permission_reply: None,
            pending_question_reply: None,
            question: None,
            shell_input: None,
            shell_focus: false,
            shell_sensitive: false,
            multi_selected: Vec::new(),
            pasted: Vec::new(),
            ctrl_c_count: 0,
            state_reset: false,
            session_save_failed: false,
            choose_after_setup: false,
            session_title: None,
            turn: None,
            validation: None,
            exo_login: None,
            model_rows: Vec::new(),
            screen: Screen::Chat,
            cancellation: None,
            events_tx,
            events_rx,
            should_quit: false,
        };
        if let Some(saved) = session::load(&app.session_id) {
            if !explicit {
                app.model = settings::restored_model(saved.model);
            }
            let previous_workspace = saved.cwd;
            app.tasks = saved.tasks;
            app.goal = saved.goal;
            app.usage = saved.usage;
            app.usage.total = saved.tokens;
            app.session_title = Some(saved.title);
            app.history = saved.messages;
            app.session_id = saved.id;
            app.restore_transcript(saved.compaction);
            app.restored_workspace(&previous_workspace);
            if app.input_history.is_empty() {
                app.input_history = session_user_prompts(&app.history);
            }
        }
        app.shared.observe(&app.session_id);
        app.refresh_model_label();
        app.refresh_counts();
        app.update_context_percent();
        app
    }

    fn alloc_message_id(&mut self) -> u64 {
        let id = self.next_message_id;
        self.next_message_id = self.next_message_id.saturating_add(1);
        id
    }

    fn push_message(&mut self, mut message: DisplayMessage) -> u64 {
        let id = self.alloc_message_id();
        message.id = id;
        self.messages.push(message);
        self.activity.dirty();
        self.trim_visible_messages();
        id
    }

    fn trim_visible_messages(&mut self) {
        // Keep every tool group available for inspection. Limit unrelated
        // display-only messages as before, independent of provider history.
        if self.messages.len() > MAX_VISIBLE_MESSAGES + self.activity.groups.len() {
            if let Some(i) = self
                .messages
                .iter()
                .position(|m| !self.activity.groups.contains_key(&m.id))
            {
                self.compactions.remove(&self.messages.remove(i).id);
            }
            self.render_cache.retain_messages(&self.messages);
        }
    }

    fn motion(&self) -> bool {
        self.focused
            && !self.metrics.pressure
            && self.is_loading
            && !self.settings["reducedMotion"].as_bool().unwrap_or(false)
            && self.pending_permission.is_none()
            && self.picker.is_none()
            && !self.has_selection()
            && crate::ui::theme::Depth::detect() != crate::ui::theme::Depth::Mono
    }

    async fn run(&mut self, tui: &mut Tui) -> io::Result<()> {
        self.init_plugins();
        let (_reader, mut term_rx) = TermEventReader::spawn();
        let mut dirty = true;
        let mut sync = tokio::time::interval(Duration::from_millis(450));
        sync.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut released = !self.capture_mouse();
        let mut selecting = self.native_selection;

        let mut last_size = tui.terminal.size().ok();

        while !self.should_quit {
            let toggle = released == self.capture_mouse() || selecting != self.native_selection;
            if released == self.capture_mouse() {
                if !self.capture_mouse() {
                    execute!(tui.terminal.backend_mut(), event::DisableMouseCapture)?;
                } else {
                    execute!(tui.terminal.backend_mut(), event::EnableMouseCapture)?;
                }
                released = !self.capture_mouse();
            }
            selecting = self.native_selection;
            if toggle || (dirty && !selecting) {
                let start = Instant::now();
                tui.draw(|frame| render::draw(frame, self))?;
                self.metrics.record(start.elapsed());
                dirty = false;
            }
            if self.screen == Screen::Chat
                && !self.is_loading
                && !selecting
                && !self.plugin_health.required()
                && self.picker.is_none()
                && self.exo_login.is_none()
                && self.validation.is_none()
                && self.queue_ready()
                && let Some(next) = self.queued.pop_front()
            {
                self.submit(next);
                dirty = true;
                continue;
            }
            if self.metrics.sample() {
                self.render_cache.invalidate_file_suggestions();
                self.render_cache.clear_messages();
            }
            let loading_sleep = if self.is_loading
                && self.focused
                && !selecting
                && !self.has_selection()
                && self.exo_login.is_none()
            {
                let elapsed_ms = self
                    .working_since
                    .map_or(0, |s| s.elapsed().as_millis() as u64);
                let interval = crate::ui::animation::interval(
                    last_size.map_or(0, |size| size.width),
                    self.motion(),
                );
                let next_tick_ms = interval.saturating_sub(elapsed_ms % interval).max(20);
                Some(tokio::time::sleep(Duration::from_millis(next_tick_ms)))
            } else {
                None
            };

            tokio::select! {
                _ = sync.tick() => { dirty |= self.sync_peers(); }
                action = tui.signals.recv() => match action {
                    #[cfg(unix)]
                    suspend::Action::Pause => {
                        self.activity.reset_pointer();
                        self.native_selection = false;
                        suspend::pause(tui, self.capture_mouse())?;
                        last_size = tui.terminal.size().ok();
                        dirty = true;
                    },
                    suspend::Action::Exit => self.should_quit = true,
                },
                maybe_term = term_rx.recv() => {
                    match maybe_term {
                        Some(Ok(ev)) => {
                            if self.process_terminal_event(ev, tui, &mut last_size)? {
                                dirty = true;
                            }
                        }
                        Some(Err(err)) => return Err(err),
                        None => break,
                    }
                }
                maybe_chat = self.events_rx.recv() => {
                    if let Some(event) = maybe_chat {
                        self.handle_chat_event(event);
                        dirty = true;
                    }
                }
                _ = async {
                    if let Some(sleep) = loading_sleep {
                        sleep.await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {
                    dirty=true;
                }
            }

            // Drain any queued terminal & chat events in batch before drawing once.
            while !self.should_quit
                && let Ok(res) = term_rx.try_recv()
            {
                match res {
                    Ok(ev) => {
                        if self.process_terminal_event(ev, tui, &mut last_size)? {
                            dirty = true;
                        }
                    }
                    Err(err) => return Err(err),
                }
            }
            let mut drained = 0;
            while !self.should_quit
                && drained < 96
                && let Ok(event) = self.events_rx.try_recv()
            {
                drained += 1;
                self.metrics.batched += 1;
                self.handle_chat_event(event);
                dirty = true;
            }
        }
        self.shutdown().await
    }
    async fn shutdown(&mut self) -> io::Result<()> {
        self.remote.stop();
        self.cancel_window_lookup();
        if let Some(cancel) = self.validation.take() {
            cancel.cancel();
        }
        if let Some(cancel) = self.cancellation.take() {
            cancel.cancel();
        }
        if let Some(mut task) = self.turn.take()
            && tokio::time::timeout(Duration::from_secs(2), &mut task)
                .await
                .is_err()
        {
            task.abort();
            let _ = task.await;
        }
        self.side = Default::default();
        self.plugin_health.shutdown();
        self.jobs.shutdown().await;
        if self.state_reset {
            fs::create_dir_all(config_dir())?;
            exoflow_sdk::providers::clear_saved()?;
            session::clear_state(&config_dir())?;
            let data = session::data_dir();
            if data != config_dir() {
                session::clear_state(&data)?
            }
        } else {
            self.collect_completed_history();
            self.persist_session();
        }
        Ok(())
    }

    // The event loop stops accepting input before the turn has joined.
    // Keep snapshots queued during shutdown. Never promote an incomplete
    // preview, reopen a permission prompt or resume work from the queue.
    fn collect_completed_history(&mut self) {
        self.events_rx.close();
        while let Ok(event) = self.events_rx.try_recv() {
            match event {
                ChatEvent::History(history) => self.history = history,
                ChatEvent::Usage(_) | ChatEvent::Compacted(_) => self.handle_chat_event(event),
                _ => {}
            }
        }
    }

    fn process_terminal_event(
        &mut self,
        event: Event,
        tui: &mut Tui,
        last_size: &mut Option<ratatui::layout::Size>,
    ) -> io::Result<bool> {
        if self.native_selection && matches!(event, Event::Paste(_) | Event::Mouse(_)) {
            return Ok(false);
        }
        match event {
            Event::FocusLost | Event::FocusGained => {
                self.activity.reset_pointer();
                self.focused = matches!(event, Event::FocusGained);
                Ok(true)
            }
            #[cfg(unix)]
            Event::Key(key) if suspend::shortcut(key) => {
                self.activity.reset_pointer();
                self.native_selection = false;
                suspend::pause(tui, self.capture_mouse())?;
                *last_size = tui.terminal.size().ok();
                Ok(true)
            }
            Event::Key(key) => Ok(self.handle_key(key)),
            Event::Mouse(_) if self.exo_login.is_some() => Ok(false),
            Event::Paste(text) if self.exo_login.is_some() => {
                if !self.discovery_in_progress()
                    && let Some(login) = self.exo_login.as_mut()
                {
                    login.insert(text.trim());
                }
                Ok(true)
            }
            Event::Paste(text) if self.picker.as_ref().is_some_and(|p| p.kind.model_search()) => {
                if let Some(mut picker) = self.picker.take() {
                    self.search_models(&mut picker, text.trim());
                    self.picker = Some(picker);
                }
                Ok(true)
            }
            Event::Paste(text)
                if self
                    .picker
                    .as_ref()
                    .is_some_and(|p| plugins::tab(p.kind).is_some()) =>
            {
                if let Some(picker) = self.picker.as_mut() {
                    let remaining = 96usize.saturating_sub(picker.query.chars().count());
                    picker
                        .query
                        .extend(text.chars().filter(|ch| !ch.is_control()).take(remaining));
                    self.plugin_browser.filter(picker, &self.settings);
                }
                Ok(true)
            }
            Event::Paste(text) if self.question.is_some() => {
                if let Some(picker) = self.picker.as_mut()
                    && !self.question.as_ref().is_some_and(|q| q.confirmation)
                    && picker.query.len() + text.len() <= MAX_INPUT_BYTES
                {
                    picker
                        .query
                        .extend(text.chars().filter(|c| !c.is_control()));
                }
                Ok(true)
            }
            Event::Paste(_)
                if self.pending_permission.is_some()
                    || self
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.kind != PickerKind::Question) =>
            {
                Ok(false)
            }
            Event::Paste(text) => {
                if text.is_empty() {
                    Ok(false)
                } else {
                    self.insert_text(&text, true);
                    Ok(true)
                }
            }
            Event::Mouse(_)
                if self
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.kind == PickerKind::Reset) =>
            {
                Ok(false)
            }
            Event::Mouse(mouse) => Ok(self.handle_mouse(mouse)),
            Event::Resize(w, h) => {
                self.activity.reset_pointer();
                self.native_selection = false;
                let next = ratatui::layout::Size {
                    width: w,
                    height: h,
                };
                if *last_size != Some(next) {
                    *last_size = Some(next);
                    tui.terminal
                        .resize(ratatui::layout::Rect::new(0, 0, w, h))?;
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
        }
    }

    // Swap the preview for its canonical text in a single UI event.
    // A stream failure can arrive before the provider sends a final block.
    // Keep the visible prefix in that case, without adding it to model history.
    fn finish_stream(&mut self, final_text: Option<String>) {
        let preview = std::mem::take(&mut self.streaming);
        if !preview.is_empty() {
            self.streaming_revision = self.streaming_revision.wrapping_add(1);
            self.activity.visible.clear();
        }
        let text = final_text.unwrap_or(preview);
        if text.trim().is_empty() {
            return;
        }
        let id = self.push_message(DisplayMessage::new(
            MessageRole::Assistant,
            String::new(),
            text.trim().to_owned(),
        ));
        if let Some(selection) = self.transcript_selection.as_mut() {
            for point in [&mut selection.anchor, &mut selection.focus] {
                if point.entry_id == render::STREAMING_ENTRY_ID {
                    point.entry_id = id;
                }
            }
        }
    }

    fn handle_chat_event(&mut self, event: ChatEvent) {
        self.metrics.last_activity = Some(Instant::now());
        match event {
            ChatEvent::PluginChecked(name, result) => self.plugin_result(name, result),
            ChatEvent::Worker(id, event) => self.worker_event(id, event),
            ChatEvent::Side(result) => self.side_result(result),
            ChatEvent::TakeFollowup(reply) => self.take_followup(reply),
            ChatEvent::ManageJob {
                action,
                mode,
                cancellation,
                reply,
            } => {
                if !cancellation.is_cancelled() && !reply.is_closed() {
                    let _ = reply.send(self.agent_job(action, mode));
                }
            }
            ChatEvent::JobOutput(id, text) => self.job_update(id, text, None),
            ChatEvent::JobDone(id, report) => self.job_update(id, String::new(), Some(report)),
            ChatEvent::Discovered(result) => self.finish_discovery(result),
            ChatEvent::ModelWindow(profile, window) => self.accept_model_window(*profile, window),
            ChatEvent::ExoLogin(request) => self.prompt_for_request(request),
            ChatEvent::ProviderChecked(result) => {
                self.dismiss_request_login();
                let Some(check) = self.validation.take() else {
                    return;
                };
                if check.is_cancelled() {
                    self.status = "Model check cancelled".into();
                    return;
                }
                self.status.clear();
                match result {
                    Ok(id) => self.select_model(id),
                    Err(e) => self.push_error(format!("Model validation failed: {e}")),
                }
            }
            ChatEvent::Changes(options) => self.changes(options),
            ChatEvent::ModelStart(start) => {
                let mut row =
                    DisplayMessage::new(MessageRole::Info, self.model.clone(), String::new());
                row.phase = Some(thinking::Phase {
                    start,
                    elapsed: None,
                    signaled: false,
                    outcome: "Waiting for the model",
                });
                self.push_message(row);
            }
            ChatEvent::ModelEnd {
                elapsed,
                signaled,
                summary,
                outcome,
            } => {
                if let Some(row) = self.messages.iter_mut().rev().find(|m| m.phase.is_some())
                    && let Some(phase) = &mut row.phase
                    && phase.elapsed.is_none()
                {
                    phase.elapsed = Some(elapsed);
                    phase.signaled = signaled;
                    phase.outcome = outcome;
                    row.text = summary;
                    row.revision += 1;
                }
            }
            ChatEvent::Status(status) => {
                logger::log_line("status", &status);
                self.status = status;
            }
            ChatEvent::Info(text) => {
                self.status.clear();
                self.push_info(text);
            }
            ChatEvent::Compacted(report) => {
                self.status.clear();
                self.push_compaction(report);
            }
            ChatEvent::Narrative(text) => {
                self.status.clear();
                self.finish_stream(Some(text));
            }
            ChatEvent::Text(text) => {
                self.metrics.provider_events += 1;
                self.metrics
                    .first_text
                    .get_or_insert_with(|| self.run_started.elapsed());
                logger::log_line("text", &text);
                let remaining = (128 * 1024usize).saturating_sub(self.streaming.len());
                let mut end = text.len().min(remaining);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                if end > 0 {
                    self.streaming.push_str(&text[..end]);
                    self.activity.visible.clear();
                    self.streaming_revision = self.streaming_revision.wrapping_add(1);
                }
            }
            ChatEvent::ClearStream => {
                if !self.streaming.is_empty() {
                    self.streaming.clear();
                    self.activity.visible.clear();
                    self.streaming_revision = self.streaming_revision.wrapping_add(1);
                }
            }
            ChatEvent::ToolStarted {
                id,
                name,
                command,
                path,
                shell_input,
            } => {
                if let Some(sender) = shell_input {
                    self.shell_input = Some(sender);
                    self.shell_sensitive = false;
                }
                self.status = crate::ui::animation::operation(
                    exoflow_sdk::tools::local_name(&name),
                    command.as_deref(),
                );
                self.add_call(
                    id,
                    DisplayMessage {
                        tool_command: command,
                        tool_path: path,
                        ..DisplayMessage::new(MessageRole::Tool, name, String::new())
                    },
                    true,
                );
            }
            ChatEvent::ToolOutput {
                id,
                name,
                content,
                failed,
            } => {
                if self.is_loading {
                    self.status = "Waiting for model".into();
                } else {
                    self.status.clear();
                }
                self.finish_call(id, name, content, failed);
            }
            ChatEvent::AgentBoard { run_id, content } => {
                let label = format!("Agent team #{run_id}");
                if let Some(message) = self
                    .messages
                    .iter_mut()
                    .find(|message| message.role == MessageRole::Info && message.label == label)
                {
                    message.text = content;
                    self.activity.dirty();
                    message.revision = message.revision.wrapping_add(1);
                } else {
                    self.push_message(DisplayMessage {
                        expanded: true,
                        ..DisplayMessage::new(MessageRole::Info, label, content)
                    });
                }
            }
            ChatEvent::OutputCard {
                name,
                content,
                language,
                path,
            } => {
                self.push_message(DisplayMessage {
                    tool_path: path,
                    tool_language: language,
                    ..DisplayMessage::new(MessageRole::Tool, name, content)
                });
            }
            ChatEvent::Permission { name, input, reply } => {
                if self
                    .picker
                    .as_ref()
                    .is_some_and(|p| matches!(p.kind, PickerKind::Side | PickerKind::Inspect))
                {
                    self.picker = None;
                }
                self.permission_allow = false;
                self.permission_scroll = 0;
                self.pending_permission = Some(access::format_permission_request(&name, &input));
                if self.native_cards {
                    self.permission_preview = Some(runtime::permission_preview(&name, input));
                }
                self.permission_reply = Some(reply);
            }
            ChatEvent::Question {
                question,
                step,
                reply,
            } => {
                if reply.is_closed() {
                    return;
                }
                self.pending_question_reply = Some(reply);
                self.open_picker(
                    PickerKind::Question,
                    format!("Question {}/{}", step.0, step.1),
                    question.options.clone(),
                    question.is_multi_select,
                );
                self.question = Some(question);
            }
            ChatEvent::ShellOutput(id, output) => {
                self.append_shell_output(id, &output);
                self.shell_sensitive |= shell_sensitive(&output);
            }
            ChatEvent::ShellInputClosed => {
                self.shell_input = None;
                self.shell_focus = false;
                self.shell_sensitive = false;
            }
            ChatEvent::ShellSensitive(sensitive) => self.shell_sensitive |= sensitive,
            ChatEvent::Usage(amount) => {
                self.metrics.record_tokens(amount.total);
                self.usage.accumulate(amount);
                self.session_usage.accumulate(amount);
            }
            ChatEvent::Checkpoint(h, tx) => {
                let _ = tx.send(self.checkpoint_history(h));
            }
            ChatEvent::Chunk(event, permit) => {
                drop(permit);
                self.handle_chat_event(*event)
            }
            ChatEvent::History(history) => {
                self.history = history;
                self.update_context_percent();
                self.persist_session();
            }
            ChatEvent::Goal(goal) => {
                if self.running_goal {
                    self.push_info(goal.display());
                    self.goal = Some(goal);
                    self.persist_session();
                }
            }
            ChatEvent::Finished => {
                self.pause_tx.send_replace(false);
                self.activity.stop_running();
                self.dismiss_request_login();
                self.permission_reply = None;
                self.pending_permission = None;
                self.permission_preview = None;
                self.finish_goal();
                if self.question.take().is_some() {
                    self.picker = None;
                    self.pending_question_reply = None;
                }
                self.finish_stream(None);
                self.is_loading = false;
                if !self.queued.is_empty()
                    && self
                        .cancellation
                        .as_ref()
                        .is_some_and(CancellationToken::is_cancelled)
                {
                    self.queue_paused = true;
                    self.push_info("Follow-ups paused · use /queue to send or edit them.".into());
                }
                if let Some(plan) = self.next_plan_mode.take() {
                    self.plan_mode = plan;
                }
                self.working_since = None;
                let elapsed = self.run_started.elapsed().as_secs();
                self.last_run_label = format!("Worked for {}:{:02}s", elapsed / 60, elapsed % 60);
                self.status.clear();
                self.cancellation = None;
                self.render_cache.invalidate_file_suggestions();
                self.persist_session();
                self.shared.finish();
                if self.exit_after_turn {
                    self.should_quit = true;
                }
            }
            ChatEvent::Error(error) => {
                self.metrics.failed = true;
                self.finish_stream(None);
                self.push_message(DisplayMessage::new(
                    MessageRole::Error,
                    "Error".into(),
                    provider_recovery_message(&error),
                ));
                self.status = "Request failed".into();
            }
        }
        self.trim_visible_messages();
    }

    fn handle_onboarding_key(&mut self, key: KeyEvent) -> bool {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c' | 'C') => {
                    self.should_quit = true;
                    return true;
                }
                KeyCode::Char('u' | 'U') => {
                    self.clear_input_state();
                    return true;
                }
                KeyCode::Char('a' | 'A') => {
                    if !self.input.is_empty() {
                        self.input_selection = Some((0, self.input.len()));
                        self.cursor = self.input.len();
                        return true;
                    }
                    return false;
                }
                _ => return false,
            }
        }
        match key.code {
            KeyCode::Esc => {
                self.should_quit = true;
                true
            }
            KeyCode::Enter => {
                let trimmed = self.input.trim().to_owned();
                let final_name = if trimmed.is_empty() {
                    "User".to_owned()
                } else {
                    trimmed
                };
                if let Err(error) = exoflow_sdk::save_username(&final_name) {
                    self.status = format!("Could not save username: {error}");
                    return true;
                }
                self.username = final_name;
                self.state_reset = false;
                self.screen = Screen::Chat;
                self.clear_input_state();
                self.status = format!("Welcome, {}! Let's code.", self.username);
                if std::mem::take(&mut self.choose_after_setup) {
                    self.open_sessions();
                }
                true
            }
            KeyCode::Char(ch)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                self.insert_text(&ch.to_string(), false);
                true
            }
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete_forward(),
            KeyCode::Left => self.collapse_or_move(-1),
            KeyCode::Right => self.collapse_or_move(1),
            KeyCode::Home => {
                self.move_home();
                true
            }
            KeyCode::End => {
                self.move_end();
                true
            }
            _ => false,
        }
    }

    fn request_reset(&mut self) {
        self.open_picker(
            PickerKind::Reset,
            "Reset ExoFlow?",
            vec!["Cancel".into(), "Reset everything".into()],
            false,
        );
    }
    fn confirm_reset(&mut self) {
        if let Some(cancel) = &self.cancellation {
            cancel.cancel()
        }
        self.state_reset = true;
        self.should_quit = true;
        self.queued.clear();
        self.history.clear();
        self.input_history.clear();
        self.settings = settings::defaults();
        self.compactions.clear();
        self.messages.clear();
        self.activity = activity::History::default();
        self.username.clear();
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        let interrupt = key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'C'));
        if self.exo_login.is_some() {
            return self.handle_login_key(key, interrupt);
        }
        if (interrupt || key.code == KeyCode::Esc)
            && self.picker.is_none()
            && let Some(cancel) = &self.validation
        {
            cancel.cancel();
            return true;
        }
        if self.native_selection {
            if interrupt || matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
                self.native_selection = false;
                return true;
            }
            return false;
        }
        let key = if interrupt && (self.picker.is_some() || self.pending_permission.is_some()) {
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
        } else {
            key
        };
        if self.screen == Screen::OnboardingUsername {
            return self.handle_onboarding_key(key);
        }
        if self.picker.is_some() {
            let mut picker = self.picker.take().expect("picker exists");
            if interrupt && picker.kind.model_search() {
                self.model_rows = Vec::new();
                return true;
            }
            if key.code == KeyCode::Esc && picker.kind == PickerKind::JobStart {
                self.start_job("Cancel");
            }
            match (picker.kind, key.code) {
                (PickerKind::Agents, KeyCode::Right) | (PickerKind::Tasks, KeyCode::Right) => {
                    if picker.kind == PickerKind::Agents {
                        self.tasks_command("")
                    }
                    return true;
                }
                (PickerKind::Agents, KeyCode::Left) | (PickerKind::Tasks, KeyCode::Left) => {
                    if picker.kind == PickerKind::Tasks {
                        self.handle_subagents_command("")
                    }
                    return true;
                }
                _ => {}
            }
            if key.code == KeyCode::Esc && picker.kind == PickerKind::Recommend {
                self.recommendation_answer(None);
                return true;
            }
            if key.code == KeyCode::Esc && picker.kind == PickerKind::PluginConfirm {
                self.pending_plugin = None;
            }
            match self.handle_picker_key(key, &mut picker) {
                PickerAction::Keep => self.picker = Some(picker),
                PickerAction::Close => {}
                PickerAction::Select(selected) => {
                    self.picker = Some(picker);
                    self.handle_picker_select(selected);
                }
            }
            return true;
        }
        if self.pending_permission.is_some() {
            match key.code {
                KeyCode::Up | KeyCode::PageUp => {
                    self.permission_scroll = self
                        .permission_scroll
                        .saturating_sub(if key.code == KeyCode::Up { 1 } else { 3 });
                    return true;
                }
                KeyCode::Down | KeyCode::PageDown => {
                    self.permission_scroll = self
                        .permission_scroll
                        .saturating_add(if key.code == KeyCode::Down { 1 } else { 3 });
                    return true;
                }
                KeyCode::Home => {
                    self.permission_scroll = 0;
                    return true;
                }
                KeyCode::Left => {
                    self.permission_allow = true;
                    return true;
                }
                KeyCode::Right => {
                    self.permission_allow = false;
                    return true;
                }
                KeyCode::Enter => {
                    self.resolve_permission(self.permission_allow);
                    return true;
                }
                KeyCode::Char('y' | 'Y') => {
                    self.resolve_permission(true);
                    return true;
                }
                KeyCode::Esc | KeyCode::Char('n' | 'N') => {
                    self.resolve_permission(false);
                    return true;
                }
                _ => return false,
            }
        }
        if self.tool_key(key) {
            return true;
        }
        if self.handle_mention_key(key) {
            return true;
        }
        // Copy shortcuts must never trigger cancel, clear-input, or quit.
        let is_copy_shortcut = (key.modifiers.contains(KeyModifiers::CONTROL)
            && key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::Char('c' | 'C')))
            || (key.modifiers.contains(KeyModifiers::ALT)
                && matches!(key.code, KeyCode::Char('c' | 'C')))
            || (key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('y' | 'Y') | KeyCode::Insert));
        if is_copy_shortcut {
            return self.copy_active_selection();
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c' | 'C') => {
                    if self.has_selection() {
                        return self.copy_active_selection();
                    }
                    if self.is_loading {
                        if let Some(cancel) = &self.cancellation {
                            cancel.cancel();
                        }
                    } else if !self.input.is_empty() {
                        self.clear_input_state();
                    } else {
                        self.ctrl_c_count = self.ctrl_c_count.saturating_add(1);
                        self.status = if self.ctrl_c_count > 1 {
                            self.should_quit = true;
                            "Saving session…".into()
                        } else {
                            "Press Ctrl+C again to quit".into()
                        };
                    }
                    return true;
                }
                KeyCode::Char('a' | 'A') => {
                    if !self.input.is_empty() {
                        self.input_selection = Some((0, self.input.len()));
                        self.cursor = self.input.len();
                        return true;
                    }
                    return false;
                }
                KeyCode::Char('x' | 'X') => {
                    if let Some(text) = self.selected_input_text() {
                        self.apply_clipboard_copy(&text);
                        self.delete_input_selection();
                        return true;
                    }
                    return false;
                }
                KeyCode::Char('j' | 'J') => {
                    self.insert_text("\n", false);
                    return true;
                }
                KeyCode::Char('o') => {
                    self.show_full_outputs = !self.show_full_outputs;
                    return true;
                }
                KeyCode::Char('q') => {
                    self.open_queue();
                    return true;
                }
                KeyCode::Char('p') => {
                    self.open_command_picker();
                    return true;
                }
                KeyCode::Char('u') => {
                    if self.input.is_empty() && self.queue_edit_index.is_none() {
                        return false;
                    }
                    self.clear_input_state();
                    return true;
                }
                _ => {}
            }
        }
        if key.modifiers.contains(KeyModifiers::ALT)
            && self.messages.is_empty()
            && !self.is_loading
            && let KeyCode::Char(digit @ '1'..='8') = key.code
        {
            self.fox_color_index = digit as u8 - b'0';
            self.status = format!("Fox color {} selected", self.fox_color_index);
            return true;
        }
        if key.code == KeyCode::PageUp {
            let prev = self.transcript_scroll;
            self.transcript_scroll = self
                .transcript_scroll
                .saturating_add(8)
                .min(self.last_transcript_max_scroll);
            return self.scroll_changed(prev);
        }
        if key.code == KeyCode::PageDown {
            let prev = self.transcript_scroll;
            self.transcript_scroll = self.transcript_scroll.saturating_sub(8);
            return self.scroll_changed(prev);
        }
        if key.code == KeyCode::BackTab
            || key.modifiers.contains(KeyModifiers::SHIFT) && key.code == KeyCode::Tab
        {
            if self.shell_input.is_some() {
                self.shell_focus = !self.shell_focus;
                self.status = if self.shell_focus {
                    "Shell focus on · Enter sends to command · Shift+Tab exits"
                } else {
                    "Shell focus off"
                }
                .into();
            } else {
                self.change_mode("");
            }
            return true;
        }
        if self.shell_focus && self.shell_input.is_some() {
            self.handle_shell_key(key);
            return true;
        }
        if (key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT))
            && key.code == KeyCode::Enter
        {
            self.insert_text("\n", false);
            return true;
        }
        if self.queue_edit_index.is_some() && key.code == KeyCode::Esc {
            self.clear_input_state();
            self.status = "Kept the original queued message".into();
            return true;
        }
        if self.is_loading && key.code == KeyCode::Esc {
            if let Some(cancel) = &self.cancellation {
                cancel.cancel();
            }
            self.status = "Cancelling…".into();
            return true;
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Enter => {
                if self.plugin_health.required()
                    && !self.input.starts_with('/')
                    && self.mcp_prompt.is_none()
                {
                    return true;
                }
                if self.mcp_prompt.is_some() {
                    let value = std::mem::take(&mut self.input);
                    self.clear_input_state();
                    self.handle_mcp_prompt(value);
                    return true;
                }
                if self.queue_edit_index.is_none() {
                    if self.is_slash_query() {
                        let options = self.command_suggestions();
                        if !options.is_empty() {
                            let idx = self.suggestion_selected.min(options.len() - 1);
                            let selected = options[idx];
                            let is_exact = std::iter::once(&selected.name)
                                .chain(selected.aliases)
                                .any(|name| name.eq_ignore_ascii_case(&self.input));
                            if !is_exact {
                                self.complete_command();
                                return true;
                            }
                        }
                        match dispatch_slash(&self.input) {
                            SlashResult::Handled => {
                                let value = std::mem::take(&mut self.input);
                                self.clear_input_state();
                                self.history_index = None;
                                self.history_draft = None;
                                self.submit(value);
                                return true;
                            }
                            SlashResult::Unknown(cmd) => {
                                self.suggestion_selected = 0;
                                self.status = format!("Unknown command: /{cmd} · Tab to complete");
                                return true;
                            }
                            SlashResult::NotACommand => {}
                        }
                    } else if let SlashResult::Unknown(cmd) = dispatch_slash(&self.input) {
                        self.suggestion_selected = 0;
                        self.status = format!("Unknown command: /{cmd} · Tab to complete");
                        return true;
                    }
                }
                let value = std::mem::take(&mut self.input);
                let edit = self.queue_edit_index.take();
                self.clear_input_state();
                self.queue_edit_index = edit;
                self.history_index = None;
                self.submit(value);
                true
            }
            KeyCode::Char(ch)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                self.insert_text(&ch.to_string(), false);
                self.ctrl_c_count = 0;
                true
            }
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete_forward(),
            KeyCode::Left if shift => self.extend_input_selection(|app| app.move_cursor(-1)),
            KeyCode::Right if shift => self.extend_input_selection(|app| app.move_cursor(1)),
            KeyCode::Home if shift => self.extend_input_selection(|app| app.move_home()),
            KeyCode::End if shift => self.extend_input_selection(|app| app.move_end()),
            KeyCode::Up if shift => {
                if self.input.is_empty() {
                    self.extend_transcript_selection_vertical(-1)
                } else {
                    self.extend_input_selection(|app| {
                        if !app.move_vertical_in_input(-1) {
                            app.cursor = 0;
                        }
                    })
                }
            }
            KeyCode::Down if shift => {
                if self.input.is_empty() {
                    self.extend_transcript_selection_vertical(1)
                } else {
                    self.extend_input_selection(|app| {
                        if !app.move_vertical_in_input(1) {
                            app.cursor = app.input.len();
                        }
                    })
                }
            }
            KeyCode::Left | KeyCode::Right
                if key.modifiers.contains(KeyModifiers::ALT)
                    || (key.modifiers.is_empty()
                        && self.input.is_empty()
                        && self.messages.is_empty()
                        && !self.is_loading) =>
            {
                if key.code == KeyCode::Left {
                    self.tasks_command("")
                } else {
                    self.handle_subagents_command("")
                }
                true
            }
            KeyCode::Left => self.collapse_or_move(-1),
            KeyCode::Right => self.collapse_or_move(1),
            KeyCode::Home => {
                let prev_sel = self.input_selection.take();
                let prev_cur = self.cursor;
                self.move_home();
                prev_sel.is_some() || self.cursor != prev_cur
            }
            KeyCode::End => {
                let prev_sel = self.input_selection.take();
                let prev_cur = self.cursor;
                self.move_end();
                prev_sel.is_some() || self.cursor != prev_cur
            }
            KeyCode::Up => self.navigate_up(),
            KeyCode::Down => self.navigate_down(),
            KeyCode::Tab => {
                if self.input.trim().is_empty() {
                    self.open_model_picker();
                    true
                } else if self.is_slash_query() {
                    self.complete_command();
                    true
                } else if !self.file_suggestions().is_empty() {
                    self.complete_file_suggestion();
                    true
                } else {
                    false
                }
            }
            KeyCode::Esc => {
                if self.input_selection.take().is_some()
                    || self.transcript_selection.take().is_some()
                    || self.home_selection.take().is_some()
                {
                    true
                } else if !self.input.is_empty() {
                    self.clear_input_state();
                    true
                } else if self.mcp_prompt.take().is_some() {
                    self.status = "MCP setup cancelled".into();
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn scroll_changed(&mut self, previous: usize) -> bool {
        if self.transcript_scroll == previous {
            return false;
        }
        self.activity.reset_pointer();
        true
    }

    fn handle_mouse(&mut self, mouse: crossterm::event::MouseEvent) -> bool {
        if !self.capture_mouse() {
            return false;
        }
        let hit = if self.picker.is_none() && self.pending_permission.is_none() {
            self.activity
                .hit(self.last_transcript_area, mouse.column, mouse.row)
        } else {
            None
        };
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.activity.focus = None;
                self.activity.press = hit.map(|item| (item, mouse.column, mouse.row));
                if hit.is_some() {
                    self.last_left_click = None;
                }
            }
            MouseEventKind::Up(MouseButton::Left) if self.tool_release(mouse.column, mouse.row) => {
                return true;
            }
            MouseEventKind::Drag(_) => self.activity.press = None,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                self.activity.press = None;
            }
            MouseEventKind::Moved
                if self.transcript_drag_anchor.is_none()
                    && self.home_drag_anchor.is_none()
                    && self.composer_drag_anchor.is_none() =>
            {
                if self.activity.hover != hit {
                    self.activity.hover = hit;
                    return true;
                }
                return false;
            }
            _ => (),
        }

        if self
            .picker
            .as_ref()
            .is_some_and(|p| p.kind == PickerKind::Status)
        {
            let key = match mouse.kind {
                MouseEventKind::ScrollUp => KeyCode::Up,
                MouseEventKind::ScrollDown => KeyCode::Down,
                _ => return false,
            };
            return self.handle_key(KeyEvent::new(key, KeyModifiers::NONE));
        }
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if let Some(picker) = self.picker.as_mut() {
                    if !picker.options.is_empty() {
                        picker.selected =
                            (picker.selected + picker.options.len() - 1) % picker.options.len();
                        let theme = if picker.kind == PickerKind::Theme {
                            picker.options.get(picker.selected).cloned()
                        } else {
                            None
                        };
                        if let Some(theme) = theme {
                            self.preview_theme(&theme);
                        }
                        return true;
                    }
                    return false;
                }
                if !rect_contains(self.last_transcript_area, mouse.column, mouse.row) {
                    return false;
                }
                let prev = self.transcript_scroll;
                self.transcript_scroll = self
                    .transcript_scroll
                    .saturating_add(4)
                    .min(self.last_transcript_max_scroll);
                self.scroll_changed(prev)
            }
            MouseEventKind::ScrollDown => {
                if let Some(picker) = self.picker.as_mut() {
                    if !picker.options.is_empty() {
                        picker.selected = (picker.selected + 1) % picker.options.len();
                        let theme = if picker.kind == PickerKind::Theme {
                            picker.options.get(picker.selected).cloned()
                        } else {
                            None
                        };
                        if let Some(theme) = theme {
                            self.preview_theme(&theme);
                        }
                        return true;
                    }
                    return false;
                }
                if !rect_contains(self.last_transcript_area, mouse.column, mouse.row) {
                    return false;
                }
                let prev = self.transcript_scroll;
                self.transcript_scroll = self.transcript_scroll.saturating_sub(4);
                self.scroll_changed(prev)
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if self.follow_home_link(mouse.column, mouse.row) {
                    return true;
                }
                if self.picker.is_some() || self.pending_permission.is_some() {
                    return false;
                }
                let now = Instant::now();
                let click_count = match self.last_left_click {
                    Some((prev_t, prev_x, prev_y, count))
                        if prev_x == mouse.column
                            && prev_y == mouse.row
                            && now.duration_since(prev_t) <= Duration::from_millis(400) =>
                    {
                        if count >= 3 { 1 } else { count + 1 }
                    }
                    _ => 1,
                };
                self.last_left_click = Some((now, mouse.column, mouse.row, click_count));

                if rect_contains(self.last_transcript_area, mouse.column, mouse.row)
                    && !self.last_transcript_rows.is_empty()
                {
                    self.home_selection = None;
                    self.home_drag_anchor = None;
                    self.composer_drag_anchor = None;
                    let had_input_sel = self.input_selection.take().is_some();
                    if let Some((pt, row_idx)) = self.hit_test_transcript(mouse.column, mouse.row) {
                        self.transcript_drag_anchor = Some(pt);
                        if click_count == 2 {
                            let row = &self.last_transcript_rows[row_idx];
                            let (ws, we) = render::word_bounds_at_col(&row.plain_text, pt.col);
                            if ws < we {
                                self.transcript_selection = Some(render::TranscriptSelection {
                                    anchor: render::TranscriptPoint {
                                        entry_id: pt.entry_id,
                                        entry_row: pt.entry_row,
                                        col: ws,
                                    },
                                    focus: render::TranscriptPoint {
                                        entry_id: pt.entry_id,
                                        entry_row: pt.entry_row,
                                        col: we,
                                    },
                                });
                                return true;
                            }
                        } else if click_count == 3 {
                            let row = &self.last_transcript_rows[row_idx];
                            if row.plain_width > 0 {
                                self.transcript_selection = Some(render::TranscriptSelection {
                                    anchor: render::TranscriptPoint {
                                        entry_id: pt.entry_id,
                                        entry_row: pt.entry_row,
                                        col: 0,
                                    },
                                    focus: render::TranscriptPoint {
                                        entry_id: pt.entry_id,
                                        entry_row: pt.entry_row,
                                        col: row.plain_width,
                                    },
                                });
                                return true;
                            }
                        }
                        let had_sel = self.transcript_selection.take().is_some();
                        return had_sel || had_input_sel;
                    }
                    return had_input_sel;
                }

                if rect_contains(self.last_composer_area, mouse.column, mouse.row) {
                    self.transcript_drag_anchor = None;
                    self.home_drag_anchor = None;
                    let had_transcript_sel = self.transcript_selection.take().is_some();
                    let byte_idx = self.hit_test_composer(mouse.column, mouse.row);
                    let prev_cursor = self.cursor;
                    let had_sel = self.input_selection.take().is_some();
                    self.cursor = byte_idx;
                    self.composer_drag_anchor = Some(byte_idx);
                    if click_count == 2 && !self.input.is_empty() {
                        let (ws, we) = word_byte_bounds(&self.input, byte_idx);
                        if ws < we {
                            self.input_selection = Some((ws, we));
                            self.cursor = we;
                            return true;
                        }
                    } else if click_count == 3 && !self.input.is_empty() {
                        self.input_selection = Some((0, self.input.len()));
                        self.cursor = self.input.len();
                        return true;
                    }
                    return had_transcript_sel || had_sel || self.cursor != prev_cursor;
                }

                if rect_contains(self.last_home_area, mouse.column, mouse.row)
                    && self.messages.is_empty()
                    && !self.is_loading
                {
                    self.transcript_drag_anchor = None;
                    self.composer_drag_anchor = None;
                    let had_input_sel = self.input_selection.take().is_some();
                    let had_home_sel = self.home_selection.take().is_some();
                    self.home_drag_anchor = Some((mouse.column, mouse.row));
                    return had_input_sel || had_home_sel;
                }

                self.transcript_selection.take().is_some()
                    | self.input_selection.take().is_some()
                    | self.home_selection.take().is_some()
            }
            MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Moved => {
                if let Some(anchor) = self.transcript_drag_anchor
                    && self.last_transcript_area.height > 0
                    && !self.last_transcript_rows.is_empty()
                {
                    if mouse.row < self.last_transcript_area.y {
                        self.transcript_scroll = self
                            .transcript_scroll
                            .saturating_add(1)
                            .min(self.last_transcript_max_scroll);
                    } else if mouse.row >= self.last_transcript_area.bottom() {
                        self.transcript_scroll = self.transcript_scroll.saturating_sub(1);
                    }
                    let clamped_row = mouse.row.clamp(
                        self.last_transcript_area.y,
                        self.last_transcript_area.bottom().saturating_sub(1),
                    );
                    if let Some((focus, _)) = self.hit_test_transcript(mouse.column, clamped_row) {
                        self.transcript_selection =
                            Some(render::TranscriptSelection { anchor, focus });
                        return true;
                    }
                } else if let Some(anchor) = self.composer_drag_anchor {
                    let byte_idx = self.hit_test_composer(mouse.column, mouse.row);
                    self.cursor = byte_idx;
                    self.input_selection = (anchor != byte_idx).then_some((anchor, byte_idx));
                    return true;
                } else if let Some(anchor) = self.home_drag_anchor
                    && self.last_home_area.width > 0
                    && self.last_home_area.height > 0
                {
                    let cx = mouse.column.clamp(
                        self.last_home_area.x,
                        self.last_home_area.right().saturating_sub(1),
                    );
                    let cy = mouse.row.clamp(
                        self.last_home_area.y,
                        self.last_home_area.bottom().saturating_sub(1),
                    );
                    self.home_selection = Some((anchor, (cx.saturating_add(1), cy)));
                    return true;
                }
                false
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let was_dragging = self.transcript_drag_anchor.take().is_some()
                    || self.composer_drag_anchor.take().is_some()
                    || self.home_drag_anchor.take().is_some();
                if was_dragging && self.has_selection() {
                    return self.copy_active_selection();
                }
                false
            }
            MouseEventKind::Up(MouseButton::Right) => {
                if self.has_selection() {
                    return self.copy_active_selection();
                }
                false
            }
            _ => false,
        }
    }

    fn hit_test_transcript(
        &self,
        column: u16,
        row: u16,
    ) -> Option<(render::TranscriptPoint, usize)> {
        let area = self.last_transcript_area;
        if area.width == 0 || area.height == 0 || self.last_transcript_rows.is_empty() {
            return None;
        }
        let total = self.last_transcript_rows.len();
        let max_scroll = total.saturating_sub(area.height as usize);
        let scroll = max_scroll.saturating_sub(self.transcript_scroll.min(max_scroll));
        let vis_y = row.saturating_sub(area.y) as usize;
        let mut row_idx = (scroll + vis_y).min(total.saturating_sub(1));

        // Walk to nearest selectable row if landed on padding without entry_id.
        if self.last_transcript_rows[row_idx].entry_id.is_none() {
            let found = (0..=row_idx)
                .rev()
                .find(|&i| self.last_transcript_rows[i].entry_id.is_some())
                .or_else(|| {
                    (row_idx + 1..total).find(|&i| self.last_transcript_rows[i].entry_id.is_some())
                });
            row_idx = found?;
        }
        let target = &self.last_transcript_rows[row_idx];
        let entry_id = target.entry_id?;
        let rel_x = column.saturating_sub(area.x) as usize;
        let col = rel_x
            .saturating_sub(target.selectable_start)
            .min(target.plain_width);
        Some((
            render::TranscriptPoint {
                entry_id,
                entry_row: target.entry_row,
                col,
            },
            row_idx,
        ))
    }

    fn hit_test_composer(&self, column: u16, row: u16) -> usize {
        let area = self.last_composer_area;
        if area.width == 0 || area.height == 0 || self.last_composer_lines.is_empty() {
            return self.cursor;
        }
        let pad_left: u16 = if area.width >= 6 { 1 } else { 0 };
        let pad_top: u16 = if area.height >= 3 { 1 } else { 0 };
        let vis_row = row.saturating_sub(area.y.saturating_add(pad_top)) as usize;
        let line_idx = (self.last_composer_scroll + vis_row)
            .min(self.last_composer_lines.len().saturating_sub(1));
        let line = &self.last_composer_lines[line_idx];
        let text_x = area.x.saturating_add(pad_left).saturating_add(2);
        let rel_col = column.saturating_sub(text_x) as usize;
        let char_in_line = render::display_col_to_char_offset(&line.text, rel_col);
        let render_char_idx = (line.char_start + char_in_line).min(line.char_end);
        self.rendered_char_to_input_byte(render_char_idx)
    }

    fn has_selection(&self) -> bool {
        self.selected_text().is_some()
    }

    fn selected_text(&self) -> Option<String> {
        if let Some(text) = self.selected_input_text() {
            return Some(text);
        }
        if let Some(sel) = self.transcript_selection
            && let Some(text) =
                render::extract_selected_transcript_text(&self.last_transcript_rows, sel)
        {
            return Some(text);
        }
        if let Some((p1, p2)) = self.home_selection
            && p1 != p2
        {
            return self.extract_selected_home_text(p1, p2);
        }
        None
    }

    fn extract_selected_home_text(&self, p1: (u16, u16), p2: (u16, u16)) -> Option<String> {
        let usable = self.last_home_area;
        if usable.width == 0 || usable.height == 0 || self.home_lines_snapshot.is_empty() {
            return None;
        }
        let (start, end) = if (p1.1, p1.0) <= (p2.1, p2.0) {
            (p1, p2)
        } else {
            (p2, p1)
        };
        let y0 = start.1.max(usable.y);
        let y1 = end.1.min(usable.bottom().saturating_sub(1));
        if y0 > y1 {
            return None;
        }
        let mut lines = Vec::new();
        for y in y0..=y1 {
            let idx = (y - usable.y) as usize;
            let Some(row_text) = self.home_lines_snapshot.get(idx) else {
                continue;
            };
            let c0 = if y == start.1 {
                start.0.saturating_sub(usable.x) as usize
            } else {
                0
            };
            let c1 = if y == end.1 {
                end.0.saturating_sub(usable.x) as usize
            } else {
                usable.width as usize
            };
            let sliced = render::slice_by_display_cols(row_text, c0, c1);
            lines.push(sliced.trim_end().to_owned());
        }
        let joined = lines.join("\n").trim_matches('\n').to_owned();
        (!joined.is_empty()).then_some(joined)
    }

    fn selected_input_text(&self) -> Option<String> {
        let (a, b) = self.input_selection?;
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        if start >= end || end > self.input.len() {
            return None;
        }
        if !self.input.is_char_boundary(start) || !self.input.is_char_boundary(end) {
            return None;
        }
        if self.shell_focus && self.shell_sensitive {
            return None;
        }
        Some(self.input[start..end].to_owned())
    }

    fn copy_active_selection(&mut self) -> bool {
        let Some(text) = self.selected_text() else {
            return false;
        };
        self.apply_clipboard_copy(&text);
        true
    }

    fn apply_clipboard_copy(&mut self, text: &str) {
        copy_to_clipboard(text);
        self.ctrl_c_count = 0;
        if !self.is_loading {
            self.status = format!("Copied {} chars", text.chars().count());
        }
    }

    fn extend_input_selection(&mut self, action: impl FnOnce(&mut Self)) -> bool {
        let anchor = self.input_selection.map(|(a, _)| a).unwrap_or(self.cursor);
        let prev_cursor = self.cursor;
        let prev_sel = self.input_selection;
        action(self);
        self.input_selection = (anchor != self.cursor).then_some((anchor, self.cursor));
        self.cursor != prev_cursor || self.input_selection != prev_sel
    }

    fn extend_transcript_selection_vertical(&mut self, delta: isize) -> bool {
        if self.last_transcript_rows.is_empty() {
            return false;
        }
        let selectable_indices: Vec<usize> = self
            .last_transcript_rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (r.entry_id.is_some() && !r.is_padding).then_some(i))
            .collect();
        if selectable_indices.is_empty() {
            return false;
        }
        let current_focus_row = self
            .transcript_selection
            .and_then(|sel| render::resolve_transcript_selection(&self.last_transcript_rows, sel))
            .map(|(_, (end_row, _))| end_row)
            .unwrap_or_else(|| *selectable_indices.last().unwrap());
        let pos_in_sel = selectable_indices
            .iter()
            .position(|&i| i >= current_focus_row)
            .unwrap_or(selectable_indices.len().saturating_sub(1));
        let next_pos = if delta < 0 {
            pos_in_sel.saturating_sub(1)
        } else {
            (pos_in_sel + 1).min(selectable_indices.len().saturating_sub(1))
        };
        let next_row_idx = selectable_indices[next_pos];
        let next_row = &self.last_transcript_rows[next_row_idx];
        let anchor = self
            .transcript_selection
            .map(|s| s.anchor)
            .unwrap_or_else(|| {
                let r = &self.last_transcript_rows[current_focus_row];
                render::TranscriptPoint {
                    entry_id: r.entry_id.unwrap(),
                    entry_row: r.entry_row,
                    col: 0,
                }
            });
        let focus = render::TranscriptPoint {
            entry_id: next_row.entry_id.unwrap(),
            entry_row: next_row.entry_row,
            col: next_row.plain_width,
        };
        self.transcript_selection = Some(render::TranscriptSelection { anchor, focus });
        true
    }

    fn clear_input_state(&mut self) {
        self.mention_picker = Default::default();
        self.input.clear();
        self.cursor = 0;
        self.pasted.clear();
        self.input_selection = None;
        self.history_index = None;
        self.history_draft = None;
        self.queue_edit_index = None;
        self.suggestion_selected = 0;
        self.clear_unknown_command_status();
    }

    fn clear_unknown_command_status(&mut self) {
        if self.status.starts_with("Unknown command:") {
            self.status.clear();
        }
    }

    fn delete_input_selection(&mut self) -> bool {
        let Some((a, b)) = self.input_selection.take() else {
            return false;
        };
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        if start >= end || end > self.input.len() {
            return false;
        }
        if !self.input.is_char_boundary(start) || !self.input.is_char_boundary(end) {
            return false;
        }
        self.replace_input_range(start, end, "");
        self.cursor = start;
        self.suggestion_selected = 0;
        true
    }

    fn collapse_or_move(&mut self, delta: isize) -> bool {
        if let Some((a, b)) = self.input_selection.take() {
            let (start, end) = if a <= b { (a, b) } else { (b, a) };
            self.cursor = if delta < 0 { start } else { end };
            return true;
        }
        let prev = self.cursor;
        self.move_cursor(delta);
        self.cursor != prev
    }

    fn move_home(&mut self) {
        let line_start = self.input[..self.cursor]
            .rfind('\n')
            .map_or(0, |idx| idx + 1);
        self.cursor = line_start;
    }

    fn move_end(&mut self) {
        let line_end = self.input[self.cursor..]
            .find('\n')
            .map_or(self.input.len(), |idx| self.cursor + idx);
        self.cursor = line_end;
    }

    fn move_vertical_in_input(&mut self, delta: isize) -> bool {
        let before = &self.input[..self.cursor];
        let cur_line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let col_chars = before[cur_line_start..].chars().count();
        if delta < 0 {
            if cur_line_start == 0 {
                return false;
            }
            let prev_line_end = cur_line_start - 1;
            let prev_line_start = self.input[..prev_line_end].rfind('\n').map_or(0, |i| i + 1);
            let target =
                advance_chars_byte_offset(&self.input[prev_line_start..prev_line_end], col_chars);
            self.cursor = self.snap_cursor_out_of_pasted(prev_line_start + target, -1);
            true
        } else {
            let Some(rel_nl) = self.input[self.cursor..].find('\n') else {
                return false;
            };
            let next_line_start = self.cursor + rel_nl + 1;
            let next_line_end = self.input[next_line_start..]
                .find('\n')
                .map_or(self.input.len(), |i| next_line_start + i);
            let target =
                advance_chars_byte_offset(&self.input[next_line_start..next_line_end], col_chars);
            self.cursor = self.snap_cursor_out_of_pasted(next_line_start + target, 1);
            true
        }
    }

    fn snap_cursor_out_of_pasted(&self, pos: usize, dir: isize) -> usize {
        for &(start, end) in &self.pasted {
            if pos > start && pos < end {
                return if dir < 0 { start } else { end };
            }
        }
        pos
    }

    fn handle_picker_key(&mut self, key: KeyEvent, picker: &mut Picker) -> PickerAction {
        if picker.kind.model_search() {
            return self.model_key(key, picker);
        }
        if picker.kind == PickerKind::Status {
            return self.status_key(key.code, picker);
        }
        if picker.kind == PickerKind::Effort {
            return self.effort_key(key, picker);
        }
        if matches!(
            picker.kind,
            PickerKind::JobOutput | PickerKind::Inspect | PickerKind::Side
        ) {
            let max = picker.options.len().saturating_sub(1);
            picker.selected = match key.code {
                KeyCode::Esc => return PickerAction::Close,
                KeyCode::Up => picker.selected.saturating_sub(1),
                KeyCode::Down => (picker.selected + 1).min(max),
                KeyCode::PageUp => picker.selected.saturating_sub(8),
                KeyCode::PageDown => (picker.selected + 8).min(max),
                KeyCode::End => max,
                KeyCode::Home => 0,
                KeyCode::Left | KeyCode::Right => {
                    let n = picker.query.parse::<usize>().unwrap_or(0);
                    picker.query = if key.code == KeyCode::Left {
                        n.saturating_sub(12)
                    } else {
                        (n + 12).min(512 * 1024)
                    }
                    .to_string();
                    picker.selected
                }
                _ => picker.selected,
            };
            return PickerAction::Keep;
        }
        if let Some(action) = self.plugin_key(picker, key) {
            return action;
        }
        if picker.kind == PickerKind::Commands {
            match key.code {
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    picker.query.clear()
                }
                KeyCode::Backspace => {
                    picker.query.pop();
                }
                KeyCode::Char(c)
                    if key
                        .modifiers
                        .intersection(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        .is_empty()
                        && picker.query.len() < 96 =>
                {
                    picker.query.push(c)
                }
                _ => return self.navigate_picker(key, picker),
            }
            picker.filter_commands();
            return PickerAction::Keep;
        }
        self.navigate_picker(key, picker)
    }
    fn navigate_picker(&mut self, key: KeyEvent, picker: &mut Picker) -> PickerAction {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('u') {
            picker.query.clear();
            return PickerAction::Keep;
        }
        if key.code == KeyCode::Esc {
            if picker.kind == PickerKind::Question {
                self.pending_question_reply = None;
                self.question = None;
                self.multi_selected.clear();
            }
            if picker.kind == PickerKind::Theme {
                if let Some(previous) = self.theme_before_picker.take() {
                    self.theme_name = previous;
                }
                PickerAction::Close
            } else {
                PickerAction::Close
            }
        } else if picker.kind == PickerKind::Theme && key.code == KeyCode::Tab {
            self.theme_scope_session = !self.theme_scope_session;
            PickerAction::Keep
        } else if key.modifiers.contains(KeyModifiers::CONTROL)
            && key.code == KeyCode::Char('p')
            && matches!(picker.kind, PickerKind::Skills | PickerKind::Mcp)
        {
            PickerAction::Select(
                picker
                    .options
                    .get(picker.selected)
                    .cloned()
                    .unwrap_or_default(),
            )
        } else {
            let visible = &picker.options;
            if visible.is_empty()
                && (picker.kind != PickerKind::Question
                    || matches!(
                        key.code,
                        KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right
                    ))
            {
                return PickerAction::Keep;
            }
            match key.code {
                KeyCode::Up | KeyCode::Left => {
                    picker.selected = (picker.selected + visible.len() - 1) % visible.len();
                    if picker.kind == PickerKind::Theme
                        && let Some(theme) = visible.get(picker.selected)
                    {
                        self.preview_theme(theme);
                    }
                    PickerAction::Keep
                }
                KeyCode::Down | KeyCode::Right => {
                    picker.selected = (picker.selected + 1) % visible.len();
                    if picker.kind == PickerKind::Theme
                        && let Some(theme) = visible.get(picker.selected)
                    {
                        self.preview_theme(theme);
                    }
                    PickerAction::Keep
                }
                KeyCode::Char(' ')
                    if picker.kind == PickerKind::Question
                        && picker.multi_select
                        && picker.query.is_empty() =>
                {
                    if self.multi_selected.contains(&picker.selected) {
                        self.multi_selected
                            .retain(|index| *index != picker.selected);
                    } else {
                        self.multi_selected.push(picker.selected);
                    }
                    PickerAction::Keep
                }
                KeyCode::Char(ch)
                    if picker.kind == PickerKind::Question
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    if !self.question.as_ref().is_some_and(|q| q.confirmation)
                        && picker.query.len() + ch.len_utf8() <= MAX_INPUT_BYTES
                    {
                        picker.query.push(ch)
                    }
                    PickerAction::Keep
                }
                KeyCode::Backspace if picker.kind == PickerKind::Question => {
                    picker.query.pop();
                    PickerAction::Keep
                }
                KeyCode::Enter => {
                    if self
                        .picker_ignore_enter_until
                        .is_some_and(|until| Instant::now() < until)
                    {
                        return PickerAction::Keep;
                    }
                    if picker.kind == PickerKind::Question {
                        let selected = if self.question.as_ref().is_some_and(|q| q.confirmation) {
                            Value::Bool(picker.selected == 1)
                        } else if picker.multi_select {
                            let mut list = self
                                .multi_selected
                                .iter()
                                .filter_map(|i| visible.get(*i))
                                .cloned()
                                .collect::<Vec<_>>();
                            if !picker.query.trim().is_empty() {
                                list.push(picker.query.clone());
                            }
                            if list.is_empty() {
                                return PickerAction::Keep;
                            }
                            json!(list)
                        } else if !picker.query.trim().is_empty() {
                            Value::String(std::mem::take(&mut picker.query))
                        } else if let Some(option) = visible.get(picker.selected) {
                            Value::String(option.clone())
                        } else {
                            return PickerAction::Keep;
                        };
                        if let Some(reply) = self.pending_question_reply.take() {
                            let _ = reply.send(selected);
                        }
                        self.question = None;
                        self.multi_selected.clear();
                        PickerAction::Close
                    } else {
                        PickerAction::Select(visible[picker.selected].clone())
                    }
                }
                _ => PickerAction::Keep,
            }
        }
    }

    fn handle_shell_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.shell_focus = false,
            KeyCode::Enter => {
                if let Some(sender) = &self.shell_input {
                    let _ = sender.try_send(format!("{}\n", self.input));
                }
                self.clear_input_state();
            }
            KeyCode::Backspace => {
                self.backspace();
            }
            KeyCode::Delete => {
                self.delete_forward();
            }
            KeyCode::Left => self.move_cursor(-1),
            KeyCode::Right => self.move_cursor(1),
            KeyCode::Char(ch)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                self.insert_text(&ch.to_string(), false);
            }
            _ => {}
        }
    }

    fn resolve_permission(&mut self, allowed: bool) {
        if let Some(reply) = self.permission_reply.take() {
            let _ = reply.send(allowed);
        }
        self.pending_permission = None;
        self.permission_preview = None;
        self.status = if allowed {
            "Permission approved"
        } else {
            "Permission denied"
        }
        .into();
    }

    fn submit(&mut self, input: String) {
        self.history_index = None;
        self.history_draft = None;
        let input = productivity::separate_attached_path(input.trim().to_owned());
        if input.is_empty() {
            return;
        }
        self.transcript_scroll = 0;
        if self.pending_permission.is_some() {
            // Only direct key events can approve a tool. Never interpret a queued prompt as consent.
            return;
        }
        if let Some(index) = self.queue_edit_index.take() {
            if !matches!(dispatch_slash(&input), SlashResult::NotACommand) {
                self.queue_edit_index = Some(index);
                self.input = input;
                self.cursor = self.input.len();
                self.status = "Queue messages only · Esc to keep the original".into();
                return;
            }
            if let Some(message) = self.queued.get_mut(index) {
                *message = input;
                self.status = "Queued message replaced".into();
            } else {
                self.push_error("That queued message no longer exists.".into());
            }
            return;
        }
        match dispatch_slash(&input) {
            SlashResult::Handled => {
                if self.handle_command(&input) {
                    return;
                }
            }
            SlashResult::Unknown(cmd) => {
                self.status = format!("Unknown command: /{cmd} · Tab to complete");
                return;
            }
            SlashResult::NotACommand => {}
        }
        if self.is_loading {
            if self.queued.len() < 32 {
                self.queued.push_back(input);
                self.followups.store(true, Ordering::Release);
            } else {
                self.input = input;
                self.cursor = self.input.len();
                self.push_info("Queue full (32) · draft kept · /queue to manage".into());
            }
            return;
        }
        if self.model.is_empty()
            || !settings::supported_source(&self.model)
            || (self.model.starts_with("custom/") || self.model.ends_with("-free"))
                && !get_models().contains(&self.model)
        {
            self.push_error("Choose an installed model with /models before sending.".into());
            self.input = input;
            self.cursor = self.input.len();
            return;
        }
        if self.validation.is_some() {
            self.input = input;
            self.cursor = self.input.len();
            self.status = "Finish the model check or press Esc to cancel".into();
            return;
        }
        if self.require_login(&input) {
            return;
        }
        if !self.recommend(&input) {
            self.submit_without_recommendation(input)
        }
    }
    fn record_prompt(&mut self, input: String) {
        self.input_history.push(input.clone());
        if self.input_history.len() > 1_000 {
            self.input_history.drain(..self.input_history.len() - 1_000);
        }
        if let Err(error) = session::save_prompt_history(&self.input_history) {
            self.push_error(format!("Prompt history save failed: {error}"));
        }
        self.history.push(json!({"role":"user", "content":input}));
        let username = self.username.clone();
        self.push_message(DisplayMessage::new(MessageRole::User, username, input));
    }

    fn submit_without_recommendation(&mut self, input: String) {
        if let Err(error) = self.shared.begin(&self.session_id) {
            self.input = input;
            self.cursor = self.input.len();
            self.push_error(error);
            return;
        }
        self.record_prompt(input);
        self.launch_recorded_turn();
    }

    fn edit_turn(&mut self, id: u64, input: String) -> Result<(), String> {
        if self.is_loading
            || !self.queued.is_empty()
            || self.validation.is_some()
            || self.pending_permission.is_some()
            || input.trim_start().starts_with('/')
            || self.model.is_empty()
            || !get_models().contains(&self.model)
        {
            return Err("Finish the active task and select a model before editing.".into());
        }
        let index = self
            .messages
            .iter()
            .position(|m| m.id == id && m.role == MessageRole::User)
            .ok_or("That message is no longer visible.")?;
        let offset = self.messages[index + 1..]
            .iter()
            .filter(|m| m.role == MessageRole::User)
            .count();
        let (cut, old) = self
            .history
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, m)| m["role"] == "user" && !session::internal(m))
            .nth(offset)
            .ok_or("This message was compacted. Restore its checkpoint before editing.")?;
        if old["content"] != self.messages[index].text {
            return Err("Conversation changed. Reopen the message.".into());
        }
        self.shared.begin(&self.session_id)?;
        if let Err(e) = self.checkpoint_history(self.history.clone()) {
            self.shared.finish();
            return Err(e);
        }
        // Regenerate only from the selected turn. The original remains recoverable.
        self.history.truncate(cut);
        self.history.push(json!({"role":"user","content":input}));
        for m in self.messages.drain(index + 1..) {
            self.activity.groups.remove(&m.id);
            self.compactions.remove(&m.id);
        }
        self.messages[index].text = input;
        self.messages[index].revision += 1;
        self.activity.dirty();
        self.render_cache.retain_messages(&self.messages);
        self.launch_recorded_turn();
        Ok(())
    }

    fn launch_recorded_turn(&mut self) {
        self.queue_paused = false;
        self.is_loading = true;
        self.working_since = Some(Instant::now());
        self.run_started = Instant::now();
        self.metrics.first_text = None;
        self.metrics.failed = false;
        self.last_run_label.clear();
        self.status = if self.plan_mode {
            "Planning…".into()
        } else {
            "Waiting for model".into()
        };
        self.streaming.clear();
        self.activity.visible.clear();
        self.streaming_revision = self.streaming_revision.wrapping_add(1);
        self.update_context_percent();
        self.persist_session();
        let cancellation = CancellationToken::new();
        self.cancellation = Some(cancellation.clone());
        let sender = self.events_tx.clone();
        let model = self.model.clone();
        let history = self.history.clone();
        let mut settings = self.request_settings();
        settings["accessMode"] = json!(self.access_mode().key());
        let cwd = self.cwd.clone();
        let username = self.username.clone();
        let plan_mode = self.plan_mode;
        let goal = if self.running_goal {
            self.goal.clone()
        } else {
            None
        };
        self.followups = Arc::new(AtomicBool::new(!self.queued.is_empty()));
        let followups = self.followups.clone();
        let pause = self.pause_tx.subscribe();
        let native_cards = self.native_cards;
        self.turn = Some(tokio::spawn(async move {
            chat::run_turn(chat::ChatTurnRequest {
                native_cards,
                pause,
                followups,
                goal,
                model,
                history,
                settings,
                cwd,
                username,
                sender,
                cancellation,
                plan_mode,
            })
            .await;
        }));
    }

    fn new_chat(&mut self) {
        if self.is_loading || self.side.active() || !self.queued.is_empty() {
            self.status = "Finish or cancel pending requests before starting a new chat.".into();
            return;
        }
        // Save while the old ID still owns its history. Empty chats stay
        // in memory until the first user message or task.
        self.persist_session();
        if self.session_save_failed {
            return;
        }
        self.clear_input_state();
        self.last_run_label.clear();
        self.transcript_drag_anchor = None;
        self.home_drag_anchor = None;
        self.metrics.reset_connection();
        self.compactions.clear();
        self.messages.clear();
        self.activity = activity::History::default();
        self.history.clear();
        self.streaming.clear();
        self.activity.visible.clear();
        self.streaming_revision = self.streaming_revision.wrapping_add(1);
        self.transcript_selection = None;
        self.home_selection = None;
        self.last_transcript_rows.clear();
        self.last_transcript_max_scroll = 0;
        self.transcript_scroll = 0;
        self.render_cache.clear_messages();
        self.session_id = session::create_id();
        self.shared.observe(&self.session_id);
        self.session_effort.clear();
        self.session_title = None;
        self.tasks = Default::default();
        self.goal = None;
        self.side = Default::default();
        self.workers.clear();
        self.usage = Default::default();
        self.metrics.recent_tokens.clear();
        self.update_context_percent();
        self.status = "New chat · /convo to resume a saved chat".into();
    }

    fn handle_command(&mut self, input: &str) -> bool {
        let mut parts = input.trim().splitn(2, char::is_whitespace);
        let command = parts.next().unwrap_or("").to_ascii_lowercase();
        let argument = parts.next().unwrap_or("").trim();
        if self.read_only() && matches!(command.as_str(), "/init" | "/verify") {
            self.push_error(
                "Read only · /init and /verify require Agent mode with write access.".into(),
            );
            return true;
        }
        match command.as_str() {
            "/pause" | "/resume" => {
                self.pause(command == "/pause");
                true
            }
            "/retry" => {
                if self.is_loading {
                    self.status = "Stop the current task first".into();
                } else if let Some(text) = session_user_prompts(&self.history).pop() {
                    self.input = text;
                    self.cursor = self.input.len();
                    self.status = "Review the prompt before resubmitting".into();
                } else {
                    self.status = "No previous prompt".into();
                }
                true
            }
            "/remote" => {
                self.remote_command(argument);
                true
            }
            "/update" => {
                let action = if argument.is_empty() {
                    "status"
                } else {
                    argument
                }
                .to_owned();
                let tx = self.events_tx.clone();
                tokio::spawn(async move {
                    let result = exoflow_updater::cli(config_dir(), &action).await;
                    let _ = tx.send(match result {
                        Ok(info) => ChatEvent::Info(info),
                        Err(reason) => ChatEvent::Error(reason),
                    });
                });
                self.status = "Update request started".into();
                true
            }
            "/quit" | "/exit" => {
                self.persist_session();
                self.should_quit = true;
                true
            }
            "/copy" => {
                self.native_selection = true;
                true
            }
            "/help" | "/?" => {
                self.open_command_picker();
                if let Some(p) = self.picker.as_mut() {
                    p.query = argument.into();
                    p.filter_commands();
                }
                true
            }
            "/mode" => {
                self.change_mode(argument);
                true
            }
            "/new" | "/clear" | "/cls" => {
                self.new_chat();
                true
            }
            "/theme" => {
                if argument.is_empty() {
                    self.open_theme_picker();
                } else {
                    self.set_theme(argument);
                }
                true
            }
            "/model" | "/models" => {
                if !self.can_switch_model() {
                    return true;
                }
                if argument == "exollmai" {
                    self.discover_exollmai("");
                } else if let Some(args) = argument.strip_prefix("exollmai ") {
                    self.discover_exollmai(args);
                } else if let Some(args) = argument.strip_prefix("add ") {
                    self.register_model(args);
                } else if argument == "add" {
                    self.model_source("Add model");
                } else if argument.is_empty() {
                    self.open_model_picker();
                } else if argument == "search" {
                    self.open_installed_models("Installed models", "");
                } else if let Some(query) = argument.strip_prefix("search ") {
                    self.open_installed_models("Installed models", query);
                } else if command == "/models" && !get_models().iter().any(|id| id == argument) {
                    self.open_installed_models("Installed models", argument);
                } else {
                    self.select_model(argument.to_owned());
                }
                true
            }
            "/settings" => {
                self.handle_settings_command(argument);
                true
            }
            "/tasks" => {
                self.tasks_command(argument);
                true
            }
            "/subagents" | "/subagent" => {
                self.handle_subagents_command(argument);
                true
            }
            "/status" | "/usage" => {
                self.open_status(command == "/usage");
                true
            }
            "/chat" | "/stats" | "/health" | "/doctor" => {
                self.push_info(self.report(&command));
                true
            }
            "/init" => {
                self.init_project(argument);
                true
            }
            "/rename" | "/checkpoint" | "/export" | "/restore" => {
                if self.is_loading {
                    self.push_error("Finish or cancel the active request first.".into());
                    return true;
                }
                if command == "/restore" {
                    if let Some(snapshot) = session::checkpoint(argument) {
                        let _guard = match self.shared.write_guard(&snapshot.id) {
                            Ok(guard) => guard,
                            Err(error) => {
                                self.push_error(error);
                                return true;
                            }
                        };
                        match session::save(&snapshot) {
                            Ok(()) => self.load_selected_session(&snapshot.id),
                            Err(e) => self.push_error(e.to_string()),
                        }
                    } else {
                        self.push_error("Use /restore <checkpoint ID>.".into())
                    }
                    return true;
                }
                if self.history.is_empty() && self.tasks.is_empty() {
                    self.push_error("Start a conversation first.".into());
                    return true;
                }
                if command == "/rename" {
                    if argument.is_empty()
                        || argument.chars().any(char::is_control)
                        || argument.chars().count() > 120
                    {
                        self.push_error("Use /rename <title> (1–120 characters).".into());
                        return true;
                    }
                    self.session_title = Some(argument.into());
                    self.persist_session();
                    self.push_info(format!("Conversation title: {argument}"));
                    return true;
                }
                let mut snapshot = session::session_from(
                    self.session_id.clone(),
                    &self.model,
                    &self.cwd,
                    self.history.clone(),
                );
                snapshot.compaction = self.latest_compaction();
                snapshot.tokens = self.usage.total;
                snapshot.tasks = self.tasks.clone();
                snapshot.goal = self.goal.clone();
                snapshot.usage = self.usage;
                if let Some(title) = &self.session_title {
                    snapshot.title = title.clone()
                }
                match session::snapshot(&snapshot, command == "/checkpoint") {
                    Ok(path) => self.push_info(format!(
                        "Saved {}{}",
                        path.display(),
                        if command == "/checkpoint" {
                            format!(
                                "\n/restore {}",
                                path.file_stem().unwrap_or_default().to_string_lossy()
                            )
                        } else {
                            String::new()
                        }
                    )),
                    Err(e) => self.push_error(e.to_string()),
                }
                true
            }
            "/diff" => {
                self.diff(None);
                true
            }
            "/reset" => {
                self.request_reset();
                true
            }
            "/verify" => {
                self.start_verification();
                true
            }
            "/access" => {
                self.access_command(argument);
                true
            }
            "/thinking" | "/think" => {
                self.thinking_command(argument);
                true
            }
            "/effort" => {
                self.effort_command(argument);
                true
            }
            "/compact" => {
                self.manual_compact();
                true
            }
            "/context" => {
                if ["auto", "low", "medium", "high"]
                    .contains(&argument.to_ascii_lowercase().as_str())
                {
                    self.context_level = argument.to_ascii_lowercase();
                    self.set_setting("contextLimit", Value::String(self.context_level.clone()));
                    self.update_context_percent();
                    self.push_info(format!("Context budget set to {}.", self.context_level));
                } else if argument.is_empty() {
                    self.open_picker(
                        PickerKind::Context,
                        self.context_heading(&context::Budget::new(&self.model, &self.settings, 0)),
                        vec![
                            "Auto · adjust to model and tools".into(),
                            "Low · about 6k tokens".into(),
                            "Medium · about 12k tokens".into(),
                            "High · about 18k tokens".into(),
                        ],
                        false,
                    );
                } else {
                    self.push_error(
                        "Use /context auto, /context low, /context medium, or /context high."
                            .into(),
                    );
                }
                true
            }
            "/convo" | "/session" | "/sessions" | "/search" => {
                self.find_sessions(argument);
                true
            }
            "/queue" | "/q" => {
                self.open_queue();
                true
            }
            "/raw" => {
                self.raw();
                true
            }
            "/ide" => {
                self.ide(argument);
                true
            }
            "/goal" => {
                if self.read_only() && !matches!(argument, "" | "cancel") {
                    self.push_error(
                        "Switch to Agent mode with write access before starting a goal.".into(),
                    );
                } else {
                    self.goal_command(argument);
                }
                true
            }
            "/btw" => {
                self.side_command(argument);
                true
            }
            "/cshell" => {
                self.jobs_command(argument);
                true
            }
            "/plugins" => {
                self.plugins_command(argument);
                true
            }
            "/skills" | "/skill" => {
                self.handle_skills_command(argument);
                true
            }
            _ => false,
        }
    }

    fn handle_picker_select(&mut self, selected: String) {
        let Some(picker) = self.picker.take() else {
            return;
        };
        match picker.kind {
            PickerKind::Commands => self.submit(selected),
            PickerKind::ExoLocation => {
                if selected == "Local instance" {
                    self.discover_exollmai("")
                } else if selected != "Hosted instance" {
                    self.discover_exollmai(&selected)
                } else {
                    self.input = "/models exollmai ".into();
                    self.cursor = self.input.len();
                    self.status =
                        "Enter hosted HTTPS base URL and optional EXOFLOW_KEY variable name".into();
                }
            }
            PickerKind::Discovered | PickerKind::Models => self.choose_model(picker.kind, selected),
            PickerKind::ModelSource => self.model_source(&selected),
            PickerKind::Theme => self.set_theme(&selected),
            PickerKind::Effort => self.effort_command(&selected),
            PickerKind::Thinking => self.thinking_command(&selected),
            PickerKind::Context => {
                self.context_level = selected
                    .split('·')
                    .next()
                    .unwrap_or("Medium")
                    .trim()
                    .to_ascii_lowercase();
                self.set_setting("contextLimit", Value::String(self.context_level.clone()));
                self.update_context_percent();
            }
            PickerKind::Access => self.access_command(&selected),
            PickerKind::FullAccessConfirm => {
                if selected == "Allow full access" && self.native_cards && !self.is_loading {
                    self.apply_access(access::Mode::Full);
                }
            }
            PickerKind::Changes => self.diff(Some(selected)),
            PickerKind::Sessions => self.load_selected_session(&selected),
            PickerKind::Reset => {
                if selected == "Reset everything" {
                    self.confirm_reset()
                }
            }
            PickerKind::Plugins | PickerKind::Market | PickerKind::Mcp | PickerKind::Skills => {
                self.plugin_select(picker)
            }
            PickerKind::PluginAction => self.plugin_action(&selected),
            PickerKind::Recommend => self.recommendation_answer(Some(&selected)),
            PickerKind::PluginConfirm => self.apply_plugin(&selected),
            PickerKind::Jobs => {
                if let Some(id) = selected
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.trim_start_matches('#').parse().ok())
                {
                    self.show_job(id, None)
                }
            }
            PickerKind::JobStart => self.start_job(&selected),
            PickerKind::Tasks => self.task_actions(&selected),
            PickerKind::TaskAction => self.tasks_command(&selected),
            PickerKind::Agents => self.inspect_agent(&selected),
            PickerKind::Inspect | PickerKind::JobOutput | PickerKind::Side | PickerKind::Status => {
            }
            PickerKind::Queue => self.select_queue(&selected),
            PickerKind::Question => {}
        }
    }

    fn open_picker(
        &mut self,
        kind: PickerKind,
        title: impl Into<String>,
        options: Vec<String>,
        multi: bool,
    ) {
        let title = title.into();
        if options.is_empty() && kind != PickerKind::Question && plugins::tab(kind).is_none() {
            self.push_info(format!("No options available for {title}."));
            return;
        }
        self.picker = Some(Picker {
            kind,
            title,
            options,
            selected: 0,
            query: String::new(),
            multi_select: multi,
        });
        self.picker_ignore_enter_until = Some(Instant::now() + Duration::from_millis(250));
        self.multi_selected.clear();
    }

    fn open_command_picker(&mut self) {
        self.open_picker(
            PickerKind::Commands,
            "Commands",
            COMMANDS.iter().map(|spec| spec.name.to_owned()).collect(),
            false,
        );
    }

    fn open_model_picker(&mut self) {
        if !self.can_switch_model() {
            return;
        }
        self.open_picker(
            PickerKind::ModelSource,
            "Model source",
            providers::sources(),
            false,
        );
    }

    fn open_theme_picker(&mut self) {
        let themes = [
            "exocore",
            "ansi-dark",
            "atom-one-dark",
            "ayu-dark",
            "default-dark",
            "dracula-dark",
            "github-dark",
            "holiday-dark",
            "shades-of-purple-dark",
            "solarized-dark",
            "tokyo-night-dark",
            "night-owl-dark",
            "monokai-dark",
            "nord-dark",
            "catppuccin-mocha",
            "gruvbox-dark",
            "material-dark",
            "rose-pine-dark",
            "kanagawa-dark",
            "ansi-light",
            "ayu-light",
            "github",
            "solarized-light",
            "quiet-light",
        ];
        let mut choices: Vec<_> = themes.iter().map(|theme| (*theme).to_owned()).collect();
        if let Some(map) = self.settings["customThemes"].as_object() {
            choices.extend(
                map.iter()
                    .filter(|(k, v)| {
                        v.is_object()
                            && k.len() <= 48
                            && k.bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    })
                    .map(|(k, _)| k.clone()),
            );
        }
        self.theme_before_picker = Some(self.theme_name.clone());
        self.open_picker(PickerKind::Theme, "Theme", choices, false);
        if let Some(picker) = self.picker.as_mut() {
            picker.selected = picker
                .options
                .iter()
                .position(|theme| theme == &self.theme_name)
                .unwrap_or(0);
        }
    }

    fn open_sessions(&mut self) {
        self.find_sessions("");
    }
    fn find_sessions(&mut self, query: &str) {
        let query = query.to_lowercase();
        let options = session::search(&query)
            .into_iter()
            .map(|saved| format!("{} · {} · {}", saved.id, saved.title, saved.updated_at))
            .collect();
        self.open_picker(PickerKind::Sessions, "Sessions", options, false);
    }

    fn queue_ready(&self) -> bool {
        !self.queue_paused
            && self.queue_edit_index.is_none()
            && !self.side.active()
            && self.mcp_prompt.is_none()
            && self.pending_question_reply.is_none()
            && self.pending_permission.is_none()
            && self.picker.is_none()
            && self.exo_login.is_none()
            && !self.should_quit
    }

    fn take_followup(&mut self, reply: tokio::sync::oneshot::Sender<Option<String>>) {
        if self.is_loading
            && self.queue_ready()
            && self.next_plan_mode.is_none()
            && self
                .cancellation
                .as_ref()
                .is_some_and(|token| !token.is_cancelled())
            && let Some(message) = self.queued.front()
            && !message.contains(['@', '#'])
            && !message.starts_with('/')
            && folder::named(message, &self.cwd).is_none()
            && folder::target(message, &self.cwd, None).is_none()
        {
            if reply.send(Some(message.clone())).is_ok() {
                let message = self.queued.pop_front().unwrap();
                self.record_prompt(message);
                self.update_context_percent();
                self.persist_session();
            }
        } else {
            let _ = reply.send(None);
        }
        self.followups
            .store(!self.queued.is_empty(), Ordering::Release);
    }

    fn open_queue(&mut self) {
        if self.queue_edit_index.is_some() {
            self.status = "Finish the current queue edit or press Esc".into();
            return;
        }
        if self.queued.is_empty() {
            self.push_info("Message queue is empty.".into());
            return;
        }
        let mut options = Vec::new();
        for (index, text) in self.queued.iter().enumerate() {
            let preview = compact_text(text, 32);
            let when = if self.is_loading { "next" } else { "now" };
            options.push(format!("[Send {when}] #{}: {preview}", index + 1));
            options.push(format!("[Edit] #{}: {preview}", index + 1));
            options.push(format!("[Replace] #{}: {preview}", index + 1));
            options.push(format!("[Delete] #{}: {preview}", index + 1));
        }
        options.push("[Clear Queue]".into());
        self.open_picker(PickerKind::Queue, "Message Queue", options, false);
    }

    fn handle_mcp_prompt(&mut self, value: String) {
        match self.mcp_prompt.take() {
            Some(McpPrompt::ServerName) => {
                let name = value.trim();
                if !plugins::valid_name(name) || name.eq_ignore_ascii_case("exomotion") {
                    self.mcp_prompt = Some(McpPrompt::ServerName);
                    self.push_error(
                        "Choose an unreserved name up to 48 letters, digits, periods, hyphens or underscores.".into(),
                    );
                    return;
                }
                self.mcp_prompt = Some(McpPrompt::ServerConfig {
                    name: name.to_owned(),
                });
                self.status = "Enter JSON with url or command, args and optional env".into();
            }
            Some(McpPrompt::ServerConfig { name }) => {
                let config = match serde_json::from_str::<McpServerConfig>(&value) {
                    Ok(config) if config.validate().is_ok() => config,
                    _ => {
                        self.mcp_prompt = Some(McpPrompt::ServerConfig { name });
                        self.push_error("Invalid MCP config. Provide an HTTPS or loopback URL, or command and string args.".into());
                        return;
                    }
                };
                let serialized = match serde_json::to_value(config) {
                    Ok(value) if value.to_string().len() <= 64 * 1024 => value,
                    _ => {
                        self.mcp_prompt = Some(McpPrompt::ServerConfig { name });
                        self.push_error("MCP config exceeds the 64 KiB limit.".into());
                        return;
                    }
                };
                let mut servers = self
                    .settings
                    .get("mcpServers")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                if servers.contains_key(&name) {
                    self.push_error(format!("MCP server {name} is already configured."));
                    return;
                }
                servers.insert(name.clone(), serialized);
                self.set_setting("mcpServers", Value::Object(servers));
                self.push_info(format!(
                    "Added MCP server {name}. It will ask permission before connecting."
                ));
            }
            None => {}
        }
    }

    fn handle_skills_command(&mut self, argument: &str) {
        let argument = argument.trim();
        if argument.is_empty() {
            self.plugin_menu(PickerKind::Skills, "");
            return;
        }
        let mut parts = argument.splitn(2, char::is_whitespace);
        let first = parts.next().unwrap_or("");
        let remainder = parts.next().unwrap_or("").trim();
        match first.to_ascii_lowercase().as_str() {
            "list" => {
                let lines = self
                    .skill_files()
                    .into_iter()
                    .map(|(name, active, project)| {
                        format!(
                            "[{}] {} ({})",
                            if active { "x" } else { " " },
                            name,
                            if project { "project" } else { "global" }
                        )
                    })
                    .collect::<Vec<_>>();
                self.push_info(if lines.is_empty() {
                    "No skills installed.".into()
                } else {
                    lines.join("\n")
                });
            }
            "delete" | "remove" | "rm" => {
                if remainder.is_empty() {
                    self.push_error("Usage: /skills delete <filename>".into());
                } else {
                    self.confirm_plugin(plugins::Pending::Delete(remainder.into()));
                }
            }
            "install" | "update" | "add" => {
                if remainder.is_empty() {
                    self.push_error(
                        "Usage: /skills install <https URL or local Markdown path>".into(),
                    );
                } else {
                    self.confirm_plugin(plugins::Pending::Skill(remainder.into()));
                }
            }
            _ => self.confirm_plugin(plugins::Pending::Skill(argument.into())),
        }
    }

    fn install_skill(&mut self, source: &str) {
        if source.starts_with("http://") {
            self.push_error("Skill downloads require an https URL.".into());
            return;
        }
        if source.starts_with("https://") {
            let cwd = self.cwd.clone();
            let sender = self.events_tx.clone();
            let source = source.to_owned();
            self.status = "Downloading project skill…".into();
            tokio::spawn(async move {
                let result = download_skill(&source, &cwd).await;
                let _ = sender.send(ChatEvent::Info(result));
            });
            return;
        }
        let source_path = PathBuf::from(source);
        let Ok(metadata) = fs::symlink_metadata(&source_path) else {
            self.push_error("Skill file could not be read.".into());
            return;
        };
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() > MAX_SKILL_BYTES as u64
        {
            self.push_error(
                "Skill source must be a regular Markdown file no larger than 512 KiB.".into(),
            );
            return;
        }
        if source_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("md"))
        {
            self.push_error("Skill source must have a .md extension.".into());
            return;
        }
        let Ok(content) = fs::read(&source_path) else {
            self.push_error("Skill file could not be read.".into());
            return;
        };
        let Some(filename) = skill_filename(
            source_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("skill.md"),
        ) else {
            self.push_error("Skill filename is invalid.".into());
            return;
        };
        match write_project_skill(&self.cwd, &filename, &content) {
            Ok(()) => self.push_info(format!(
                "Installed project skill: {}",
                project_skills(&self.cwd).join(filename).display()
            )),
            Err(error) => self.push_error(format!("Failed to install skill: {error}")),
        }
    }

    fn delete_skill(&mut self, filename: &str) {
        if filename.is_empty()
            || filename.contains(['/', '\\'])
            || filename == "."
            || filename == ".."
        {
            self.push_error("Use a skill filename without directory components.".into());
            return;
        }
        let directory = project_skills(&self.cwd);
        let path = directory.join(filename);
        let deleted = path.extension().is_some_and(|e| e == "md")
            && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
            && path.canonicalize().is_ok_and(|v| {
                config_dir()
                    .canonicalize()
                    .is_ok_and(|root| v.starts_with(root))
            })
            && fs::remove_file(path).is_ok();
        if deleted {
            let mut disabled = self
                .settings
                .get("disabledSkills")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            disabled.retain(|item| item.as_str() != Some(filename));
            self.set_setting("disabledSkills", Value::Array(disabled));
            self.push_info(format!("Deleted project skill: {filename}"));
        } else {
            self.push_error(format!(
                "No managed copy of {filename}. Workspace files are read-only here."
            ));
        }
    }

    fn select_queue(&mut self, value: &str) {
        if value == "[Clear Queue]" {
            self.queued.clear();
            return;
        }
        let action = value
            .split(']')
            .next()
            .unwrap_or_default()
            .trim_start_matches('[');
        let Some(number) = value
            .split('#')
            .nth(1)
            .and_then(|part| part.split(':').next())
            .and_then(|number| number.parse::<usize>().ok())
        else {
            return;
        };
        if number == 0 || number > self.queued.len() {
            return;
        }
        match action {
            "Send now" | "Send next" => {
                if let Some(message) = self.queued.remove(number - 1) {
                    if self.is_loading {
                        self.queued.push_front(message);
                    } else {
                        self.submit(message);
                    }
                }
            }
            "Edit" | "Replace" if !self.input.is_empty() => {
                self.status = "Finish your current draft before editing a queued message".into();
            }
            "Edit" => {
                if let Some(message) = self.queued.remove(number - 1) {
                    self.input = message;
                    self.cursor = self.input.len();
                    self.pasted.clear();
                    self.input_selection = None;
                }
            }
            "Replace" => {
                if let Some(message) = self.queued.get(number - 1) {
                    self.input = message.clone();
                    self.cursor = self.input.len();
                    self.pasted.clear();
                    self.input_selection = None;
                    self.queue_edit_index = Some(number - 1);
                    self.status =
                        "Edit the message, then Enter to replace it in the queue · Esc to cancel"
                            .into();
                }
            }
            "Delete" => {
                self.queued.remove(number - 1);
            }
            _ => {}
        }
    }

    fn restored_workspace(&mut self, saved: &str) {
        // The session may come from a project or Android shared storage.
        // Never treat serialized metadata as permission to open another root.
        if !saved.is_empty() && self.cwd != std::path::Path::new(saved) {
            self.push_info(format!("Saved workspace differs. Tools will stay in {}. To work elsewhere, launch ExoFlow there with --convo {}.",self.cwd.display(),self.session_id));
        }
    }
    fn load_selected_session(&mut self, value: &str) {
        if !self.queued.is_empty() {
            self.push_info("Send or clear /queue before switching conversations.".into());
            return;
        }
        if self.is_loading {
            self.push_error("Finish or cancel the current request first.".into());
            return;
        }
        let id = value.split(" · ").next().unwrap_or(value);
        let Some(saved) = session::load(id) else {
            self.push_error(format!("Session {id} not found."));
            return;
        };
        let switching = self.session_id != saved.id;
        if switching {
            self.session_effort.clear();
            self.side = Default::default();
            self.workers.clear();
        }
        self.session_id = saved.id;
        self.shared.observe(&self.session_id);
        self.session_title = Some(saved.title);
        self.metrics.recent_tokens.clear();
        self.metrics.reset_connection();
        self.model = settings::restored_model(saved.model);
        self.refresh_model_label();
        let previous_workspace = saved.cwd;
        self.tasks = saved.tasks;
        self.goal = saved.goal;
        self.usage = saved.usage;
        self.usage.total = saved.tokens;
        if !switching && self.history == saved.messages {
            // Metadata-only changes such as a rename must preserve the viewport.
            self.update_context_percent();
            return;
        }
        self.history = saved.messages;
        self.transcript_scroll = 0;
        self.transcript_selection = None;
        self.home_selection = None;
        self.last_transcript_rows.clear();
        self.last_transcript_max_scroll = 0;
        self.render_cache.clear_messages();
        self.compactions.clear();
        self.messages.clear();
        self.activity = activity::History::default();
        self.restore_transcript(saved.compaction);
        if self.input_history.is_empty() {
            self.input_history = session_user_prompts(&self.history);
        }
        self.restored_workspace(&previous_workspace);
        if switching {
            self.push_info(format!("Session switched to: {}", self.session_id));
        }
        self.update_context_percent();
    }

    fn preview_theme(&mut self, name: &str) {
        self.theme_name = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    }

    fn set_theme(&mut self, name: &str) {
        self.theme_name = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
        if !self.theme_scope_session {
            self.set_setting("syntaxTheme", Value::String(self.theme_name.clone()));
        }
        self.theme_scope_session = false;
        self.theme_before_picker = None;
    }

    fn input_mapping(&self) -> (String, Vec<usize>) {
        if self.shell_focus && self.shell_sensitive {
            let mut map: Vec<usize> = self.input.char_indices().map(|(b, _)| b).collect();
            map.push(self.input.len());
            let masked = "•".repeat(self.input.chars().count());
            return (masked, map);
        }
        let mut rendered = String::with_capacity(self.input.len());
        let mut map = Vec::with_capacity(self.input.len() + 1);
        let mut pos = 0usize;
        for &(start, end) in &self.pasted {
            if start > end
                || end > self.input.len()
                || start < pos
                || !self.input.is_char_boundary(start)
                || !self.input.is_char_boundary(end)
            {
                continue;
            }
            for (rel_b, ch) in self.input[pos..start].char_indices() {
                map.push(pos + rel_b);
                rendered.push(ch);
            }
            let marker = format!(
                "[Pasted Content {} chars]",
                self.input[start..end].chars().count()
            );
            for (idx, ch) in marker.chars().enumerate() {
                map.push(if idx == 0 { start } else { end });
                rendered.push(ch);
            }
            pos = end;
        }
        for (rel_b, ch) in self.input[pos..].char_indices() {
            map.push(pos + rel_b);
            rendered.push(ch);
        }
        map.push(self.input.len());
        (rendered, map)
    }

    pub fn input_and_cursor_for_render(&self) -> (String, usize) {
        let (rendered, map) = self.input_mapping();
        let target = self.cursor.min(self.input.len());
        let cursor_chars = map
            .iter()
            .position(|&b| b >= target)
            .unwrap_or(map.len() - 1);
        (rendered, cursor_chars)
    }

    pub fn input_selection_char_range(&self) -> Option<(usize, usize)> {
        let (a, b) = self.input_selection?;
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        if start >= end || end > self.input.len() {
            return None;
        }
        let (_, map) = self.input_mapping();
        let c_start = map.iter().position(|&off| off >= start).unwrap_or(0);
        let c_end = map
            .iter()
            .position(|&off| off >= end)
            .unwrap_or(map.len().saturating_sub(1));
        (c_start < c_end).then_some((c_start, c_end))
    }

    fn rendered_char_to_input_byte(&self, char_idx: usize) -> usize {
        let (_, map) = self.input_mapping();
        let clamped = char_idx.min(map.len().saturating_sub(1));
        map.get(clamped).copied().unwrap_or(self.input.len())
    }

    fn set_setting(&mut self, key: &str, value: Value) {
        if !self.settings.is_object() {
            self.settings = Value::Object(Map::new());
        }
        if let Some(object) = self.settings.as_object_mut() {
            object.insert(key.to_owned(), value);
        }
        if matches!(key, "disabledSkills" | "mcpServers" | "disabledMcp") {
            self.refresh_counts();
        }
        if let Err(error) = settings::save(&self.settings) {
            self.status = format!("Settings save failed: {error}");
        }
    }

    fn handle_settings_command(&mut self, argument: &str) {
        let mut parts = argument.split_whitespace();
        let Some(requested_key) = parts.next() else {
            let keys = [
                "accessMode",
                "autoWebSearch",
                "showTokens",
                "mascot",
                "reducedMotion",
                "animationSpeed",
                "retentionDays",
                "contextLimit",
                "model",
                "syntaxTheme",
                "highlightColor",
                "webServerPort",
                "exocoreApiKey",
                "subagentCount",
                "subagentEnabled",
            ];
            let rows = keys
                .iter()
                .map(|key| {
                    if *key == "accessMode" {
                        return format!("{key:<22} {}", self.access_mode().label());
                    }
                    let value = self.settings.get(*key).unwrap_or(&Value::Null);
                    format!("{key:<22} {}", settings::display_value(key, value))
                })
                .collect::<Vec<_>>()
                .join("\n");
            self.push_info(format!(
                "Settings\n{rows}\n\nTool history · F6 or Ctrl+O\n/settings tools.mouse_interaction on|off\n/settings tools.syntax_highlighting on|off\n\nUsage: /settings <key> <value> (API keys are masked)"
            ));
            return;
        };
        if requested_key.contains('.') && self.tool_setting(requested_key, parts.clone().next()) {
            return;
        }
        let Some(key) = settings_key(requested_key) else {
            self.push_error(format!("Unknown setting: {requested_key}"));
            return;
        };
        let value = parts.collect::<Vec<_>>().join(" ");
        if matches!(key, "alwaysAllowAccess" | "accessMode") {
            self.access_command(&value);
            return;
        }
        if value.is_empty() {
            if let Some(current) = self.settings.get(key).and_then(Value::as_bool) {
                let updated = Value::Bool(!current);
                self.set_setting(key, updated.clone());
                self.push_info(format!(
                    "Updated {key}: {}.",
                    settings::display_value(key, &updated)
                ));
                return;
            }
            let current = self.settings.get(key).unwrap_or(&Value::Null);
            self.push_info(format!("{key}: {}", settings::display_value(key, current)));
            return;
        }
        let parsed = match key {
            "retentionDays" => match value.parse::<u64>() {
                Ok(n @ 0..=36500) => json!(n),
                _ => {
                    self.push_error("Use a number of days, or 0 to retain all sessions.".into());
                    return;
                }
            },
            "animationSpeed" => match value.parse::<u64>() {
                Ok(n @ 25..=300) => json!(n),
                _ => {
                    self.push_error("Use 25–300 percent.".into());
                    return;
                }
            },
            "mascot" => match value.to_ascii_lowercase().as_str() {
                m @ ("hd" | "standard" | "compact" | "minimal" | "off") => json!(m),
                _ => {
                    self.push_error("Use hd, standard, compact, minimal or off.".into());
                    return;
                }
            },
            "reducedMotion" | "autoWebSearch" | "showTokens" | "subagentEnabled" => {
                match value.to_ascii_lowercase().as_str() {
                    "on" | "true" | "1" => Value::Bool(true),
                    "off" | "false" | "0" => Value::Bool(false),
                    _ => {
                        self.push_error(format!("Use on or off for {key}."));
                        return;
                    }
                }
            }
            "contextLimit"
                if ["auto", "low", "medium", "high"]
                    .contains(&value.to_ascii_lowercase().as_str()) =>
            {
                Value::String(value.to_ascii_lowercase())
            }
            "subagentCount" => match value.parse::<i64>() {
                Ok(count) if count >= 0 => json!(subagents::normalize_count(
                    Some(count),
                    subagents::DEFAULT_SUBAGENT_COUNT
                )),
                _ => {
                    self.push_error("Use a non-negative worker count.".into());
                    return;
                }
            },
            "webServerPort" => match value.parse::<u16>() {
                Ok(port) if port > 0 => json!(port),
                _ => {
                    self.push_error("Port must be between 1 and 65535.".into());
                    return;
                }
            },
            "highlightColor"
                if [
                    "orange", "theme", "cyan", "green", "red", "yellow", "purple", "blue",
                ]
                .contains(&value.to_ascii_lowercase().as_str())
                    || valid_hex_color(&value) =>
            {
                Value::String(value.to_ascii_lowercase())
            }
            "syntaxTheme" if value.len() <= 64 => {
                Value::String(value.to_ascii_lowercase().replace([' ', '_'], "-"))
            }
            "model" => {
                self.select_model(value);
                return;
            }
            "exocoreApiKey" if value.len() <= 4096 => Value::String(value),
            "contextLimit" => {
                self.push_error("Use auto, low, medium, or high for contextLimit.".into());
                return;
            }
            "highlightColor" => {
                self.push_error("Use a supported color preset or #RRGGBB.".into());
                return;
            }
            _ => {
                self.push_error(format!("Invalid value for {key}."));
                return;
            }
        };
        if key == "syntaxTheme" {
            self.theme_name = parsed.as_str().unwrap_or("exocore").to_owned();
        }
        self.set_setting(key, parsed);
        self.push_info(format!("Updated {key}."));
    }

    fn init_project(&mut self, argument: &str) {
        if !argument.is_empty()
            && !["p", "project"].contains(&argument.to_ascii_lowercase().as_str())
        {
            self.push_error("Usage: /init p".into());
            return;
        }
        let path = self.cwd.join("exocode.md");
        if path.exists() {
            self.push_info(format!(
                "Project context already exists: {}",
                path.display()
            ));
            return;
        }
        let template = "# ExoFlow Project Context\n\n## Project\n- Purpose:\n- Stack:\n- Entry points:\n\n## Commands\n- Install:\n- Run:\n- Test:\n\n## Notes\n-\n";
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| file.write_all(template.as_bytes()))
        {
            Ok(()) => self.push_info(format!("Created project context: {}", path.display())),
            Err(error) => self.push_error(format!("Could not create project context: {error}")),
        }
    }

    fn remove_mcp(&mut self, name: &str) {
        if name == "exomotion" && self.settings["mcpServers"][name]["builtin"] == true {
            self.push_info("ExoMotion is built in. Disable it on the MCP tab.".into());
            return;
        }
        if name.is_empty() {
            self.push_error("Use /plugins mcp remove <server-name>".into());
            return;
        }
        let Some(mut servers) = self
            .settings
            .get("mcpServers")
            .and_then(Value::as_object)
            .cloned()
        else {
            self.push_error(format!("MCP server not found: {name}"));
            return;
        };
        if servers.remove(name).is_none() {
            self.push_error(format!("MCP server not found: {name}"));
            return;
        }
        self.set_setting("mcpServers", Value::Object(servers));
        let mut disabled = self
            .settings
            .get("disabledMcp")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        disabled.retain(|item| item.as_str() != Some(name));
        self.set_setting("disabledMcp", Value::Array(disabled));
        self.push_info(format!("Removed MCP server: {name}"));
    }

    fn start_verification(&mut self) {
        if !exoflow_sdk::tools::supports_shell() {
            self.push_error("Local build commands are unavailable on this device.".into());
            return;
        }
        if self.is_loading {
            self.push_info("Wait for the current response before running verification.".into());
            return;
        }
        let cwd = self.cwd.clone();
        let sender = self.events_tx.clone();
        self.status = "Running project verification…".into();
        tokio::spawn(async move {
            let result = verify::run_verification(&cwd).await;
            let _ = sender.send(ChatEvent::Info(verify::format_result(&result)));
        });
    }

    fn persist_session(&mut self) {
        if self.state_reset || (self.history.is_empty() && self.tasks.is_empty()) {
            return;
        }
        let mut session = session::session_from(
            self.session_id.clone(),
            &self.model,
            &self.cwd,
            self.history.clone(),
        );
        if let Some(title) = &self.session_title {
            session.title = title.clone();
        }
        session.compaction = self.latest_compaction();
        session.tokens = self.usage.total;
        session.tasks = self.tasks.clone();
        session.goal = self.goal.clone();
        session.usage = self.usage;
        let _guard = match self.shared.write_guard(&self.session_id) {
            Ok(g) => g,
            Err(reason) => {
                self.status = reason;
                self.session_save_failed = true;
                return;
            }
        };
        if let Err(error) = session::save(&session) {
            self.session_save_failed = true;
            self.status = format!("Session save failed: {error}");
        } else {
            self.shared.observe(&self.session_id);
            self.session_save_failed = false;
            if self.status.starts_with("Session save failed:") {
                self.status.clear();
            }
        }
    }

    fn update_context_percent(&mut self) {
        let budget = context::Budget::new(&self.model, &self.settings, 0);
        let (tokens, percent) = budget.pressure(&self.model, &self.history);
        self.metrics.history_tokens = tokens as u64;
        self.context_percent = percent.min(100) as u16;
    }

    fn refresh_counts(&mut self) {
        self.mention_picker = Default::default();
        self.active_skill_count = self
            .skill_files()
            .iter()
            .filter(|(_, active, _)| *active)
            .count();
        let disabled = self
            .settings
            .get("disabledMcp")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.mcp_count = self
            .settings
            .get("mcpServers")
            .and_then(Value::as_object)
            .map(|servers| {
                servers
                    .keys()
                    .filter(|name| !disabled.iter().any(|item| item.as_str() == Some(name)))
                    .count()
            })
            .unwrap_or(0);
    }

    fn push_info(&mut self, text: String) {
        self.push_message(DisplayMessage::new(MessageRole::Info, String::new(), text));
    }
    fn push_error(&mut self, text: String) {
        self.push_message(DisplayMessage::new(
            MessageRole::Error,
            "Error".into(),
            text,
        ));
    }

    fn replace_input_range(&mut self, start: usize, end: usize, replacement: &str) {
        let removed_len = end.saturating_sub(start);
        let inserted_len = replacement.len();
        let delta = inserted_len as isize - removed_len as isize;
        self.input.replace_range(start..end, replacement);

        let mut updated = Vec::with_capacity(self.pasted.len());
        for (ps, pe) in self.pasted.drain(..) {
            if pe <= start {
                updated.push((ps, pe));
            } else if ps >= end {
                let ns = (ps as isize + delta).max(0) as usize;
                let ne = (pe as isize + delta).max(0) as usize;
                if ne > ns {
                    updated.push((ns, ne));
                }
            }
            // Spans overlapping [start..end) are broken/deleted cleanly.
        }
        self.pasted = updated;
        self.pasted.sort_by_key(|span| span.0);
    }

    fn insert_text(&mut self, text: &str, pasted: bool) {
        if text.is_empty() {
            return;
        }
        let dropped = pasted.then(|| self.spaced_path_paste(text)).flatten();
        let text = dropped.as_deref().unwrap_or(text);
        let had_selection = self.input_selection.is_some();
        let selected_len = self
            .input_selection
            .map(|(a, b)| a.abs_diff(b))
            .unwrap_or(0);
        if self
            .input
            .len()
            .saturating_sub(selected_len)
            .saturating_add(text.len())
            > MAX_INPUT_BYTES
        {
            self.status = "Input is limited to 64 KiB.".into();
            return;
        }
        if had_selection {
            self.delete_input_selection();
        }
        let begin = self.cursor.min(self.input.len());
        self.replace_input_range(begin, begin, text);
        self.cursor = begin + text.len();
        self.suggestion_selected = 0;
        self.clear_unknown_command_status();
        if pasted && (text.len() >= 256 || text.contains('\n')) {
            self.pasted.push((begin, begin + text.len()));
            self.pasted.sort_by_key(|span| span.0);
        }
    }

    fn backspace(&mut self) -> bool {
        if self.delete_input_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        if let Some((start, end)) = self
            .pasted
            .iter()
            .copied()
            .find(|(start, end)| self.cursor > *start && self.cursor <= *end)
        {
            self.replace_input_range(start, end, "");
            self.cursor = start;
            self.suggestion_selected = 0;
            self.clear_unknown_command_status();
            return true;
        }
        let previous = previous_char_boundary(&self.input, self.cursor);
        self.replace_input_range(previous, self.cursor, "");
        self.cursor = previous;
        self.suggestion_selected = 0;
        self.clear_unknown_command_status();
        true
    }

    fn delete_forward(&mut self) -> bool {
        if self.delete_input_selection() {
            return true;
        }
        if self.cursor >= self.input.len() {
            return false;
        }
        if let Some((start, end)) = self
            .pasted
            .iter()
            .copied()
            .find(|(start, end)| self.cursor >= *start && self.cursor < *end)
        {
            self.replace_input_range(start, end, "");
            self.cursor = start;
            self.suggestion_selected = 0;
            self.clear_unknown_command_status();
            return true;
        }
        let next = next_char_boundary(&self.input, self.cursor);
        self.replace_input_range(self.cursor, next, "");
        self.suggestion_selected = 0;
        self.clear_unknown_command_status();
        true
    }

    fn move_cursor(&mut self, delta: isize) {
        if delta < 0 {
            if let Some((start, _)) = self
                .pasted
                .iter()
                .copied()
                .find(|(start, end)| self.cursor > *start && self.cursor <= *end)
            {
                self.cursor = start;
            } else {
                self.cursor = previous_char_boundary(&self.input, self.cursor);
            }
        } else if let Some((_, end)) = self
            .pasted
            .iter()
            .copied()
            .find(|(start, end)| self.cursor >= *start && self.cursor < *end)
        {
            self.cursor = end;
        } else {
            self.cursor = next_char_boundary(&self.input, self.cursor);
        }
    }

    fn navigate_up(&mut self) -> bool {
        self.input_selection = None;
        if self.is_slash_query() {
            self.cycle_suggestion(-1);
            return true;
        }
        let files = self.file_suggestions();
        if !files.is_empty() {
            self.suggestion_selected = (self.suggestion_selected + files.len() - 1) % files.len();
            return true;
        }
        if self.move_vertical_in_input(-1) {
            return true;
        }
        if self.input_history.is_empty() {
            return false;
        }
        if self.history_index.is_none() {
            self.history_draft = Some(self.input.clone());
        }
        let index = self
            .history_index
            .unwrap_or(self.input_history.len())
            .saturating_sub(1);
        self.history_index = Some(index);
        self.input = self.input_history[index].clone();
        self.cursor = self.input.len();
        self.pasted.clear();
        true
    }

    fn navigate_down(&mut self) -> bool {
        self.input_selection = None;
        if self.is_slash_query() {
            self.cycle_suggestion(1);
            return true;
        }
        let files = self.file_suggestions();
        if !files.is_empty() {
            self.suggestion_selected = (self.suggestion_selected + 1) % files.len();
            return true;
        }
        if self.move_vertical_in_input(1) {
            return true;
        }
        let Some(index) = self.history_index else {
            return false;
        };
        if index + 1 >= self.input_history.len() {
            self.history_index = None;
            self.input = self.history_draft.take().unwrap_or_default();
            self.cursor = self.input.len();
            self.pasted.clear();
            self.input_selection = None;
        } else {
            self.history_index = Some(index + 1);
            self.input = self.input_history[index + 1].clone();
            self.cursor = self.input.len();
            self.pasted.clear();
        }
        true
    }

    fn is_slash_query(&self) -> bool {
        self.input.starts_with('/')
            && !self.input.chars().any(char::is_whitespace)
            && !self.input[1..].contains('/')
    }

    fn command_suggestions(&self) -> Vec<&'static CommandSpec> {
        if !self.is_slash_query() {
            return Vec::new();
        }
        let query = self.input.to_ascii_lowercase();
        let mut primary: Vec<&'static CommandSpec> = COMMANDS
            .iter()
            .filter(|spec| spec.name.starts_with(&query))
            .collect();
        if !primary.is_empty() {
            // A full command such as /mode must win over a longer prefix like /model.
            primary.sort_by_key(|spec| spec.name != query);
            return primary;
        }
        COMMANDS
            .iter()
            .filter(|spec| spec.aliases.iter().any(|alias| alias.starts_with(&query)))
            .collect()
    }

    fn cycle_suggestion(&mut self, direction: isize) {
        let suggestions = self.command_suggestions();
        if suggestions.is_empty() {
            self.suggestion_selected = 0;
            return;
        }
        let current = self.suggestion_selected.min(suggestions.len() - 1);
        self.suggestion_selected =
            (current as isize + direction).rem_euclid(suggestions.len() as isize) as usize;
    }

    fn complete_command(&mut self) {
        let suggestions = self.command_suggestions();
        if suggestions.is_empty() {
            return;
        }
        let idx = self.suggestion_selected.min(suggestions.len() - 1);
        let suggestion = suggestions[idx].name;
        self.input = format!("{suggestion} ");
        self.cursor = self.input.len();
        self.pasted.clear();
        self.input_selection = None;
        self.suggestion_selected = 0;
        self.clear_unknown_command_status();
    }

    fn file_suggestions(&mut self) -> Vec<String> {
        let before = &self.input[..self.cursor.min(self.input.len())];
        let Some(at) = before.rfind('#') else {
            return vec![];
        };
        if at > 0 && !before[..at].ends_with(char::is_whitespace) {
            return vec![];
        }
        let query = &before[at + 1..];
        let query = if let Some(s) = query.strip_prefix('"') {
            if s.contains('"') {
                return vec![];
            }
            s
        } else {
            if query.chars().any(char::is_whitespace) {
                return vec![];
            }
            query
        };
        if let Some((cwd, q, results)) = &self.render_cache.file_suggestions
            && cwd == &self.cwd
            && q == query
        {
            return results.clone();
        }
        let results = productivity::suggestions(&self.cwd, query);
        self.render_cache.file_suggestions =
            Some((self.cwd.clone(), query.into(), results.clone()));
        results
    }
    fn complete_file_suggestion(&mut self) {
        let files = self.file_suggestions();
        let Some(path) = files.get(self.suggestion_selected.min(files.len().saturating_sub(1)))
        else {
            return;
        };
        let end = self.cursor.min(self.input.len());
        let Some(at) = self.input[..end].rfind('#') else {
            return;
        };
        let quoted = path.chars().any(char::is_whitespace);
        let dir = path.ends_with('/');
        let closing =
            self.input[at + 1..end].starts_with('"') && self.input[end..].starts_with('"');
        let mut selected = if quoted {
            format!("\"{path}\"")
        } else {
            path.clone()
        };
        if !dir {
            selected.push(' ')
        }
        self.replace_input_range(at + 1, end + usize::from(closing), &selected);
        self.cursor = at + 1 + selected.len() - usize::from(quoted && dir);
        self.input_selection = None;
        self.suggestion_selected = 0;
    }

    fn skill_files(&self) -> Vec<(String, bool, bool)> {
        let mut files = Vec::new();
        let disabled = self
            .settings
            .get("disabledSkills")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let dirs = [
            config_dir().join("skills"),
            project_skills(&self.cwd),
            self.cwd.join("exoflow/skills"),
            self.cwd.join(".exocode/skills"),
            self.cwd.join("skills"),
        ];
        for (index, dir) in dirs.into_iter().enumerate() {
            let project = index > 0;
            if dir.symlink_metadata().is_ok_and(|m| m.is_dir())
                && let Ok(entries) = fs::read_dir(dir)
            {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if entry.file_type().is_ok_and(|kind| kind.is_file())
                        && path.extension().is_some_and(|ext| ext == "md")
                        && let Some(name) = path.file_name().and_then(|name| name.to_str())
                    {
                        let active = !disabled.iter().any(|item| item.as_str() == Some(name));
                        files.push((name.to_owned(), active, project));
                    }
                }
            }
        }
        files.sort_by(|left, right| left.0.cmp(&right.0).then(left.2.cmp(&right.2)));
        files
    }
}

fn display_history_message(message: &Value) -> Option<DisplayMessage> {
    if session::internal(message) {
        return None;
    }
    let role = match message.get("role").and_then(Value::as_str)? {
        "user" => MessageRole::User,
        "assistant" => MessageRole::Assistant,
        _ => return None,
    };
    let text = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    (!text.is_empty()).then_some(DisplayMessage {
        id: 0,
        revision: 0,
        role,
        label: String::new(),
        text,
        expanded: false,
        tool_command: None,
        tool_path: None,
        tool_language: None,
        phase: None,
    })
}

fn session_user_prompts(history: &[Value]) -> Vec<String> {
    history
        .iter()
        .filter(|message| message["role"] == "user" && !session::internal(message))
        .filter_map(|message| {
            message
                .get("content")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect()
}

fn load_input_history() -> Vec<String> {
    let mut history = session::load_prompt_history();
    if history.is_empty() {
        for saved in session::prompt_sessions().into_iter().rev() {
            history.extend(session_user_prompts(&saved.messages));
        }
        if history.len() > 1_000 {
            history.drain(..history.len() - 1_000);
        }
        let _ = session::save_prompt_history(&history);
    }
    history
}

fn rect_contains(rect: ratatui::layout::Rect, x: u16, y: u16) -> bool {
    x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom()
}

fn advance_chars_byte_offset(slice: &str, count: usize) -> usize {
    slice
        .char_indices()
        .nth(count)
        .map_or(slice.len(), |(offset, _)| offset)
}

fn word_byte_bounds(text: &str, byte_idx: usize) -> (usize, usize) {
    let idx = byte_idx.min(text.len());
    let spans: Vec<(usize, usize, char)> = text
        .char_indices()
        .map(|(b, ch)| (b, b + ch.len_utf8(), ch))
        .collect();
    if spans.is_empty() {
        return (0, 0);
    }
    let pos = spans
        .iter()
        .position(|&(s, e, _)| idx >= s && idx < e)
        .unwrap_or(spans.len().saturating_sub(1));
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let target_word = is_word(spans[pos].2);
    let target_ws = spans[pos].2.is_whitespace();
    let matches_class = |c: char| {
        if target_word {
            is_word(c)
        } else if target_ws {
            c.is_whitespace()
        } else {
            !is_word(c) && !c.is_whitespace()
        }
    };
    let mut start = pos;
    while start > 0 && matches_class(spans[start - 1].2) {
        start -= 1;
    }
    let mut end = pos;
    while end + 1 < spans.len() && matches_class(spans[end + 1].2) {
        end += 1;
    }
    (spans[start].0, spans[end].1)
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) & 0x3f] as char);
        out.push(TABLE[(triple >> 12) & 0x3f] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(triple >> 6) & 0x3f] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[triple & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn copy_to_clipboard(text: &str) {
    if text.is_empty() {
        return;
    }
    // OSC 52 works across modern terminal emulators and SSH without blocking.
    if text.len() <= 100_000 && io::stdout().is_terminal() {
        let encoded = encode_base64(text.as_bytes());
        let seq = if std::env::var_os("TMUX").is_some() {
            format!("\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\")
        } else {
            format!("\x1b]52;c;{encoded}\x07")
        };
        let mut stdout = io::stdout();
        let _ = stdout.write_all(seq.as_bytes());
        let _ = stdout.flush();
    }

    // Best-effort OS clipboard write in a background task for terminals without OSC 52.
    let owned = text.to_owned();
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
                &[("pbcopy", &[])]
            } else {
                &[
                    ("wl-copy", &[]),
                    ("xclip", &["-selection", "clipboard"]),
                    ("xsel", &["-b", "-i"]),
                ]
            };
            for (program, args) in candidates {
                if *program == "wl-copy" && std::env::var_os("WAYLAND_DISPLAY").is_none() {
                    continue;
                }
                if (*program == "xclip" || *program == "xsel")
                    && std::env::var_os("DISPLAY").is_none()
                {
                    continue;
                }
                let Ok(mut child) = tokio::process::Command::new(program)
                    .args(*args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    continue;
                };
                if let Some(mut stdin) = child.stdin.take() {
                    use tokio::io::AsyncWriteExt;
                    let _ = stdin.write_all(owned.as_bytes()).await;
                    let _ = stdin.shutdown().await;
                }
                if let Ok(Ok(status)) =
                    tokio::time::timeout(Duration::from_millis(500), child.wait()).await
                    && status.success()
                {
                    break;
                }
            }
        });
    }
}

fn compact_text(text: &str, max: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max {
        return clean;
    }
    clean
        .chars()
        .take(max.saturating_sub(1))
        .collect::<String>()
        + "…"
}

fn valid_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn settings_key(value: &str) -> Option<&'static str> {
    const KEYS: &[(&str, &str)] = &[
        ("mascot", "Mascot"),
        ("reducedMotion", "Reduced Motion"),
        ("animationSpeed", "Animation speed"),
        ("retentionDays", "Retention days"),
        ("accessMode", "Access Mode"),
        ("alwaysAllowAccess", "Always Allow Access"),
        ("autoWebSearch", "Auto Web Search"),
        ("showTokens", "Show Token Count"),
        ("contextLimit", "Context Limit"),
        ("model", "Default Model"),
        ("syntaxTheme", "Syntax Theme"),
        ("highlightColor", "AI Highlight Color"),
        ("webServerPort", "Web Server Port"),
        ("exocoreApiKey", "Exocore API Key"),
        ("subagentCount", "Subagent Count"),
        ("subagentEnabled", "Subagents Enabled"),
    ];
    let query = value.to_ascii_lowercase();
    KEYS.iter()
        .find(|(key, label)| {
            key.eq_ignore_ascii_case(value) || label.to_ascii_lowercase().contains(&query)
        })
        .map(|(key, _)| *key)
}

fn skill_filename(source_name: &str) -> Option<String> {
    let base = source_name.rsplit(['/', '\\']).next()?.trim();
    if base.is_empty() || base == "." || base == ".." {
        return None;
    }
    let mut clean = base
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '-'
            }
        })
        .take(100)
        .collect::<String>();
    while clean.starts_with('.') {
        clean.remove(0);
    }
    if clean.is_empty() {
        return None;
    }
    if !clean.to_ascii_lowercase().ends_with(".md") {
        clean.push_str(".md");
    }
    Some(clean)
}

fn write_project_skill(cwd: &std::path::Path, filename: &str, content: &[u8]) -> io::Result<()> {
    if content.len() > MAX_SKILL_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "skill exceeds 512 KiB",
        ));
    }
    std::str::from_utf8(content)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let dir = project_skills(cwd);
    if !skill_filename(filename).is_some_and(|s| s == filename) {
        return Err(io::Error::other("Invalid skill filename"));
    }
    exoflow_sdk::config::atomic_write(&dir.join(filename), content)
}

async fn download_skill(source: &str, cwd: &std::path::Path) -> String {
    let result = async {
        let url = reqwest::Url::parse(source).map_err(|_| "Invalid skill URL".to_owned())?;
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            return Err("Skill downloads require a credential-free https URL.".to_owned());
        }
        let filename = skill_filename(
            url.path_segments()
                .and_then(|mut segments| segments.next_back())
                .unwrap_or("skill.md"),
        )
        .ok_or_else(|| "The URL does not contain a usable skill filename.".to_owned())?;
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Could not initialize the download client.".to_owned())?;
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|_| "Skill download request failed.".to_owned())?;
        if !response.status().is_success() {
            return Err(format!(
                "Skill download returned HTTP {}.",
                response.status().as_u16()
            ));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_SKILL_BYTES as u64)
        {
            return Err("Skill download exceeds 512 KiB.".to_owned());
        }
        use futures_util::StreamExt;
        let mut stream = response.bytes_stream();
        let mut content = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| "Skill download was interrupted.".to_owned())?;
            if content.len().saturating_add(chunk.len()) > MAX_SKILL_BYTES {
                return Err("Skill download exceeds 512 KiB.".to_owned());
            }
            content.extend_from_slice(&chunk);
        }
        write_project_skill(cwd, &filename, &content)
            .map_err(|error| format!("Could not save skill: {error}"))?;
        Ok::<_, String>(filename)
    };
    match tokio::time::timeout(std::time::Duration::from_secs(30), result).await {
        Ok(Ok(filename)) => format!(
            "Installed project skill: {}",
            project_skills(cwd).join(filename).display()
        ),
        Ok(Err(error)) => format!("Failed to install skill: {error}"),
        Err(_) => "Failed to install skill: download timed out after 30 seconds.".into(),
    }
}

fn shell_sensitive(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    access::redact(text) != text
        || [
            "password",
            "passphrase",
            "passcode",
            "secret",
            "token",
            "otp",
            "2fa",
            "pin",
            "sudo",
        ]
        .iter()
        .any(|word| lower.contains(word))
}

fn previous_char_boundary(text: &str, index: usize) -> usize {
    text[..index.min(text.len())]
        .char_indices()
        .last()
        .map_or(0, |(offset, _)| offset)
}

fn next_char_boundary(text: &str, index: usize) -> usize {
    text[index.min(text.len())..]
        .char_indices()
        .nth(1)
        .map_or(text.len(), |(offset, _)| index.min(text.len()) + offset)
}

fn provider_recovery_message(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    if [
        "api key",
        "apikey",
        "unauthorized",
        "authentication",
        "credential",
        "401",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        format!(
            "{error}\nCheck the selected provider credentials with /settings, then retry or use /model."
        )
    } else {
        error.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn settings_accept_source_setting_keys_and_label_aliases() {
        assert_eq!(settings_key("alwaysAllowAccess"), Some("alwaysAllowAccess"));
        assert_eq!(
            settings_key("Always Allow Access"),
            Some("alwaysAllowAccess")
        );
        assert_eq!(settings_key("Token Count"), Some("showTokens"));
        assert_eq!(settings_key("exocoreApiKey"), Some("exocoreApiKey"));
        assert_eq!(settings_key("no such setting"), None);
    }

    #[test]
    fn restored_workspace_and_internal_messages_are_not_user_authority() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        let cwd = app.cwd.clone();
        app.restored_workspace("/a-different-untrusted-directory");
        assert_eq!(app.cwd, cwd);
        let messages = vec![
            json!({"role":"user","content":"inspect the app"}),
            json!({"role":"user","content":"hidden","internal":true}),
            json!({"role":"user","content":"[System: Execution loop advanced. Continue from the current state.]"}),
        ];
        assert_eq!(session_user_prompts(&messages), ["inspect the app"]);
        assert!(display_history_message(&messages[1]).is_none());
    }
    #[test]
    fn agent_board_updates_replace_the_existing_transcript_card() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.handle_chat_event(ChatEvent::AgentBoard {
            run_id: 1,
            content: "## Agent team · 0/1 finished\n1 · UI · Queued".into(),
        });
        app.handle_chat_event(ChatEvent::AgentBoard {
            run_id: 1,
            content: "## Agent team · 1/1 finished\n1 · UI · Completed".into(),
        });
        assert_eq!(app.messages.len(), 1);
        assert_eq!(app.messages[0].role, MessageRole::Info);
        assert_eq!(app.messages[0].label, "Agent team #1");
        assert!(app.messages[0].text.contains("Completed"));
    }

    #[test]
    fn pasted_spans_and_input_selection_remain_consistent_on_edits() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.insert_text("ab", false);
        let pasted = "x".repeat(300);
        app.insert_text(&pasted, true);
        app.insert_text("yz", false);

        // Collapsed view: "ab[Pasted Content 300 chars]yz"
        let (rendered, cursor_chars) = app.input_and_cursor_for_render();
        assert_eq!(rendered, "ab[Pasted Content 300 chars]yz");
        assert_eq!(cursor_chars, rendered.chars().count());

        // Move left across 'z', 'y', then over the collapsed paste block atomically
        app.move_cursor(-1);
        app.move_cursor(-1);
        assert_eq!(app.cursor, 302);
        app.move_cursor(-1);
        assert_eq!(app.cursor, 2);

        // Delete 'b' before the pasted span: pasted span must shift left by 1
        app.backspace();
        assert_eq!(app.cursor, 1);
        assert_eq!(app.pasted, vec![(1, 301)]);
        let (rendered2, cursor_chars2) = app.input_and_cursor_for_render();
        assert_eq!(rendered2, "a[Pasted Content 300 chars]yz");
        assert_eq!(cursor_chars2, 1);

        // Ctrl+A selects all input; typing replaces it cleanly
        assert!(app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL)));
        assert_eq!(app.input_selection, Some((0, app.input.len())));
        assert!(app.handle_key(KeyEvent::new(KeyCode::Char('!'), KeyModifiers::NONE)));
        assert_eq!(app.input, "!");
        assert!(app.pasted.is_empty());
        assert_eq!(app.input_selection, None);
    }

    #[test]
    fn multiline_up_and_down_navigate_within_input_before_history() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.input_history = vec!["old history".into()];
        app.insert_text("first", false);
        assert!(app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)));
        app.insert_text("second", false);
        assert_eq!(app.input, "first\nsecond");

        // Pressing Up moves cursor to line 0 ("first"), not overwriting with input_history
        assert!(app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        assert_eq!(app.input, "first\nsecond");
        assert_eq!(app.cursor, 5); // end of "first"

        // Pressing Down moves back to line 1 ("second") at the same column (5)
        assert!(app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert_eq!(app.cursor, 11);

        // Pressing Up to line 0 then Up again cycles input_history
        assert!(app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        assert!(app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        assert_eq!(app.input, "old history");
    }

    #[test]
    fn prompt_history_keys_never_scroll_the_transcript() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.input_history = vec!["older prompt".into(), "newer prompt".into()];
        app.transcript_scroll = 3;
        app.last_transcript_max_scroll = 20;

        assert!(app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        assert_eq!(app.input, "newer prompt");
        assert_eq!(app.transcript_scroll, 3);
        assert!(app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert_eq!(app.input, "");
        assert_eq!(app.transcript_scroll, 3);
        assert!(!app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert_eq!(app.transcript_scroll, 3);
    }

    #[test]
    fn mouse_wheel_scrolls_only_when_pointer_is_over_transcript() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.last_transcript_area = ratatui::layout::Rect::new(5, 3, 40, 12);
        app.last_transcript_max_scroll = 20;
        let scroll_up = |column, row| crossterm::event::MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        assert!(!app.handle_mouse(scroll_up(10, 20)));
        assert_eq!(app.transcript_scroll, 0);
        assert!(app.handle_mouse(scroll_up(10, 5)));
        assert_eq!(app.transcript_scroll, 4);
    }

    #[test]
    fn theme_picker_previews_theme_live_while_navigating() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.theme_name = "github-dark".into();
        app.open_theme_picker();

        let current = app.picker.as_ref().unwrap().selected;
        assert_eq!(app.picker.as_ref().unwrap().options[current], "github-dark");

        // Moving down previews the next theme without closing the picker.
        assert!(app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert!(app.picker.is_some());
        let next = app.picker.as_ref().unwrap().selected;
        assert_eq!(app.theme_name, app.picker.as_ref().unwrap().options[next]);
        assert_ne!(app.theme_name, "github-dark");

        // Moving back up previews the previous theme live again.
        assert!(app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        assert_eq!(app.theme_name, "github-dark");
    }

    #[test]
    fn theme_picker_escape_reverts_preview_to_previous_theme() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.theme_name = "github-dark".into();
        app.open_theme_picker();

        assert!(app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert_ne!(app.theme_name, "github-dark");

        assert!(app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(app.picker.is_none());
        assert_eq!(app.theme_name, "github-dark");
    }

    #[test]
    fn theme_picker_scroll_previews_theme_live() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.theme_name = "github-dark".into();
        app.open_theme_picker();

        let scroll_down = |column, row| crossterm::event::MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        assert!(app.handle_mouse(scroll_down(10, 5)));
        assert!(app.picker.is_some());
        let selected = app.picker.as_ref().unwrap().selected;
        assert_eq!(
            app.theme_name,
            app.picker.as_ref().unwrap().options[selected]
        );
        assert_ne!(app.theme_name, "github-dark");
    }

    #[test]
    fn mouse_drag_selects_and_copies_transcript_text() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.last_transcript_area = ratatui::layout::Rect::new(0, 0, 12, 1);
        app.last_transcript_rows = vec![render::TranscriptRow {
            line: ratatui::text::Line::from("hello world"),
            entry_id: Some(7),
            entry_row: 0,
            selectable_start: 0,
            plain_text: "hello world".into(),
            plain_width: 11,
            hard_break_before: true,
            soft_space_before: false,
            is_padding: false,
        }];
        let event = |kind, column| crossterm::event::MouseEvent {
            kind,
            column,
            row: 0,
            modifiers: KeyModifiers::NONE,
        };

        assert!(!app.handle_mouse(event(MouseEventKind::Down(MouseButton::Left), 0)));
        assert!(app.handle_mouse(event(MouseEventKind::Moved, 5)));
        assert_eq!(app.selected_text().as_deref(), Some("hello"));
        assert!(app.handle_mouse(event(MouseEventKind::Up(MouseButton::Left), 5)));
        assert!(app.status.contains("Copied 5 chars"));
    }

    #[test]
    fn clicking_composer_clears_transcript_selection() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.last_composer_area = ratatui::layout::Rect::new(0, 10, 20, 3);
        app.transcript_selection = Some(render::TranscriptSelection {
            anchor: render::TranscriptPoint {
                entry_id: 7,
                entry_row: 0,
                col: 0,
            },
            focus: render::TranscriptPoint {
                entry_id: 7,
                entry_row: 0,
                col: 4,
            },
        });
        let click = crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 2,
            row: 11,
            modifiers: KeyModifiers::NONE,
        };

        assert!(app.handle_mouse(click));
        assert!(app.transcript_selection.is_none());
    }

    #[test]
    fn ctrl_c_copies_active_selection_without_clearing_input_or_quitting() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.insert_text("draft message", false);
        let msg_id = app.push_message(DisplayMessage::new(
            MessageRole::Assistant,
            String::new(),
            "Select this response".into(),
        ));
        let backend = TestBackend::new(60, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render::draw(f, &mut app)).unwrap();

        app.transcript_selection = Some(render::TranscriptSelection {
            anchor: render::TranscriptPoint {
                entry_id: msg_id,
                entry_row: 0,
                col: 7,
            },
            focus: render::TranscriptPoint {
                entry_id: msg_id,
                entry_row: 0,
                col: 11,
            },
        });
        assert_eq!(app.selected_text().as_deref(), Some("this"));

        // Ctrl+C copies selection without clearing input or quitting
        assert!(app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)));
        assert_eq!(app.input, "draft message");
        assert_eq!(app.ctrl_c_count, 0);
        assert!(!app.should_quit);
        assert!(app.status.contains("Copied 4 chars"));
    }

    #[test]
    fn shutdown_uses_the_latest_completed_snapshot_and_ignores_partial_previews() {
        let mut a = App::new(
            "Ada".into(),
            Some("deepseek-free".into()),
            None,
            false,
            false,
        );
        let mut h = vec![json!({"role":"user","content":"Read project"})];
        a.events_tx.send(ChatEvent::History(h.clone())).unwrap();
        h.push(json!({"role":"assistant","content":"Read two files."}));
        a.events_tx.send(ChatEvent::History(h.clone())).unwrap();
        a.events_tx
            .send(ChatEvent::Text("incomplete".into()))
            .unwrap();
        a.collect_completed_history();
        assert_eq!(a.history, h);
        assert!(a.streaming.is_empty());
    }

    #[test]
    fn transcript_selection_survives_streaming_and_finalization() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.is_loading = true;
        app.handle_chat_event(ChatEvent::Text("First streaming line\n".into()));

        let backend = TestBackend::new(60, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render::draw(f, &mut app)).unwrap();

        app.transcript_selection = Some(render::TranscriptSelection {
            anchor: render::TranscriptPoint {
                entry_id: render::STREAMING_ENTRY_ID,
                entry_row: 0,
                col: 0,
            },
            focus: render::TranscriptPoint {
                entry_id: render::STREAMING_ENTRY_ID,
                entry_row: 0,
                col: 5,
            },
        });

        // More chunks arrive while selected
        app.handle_chat_event(ChatEvent::Text("Second streaming line".into()));
        terminal.draw(|f| render::draw(f, &mut app)).unwrap();
        assert_eq!(app.selected_text().as_deref(), Some("First"));

        // Finalizing the preview keeps the selection on its permanent ID.
        app.handle_chat_event(ChatEvent::Narrative(
            "First streaming line\nSecond streaming line".into(),
        ));
        app.handle_chat_event(ChatEvent::Finished);
        terminal.draw(|f| render::draw(f, &mut app)).unwrap();
        assert_eq!(app.messages.len(), 1);
        assert_eq!(app.selected_text().as_deref(), Some("First"));
    }

    #[test]
    fn home_click_does_not_trigger_actions_or_animate_fox() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render::draw(f, &mut app)).unwrap();

        let fox = render::fox_bounds(ratatui::layout::Rect::new(0, 0, 100, 25), &app);
        let down = crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: fox.x + 1,
            row: fox.y + 1,
            modifiers: KeyModifiers::NONE,
        };
        let up = crossterm::event::MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: fox.x + 1,
            row: fox.y + 1,
            modifiers: KeyModifiers::NONE,
        };
        assert!(!app.handle_mouse(down));
        assert!(!app.handle_mouse(up));
        assert!(app.home_selection.is_none());
        assert_eq!(app.fox_color_index, 0);
    }

    #[test]
    fn dispatch_slash_classifies_commands_unknowns_and_paths() {
        assert_eq!(dispatch_slash("hello world"), SlashResult::NotACommand);
        assert_eq!(dispatch_slash("/usr/bin"), SlashResult::NotACommand);
        assert_eq!(
            dispatch_slash("  /etc/hosts check"),
            SlashResult::NotACommand
        );
        assert_eq!(dispatch_slash("/ace"), SlashResult::Unknown("ace".into()));
        assert_eq!(
            dispatch_slash("  /ace --flag"),
            SlashResult::Unknown("ace".into())
        );
        assert_eq!(dispatch_slash("/"), SlashResult::Unknown(String::new()));

        let mut seen = std::collections::HashSet::new();
        for spec in COMMANDS {
            assert!(seen.insert(spec.name), "duplicate command {}", spec.name);
            assert_eq!(dispatch_slash(spec.name), SlashResult::Handled);
            assert_eq!(
                dispatch_slash(&spec.name.to_ascii_uppercase()),
                SlashResult::Handled
            );
            for alias in spec.aliases {
                assert!(seen.insert(*alias), "duplicate alias {alias}");
                assert_eq!(dispatch_slash(alias), SlashResult::Handled);
            }
        }
    }

    #[test]
    fn enter_on_unknown_command_keeps_input_skips_model_and_guards_stale_selection() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.input = "/ace".into();
        app.cursor = app.input.len();
        app.suggestion_selected = 2; // Stale selection must not fire /access or anything else

        assert!(app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
        assert_eq!(app.input, "/ace");
        assert!(app.messages.is_empty());
        assert!(app.history.is_empty());
        assert!(!app.is_loading);
        assert_eq!(app.suggestion_selected, 0);
        assert_eq!(app.status, "Unknown command: /ace · Tab to complete");

        // Editing back to /ac clears the error status and Tab completes /access
        assert!(app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)));
        assert_eq!(app.input, "/ac");
        assert_eq!(app.status, "");
        assert!(app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        assert_eq!(app.input, "/access ");
    }

    #[test]
    fn unknown_command_with_args_and_direct_submit_never_reach_model() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.input = "/ace arg".into();
        app.cursor = app.input.len();

        assert!(app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
        assert_eq!(app.input, "/ace arg");
        assert!(app.messages.is_empty());
        assert!(app.history.is_empty());
        assert!(!app.is_loading);
        assert_eq!(app.status, "Unknown command: /ace · Tab to complete");

        app.submit("/bogus".into());
        assert!(app.messages.is_empty());
        assert!(app.history.is_empty());
        assert!(!app.is_loading);
        assert_eq!(app.status, "Unknown command: /bogus · Tab to complete");
    }

    #[test]
    fn enter_completes_a_prefix_and_dispatches_only_a_finished_command() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.input = "/c".into();
        app.cursor = app.input.len();
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert!(app.handle_key(enter));
        assert_eq!(app.input, "/chat ");
        assert!(app.messages.is_empty() && app.history.is_empty());
        assert!(app.handle_key(enter));
        assert_eq!(app.input, "");
        assert!(!app.is_loading);
        assert!(app.history.is_empty());
        assert_eq!(app.messages.len(), 1);
        assert_eq!(app.messages[0].role, MessageRole::Info);
        assert!(app.messages[0].text.contains("Model:"));
    }

    #[test]
    fn new_chat_completes_before_switching_and_keeps_preferences() {
        let mut app = App::new(
            "Ada".into(),
            Some("deepseek-free".into()),
            None,
            false,
            true,
        );
        let previous = app.session_id.clone();
        let cwd = app.cwd.clone();
        app.session_title = Some("Old".into());
        app.input_history.push("old prompt".into());
        app.usage.total = 500;
        app.session_usage.total = 500;
        app.push_info("Previous info".into());
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        app.insert_text("/ne", false);
        app.handle_key(enter);
        assert_eq!(app.input, "/new ");
        assert_eq!(app.session_id, previous);
        app.handle_key(enter);
        assert_ne!(app.session_id, previous);
        assert!(app.input.is_empty() && app.history.is_empty() && app.messages.is_empty());
        assert!(app.session_title.is_none() && !app.is_loading);
        assert_eq!(app.usage.total, 0);
        assert_eq!(app.session_usage.total, 500);
        assert_eq!(app.input_history.last().unwrap(), "old prompt");
        assert_eq!(app.model, "deepseek-free");
        assert_eq!(app.cwd, cwd);
        assert!(app.plan_mode && app.status.starts_with("New chat"));
        assert!(session::load(&app.session_id).is_none());
    }

    #[test]
    fn new_chat_keeps_the_original_when_busy_or_saving_fails() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.session_id = "invalid/id".into();
        app.history.push(json!({"role":"user","content":"Keep me"}));
        app.is_loading = true;
        app.submit("/new".into());
        assert!(!app.session_save_failed);
        assert!(app.queued.is_empty());
        app.is_loading = false;
        app.submit("/new".into());
        assert!(app.session_save_failed);
        assert_eq!(app.session_id, "invalid/id");
        assert_eq!(app.history[0]["content"], "Keep me");
    }

    #[test]
    fn btw_prefix_leaves_room_to_type_a_question() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.insert_text("/b", false);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.input, "/btw ");
        assert_eq!(app.cursor, 5);
        app.insert_text("hi", false);
        assert_eq!(app.input, "/btw hi");
        assert!(!app.is_loading && app.messages.is_empty() && app.history.is_empty());
    }

    #[test]
    fn mode_changes_during_work_are_applied_only_on_finish() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.is_loading = true;
        let change = KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT);
        app.handle_key(change);
        assert!(!app.plan_mode && app.next_plan_mode == Some(true));
        app.handle_key(change);
        assert!(!app.plan_mode && app.next_plan_mode.is_none());
        app.submit("/mode plan".into());
        assert!(!app.plan_mode && app.next_plan_mode == Some(true));
        assert!(app.messages.is_empty() && app.queued.is_empty());
        app.handle_chat_event(ChatEvent::Finished);
        assert!(app.plan_mode && app.next_plan_mode.is_none());
        assert!(app.messages.is_empty());
    }

    #[test]
    fn model_picker_lists_active_sources_and_allows_return() {
        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.open_model_picker();
        {
            let picker = app.picker.as_ref().expect("model source picker open");
            assert_eq!(picker.kind, PickerKind::ModelSource);
            assert_eq!(picker.title, "Model source");
            assert_eq!(
                picker.options,
                vec![
                    "[Exocore]",
                    "[ExoLlmAI]",
                    "Installed models",
                    "Custom providers",
                    "Add model"
                ]
            );
        }

        app.handle_picker_select("Installed models".into());
        assert_eq!(
            app.picker.as_ref().unwrap().options,
            exoflow_sdk::get_models()
        );
        // Esc from Exocore models returns to the source picker.
        assert!(app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        let picker = app.picker.as_ref().expect("back to model source picker");
        assert_eq!(picker.kind, PickerKind::ModelSource);
        assert_eq!(
            picker.options,
            vec![
                "[Exocore]",
                "[ExoLlmAI]",
                "Installed models",
                "Custom providers",
                "Add model"
            ]
        );
    }

    #[test]
    fn queued_messages_wait_during_edits_and_survive_cancellation_or_a_closed_turn() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.is_loading = true;
        let token = CancellationToken::new();
        app.cancellation = Some(token.clone());
        app.submit("test the app".into());
        app.submit("also the API".into());
        assert!(app.followups.load(Ordering::Acquire));
        app.select_queue("[Send next] #2: also the API");
        assert_eq!(app.queued[0], "also the API");
        app.select_queue("[Replace] #1: also the API");
        assert!(!app.queue_ready());
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        app.handle_chat_event(ChatEvent::TakeFollowup(tx));
        assert!(rx.try_recv().unwrap().is_none());
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!token.is_cancelled());
        assert!(app.input.is_empty());
        assert!(app.queue_ready());
        assert_eq!(app.queued[0], "also the API");
        app.select_queue("[Replace] #1: also the API");
        app.submit("also test GET".into());
        let (tx, rx) = tokio::sync::oneshot::channel();
        drop(rx);
        app.handle_chat_event(ChatEvent::TakeFollowup(tx));
        assert_eq!(app.queued[0], "also test GET");
        assert!(app.history.is_empty());
        token.cancel();
        app.handle_chat_event(ChatEvent::Finished);
        assert!(app.queue_paused && !app.queue_ready());
        assert_eq!(app.queued.len(), 2);
    }

    #[test]
    fn queue_full_keeps_draft_and_scoped_requests_wait_for_a_fresh_turn() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.is_loading = true;
        app.cancellation = Some(CancellationToken::new());
        app.submit("@editor create a new project".into());
        for i in 1..32 {
            app.submit(format!("queued {i}"));
        }
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        app.handle_chat_event(ChatEvent::TakeFollowup(tx));
        assert!(rx.try_recv().unwrap().is_none());
        app.submit("draft 🦊".into());
        assert_eq!(app.input, "draft 🦊");
        assert_eq!(app.cursor, app.input.len());
        assert_eq!(app.queued.len(), 32);
        app.select_queue("[Edit] #1: mentioned");
        assert_eq!(app.input, "draft 🦊");
        assert_eq!(app.queued.len(), 32);
        app.select_queue("[Delete] #1: mentioned");
        assert_eq!(app.queued[0], "queued 1");
    }

    #[test]
    fn reset_always_requires_interactive_confirmation() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.submit("/reset confirm".into());
        assert_eq!(app.picker.as_ref().unwrap().selected, 0);
        app.picker_ignore_enter_until = None;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.state_reset && !app.should_quit);
        app.submit("/reset".into());
        app.picker_ignore_enter_until = None;
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.should_quit && app.state_reset && app.username.is_empty());
    }
    #[test]
    fn question_answers_preserve_draft_and_cancel_without_fabricating_input() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.input = "draft".into();
        for (value, keys, expected) in [
            (
                json!({"question":"Q"}),
                vec![KeyCode::Char('E'), KeyCode::Char('界'), KeyCode::Enter],
                Some(json!("E界")),
            ),
            (
                json!({"question":"Q","options":["a,b","c"],"is_multi_select":true}),
                vec![
                    KeyCode::Char(' '),
                    KeyCode::Down,
                    KeyCode::Char(' '),
                    KeyCode::Enter,
                ],
                Some(json!(["a,b", "c"])),
            ),
            (
                json!({"question":"Q","confirmation":true}),
                vec![KeyCode::Enter],
                Some(json!(false)),
            ),
            (json!({"question":"Q"}), vec![KeyCode::Esc], None),
        ] {
            let (reply, mut rx) = oneshot::channel();
            app.handle_chat_event(ChatEvent::Question {
                question: exoflow_sdk::questions::Question::parse(&value)
                    .unwrap()
                    .remove(0),
                step: (1, 1),
                reply,
            });
            app.picker_ignore_enter_until = None;
            for k in keys {
                app.handle_key(KeyEvent::new(k, KeyModifiers::NONE));
            }
            assert!(app.picker.is_none());
            assert_eq!(rx.try_recv().ok(), expected);
            assert_eq!(app.input, "draft");
        }
    }
    #[test]
    fn modal_and_selection_interrupts_do_not_cancel_the_agent() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.is_loading = true;
        let token = CancellationToken::new();
        app.cancellation = Some(token.clone());
        let ctrl = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        app.submit("/copy".into());
        assert!(app.native_selection);
        app.handle_key(ctrl);
        assert!(!app.native_selection && !token.is_cancelled());
        app.open_theme_picker();
        app.handle_key(ctrl);
        assert!(app.picker.is_none() && !token.is_cancelled());
        let (tx, mut rx) = oneshot::channel();
        app.handle_chat_event(ChatEvent::Permission {
            name: "shell".into(),
            input: json!({}),
            reply: tx,
        });
        app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        assert!(rx.try_recv().is_err());
        app.handle_key(ctrl);
        assert!(!rx.try_recv().unwrap());
        assert!(!token.is_cancelled());
        app.handle_key(ctrl);
        assert!(token.is_cancelled());
    }
}
