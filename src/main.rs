use p5_tetris::{game_board, parser}; 
use p5_tetris::game_engine::{GameEngine, Move, advance_multiplayer_frame};
use clap::Parser;
use std::path::Path;

#[derive(Parser, Debug)]
struct Args{
    #[arg(
        long = "simulate-inputs-single-player",
        default_value = "drop-after-doing-nothing.txt",
        conflicts_with = "simulate_inputs_multi_player"
    )]
    simulate_inputs_single_player: String,

    #[arg(long = "simulate-inputs-multi-player", num_args = 1..)]
    simulate_inputs_multi_player: Vec<String>,

    #[arg(long = "resources", default_value = "resources")]
    resources: String,
}

// Number of board lines to print per player (20 visible rows + 2 hidden spawn rows).
const OUTPUT_LINES: usize = 22;
// Gap between boards printed side by side.
const BOARD_SEPARATOR: &str = "    ";

fn main() {
    let args = Args::parse();

    let resource_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests")
        .join(&args.resources);

    if !args.simulate_inputs_multi_player.is_empty() {
        run_multi_player(&args.simulate_inputs_multi_player, &resource_path);
    } else {
        run_single_player(&args.simulate_inputs_single_player, &resource_path);
    }
}

/// Resolves an input file the same way for both modes: relative names are looked up
/// in cli-tests/, absolute paths (e.g. the mktemp files runt passes) are used as-is.
fn input_path(file: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests")
        .join(file)
        .to_str()
        .unwrap()
        .to_string()
}

fn run_single_player(input_file: &str, resource_path: &Path) {
    // Initialized with path to inputs
    let mut engine = GameEngine::new(resource_path.to_str().unwrap());
    let moves = parser::fetch_moves(&input_path(input_file));

    for command in moves {
        engine.advance_frame(command);
    }

    print!("{}", engine.board_state());
}

/// Runs one game per input file, all advancing one frame at a time together,
/// then prints every player's board side by side.
fn run_multi_player(input_files: &[String], resource_path: &Path) {
    // our input files will be the similar to how it worked for single player
    // we just have to loop through what is in our input files and push it to a list of all
    // the engines we currently have running.
    let mut engines: Vec<GameEngine> = Vec::new();
    let mut move_lists: Vec<Vec<Move>> = Vec::new();

    for file in input_files {
        engines.push(GameEngine::new(resource_path.to_str().unwrap()));
        move_lists.push(parser::fetch_moves(&input_path(file)));
    }

    // Step every player's game frame by frame so they stay in sync (garbage will
    // need this later). A player whose inputs ran out just stops advancing.
    let num_frames = move_lists.iter().map(|moves| moves.len()).max().unwrap_or(0);
    for frame in 0..num_frames {
        // this frame's move for each player (None if their input file ran out)
        let moves: Vec<Option<Move>> = move_lists.iter().map(|list| list.get(frame).copied()).collect();
        // advance both players + handle garbage (shared with the multiplayer bot, see game_engine.rs)
        advance_multiplayer_frame(&mut engines, &moves, frame);
    }

    print!("{}", side_by_side_print(&engines));
}

/// Joins each player's serialized board line by line, separated by four spaces,
/// keeping only the top 22 lines of each board.
fn side_by_side_print(engines: &[GameEngine]) -> String {
    let boards: Vec<String> = engines.iter().map(|engine| engine.board_state()).collect();

    let mut board_lines: Vec<Vec<&str>> = Vec::new();

    // Get each board into the board lines vec
    // each board has 22 lines, so we take at max 22 lines from our board.lines() call
    // .lines returns an iterator, where each value is the line of text
    // take also 'takes' those 22 lines I was talking about
    for board in &boards {
        let mut lines: Vec<&str> = Vec::new();
        for line in board.lines().take(OUTPUT_LINES) {
            lines.push(line);
        }
        board_lines.push(lines);
    }

    let num_lines = board_lines.iter().map(|lines| lines.len()).max().unwrap();
    let mut out = String::new();
    for i in 0..num_lines {
        // build one line at a time
        let row: Vec<&str> = board_lines
            .iter()
            .map(|lines| lines.get(i).copied().unwrap_or(""))
            .collect();
        out.push_str(&row.join(BOARD_SEPARATOR));
        out.push('\n');
    }
    out
}