use std::fs;

use p5_tetris::game_engine::{GameEngine}; 
use p5_tetris::parser; 
use std::path::Path;


fn test_engine_harness(resource_path: &str, move_path: &str, expected_path: &str){
    // Initialized with path to inputs
    let mut engine = GameEngine::new(resource_path); 
    let mut moves = parser::fetch_moves(move_path);

    for cmd in moves.into_iter(){
        engine.advance_frame(cmd);
    }

    let actual = engine.board_state(); 
    let expected = fs::read_to_string(expected_path).unwrap(); 

    assert_eq!(actual, expected); 
}

#[test]
fn test_drop_after_doing_nothing(){
    let resource_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources");

    let move_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests/single-player")
        .join("drop-after-doing-nothing.txt");

    let expected_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests/single-player")
        .join("drop-after-doing-nothing.expect");

    test_engine_harness(resource_path.to_str().unwrap(), move_path.to_str().unwrap(), expected_path.to_str().unwrap()); 
}