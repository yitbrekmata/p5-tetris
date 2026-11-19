use p5_tetris::bot::{SinglePlayerBot, MultiPlayerBot, TreeSearchBot, MultiTreeSearchBot};
use std::path::PathBuf;

// Each module's #[test] functions are reported separately, e.g.
// `cost_func_tests::test_cost_single_hole ... FAILED`.
// Run all of them with:   cargo test --test bot_test
// Run one group with:     cargo test --test bot_test cost_func_tests
#[path = "bot_test_harness/cost_func_tests.rs"]
mod cost_func_tests;
#[path = "bot_test_harness/survival_tests.rs"]
mod survival_tests;

pub type MySinglePlayerBot = TreeSearchBot; 

#[test]
fn create_bot_and_get_any_action_test() {
    let config_path: PathBuf = "resources".into();
    let mut bot = MySinglePlayerBot::new(&config_path);
    let m = bot.get_move();
    bot.update_with(m);
}

pub type MyMultiPlayerBot = MultiTreeSearchBot;

#[test]
fn create_mut_bot_and_get_any_action_test() {
    let config_path: PathBuf = "resources".into();
    let mut bot = MyMultiPlayerBot::new(&config_path);
    let m = bot.get_move();
    bot.update_with(&[m, p5_tetris::bot::TetrisAction::E]);
}