use std::sync::{Mutex, OnceLock};
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenUpdate {
    pub total: i64,
    pub session_total: i64,
    pub added: i64,
}

#[derive(Debug)]
struct State {
    total: i64,
    session_total: i64,
}

#[derive(Debug)]
pub struct TokenCounter {
    state: Mutex<State>,
    updates: broadcast::Sender<TokenUpdate>,
}

impl Default for TokenCounter {
    fn default() -> Self {
        let (updates, _) = broadcast::channel(64);
        Self {
            state: Mutex::new(State {
                total: 0,
                session_total: 0,
            }),
            updates,
        }
    }
}

impl TokenCounter {
    pub fn subscribe(&self) -> broadcast::Receiver<TokenUpdate> {
        self.updates.subscribe()
    }

    pub fn add(&self, amount: i64) {
        if amount <= 0 {
            return;
        }
        let mut state = self.state.lock().expect("token counter poisoned");
        state.total = state.total.saturating_add(amount);
        state.session_total = state.session_total.saturating_add(amount);
        let update = TokenUpdate {
            total: state.total,
            session_total: state.session_total,
            added: amount,
        };
        drop(state);
        let _ = self.updates.send(update);
    }

    pub fn get_total(&self) -> i64 {
        self.state.lock().expect("token counter poisoned").total
    }

    pub fn get_session_total(&self) -> i64 {
        self.state
            .lock()
            .expect("token counter poisoned")
            .session_total
    }

    pub fn reset_session(&self) {
        let mut state = self.state.lock().expect("token counter poisoned");
        state.session_total = 0;
        let update = TokenUpdate {
            total: state.total,
            session_total: 0,
            added: 0,
        };
        drop(state);
        let _ = self.updates.send(update);
    }

    pub fn reset_total(&self) {
        let mut state = self.state.lock().expect("token counter poisoned");
        state.total = 0;
        state.session_total = 0;
        drop(state);
        let _ = self.updates.send(TokenUpdate {
            total: 0,
            session_total: 0,
            added: 0,
        });
    }

    pub fn set(&self, total: i64) {
        let mut state = self.state.lock().expect("token counter poisoned");
        let added = total.saturating_sub(state.total);
        state.total = total;
        state.session_total = state.session_total.saturating_add(added);
        let update = TokenUpdate {
            total,
            session_total: state.session_total,
            added,
        };
        drop(state);
        let _ = self.updates.send(update);
    }
}

pub fn token_counter() -> &'static TokenCounter {
    static COUNTER: OnceLock<TokenCounter> = OnceLock::new();
    COUNTER.get_or_init(TokenCounter::default)
}

#[allow(non_snake_case)]
pub fn tokenCounter() -> &'static TokenCounter {
    token_counter()
}
