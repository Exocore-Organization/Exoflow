//! A local game, independent of conversation turns, access modes and chat history.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
mod board;
mod engine;
mod pieces;
mod screens;
mod sound;
mod storage;
use engine::Game;

const LEVELS: [&str; 5] = ["Beginner", "Casual", "Club", "Strong", "Expert"];
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
enum Opponent {
    #[default]
    Pet,
    Local,
    Model(String),
}

#[derive(Clone, Serialize, Deserialize)]
struct Match {
    version: u8,
    moves: Vec<String>,
    side: bool,
    level: u8,
    opponent: Opponent,
    resigned: bool,
    palette: [[u8; 3]; 3],
    coordinates: bool,
    sound: bool,
}
impl Default for Match {
    fn default() -> Self {
        Self {
            version: 1,
            moves: vec![],
            side: true,
            level: 2,
            opponent: Opponent::Pet,
            resigned: false,
            palette: board::THEMES[0].1,
            coordinates: true,
            sound: true,
        }
    }
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Screen {
    #[default]
    Board,
    Setup,
    Design,
    Games,
    Pets,
    Resign,
}
enum Thinking {
    Offline(mpsc::Receiver<Option<String>>),
    Online(String, Instant),
}

#[derive(Default)]
pub(super) struct Chess {
    folder: Option<PathBuf>,
    panel: Screen,
    data: Match,
    next: Match,
    started: bool,
    redo: Vec<(Vec<String>, bool)>,
    random_side: bool,
    flip: bool,
    position: Game,
    notation: Vec<String>,
    result: Option<String>,
    legal: Vec<String>,
    checked: bool,
    selected: Option<u8>,
    promotion: Option<String>,
    pieces: pieces::Pieces,
    job: Option<Thinking>,
    paused: bool,
    notice: String,
    warning: String,
    saves: Vec<PathBuf>,
}

fn square(s: &str) -> u8 {
    let b = s.as_bytes();
    b[0] - b'a' + 8 * (b[1] - b'1')
}
fn fresh_id() -> String {
    let mut bytes = [0; 12];
    if getrandom::fill(&mut bytes).is_ok() {
        hex::encode(bytes)
    } else {
        chrono::Utc::now().format("%Y%m%d%H%M%S%f").to_string()
    }
}

impl Chess {
    pub(super) fn preview(&mut self, ui: &mut Ui) -> (&'static str, String) {
        self.board(ui, ui.available_width(), false);
        if let Some(outcome) = &self.result {
            return ("Review", outcome.clone());
        }
        if self.data.moves.is_empty() {
            return ("Play", "1–2 players  ·  Offline or AI".into());
        }
        let side = if self.position.white() {
            "White"
        } else {
            "Black"
        };
        (
            "Continue",
            format!("Move {}  ·  {side} to play", self.data.moves.len() / 2 + 1),
        )
    }

