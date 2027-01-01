use super::*;
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

fn read(file: &Path) -> Option<Match> {
    let meta = file.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 256 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

impl Chess {
    pub(in super::super) fn init(&mut self, root: &Path) {
        if self.folder.is_some() {
            return;
        }
        let folder = root.join("chess");
        let file = folder.join("current.json");
        self.folder = Some(folder);
        if file.exists() && !read(&file).is_some_and(|game| self.load_match(game)) {
            self.warning = "Could not restore this board. Check saved games.".into();
        }
        self.sync();
    }
    fn store(&self, name: &str) -> io::Result<()> {
        let folder = self.folder.as_ref().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(folder)?;
        let mut tmp = tempfile::NamedTempFile::new_in(folder)?;
        tmp.write_all(&serde_json::to_vec(&self.data)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(folder.join(name))?;
        Ok(())
    }
    pub(super) fn autosave(&mut self) {
        if self.store("current.json").is_err() {
            self.warning = "Could not save the board. Check local storage.".into();
        } else {
            self.warning.clear();
        }
    }
    pub(super) fn save(&mut self) -> bool {
        let name = format!(
            "{}-{}.json",
            chrono::Local::now().format("%Y-%m-%d %H-%M-%S"),
            fresh_id()
        );
        if self.store(&name).is_err() {
            self.warning = "Could not save the game.".into();
            return false;
        }
        self.notice = "Board saved in History.".into();
        self.warning.clear();
        true
    }
    pub(super) fn history(&mut self) {
        self.saves.clear();
        if let Some(folder) = &self.folder
            && let Ok(entries) = fs::read_dir(folder)
        {
            self.saves = entries
                .flatten()
                .map(|e| e.path())
                .filter(|file| {
                    file.extension().is_some_and(|s| s == "json")
                        && file.file_name().is_some_and(|s| s != "current.json")
                })
                .collect();
            self.saves.sort_unstable_by(|a, b| b.cmp(a));
        }
        self.panel = Screen::Games;
    }
    pub(super) fn restore(&mut self, index: usize) {
        if let Some(data) = self.saves.get(index).and_then(|path| read(path)) {
            if !self.data.moves.is_empty() && !self.save() {
                return;
            }
            if self.load_match(data) {
                self.redo.clear();
                self.panel = Screen::Board;
                self.autosave();
                return;
            }
        }
        self.warning = "This save is invalid. Your game is unchanged.".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn autosave_snapshot_and_invalid_replay() {
        let root = tempfile::tempdir().unwrap();
        let mut game = Chess::default();
        game.init(root.path());
        game.data.sound = false;
        assert!(game.play("e2e4"));
        assert!(game.save());
        assert!(game.play("e7e5"));
        let mut next = Chess::default();
        next.init(root.path());
        assert_eq!(next.position.fen(), game.position.fen());
        next.history();
        next.restore(0);
        assert_eq!(next.data.moves, ["e2e4"]);
        let mut bad = next.data.clone();
        bad.moves.push("非法".into());
        assert!(!next.load_match(bad));
        assert_eq!(next.data.moves, ["e2e4"]);
    }
}
