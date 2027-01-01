//! Offline chess rules and computer opponent. Squares run from a1 (0) to h8 (63).
use std::time::{Duration, Instant};

const EMPTY: u8 = 0;
const ORTHOGONAL: [(i8, i8); 4] = [(0, 1), (0, -1), (1, 0), (-1, 0)];
const DIAGONAL: [(i8, i8); 4] = [(1, 1), (-1, 1), (1, -1), (-1, -1)];
const KNIGHT: [(i8, i8); 8] = [
    (1, 2),
    (1, -2),
    (-1, 2),
    (-1, -2),
    (2, 1),
    (2, -1),
    (-2, 1),
    (-2, -1),
];

fn step(square: u8, dx: i8, dy: i8) -> Option<u8> {
    let file = (square % 8) as i8 + dx;
    let rank = (square / 8) as i8 + dy;
    if (0..8).contains(&file) && (0..8).contains(&rank) {
        Some((8 * rank + file) as u8)
    } else {
        None
    }
}

fn name(square: u8) -> String {
    format!(
        "{}{}",
        (b'a' + square % 8) as char,
        (b'1' + square / 8) as char
    )
}

fn colored(piece: u8, white: bool) -> u8 {
    if white {
        piece.to_ascii_uppercase()
    } else {
        piece.to_ascii_lowercase()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Move {
    from: u8,
    to: u8,
    promotion: u8,
}

impl Move {
    fn new(from: u8, to: u8) -> Self {
        Self {
            from,
            to,
            promotion: EMPTY,
        }
    }

    fn uci(self) -> String {
        let mut s = name(self.from);
        s.push_str(&name(self.to));
        if self.promotion != EMPTY {
            s.push(self.promotion as char);
        }
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Position {
    board: [u8; 64],
    white: bool,
    kings: [u8; 2], // Indexed by white as usize.
    castles: u8,    // KQkq in bits 0..3.
    ep: Option<u8>,
}

impl Default for Position {
    fn default() -> Self {
        let mut board = [EMPTY; 64];
        board[..16].copy_from_slice(b"RNBQKBNRPPPPPPPP");
        board[48..].copy_from_slice(b"pppppppprnbqkbnr");
        Self {
            board,
            white: true,
            kings: [60, 4],
            castles: 15,
            ep: None,
        }
    }
}

impl Position {
    fn at(&self, sq: u8) -> u8 {
        self.board[sq as usize]
    }

    fn attacked(&self, square: u8, by_white: bool) -> bool {
        for (dx, dy) in KNIGHT {
            if step(square, dx, dy).is_some_and(|sq| self.at(sq) == colored(b'N', by_white)) {
                return true;
            }
        }
        for (directions, slider) in [(DIAGONAL, b'B'), (ORTHOGONAL, b'R')] {
            for (dx, dy) in directions {
                let mut cursor = square;
                while let Some(sq) = step(cursor, dx, dy) {
                    let piece = self.at(sq);
                    if piece != EMPTY {
                        if piece.is_ascii_uppercase() == by_white {
                            let kind = piece.to_ascii_uppercase();
                            let adjacent = cursor == square;
                            if kind == slider
                                || kind == b'Q'
                                || (adjacent && kind == b'K')
                                || (adjacent
                                    && kind == b'P'
                                    && slider == b'B'
                                    && (dy < 0) == by_white)
                            {
                                return true;
                            }
                        }
                        break;
                    }
                    cursor = sq;
                }
            }
        }
        false
    }

    fn in_check(&self, white: bool) -> bool {
        self.attacked(self.kings[white as usize], !white)
    }

    fn pawn_moves(&self, from: u8, moves: &mut Vec<Move>) {
        let dy = if self.white { 1 } else { -1 };
        let mut add = |to: u8| {
            if matches!(to / 8, 0 | 7) {
                for promotion in *b"qrbn" {
                    moves.push(Move {
                        from,
                        to,
                        promotion,
                    });
                }
            } else {
                moves.push(Move::new(from, to));
            }
        };
        if let Some(to) = step(from, 0, dy)
            && self.at(to) == EMPTY
        {
            add(to);
            if from / 8 == if self.white { 1 } else { 6 }
                && let Some(two) = step(to, 0, dy)
                && self.at(two) == EMPTY
            {
                add(two);
            }
        }
        for dx in [-1, 1] {
            if let Some(to) = step(from, dx, dy) {
                let target = self.at(to);
                if Some(to) == self.ep
                    || (target != EMPTY && target.is_ascii_uppercase() != self.white)
                {
                    add(to);
                }
            }
        }
    }

    fn castle_moves(&self, from: u8, moves: &mut Vec<Move>) {
        let rights = self.castles >> if self.white { 0 } else { 2 };
        if rights & 3 == 0 || self.in_check(self.white) {
            return;
        }
        // The ordinary legality filter checks the destination after both pieces move.
        if rights & 1 != 0
            && self.at(from + 1) == EMPTY
            && self.at(from + 2) == EMPTY
            && !self.attacked(from + 1, !self.white)
        {
            moves.push(Move::new(from, from + 2));
        }
        if rights & 2 != 0
            && self.at(from - 1) == EMPTY
            && self.at(from - 2) == EMPTY
            && self.at(from - 3) == EMPTY
            && !self.attacked(from - 1, !self.white)
        {
            moves.push(Move::new(from, from - 2));
        }
    }

    fn moves(&self) -> Vec<Move> {
        let mut moves = Vec::with_capacity(48);
        for from in 0..64 {
            let piece = self.at(from);
            if piece == EMPTY || piece.is_ascii_uppercase() != self.white {
                continue;
            }
            let kind = piece.to_ascii_uppercase();
            let directions: &[(i8, i8)] = match kind {
                b'P' => {
                    self.pawn_moves(from, &mut moves);
                    continue;
                }
                b'N' => &KNIGHT,
                b'R' => &ORTHOGONAL,
                b'B' => &DIAGONAL,
                b'K' | b'Q' => {
                    if kind == b'K' {
                        self.castle_moves(from, &mut moves);
                    }
                    self.rays(from, &DIAGONAL, kind == b'K', &mut moves);
                    &ORTHOGONAL
                }
                _ => unreachable!(),
            };
            self.rays(from, directions, matches!(kind, b'K' | b'N'), &mut moves);
        }
        moves.retain(|&mv| !self.after(mv).in_check(self.white));
        moves
    }

    fn rays(&self, from: u8, directions: &[(i8, i8)], single: bool, moves: &mut Vec<Move>) {
        for &(dx, dy) in directions {
            let mut cursor = from;
            while let Some(to) = step(cursor, dx, dy) {
                let target = self.at(to);
                if target == EMPTY || target.is_ascii_uppercase() != self.white {
                    moves.push(Move::new(from, to));
                }
                if single || target != EMPTY {
                    break;
                }
                cursor = to;
            }
        }
    }

    fn capture(&self, mv: Move) -> u8 {
        if Some(mv.to) == self.ep && self.at(mv.from).eq_ignore_ascii_case(&b'P') {
            colored(b'P', !self.white)
        } else {
            self.at(mv.to)
        }
    }

    fn after(&self, mv: Move) -> Self {
        let mut next = *self;
        let piece = self.at(mv.from);
        next.white = !self.white;
        next.ep = None;
        next.board[mv.from as usize] = EMPTY;
        next.board[mv.to as usize] = if mv.promotion == EMPTY {
            piece
        } else {
            colored(mv.promotion, self.white)
        };
        match piece.to_ascii_uppercase() {
            b'P' => {
                if Some(mv.to) == self.ep {
                    next.board[(mv.from / 8 * 8 + mv.to % 8) as usize] = EMPTY;
                } else if mv.from.abs_diff(mv.to) == 16 {
                    next.ep = Some((mv.from + mv.to) / 2);
                }
            }
            b'K' => {
                next.kings[self.white as usize] = mv.to;
                next.castles &= if self.white { 12 } else { 3 };
                if mv.from.abs_diff(mv.to) == 2 {
                    let (corner, dest) = if mv.to > mv.from {
                        (mv.from + 3, mv.from + 1)
                    } else {
                        (mv.from - 4, mv.from - 1)
                    };
                    next.board[dest as usize] = self.at(corner);
                    next.board[corner as usize] = EMPTY;
                }
            }
            _ => {}
        }
        for sq in [mv.from, mv.to] {
            next.castles &= !match sq {
                7 => 1,
                0 => 2,
                63 => 4,
                56 => 8,
                _ => 0,
            };
        }
        next
    }

    // FEN keeps every double-push target. Repetition only counts it if a legal
    // en passant capture exists, including the discovered-check restriction.
    fn repetition_key(mut self) -> Self {
        if let Some(to) = self.ep {
            let dy = if self.white { -1 } else { 1 };
            if ![-1, 1].into_iter().any(|dx| {
                step(to, dx, dy).is_some_and(|from| {
                    self.at(from) == colored(b'P', self.white)
                        && !self.after(Move::new(from, to)).in_check(self.white)
                })
            }) {
                self.ep = None;
            }
        }
        self
    }

    fn insufficient(&self) -> bool {
        let mut knights = 0;
        let mut bishop_color = None;
        for (sq, piece) in self.board.iter().enumerate() {
            match piece.to_ascii_uppercase() {
                EMPTY | b'K' => {}
                b'N' => knights += 1,
                b'B' => {
                    let color = (sq % 8 + sq / 8) % 2;
                    if bishop_color.is_some_and(|other| other != color) {
                        return false;
                    }
                    bishop_color = Some(color);
                }
                _ => return false,
            }
        }
        knights == 0 || (knights == 1 && bishop_color.is_none())
    }
}

#[derive(Default, Clone)]
pub struct Game {
    pos: Position,
    history: Vec<Position>,
    halfmove: usize,
}

impl Game {
    pub fn piece(&self, sq: u8) -> Option<char> {
        self.pos
            .board
            .get(sq as usize)
            .copied()
            .filter(|&p| p != EMPTY)
            .map(char::from)
    }

    pub fn white(&self) -> bool {
        self.pos.white
    }

    pub fn check(&self) -> bool {
        self.pos.in_check(self.white())
    }

    // Automatically claim the two claimable draws for both players.
    fn draw(&self) -> Option<&'static str> {
        if self.pos.insufficient() {
            return Some("Draw by insufficient material");
        }
        if self.halfmove >= 100 {
            return Some("Draw by fifty-move rule");
        }
        if self.halfmove >= 8 {
            let key = self.pos.repetition_key();
            let previous = self
                .history
                .iter()
                .rev()
                .take(self.halfmove)
                .skip(1)
                .step_by(2);
            if previous.filter(|&&pos| pos == key).nth(1).is_some() {
                return Some("Draw by threefold repetition");
            }
        }
        None
    }

    pub fn outcome(&self) -> Option<String> {
        if self.pos.moves().is_empty() {
            return Some(if self.check() {
                let winner = if self.white() { "Black" } else { "White" };
                format!("{winner} wins by checkmate")
            } else {
                "Draw by stalemate".into()
            });
        }
        self.draw().map(str::to_owned)
    }

    pub fn legal(&self) -> Vec<String> {
        if self.draw().is_some() {
            return Vec::new();
        }
        self.pos.moves().into_iter().map(Move::uci).collect()
    }

    fn push(&mut self, mv: Move) {
        self.history.push(self.pos.repetition_key());
        self.halfmove =
            if self.pos.at(mv.from).eq_ignore_ascii_case(&b'P') || self.pos.at(mv.to) != EMPTY {
                0
            } else {
                self.halfmove + 1
            };
        self.pos = self.pos.after(mv);
    }

    pub fn play(&mut self, uci: &str) -> bool {
        if self.draw().is_none()
            && let Some(mv) = self.pos.moves().into_iter().find(|m| m.uci() == uci)
        {
            self.push(mv);
            return true;
        }
        false
    }

    /// Format a legal move before playing it. Unknown input passes through unchanged.
    pub fn san(&self, uci: &str) -> String {
        let moves = self.pos.moves();
        let Some(&mv) = moves.iter().find(|m| m.uci() == uci) else {
            return uci.to_owned();
        };
        let piece = self.pos.at(mv.from);
        let kind = piece.to_ascii_uppercase();
        let mut san = String::new();
        if kind == b'K' && mv.from.abs_diff(mv.to) == 2 {
            san.push_str(if mv.from < mv.to { "O-O" } else { "O-O-O" });
        } else {
            let capture = self.pos.capture(mv) != EMPTY;
            let file = (b'a' + mv.from % 8) as char;
            if kind == b'P' {
                if capture {
                    san.push(file);
                }
            } else {
                san.push(kind as char);
                let mut others = moves
                    .iter()
                    .filter(|m| m.from != mv.from && m.to == mv.to && self.pos.at(m.from) == piece);
                if others.clone().next().is_some() {
                    let same_file = others.clone().any(|m| m.from % 8 == mv.from % 8);
                    if !same_file || others.any(|m| m.from / 8 == mv.from / 8) {
                        san.push(file);
                    }
                    if same_file {
                        san.push((b'1' + mv.from / 8) as char);
                    }
                }
            }
            if capture {
                san.push('x');
            }
            san.push_str(&name(mv.to));
            if mv.promotion != EMPTY {
                san.push('=');
                san.push(mv.promotion.to_ascii_uppercase() as char);
            }
        }
        let next = self.pos.after(mv);
        if next.in_check(next.white) {
            san.push(if next.moves().is_empty() { '#' } else { '+' });
        }
        san
    }

    pub fn fen(&self) -> String {
        let mut s = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                if let Some(piece) = self.piece(rank * 8 + file) {
                    if empty != 0 {
                        s.push((b'0' + empty) as char);
                        empty = 0;
                    }
                    s.push(piece);
                } else {
                    empty += 1;
                }
            }
            if empty != 0 {
                s.push((b'0' + empty) as char);
            }
            if rank > 0 {
                s.push('/');
            }
        }
        s.push_str(if self.white() { " w " } else { " b " });
        if self.pos.castles == 0 {
            s.push('-');
        }
        for (bit, letter) in "KQkq".chars().enumerate() {
            if self.pos.castles & (1 << bit) != 0 {
                s.push(letter);
            }
        }
        let ep = self.pos.ep.map(name).unwrap_or_else(|| "-".into());
        format!("{s} {ep} {} {}", self.halfmove, 1 + self.history.len() / 2)
    }

    /// Iterative deepening keeps the last completed result if time runs out.
    pub fn best(&self, level: u8) -> Option<String> {
        if self.draw().is_some() {
            return None;
        }
        let level = level.clamp(1, 5);
        let millis = [20, 55, 130, 320, 750][level as usize - 1];
        let search = Search {
            deadline: Instant::now() + Duration::from_millis(millis),
            extensions: [0, 0, 2, 4, 6][level as usize - 1],
        };
        let mut game = self.clone();
        let mut moves = self.pos.moves();
        self.pos.order(&mut moves);
        let mut best = *moves.first()?;
        for depth in 1..=level {
            let mut candidate = best;
            let mut score = -INF;
            for &mv in &moves {
                let Some(reply) = search.child(&mut game, mv, depth as i32 - 1, -INF, -score, 1)
                else {
                    return Some(best.uci());
                };
                if -reply > score {
                    score = -reply;
                    candidate = mv;
                }
            }
            best = candidate;
            if score >= MATE - 32 {
                break;
            }
            moves.sort_by_key(|&mv| mv != best);
        }
        Some(best.uci())
    }
}

const INF: i32 = 100_000;
const MATE: i32 = 90_000;

fn material(p: u8) -> i32 {
    match p.to_ascii_uppercase() {
        b'P' => 100,
        b'N' => 320,
        b'B' => 335,
        b'R' => 500,
        b'Q' => 925,
        b'K' => 20_000,
        _ => 0,
    }
}

impl Position {
    fn order(&self, moves: &mut [Move]) {
        moves.sort_unstable_by_key(|&mv| {
            let gain = material(self.capture(mv)) + material(mv.promotion);
            if gain == 0 {
                0
            } else {
                material(self.at(mv.from)).min(1000) - gain * 16
            }
        });
    }

    fn evaluate(&self) -> i32 {
        let mut score = [0; 2];
        let mut bishops = [0; 2];
        let mut pawns = [[0; 10]; 2];
        let mut heavy = 0;
        for (sq, &piece) in self.board.iter().enumerate() {
            if piece == EMPTY {
                continue;
            }
            let side = piece.is_ascii_uppercase() as usize;
            let file = (sq % 8) as i32;
            let row = (sq / 8) as i32;
            let rank = if side == 1 { row } else { 7 - row };
            let center = file.min(7 - file) + rank.min(7 - rank);
            let bonus = match piece.to_ascii_uppercase() {
                b'P' => {
                    pawns[side][file as usize + 1] += 1;
                    rank * rank * 2
                        + if (3..=4).contains(&file) {
                            6 * rank.min(3)
                        } else {
                            0
                        }
                }
                b'N' => center * 10,
                b'B' => {
                    bishops[side] += 1;
                    center * 5
                }
                b'R' => {
                    heavy += 1;
                    if rank == 6 { 25 } else { 0 }
                }
                b'Q' => {
                    heavy += 2;
                    center
                }
                _ => 0,
            };
            score[side] += material(piece) + bonus;
        }
        for side in 0..2 {
            if bishops[side] >= 2 {
                score[side] += 30;
            }
            for cols in pawns[side].windows(3) {
                if cols[1] > 0 {
                    score[side] -= 14 * (cols[1] - 1);
                    if cols[0] + cols[2] == 0 {
                        score[side] -= 10;
                    }
                }
            }
            let king = self.kings[side] as i32;
            let file = king % 8;
            let row = king / 8;
            let rank = if side == 1 { row } else { 7 - row };
            if heavy <= 2 {
                score[side] += 9 * (file.min(7 - file) + rank.min(7 - rank));
            } else if rank == 0 && matches!(file, 2 | 6) {
                score[side] += 40;
            } else {
                score[side] -= rank * 15;
            }
        }
        score[self.white as usize] - score[!self.white as usize]
    }
}

struct Search {
    deadline: Instant,
    extensions: i32,
}

impl Search {
    fn child(
        &self,
        game: &mut Game,
        mv: Move,
        depth: i32,
        alpha: i32,
        beta: i32,
        ply: i32,
    ) -> Option<i32> {
        let (pos, halfmove) = (game.pos, game.halfmove);
        game.push(mv);
        let result = self.negamax(game, depth, alpha, beta, ply);
        game.pos = pos;
        game.halfmove = halfmove;
        game.history.pop();
        result
    }

    fn negamax(
        &self,
        game: &mut Game,
        depth: i32,
        mut alpha: i32,
        beta: i32,
        ply: i32,
    ) -> Option<i32> {
        if Instant::now() >= self.deadline {
            return None;
        }
        let mut moves = game.pos.moves();
        if moves.is_empty() {
            return Some(if game.check() { ply - MATE } else { 0 });
        }
        if game.draw().is_some() {
            return Some(0);
        }
        if depth <= -self.extensions {
            return Some(game.pos.evaluate());
        }
        // At the horizon finish active capture sequences and allow check evasions.
        if depth <= 0 && !game.check() {
            alpha = alpha.max(game.pos.evaluate());
            if alpha >= beta {
                return Some(alpha);
            }
            moves.retain(|&mv| mv.promotion != EMPTY || game.pos.capture(mv) != EMPTY);
        }
        game.pos.order(&mut moves);
        for mv in moves {
            let score = -self.child(game, mv, depth - 1, -beta, -alpha, ply + 1)?;
            alpha = alpha.max(score);
            if alpha >= beta {
                break;
            }
        }
        Some(alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(board: &str, white: bool, castles: u8) -> Game {
        let mut game = Game::default();
        let pos = &mut game.pos;
        pos.board.fill(EMPTY);
        pos.white = white;
        pos.castles = castles;
        for (rank, row) in board.split('/').rev().enumerate() {
            let mut file = 0;
            for piece in row.bytes() {
                if piece.is_ascii_digit() {
                    file += (piece - b'0') as usize;
                } else {
                    let sq = 8 * rank + file;
                    pos.board[sq] = piece;
                    if piece.eq_ignore_ascii_case(&b'K') {
                        pos.kings[piece.is_ascii_uppercase() as usize] = sq as u8;
                    }
                    file += 1;
                }
            }
            assert_eq!(file, 8);
        }
        game
    }

    fn play(game: &mut Game, sequence: &str) {
        for uci in sequence.split_whitespace() {
            assert!(game.play(uci), "illegal {uci} in {}", game.fen());
        }
    }

    fn perft(pos: Position, depth: usize) -> usize {
        let moves = pos.moves();
        if depth == 1 {
            return moves.len();
        }
        moves
            .into_iter()
            .map(|mv| perft(pos.after(mv), depth - 1))
            .sum()
    }

    #[test]
    fn standard_perft_positions() {
        assert_eq!(perft(Game::default().pos, 4), 197_281);
        let kiwipete = position(
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R",
            true,
            15,
        );
        assert_eq!(perft(kiwipete.pos, 3), 97_862);
        let endgame = position("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8", true, 0);
        assert_eq!(perft(endgame.pos, 4), 43_238);
        let promotion = position("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R", true, 3);
        assert_eq!(perft(promotion.pos, 3), 62_379);
    }

    #[test]
    fn invalid_input_and_fen_clocks() {
        let mut game = Game::default();
        assert_eq!(game.piece(0), Some('R'));
        assert_eq!(game.piece(63), Some('r'));
        assert_eq!(game.piece(255), None);
        for invalid in ["", "K", "e2e5", "a7a6", "e2e4q", "♞f3"] {
            assert!(!game.play(invalid));
        }
        assert_eq!(
            game.fen(),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
        play(&mut game, "g1f3 g8f6 d2d4");
        assert_eq!(
            game.fen(),
            "rnbqkb1r/pppppppp/5n2/8/3P4/5N2/PPP1PPPP/RNBQKB1R b KQkq d3 0 2"
        );
    }

    #[test]
    fn castling_tracks_attacks_and_lost_rights() {
        let mut game = position("r3k2r/8/8/8/8/8/8/R3K2R", true, 15);
        assert_eq!(game.san("e1g1"), "O-O");
        play(&mut game, "e1g1 e8c8");
        assert_eq!(game.fen(), "2kr3r/8/8/8/8/8/8/R4RK1 w - - 2 2");
        let mut game = position("r3k2r/8/8/8/8/8/8/R3K2R", true, 15);
        play(&mut game, "a1a8");
        assert_eq!(game.pos.castles, 5);
        let mut through_check = position("k4r2/8/8/8/8/8/8/4K2R", true, 1);
        assert!(!through_check.play("e1g1"));
    }

    #[test]
    fn en_passant_legality_and_repetition() {
        let mut game = Game::default();
        play(&mut game, "e2e4 a7a6 e4e5 d7d5");
        assert_eq!(game.pos.repetition_key().ep, Some(43));
        assert_eq!(game.san("e5d6"), "exd6");
        play(&mut game, "e5d6");
        assert_eq!(game.piece(35), None);
        let mut pinned = position("k7/5p2/8/r5PK/8/8/8/8", false, 0);
        play(&mut pinned, "f7f5");
        assert!(!pinned.play("g5f6"));
        assert_eq!(pinned.pos.repetition_key().ep, None);
        let mut game = Game::default();
        play(&mut game, "e2e4 g8f6 g1f3 f6g8 f3g1 g8f6 g1f3 f6g8 f3g1");
        assert_eq!(
            game.outcome().as_deref(),
            Some("Draw by threefold repetition")
        );
        assert!(game.legal().is_empty());
        assert!(!game.play("e7e5"));
        assert!(game.best(3).is_none());
    }

    #[test]
    fn promotions_and_disambiguation() {
        let mut game = position("7k/1P6/8/8/8/8/8/7K", true, 0);
        assert!(!game.play("b7b8"));
        assert_eq!(game.san("b7b8q"), "b8=Q+");
        for suffix in ['q', 'r', 'b', 'n'] {
            let mut branch = game.clone();
            assert!(branch.play(&format!("b7b8{suffix}")));
            assert_eq!(branch.piece(57), Some(suffix.to_ascii_uppercase()));
        }
        let knights = position("7k/8/8/8/8/1N6/8/1N3N1K", true, 0);
        assert_eq!(knights.san("b1d2"), "Nb1d2");
        assert_eq!(knights.san("b3d2"), "N3d2");
        assert_eq!(knights.san("f1d2"), "Nfd2");
    }

    #[test]
    fn stalemate_insufficient_and_move_limit() {
        let stalemate = position("7k/5Q2/6K1/8/8/8/8/8", false, 0);
        assert_eq!(stalemate.outcome().as_deref(), Some("Draw by stalemate"));
        let bishops = position("7k/4b3/8/8/8/8/8/2B4K", true, 0);
        assert_eq!(
            bishops.outcome().as_deref(),
            Some("Draw by insufficient material")
        );
        let mut game = position("7k/8/8/8/8/8/8/R6K", true, 0);
        game.halfmove = 99;
        play(&mut game, "a1a2");
        assert_eq!(game.outcome().as_deref(), Some("Draw by fifty-move rule"));
    }

    #[test]
    fn all_levels_find_mate_without_mutating_game() {
        let mut game = Game::default();
        play(&mut game, "f2f3 e7e5 g2g4");
        for level in 1..=5 {
            assert_eq!(game.best(level).as_deref(), Some("d8h4"));
        }
        assert_eq!(game.san("d8h4"), "Qh4#");
        play(&mut game, "d8h4");
        assert!(game.check());
        assert_eq!(game.outcome().as_deref(), Some("Black wins by checkmate"));
        assert!(game.best(5).is_none());
    }
}
