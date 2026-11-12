use p5_tetris::parser::{KickTable, Parser, TetrominoData};
use p5_tetris::piece::{Offset}; 

#[test]
fn test_parser_o(){
    let parser = Parser::new("test1.txt");
    
    let o_type = parser.piece("o"); 

    let expected = TetrominoData
    {
        states: vec![
            [Offset( 0,  1), Offset( 1,  1), Offset( 0,  0), Offset( 1,  0)],
            [Offset( 0,  0), Offset( 1,  0), Offset( 0, -1), Offset( 1, -1)],
            [Offset(-1,  0), Offset( 0,  0), Offset(-1, -1), Offset( 0, -1)],
            [Offset(-1,  1), Offset( 0,  1), Offset(-1,  0), Offset( 0,  0)],
        ],
        wall_kick: KickTable::O
    };

    assert_eq!(&expected, o_type);
}