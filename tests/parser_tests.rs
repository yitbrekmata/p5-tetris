use p5_tetris::parser;
use p5_tetris::game_engine::{KickTable};
use p5_tetris::piece::{KickOffsets, KickType, Offset}; 
use std::collections::{HashMap};

// #[test]
// fn test_parser_o(){
//     let parser = Parser::new("test1.txt");
    
//     let o_type = parser.piece("o"); 

//     let expected = TetrominoData
//     {
//         states: vec![
//             [Offset( 0,  1), Offset( 1,  1), Offset( 0,  0), Offset( 1,  0)],
//             [Offset( 0,  0), Offset( 1,  0), Offset( 0, -1), Offset( 1, -1)],
//             [Offset(-1,  0), Offset( 0,  0), Offset(-1, -1), Offset( 0, -1)],
//             [Offset(-1,  1), Offset( 0,  1), Offset(-1,  0), Offset( 0,  0)],
//         ],
//         wall_kick: KickTable::O
//     };

//     assert_eq!(&expected, o_type);
// }

#[test]
fn test_parser_wall_kick(){
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/resources/wall_kicks.json");
    let kick_table: KickTable = parser::fetch_wall_kicks();

    let test_table: KickTable = HashMap::from([
        (KickType::Normal, KickOffsets {
            o: vec![
                Offset( 0,  0),
                Offset( 0,  0),
                Offset( 0,  0),
                Offset( 0,  0),
                Offset( 0,  0),
            ],
            r: vec![
                Offset( 0,  0),
                Offset( 1,  0),
                Offset( 1, -1),
                Offset( 0,  2),
                Offset( 1,  2),
            ],
            t: vec![
                Offset( 0,  0),
                Offset( 0,  0),
                Offset( 0,  0),
                Offset( 0,  0),
                Offset( 0,  0),
            ],
            l: vec![
                Offset( 0,  0),
                Offset(-1,  0),
                Offset(-1, -1),
                Offset( 0,  2),
                Offset(-1,  2),
            ],
        }),
        (KickType::I, KickOffsets {
            o: vec![
                Offset( 0,  0),
                Offset(-1,  0),
                Offset( 2,  0),
                Offset(-1,  0),
                Offset( 2,  0),
            ],
            r: vec![
                Offset(-1,  0),
                Offset( 0,  0),
                Offset( 0,  0),
                Offset( 0,  1),
                Offset( 0, -2),
            ],
            t: vec![
                Offset(-1,  1),
                Offset( 1,  1),
                Offset(-2,  1),
                Offset( 1,  0),
                Offset(-2,  0),
            ],
            l: vec![
                Offset( 0,  1),
                Offset( 0,  1),
                Offset( 0,  1),
                Offset( 0, -1),
                Offset( 0,  2),
            ],
        }),
        (KickType::O, KickOffsets {
            o: vec![
                Offset( 0,  0),
            ],
            r: vec![
                Offset( 0, -1),
            ],
            t: vec![
                Offset(-1, -1),
            ],
            l: vec![
                Offset(-1,  0),
            ],
        }),
    ]);
    
    assert_eq!(kick_table, test_table);
}