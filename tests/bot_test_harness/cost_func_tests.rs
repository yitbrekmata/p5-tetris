use p5_tetris::bot::TetrisAction::C;
use p5_tetris::game_board::GameBoard;
use p5_tetris::piece::{KickType, Offset, Piece, Point, Tetromino};

/*
Will change if we reweigh our weights as set out in game_board

Recall: (change on update to these weights)
const HOLE_WEIGHT: usize = 5;
const FLATNESS_WEIGHT: usize = 1;
const HEIGHT_WEIGHT: usize = 2;

cost = fill_needed * FLATNESS_WEIGHT + holes * HOLE_WEIGHT + max_height * HEIGHT_WEIGHT
  - height of a column = (row index of its topmost block) + 1, row 0 is the floor
  - hole = empty cell with a block somewhere above it in the same column
  - fill_needed = sum over columns of (max_height - height), skipping the
    deepest well (first column with the minimum height)
*/

const HOLE_WEIGHT: i32 = 5;
const FLATNESS_WEIGHT: i32 = 1;
const HEIGHT_WEIGHT: i32 = 2;

const WIDTH: usize = 10;
const HEIGHT: usize = 20;

fn expected(fill_needed: i32, holes: i32, max_height: i32) -> i32 {
    fill_needed * FLATNESS_WEIGHT + holes * HOLE_WEIGHT + max_height * HEIGHT_WEIGHT
}

/// Builds a 10x22 board from an ASCII picture.
/// The picture is written like you'd see it on screen, so the
/// LAST line is row 0 (the floor). '#' is a locked block (1), '@' is a cell of the
/// currently falling, unlocked piece (2), anything else is empty (0).
/// Lines shorter than the board width are padded with empty cells.
fn board_from_picture(picture: &[&str]) -> GameBoard {
    let dummy = Tetromino::new(vec![[Offset(0, 0); 4]; 4], KickType::O); // This would be a square
    let hard_coded_seed_value = [6, 7, 6, 7, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4];
    let mut board = GameBoard::new(Piece::new(dummy, Point(4, 20)), hard_coded_seed_value, WIDTH, HEIGHT);

    for (i, line) in picture.iter().rev().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            match ch {
                '.' => board.game_matrix[i][col] = 0,
                '#' => board.game_matrix[i][col] = 1,
                '@' => board.game_matrix[i][col] = 2,
                _ => {}
            }
        }
    }
    board
}

#[test]
fn test_cost_empty_board_is_zero() {
    let board = board_from_picture(&[]);
    assert_eq!(board.cost(), 0);
}

#[test]
fn test_cost_single_full_bottom_row() { // fail
    // All heights 1, no holes, perfectly flat.
    let board = board_from_picture(&["##########"]);
    assert_eq!(board.cost(), expected(0, 0, 1)); // 2
}

#[test]
fn test_cost_single_block_on_floor() { // fail
    // heights = [1,0,0,0,0,0,0,0,0,0], max = 1
    // deepest well = col 1 (first min) is skipped, cols 2..9 each need 1 -> fill 8
    let board = board_from_picture(&["#........."]);
    assert_eq!(board.cost(), expected(8, 0, 1)); // 10
}

#[test]
fn test_cost_single_hole() { // fail
    // col 0: block at row 1, empty at row 0 -> height 2, 1 hole
    // max = 2, well = col 1, cols 2..9 each need 2 -> fill 16
    let board = board_from_picture(&[
        "#.........",
        "..........",
    ]);
    assert_eq!(board.cost(), expected(16, 1, 2)); // 25
}

#[test]
fn test_cost_hole_under_flat_surface() { // fail
    // Flat height 2 everywhere, one hole at (col 3, row 0).
    let board = board_from_picture(&[
        "##########",
        "###.######",
    ]);
    assert_eq!(board.cost(), expected(0, 1, 2)); // 9
}