    fn human(&self) -> bool {
        self.data.opponent == Opponent::Local || self.position.white() == self.data.side
    }
    fn sync(&mut self) {
        self.legal = self.position.legal();
        self.checked = self.position.check();
        self.result = if self.data.resigned {
            let white = if self.data.opponent == Opponent::Local {
                self.position.white()
            } else {
                self.data.side
            };
            Some(
                if white {
                    "White resigned"
                } else {
                    "Black resigned"
                }
                .into(),
            )
        } else {
            self.position.outcome()
        };
        self.selected = None;
        self.promotion = None;
    }
    fn load_match(&mut self, game: Match) -> bool {
        if game.version != 1 || !(1..=5).contains(&game.level) || game.moves.len() > 20000 {
            return false;
        }
        let mut pos = Game::default();
        let mut notation = vec![];
        for mv in &game.moves {
            if !pos.legal().contains(mv) {
                return false;
            }
            notation.push(pos.san(mv));
            if !pos.play(mv) {
                return false;
            }
        }
        self.started = true;
        self.position = pos;
        self.notation = notation;
        self.data = game;
        self.flip = !self.data.side;
        self.job = None;
        self.notice.clear();
        self.sync();
        self.paused = !self.human() && matches!(self.data.opponent, Opponent::Model(_));
        true
    }
    fn play(&mut self, mv: &str) -> bool {
        if self.result.is_some() || !self.legal.iter().any(|m| m == mv) {
            return false;
        }
        let san = self.position.san(mv);
        if !self.position.play(mv) {
            return false;
        }
        if self.data.sound {
            sound::play(san.contains('x'));
        }
        self.redo.clear();
        self.data.moves.push(mv.into());
        self.notation.push(san);
        self.sync();
        self.notice.clear();
        self.paused = false;
        self.autosave();
        true
    }
    fn choose(&mut self, sq: u8) {
        if !self.human() || self.result.is_some() || self.promotion.is_some() {
            return;
        }
        if self.selected == Some(sq) {
            self.selected = None;
            return;
        }
        if let Some(from) = self.selected
            && let Some(mv) = self
                .legal
                .iter()
                .find(|m| square(m) == from && square(&m[2..]) == sq)
                .cloned()
        {
            if mv.len() == 5 {
                self.promotion = Some(mv[..4].to_owned());
            } else {
                self.play(&mv);
            }
        } else {
            self.selected = self
                .position
                .piece(sq)
                .filter(|p| p.is_ascii_uppercase() == self.position.white())
                .map(|_| sq);
        }
    }
    fn undo(&mut self) {
        let mut prev = self.data.clone();
        if prev.resigned {
            prev.resigned = false;
        } else {
            let count = if prev.opponent != Opponent::Local && self.human() {
                2
            } else {
                1
            };
            prev.moves.truncate(prev.moves.len().saturating_sub(count));
        }
        self.redo.push((
            self.data.moves[prev.moves.len()..].to_vec(),
            self.data.resigned,
        ));
        let flip = self.flip;
        self.load_match(prev);
        self.flip = flip;
        self.autosave();
    }
    fn redo(&mut self) {
        let Some((moves, resigned)) = self.redo.pop() else {
            return;
        };
        let mut next = self.data.clone();
        next.moves.extend(moves);
        next.resigned = resigned;
        let flip = self.flip;
        self.load_match(next);
        self.flip = flip;
        self.autosave();
    }
    pub(super) fn enter(&mut self) {
        if !self.started {
            self.next = self.data.clone();
            self.panel = Screen::Setup;
        }
    }
    fn cancel(&mut self, app: &mut Native) {
        if let Some(Thinking::Online(id, _)) = self.job.take() {
            if !app.busy {
                app.dispatch(json!({"op":"chess_cancel","id":id}));
            }
            self.paused = true;
        }
    }
    fn tick(&mut self, ui: &Ui, app: &mut Native, connected: bool) {
        if self.human() || self.result.is_some() || self.paused {
            return;
        }
        if self.job.is_none() {
            if let Opponent::Model(model) = &self.data.opponent {
                if !connected || app.state.get("chess").is_none() {
                    self.paused = true;
                    self.notice = "Connect a compatible TUI to play this model.".into();
                    return;
                }
                if app.busy {
                    return;
                }
                let id = fresh_id();
                if app.dispatch(json!({"op":"chess","id":id,"model":model,"fen":self.position.fen(),"moves":self.legal})){
                    self.job=Some(Thinking::Online(id,Instant::now()));
                }
            } else {
                let game = self.position.clone();
                let level = self.data.level;
                let (tx, rx) = mpsc::sync_channel(1);
                let ctx = ui.ctx().clone();
                if std::thread::Builder::new()
                    .name("chess".into())
                    .spawn(move || {
                        let start = Instant::now();
                        let choice = game.best(level);
                        std::thread::sleep(
                            Duration::from_millis(320).saturating_sub(start.elapsed()),
                        );
                        let _ = tx.send(choice);
                        ctx.request_repaint();
                    })
                    .is_err()
                {
                    self.notice = "Cannot start the opponent.".into();
                    self.paused = true;
                    return;
                }
                self.job = Some(Thinking::Offline(rx));
            }
        }
        let result = match &self.job {
            Some(Thinking::Offline(rx)) => match rx.try_recv() {
                Ok(mv) => mv,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => None,
            },
            Some(Thinking::Online(id, start)) => {
                let reply = &app.state["chess"];
                if reply["id"] == *id && reply["status"] == "done" {
                    Some(text(reply, "move").to_string())
                } else if !connected
                    || start.elapsed().as_secs() >= 50
                    || (reply["id"] == *id && reply["status"] == "error")
                {
                    None
                } else {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                    return;
                }
            }
            None => return,
        };
        self.job = None;
        if !result.is_some_and(|mv| self.play(&mv)) {
            self.paused = true;
            self.notice = "No legal reply. Retry or switch to offline play.".into();
        }
    }
    fn back(&mut self, app: &mut Native) {
        if self.promotion.take().is_some() {
            return;
        }
        if self.panel == Screen::Board || !self.started {
            self.cancel(app);
            app.view.page = Page::MiniGames;
        } else {
            self.panel = Screen::Board;
        }
    }
}

pub(super) fn show(app: &mut Native, ui: &mut Ui, connected: bool) {
    let c = app.view.colors(ui, app.state);
    c.apply(ui);
    let mut chess = std::mem::take(&mut app.view.chess);
    chess.show(app, ui, c, connected);
    app.view.chess = chess;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redo_reuses_the_exact_reply_and_new_moves_discard_future_turns() {
        let profile = tempfile::tempdir().unwrap();
        let mut chess = Chess::default();
        chess.init(profile.path());
        chess.data.sound = false;
        chess.data.opponent = Opponent::Model("test".into());
        for mv in ["e2e4", "e7e5", "g1f3", "b8c6"] {
            assert!(chess.play(mv));
        }
        let fen = chess.position.fen();
        chess.undo();
        chess.undo();
        assert!(chess.data.moves.is_empty());
        chess.redo();
        assert_eq!(chess.data.moves, ["e2e4", "e7e5"]);
        chess.redo();
        assert_eq!(chess.position.fen(), fen);
        assert!(chess.human() && chess.job.is_none());
        chess.undo();
        assert!(chess.play("f1c4"));
        assert!(chess.redo.is_empty());
    }
}
