use p5_tetris::game_board; 
use p5_tetris::parser::{Parser}; 
use p5_tetris::game_engine::{GameEngine};

fn main() {
    let mut engine = GameEngine::new("cli-tests/single-player/soft-drop.txt");
    
    for cmd in engine.parser.move_list.clone().into_iter(){
        engine.advance_frame(cmd);
    }

    println!("{}", engine.board_state());

}