use p5_tetris::{game_board, parser}; 
use p5_tetris::game_engine::{GameEngine, Move, advance_multiplayer_frame};
use p5_tetris::bot::{MultiPlayerBot, MultiTreeSearchBot, MultiRandomBot, TetrisAction, TreeSearchBotType, to_move};
use clap::Parser;
use std::path::Path;
use std::fs;

const ALL_ACTIONS: [TetrisAction; 7] = [
    TetrisAction::C,
    TetrisAction::W,
    TetrisAction::L,
    TetrisAction::R,
    TetrisAction::D,
    TetrisAction::H,
    TetrisAction::E,
];
// Soley for the random bot

enum AnyBot {
    Good(MultiTreeSearchBot),
    Bad(MultiRandomBot),
}

impl AnyBot {
    fn from_name(name: &str, config: &Path) -> AnyBot {
        match name {
            "good-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicGoodBot)),
            "deep-good-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepGoodBot)),

            "balance-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicAllRounder)),
            "deep-balance-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepAllRounder)),

            "tetris-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicLineHunter)),
            "deep-tetris-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepLineHunter)),

            "survivor-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicSurvivor)),
            "deep-survivor-bot" => AnyBot::Good(MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepSurvivor)),

            "bad-bot"  => AnyBot::Bad(MultiRandomBot::new(config)),
            _ => panic!("unknown bot: {name} (see --list-bots)"), // AnyBot::Good(MultiTreeSearchBot::new(config)) for the lols and see how far they make it
        }
    }

    fn get_move(&self) -> TetrisAction {
        match self { 
            AnyBot::Good(bot) => bot.get_move(), 
            AnyBot::Bad(bot) => bot.get_move() 
        }
    }

    fn update_with(&mut self, actions: &[TetrisAction]) {
        match self { 
            AnyBot::Good(bot) => bot.update_with(actions), 
            AnyBot::Bad(bot) => bot.update_with(actions) 
        }
    }
}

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

    #[arg(long = "list-bots")]
    list_bots: bool,                 // a bool field = a flag with no value

    #[arg(long = "trace-bot-run", requires_all = ["p1", "p2", "o1", "o2"])]
    trace_bot_run: bool,

    #[arg(long = "p1")] p1: Option<String>,   // bot name for player 1
    #[arg(long = "p2")] p2: Option<String>,   // bot name for player 2
    #[arg(long = "o1")] o1: Option<String>,   // trace file to write for player 1
    #[arg(long = "o2")] o2: Option<String>,   // trace file to write for player 2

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

    // print thie names
    if args.list_bots {
        println!("good-bot");
        println!("deep-good-bot");
        
        println!("balance-bot");
        println!("deep-balance-bot");

        println!("tetris-bot");
        println!("deep-tetris-bot");

        println!("survivor-bot");
        println!("deep-survivor-bot");

        println!("bad-bot");
    }

    else if args.trace_bot_run  {
        run_bot_game(args.p1, args.p2, args.o1, args.o2, &resource_path);
    }

    else if !args.simulate_inputs_multi_player.is_empty() {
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

/// Runs one multiplayer game for the bots against each other
/// then prints final board
fn run_bot_game(bot1_name: Option<String>, bot2_name: Option<String>, bot1_trace: Option<String>, bot2_trace: Option<String>, resource_path: &Path) {
    let mut engines = vec![GameEngine::new(resource_path.to_str().unwrap()), GameEngine::new(resource_path.to_str().unwrap())];
    let mut frame = 0;
    
    let mut bot1 = AnyBot::from_name(&bot1_name.unwrap(), resource_path);
    let mut bot2 = AnyBot::from_name(&bot2_name.unwrap(), resource_path);

    let mut trace1 = String::new(); 
    let mut trace2 = String::new(); 


    while !engines[0].board.is_over && !engines[1].board.is_over{ // frame check for timeout
        let action_from_bot1 = bot1.get_move();
        let action_from_bot2 = bot2.get_move();

        trace1.push(action_to_char(action_from_bot1));
        trace2.push(action_to_char(action_from_bot2));

        advance_multiplayer_frame(&mut engines, &[Some(to_move(action_from_bot1)), Some(to_move(action_from_bot2))], frame);


        bot1.update_with(&[action_from_bot1, action_from_bot2]);
        bot2.update_with(&[action_from_bot2, action_from_bot1]);

        frame+=1;
    }

    // do the thing where we write to a file
    fs::write(bot1_trace.unwrap(), &trace1).expect("failed to write t1.txt");
    fs::write(bot2_trace.unwrap(), &trace2).expect("failed to write t2.txt");


    print!("{}", side_by_side_print(&engines));
}

// convert an enum Move type (our representation) to a TetrisAction
fn action_to_char(move_cmd: TetrisAction) -> char {
    let to_return = match move_cmd {
        TetrisAction::C => 'C', //weird but im mapping dec -> char
        TetrisAction::W => 'W',
        TetrisAction::L => 'L',
        TetrisAction::R => 'R', 
        TetrisAction::D => 'D',
        TetrisAction::H => 'H',
        TetrisAction::E => 'E',
    };
    return to_return;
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