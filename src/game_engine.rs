
use crate::game_board::GameBoard;
use crate::randomizer::{self, BagRandomizer};
use crate::parser::{Parser, KickTable};
use crate::piece::{Piece, PieceDesc, Shape};


pub struct GameEngine {
    board: GameBoard, 
    randomizer: BagRandomizer<Shape>, 
    parser: Parser, 
    frame_count: u8, 
    is_valid: bool, 
}


impl GameEngine  {
    // Instantiates a parser, gameboard, randomizer_bag
    pub fn new() -> Self{
        let parser: Parser = Parser::new();
        let width = parser.config.width;
        let height = parser.config.height;
        let board = vec![vec![0u8; width]; height];

        let shape_o = Shape::O(PieceDesc {
            rotations: parser.tetrominoes["o"],
            wall_kick: parser.wall_kicks[&KickTable::O]
        });
        let shape_i = Shape::I(PieceDesc {
            rotations: parser.tetrominoes["i"],
            wall_kick: parser.wall_kicks[&KickTable::I] 
        });
        let shape_j = Shape::J(PieceDesc {
            rotations: parser.tetrominoes["j"],
            wall_kick: parser.wall_kicks[&KickTable::Normal] 
        });
        let shape_l = Shape::L(PieceDesc {
            rotations: parser.tetrominoes["l"],
            wall_kick: parser.wall_kicks[&KickTable::Normal] 
        });
        let shape_s = Shape::S(PieceDesc {
            rotations: parser.tetrominoes["s"],
            wall_kick: parser.wall_kicks[&KickTable::Normal] 
        });
        let shape_t = Shape::T(PieceDesc {
            rotations: parser.tetrominoes["t"],
            wall_kick: parser.wall_kicks[&KickTable::Normal] 
        });
        let shape_z = Shape::Z(PieceDesc {
            rotations: parser.tetrominoes["z"],
            wall_kick: parser.wall_kicks[&KickTable::Normal] 
        });


        let shapes: Vec<Shape> = vec![shape_o, shape_i, shape_j, shape_l, shape_s, shape_t, shape_z];

        let mut randomizer = BagRandomizer::from_parts(shapes.into_iter(), parser.config.random_seed);

        Self {
            board: GameBoard {
                state: board,
                current_piece: *randomizer.cur(),
                is_over: false
            }, 
            randomizer: randomizer, 
            parser: parser, 
            frame_count: 0, 
            is_valid: false, // Check move if valid
        }

    }

    // ADVANCE FRAME METHOD?
    pub fn advance_frame(&mut self, piece: Piece){
        self.frame_count += 1;
        if self.frame_count >= 20 { // activate gravity
            self.board.move_down();
            self.frame_count = 0;
        } else if self.frame_count >= 15 { // activate lock
            self.board.lock_piece(piece);
        } 
    }
}