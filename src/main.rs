use p5_tetris::game_board; 
use p5_tetris::parser::{Parser}; 
use p5_tetris::game_engine::{GameEngine};

fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/cli-tests/single-player/soft-drop.txt");
    let mut engine = GameEngine::new(path);
    
    for cmd in engine.parser.move_list.clone().into_iter(){
        engine.advance_frame(cmd);
    }

    println!("{}", engine.board_state());

}