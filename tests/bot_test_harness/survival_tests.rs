use p5_tetris::bot::{SinglePlayerBot, TetrisAction, TreeSearchBot};
use p5_tetris::game_engine::{GameEngine, Move};
use std::path::Path;

const MOVES_TO_SURVIVE: usize = 40;
// Safety net so a stuck bot can't loop forever. A placement takes at most a
// handful of key presses, so this is far more frames than 40 placements need.
const MAX_FRAMES: usize = MOVES_TO_SURVIVE * 200;

fn to_move(action: TetrisAction) -> Move {
    match action {
        TetrisAction::C => Move::C,
        TetrisAction::W => Move::W,
        TetrisAction::L => Move::L,
        TetrisAction::R => Move::R,
        TetrisAction::D => Move::D,
        TetrisAction::H => Move::H,
        TetrisAction::E => Move::E,
    }
}

/// One game, one bot: the bot must place 40 pieces (40 hard drops) without topping out.
#[test]
fn bot_survives_40_moves() {
    let resource_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
    let mut engine = GameEngine::new(resource_path.to_str().unwrap());
    let mut bot = TreeSearchBot::new(&resource_path);

    let mut moves_made = 0;
    let mut frames = 0;

    while moves_made < MOVES_TO_SURVIVE && !engine.board.is_over && frames < MAX_FRAMES {
        let action = bot.get_move();
        if action == TetrisAction::H {
            moves_made += 1; // a hard drop locks the piece = one move
        }
        engine.advance_frame(to_move(action)); // play it in the real game
        bot.update_with(action);               // and keep the bot's copy in sync
        frames += 1;
    }

    println!("Final board after {moves_made} moves ({frames} frames):");
    println!("{}", engine.board_state());

    assert!(
        !engine.board.is_over,
        "bot topped out after only {moves_made} moves"
    );
    assert_eq!(
        moves_made, MOVES_TO_SURVIVE,
        "bot only made {moves_made} moves in {frames} frames"
    );
}
