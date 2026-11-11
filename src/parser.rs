use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::fs;

pub type Offset = (i32, i32); // [x, y] arrays become tuples

// config.json
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub width: usize,
    pub height: usize,
    pub gravity: u32,
    pub gravity_decrease: u32,
    pub lock_delay: u32,
    pub random_seed: [u8; 16],
}

// one entry in tetrominoes.json
#[derive(Debug, Clone, Deserialize)]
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

pub struct Parser {
    pub config: Config,
    pub tetrominoes: HashMap<String, TetrominoData>,
    pub wall_kicks: HashMap<KickTable, Kicks>,
}

impl Parser {
    pub fn new() -> Self {
        let config: Config = serde_json::from_str(&Self::read("config.json")).expect("bad config.json");
        let tetrominoes: HashMap<String, TetrominoData> = serde_json::from_str(&Self::read("tetrominoes.json")).expect("bad tetrominoes.json");
        let wall_kicks: HashMap<KickTable, Kicks> =serde_json::from_str(&Self::read("wall_kicks.json")).expect("bad wall_kicks.json");
    
        Parser { config, tetrominoes, wall_kicks }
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