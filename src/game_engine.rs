
use crate::game_board::GameBoard;
use crate::randomizer::BagRandomizer;
use crate::parser::{Parser, KickTable};
use crate::piece::{Piece, PieceDesc, Shape, Point};
use crate::parser::Move;
use crate::piece::RotationCmd;

pub struct GameEngine {
    board: GameBoard, 
    randomizer: BagRandomizer<Shape>, 
    pub parser: Parser, 
    frame_count: u8, 
    is_valid: bool, 
}


impl GameEngine  {
    // Instantiates a parser, gameboard, randomizer_bag
    pub fn new(file_name: &str) -> Self{
        let parser: Parser = Parser::new(file_name);
        let width = parser.config.width;
        let height = parser.config.height;

        let shape_o = Shape::O(PieceDesc {
            rotations: parser.tetrominoes["o"].clone(),
            wall_kick: parser.wall_kicks[&KickTable::O].clone()
        });
        let shape_i = Shape::I(PieceDesc {
            rotations: parser.tetrominoes["i"].clone(),
            wall_kick: parser.wall_kicks[&KickTable::I].clone() 
        });
        let shape_j = Shape::J(PieceDesc {
            rotations: parser.tetrominoes["j"].clone(),
            wall_kick: parser.wall_kicks[&KickTable::Normal].clone() 
        });
        let shape_l = Shape::L(PieceDesc {
            rotations: parser.tetrominoes["l"].clone(),
            wall_kick: parser.wall_kicks[&KickTable::Normal].clone() 
        });
        let shape_s = Shape::S(PieceDesc {
            rotations: parser.tetrominoes["s"].clone(),
            wall_kick: parser.wall_kicks[&KickTable::Normal].clone() 
        });
        let shape_t = Shape::T(PieceDesc {
            rotations: parser.tetrominoes["t"].clone(),
            wall_kick: parser.wall_kicks[&KickTable::Normal].clone() 
        });
        let shape_z = Shape::Z(PieceDesc {
            rotations: parser.tetrominoes["z"].clone(),
            wall_kick: parser.wall_kicks[&KickTable::Normal].clone() 
        });


        let shapes: Vec<Shape> = vec![shape_o, shape_i, shape_j, shape_l, shape_s, shape_t, shape_z];

        let randomizer = BagRandomizer::from_parts(shapes.into_iter(), parser.config.random_seed);

        Self {
            // cur() returns &Shape; clone it to get an owned Shape. Spawn at col 4, row 20.
            // height + 4: extra hidden rows above the visible board for spawning.
            board: GameBoard::new(Piece::new(randomizer.cur().clone(), Point(4, 0)), width, height),
            randomizer: randomizer, 
            parser: parser, 
            frame_count: 0, 
            is_valid: false, // Check move if valid
        }

    }

    // ADVANCE FRAME METHOD?
    pub fn advance_frame(&mut self, cmd: Move){

        // Quick handler I had to write, formalize later.
        match cmd{
            Move::C => self.board.rotate_piece(RotationCmd::C), 
            Move::W => self.board.rotate_piece(RotationCmd::W), 
            Move::L => self.board.move_left(), 
            Move::R => self.board.move_right(), 
            Move::D => self.board.move_down(), 
            Move::H => self.board.hard_down(),
            Move::E => true,
        }; 

        // Do we still apply gravity if user forecefully moved down? 
        self.frame_count += 1; 
        if self.frame_count >= self.parser.config.gravity {
            self.board.move_down(); 
        }

        if !self.board.can_move_down() && self.frame_count >= self.parser.config.lock_delay {
            self.randomizer.next(); 
            let shape = self.randomizer.cur().clone(); 

            self.board.lock_piece(Piece::new(shape, Point(4, 0)));
            self.frame_count = 0;
        }
    }

    pub fn board_state(&self) -> String{
        self.board.serialize()
    }
}