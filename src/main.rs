use p5_tetris::{game_board, parser}; 
use p5_tetris::game_engine::{GameEngine};
use clap::Parser;
use std::path::Path;

#[derive(Parser, Debug)]
struct Args{
    #[arg(long = "simulate-inputs-single-player", default_value_t = "drop-after-doing-nothing.txt".to_string())]
    simulate_inputs_single_player: String, 

    #[arg(long = "resources", default_value_t = "resources".to_string())]
    resources: String
}

fn main() {
    let args = Args::parse(); 

    let move_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests/single-player")
        .join(&args.simulate_inputs_single_player);

    let resource_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(&args.resources);
    
    // Initialized with path to inputs
    let mut engine = GameEngine::new(resource_path.to_str().unwrap());

    let mut moves = parser::fetch_moves(move_path.to_str().unwrap());
    
    for cmd in moves.into_iter(){
        println!("Handling {:?}", cmd); 
        engine.advance_frame(cmd);
        println!("{}", engine.board_state());
        println!("\n\n\n")
    }

    println!("{}", engine.board_state());
}