use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::fs;
use crate::piece::{Point, Offset, KickType};
use crate::game_engine::{Move, BoardConfig, TetrominoTable, KickTable, GameConfig};
use std::io;

pub fn fetch_game_config(resources: &str) -> io::Result<GameConfig>{
    let path = if resources.is_empty(){
        Path::new(env!("CARGO_MANIFEST_DIR")).join("resources")
    }
    else{
        Path::new(resources).to_path_buf()
    };

    let board_text = fs::read_to_string(path.join("config.json"))?;
    let pieces_text = fs::read_to_string(path.join("tetrominoes.json"))?;
    let kicks_text = fs::read_to_string(path.join("wall_kicks.json"))?;

    let board = serde_json::from_str(&board_text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let pieces = serde_json::from_str(&pieces_text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let kicks = serde_json::from_str(&kicks_text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(GameConfig::new(board, pieces, kicks))
}

fn read(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join(file);
    fs::read_to_string(&path).expect("couldn't read file")
}

// Fetches game config from config.json in resources folder. Initializes BoardConfig struct
pub fn fetch_board_config() -> BoardConfig{
    serde_json::from_str(&read("config.json")).expect("Bad config.json")
}

pub fn fetch_moves(file_name: &str) -> Vec<Move>{
    let move_buffer = read(file_name);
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

    move_list

}

// Fetches all necessary data from tetrominoes.json in resources folder. 
// Returns a Hashmap<String, Tetromino> which gets passed into the NewType TetrominoTable
pub fn fetch_tetrominoes() -> TetrominoTable{
    serde_json::from_str(&read("tetrominoes.json")).expect("bad tetrominoes.json")
}

// Fetches all necessary data from wall_kicks.json in resources folder. 
// Returns a HashMap<KickType, KickOffsets> which gets passed into the NewType KickTable
pub fn fetch_wall_kicks() -> KickTable{
    serde_json::from_str(&read("wall_kicks.json")).expect("bad wall_kicks.json")
}
