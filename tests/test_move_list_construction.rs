// use p5_tetris::parser::{Move, Parser};

// // Parser::read joins paths onto resources/, so test inputs are reached via "../tests/".
// fn parse(file: &str) -> Vec<Move> {
//     Parser::new(&format!("../tests/{file}")).move_list
// }

// // Move doesn't derive Debug/PartialEq, so turn each move back into its letter for comparisons.
// fn to_string(moves: &[Move]) -> String {
//     moves
//         .iter()
//         .map(|m| match m {
//             Move::C => 'C',
//             Move::W => 'W',
//             Move::L => 'L',
//             Move::R => 'R',
//             Move::D => 'D',
//             Move::H => 'H',
//             Move::E => 'E',
//         })
//         .collect()
// }

// // test1.txt: a single line of mixed moves. Every move must be kept, in file order.
// #[test]
// fn test1() {
//     let moves = parse("test1.txt");
//     let expected = "HHRRHWLLLLHWLLHRRHWLHWRRRRRH";

//     assert_eq!(moves.len(), expected.len());
//     assert!(matches!(moves[0], Move::H), "index 0 should be the first move in the file");
//     assert!(matches!(moves[moves.len() - 1], Move::H), "last index should be the last move in the file");
//     assert_eq!(to_string(&moves), expected);
// }

// // test2.txt: E's spread over many lines, including a blank line and no trailing newline.
// // Whitespace must be ignored, so we should get exactly the 810 non-whitespace characters.
// #[test]
// fn test2() {
//     let moves = parse("test2.txt");

//     assert_eq!(moves.len(), 810);
//     assert!(moves.iter().all(|m| matches!(m, Move::E)));
// }

// // test3.txt: one repeated move followed by a trailing newline, which must not become a move.
// #[test]
// fn test3() {
//     let moves = parse("test3.txt");

//     assert_eq!(moves.len(), 10);
//     assert_eq!(to_string(&moves), "LLLLLLLLLL");
// }