#[test]
fn test_cost_multiple_holes_in_one_column() { // fail
    // col 0 has blocks at rows 4 and 2, empties at rows 3, 1, 0 -> 3 holes, height 5
    // every other column has height 1
    // max = 5, well = col 1 (first min) skipped, cols 2..9 each need 4 -> fill 32
    let board = board_from_picture(&[
        "#.........",
        "..........",
        "#.........",
        "..........",
        ".#########",
    ]);
    assert_eq!(board.cost(), expected(32, 3, 5)); // 57
}

#[test]
fn test_cost_single_deep_well_is_not_penalized() { // fail
    // cols 0..8 height 4, col 9 empty: the well is ignored for flatness.
    let board = board_from_picture(&[
        "#########.",
        "#########.",
        "#########.",
        "#########.",
    ]);
    assert_eq!(board.cost(), expected(0, 0, 4)); // 8
}

#[test]
fn test_cost_only_one_well_is_forgiven() { // fail
    // cols 0..7 height 2, cols 8 and 9 empty.
    // well = col 8 (first min), col 9 still needs 2 -> fill 2
    let board = board_from_picture(&[
        "########..",
        "########..",
    ]);
    assert_eq!(board.cost(), expected(2, 0, 2)); // 6
}


#[test]
fn test_cost_taller_flat_board_is_worse() { // fail
    let short = board_from_picture(&["#########."]);
    let tall = board_from_picture(&[
        "#########.",
        "#########.",
        "#########.",
    ]);
    assert!(tall.cost() > short.cost());
}

#[test]
fn test_cost_flat_is_better_than_bumpy_with_same_cells() { // fail
    // Both boards keep the same right-side well; the bumpy one also has holes.
    let flat = board_from_picture(&[
        "#########.",
        "#########.",
    ]);
    let bumpy = board_from_picture(&[
        "#.#.#.#.#.",
        "#########.",
        "#.#.#.#.#.",
    ]);
    assert!(bumpy.cost() > flat.cost());
}

// ---------------------------------------------------------------------------
// Unlocked (falling) piece cells must be ignored: only locked blocks (1) count.
// ---------------------------------------------------------------------------

#[test]
fn test_cost_falling_piece_on_empty_board_is_zero() {
    // An unlocked T piece hovering in the air is not part of the stack.
    let board = board_from_picture(&[
        "....@.....",
        "...@@@....",
        "..........",
        "..........",
    ]);
    assert_eq!(board.cost(), 0);
}

#[test]
fn test_cost_falling_piece_does_not_create_holes_or_height() {
    // The falling I piece over a flat floor must not make the empty cells
    // under it count as holes, or raise the max height.
    let locked_only = board_from_picture(&["##########"]);
    let with_falling = board_from_picture(&[
        "...@@@@...",
        "..........",
        "..........",
        "##########",
    ]);
    assert_eq!(with_falling.cost(), locked_only.cost());
    assert_eq!(with_falling.cost(), expected(0, 0, 1)); // 2
}

#[test]
fn test_cost_falling_piece_resting_on_stack_is_ignored() {
    // Piece has landed but not locked yet: it still shouldn't change the cost.
    let locked_only = board_from_picture(&[
        "#.........",
        "##..#.....",
    ]);
    let with_falling = board_from_picture(&[
        "@@........",
        "#@@.......",
        "##..#.....",
    ]);
    assert_eq!(with_falling.cost(), locked_only.cost());
}

#[test]
fn test_cost_falling_piece_inside_well_is_ignored() { // fail
    // An unlocked I piece dropping into the well must not "fill" it.
    let locked_only = board_from_picture(&[
        "#########.",
        "#########.",
        "#########.",
        "#########.",
    ]);
    let with_falling = board_from_picture(&[
        "#########@",
        "#########@",
        "#########@",
        "#########@",
    ]);
    assert_eq!(with_falling.cost(), locked_only.cost());
    assert_eq!(with_falling.cost(), expected(0, 0, 4)); // 8
}
