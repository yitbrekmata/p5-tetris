use std::fs;

use p5_tetris::game_engine::{GameEngine}; 
use p5_tetris::parser; 
use std::path::Path;


fn test_engine_harness(move_dir: &str, expected_dir: &str){
    let resource_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .to_str()
        .unwrap()
        .to_string();

    let move_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests/single-player")
        .join(move_dir)
        .to_str()
        .unwrap()
        .to_string();

    let expected_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests/single-player")
        .join(expected_dir)
        .to_str()
        .unwrap()
        .to_string();

    // Initialized with path to inputs
    let mut engine = GameEngine::new(&resource_path); 
    let mut moves = parser::fetch_moves(&move_path);

    for cmd in moves.into_iter(){
        engine.advance_frame(cmd);
    }

    let actual = engine.board_state(); 
    let expected = fs::read_to_string(&expected_path).unwrap(); 

    assert_eq!(actual, expected); 
}

#[test]
fn test_drop_after_doing_nothing(){
    let move_path = "drop-after-doing-nothing.txt"; 
    let expected_path = "drop-after-doing-nothing.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_drop_two_after_doing_nothing(){
    let move_path = "drop-two-after-doing-nothing.txt"; 
    let expected_path = "drop-two-after-doing-nothing.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_hard_drop_right_hard_drop(){
    let move_path = "hard-drop-right-hard-drop.txt"; 
    let expected_path = "hard-drop-right-hard-drop.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_hard_drop(){
    let move_path = "hard-drop.txt"; 
    let expected_path = "hard-drop.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_last_minute_soft_drop(){
    let move_path = "last-minute-soft-drop.txt"; 
    let expected_path = "last-minute-soft-drop.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_line_clear(){
    let move_path = "line-clear.txt"; 
    let expected_path = "line-clear.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_move_left(){
    let move_path = "move-left.txt"; 
    let expected_path = "move-left.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_move_right(){
    let move_path = "move-right.txt"; 
    let expected_path = "move-right.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_rotate_counter_clockwise(){
    let move_path = "rotate-counter-clockwise.txt"; 
    let expected_path = "rotate-counter-clockwise.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_soft_drop(){
    let move_path = "soft-drop.txt"; 
    let expected_path = "soft-drop.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_start_soft_drop_but_stop(){
    let move_path = "start-soft-drop-but-stop.txt"; 
    let expected_path = "start-soft-drop-but-stop.expect"; 

    test_engine_harness(move_path, expected_path); 
}

#[test]
fn test_topped_out(){
    let move_path = "topped-out.txt"; 
    let expected_path = "topped-out.expect"; 

    test_engine_harness(move_path, expected_path); 
}