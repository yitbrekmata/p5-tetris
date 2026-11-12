use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::fs;
use crate::piece::Offset;


// config.json
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub width: usize,
    pub height: usize,
    pub gravity: u8,
    pub gravity_decrease: u8,
    pub lock_delay: u8,
    pub random_seed: [u8; 16],
}

// one entry in tetrominoes.json
#[derive(Debug, Clone, Deserialize, PartialEq)] // not Copy: contains a Vec
pub struct TetrominoData {
    pub states: Vec<[Offset; 4]>, // 4 rotation states, 4 cells each
    pub wall_kick: KickTable,     // "Normal" / "I" / "O"
}

// The values of "wall_kick" and the top-level keys of wall_kicks.json
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum KickTable {
    Normal,
    I,
    O,
}
// one table in wall_kicks.json: offsets for each rotation state
#[derive(Debug, Clone, Deserialize)]
pub struct Kicks {
    pub o: Vec<Offset>,
    pub r: Vec<Offset>,
    pub t: Vec<Offset>,
    pub l: Vec<Offset>,
}


#[derive(Debug, Clone, Copy)]
pub enum Move {
    C,
    W,
    L,
    R,
    D,
    H,
    E,
}

pub struct Parser {
    pub config: Config,
    pub tetrominoes: HashMap<String, TetrominoData>,
    pub wall_kicks: HashMap<KickTable, Kicks>,
    pub move_list: Vec<Move>,
}

impl Parser {
    pub fn new(move_file_name: &str) -> Self {
        let config: Config = serde_json::from_str(&Self::read("config.json")).expect("bad config.json");
        let tetrominoes: HashMap<String, TetrominoData> = serde_json::from_str(&Self::read("tetrominoes.json")).expect("bad tetrominoes.json");
        let wall_kicks: HashMap<KickTable, Kicks> =serde_json::from_str(&Self::read("wall_kicks.json")).expect("bad wall_kicks.json");

        let move_buffer = &Self::read(move_file_name);
        let mut move_list: Vec<Move> = Vec::new();

        let chars: Vec<char> = move_buffer
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();

        for char in chars {
            let cur_move: Move = match char.to_ascii_lowercase() {
                'c' => Move::C,
                'w' => Move::W,
                'l' => Move::L,
                'r' => Move::R,
                'd' => Move::D,
                'h' => Move::H,
                'e' => Move::E,
                _ => Move::E,
            };

            move_list.push(cur_move);
        }

        

    
        Parser { config, tetrominoes, wall_kicks, move_list }
    }

    fn read(file: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join(file);
        fs::read_to_string(&path).expect("couldn't read file")
    }

    pub fn piece(&self, name: &str) -> &TetrominoData {
        &self.tetrominoes[name]
    }

    // the kick table that applies to a given piece
    pub fn kicks_for(&self, name: &str) -> &Kicks {
        &self.wall_kicks[&self.piece(name).wall_kick]
    }
}