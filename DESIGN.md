# P5 Tetris: Design Document

Shehroze Kiani (szk7)
Kaleb Getachew (kg594)
Yitbrek Mata (ym582)

## Architecture

### GameBoard (game_board.rs)
- Each grid in our game board can have two states: empty (0) or locked block (1). The falling piece is kept separately as current_piece and drawn on top in serialize().
- is_filled(row_idx)
- lock_piece(next_piece)
- is_valid_move(piece)
- is_terminated()
- move_left(), move_right(), move_down(), hard_down()
- rotate_piece(rotation, kick_table)
- serialize()
- cost(): takes a gameboard and scores it based on the criteria specified in the handout. Part of the gameboard class.

### Piece Struct (piece.rs)
- tetromino: the shape (its 4 rotation states) and which wall kick table it uses
- current_rotation
- origin: position
- cells(): the 4 board cells the piece covers for its current rotation

### Rotation
- Has all the SRS info for all 7 block types (tetrominoes.json, wall_kicks.json).
- rotate_piece (in GameBoard): given a piece and the board, finds the next valid rotation using the kick table, and if none are possible, just leaves the piece as it was.

### GameEngine (game_engine.rs) (Middle Logic)
- advance_frame(move)
- Current piece: a struct holding position, rotation
- Gravity

### Parser (parser.rs)

### Randomizer (randomizer.rs)

### Bot (bot.rs)
- Node: a single node to search in our tree, which has a board and a depth, so we can record how deep to go.
  - board: locked cells after the placements so far
  - depth: how many pieces have been placed to get here
  - move_sequence: the keys/ctrl sequence we would press, to start down the path to this node
- TreeSearchBot:
  - engine: the bot's own copy of the game, includes board, random bag, kick table
  - planned_keys: keys to press for the current piece
- SEARCH_DEPTH: how many moves ahead to look
- NUM_WORKERS: number of threads
- We need a translation method between our own move types and pieces and the given code's types.

## Implementation

### Bot
The task is to build a bot that, given a game board state, will be able to generate the next predicted move for the next frame. The valid moves it can make are the same as a player: E, H, L, R, D, C, W.. 
Our design evaluates a game tree in order to produce the next move. Start at a node, go down in depth, find all the variations, and see the best possibility.

**placements:** returns a list of {board, move_sequence}, where the list contains every possible combination of rotation and position. Only does rotations, slides/moves, and hard drops. We don't do the really fancy moves (i.e. a T-spin).
- drop_and_lock: hard drops the piece, locks it, and returns the new board, and also returns the keys/move sequence to get there. Returns None if the game is over (we are above row 20).
- The first level/row of nodes just copies the root's keys; lower level nodes should just copy the parent's keys.
- Only calculate the score if the depth is what we want, no need to calculate it prematurely.

**find_best_sequence:** searches max_depth pieces ahead and returns the move_sequence to play.
- Add root state to work queue
- Initialize threads to run placements
- Wait until all threads are done processing the queue (until depth is achieved)
- Return best scoring board

It sets up the work queue, a counter for the number of boards waiting or being worked on, and best, to keep track of the best board found so far (best: {score, move_sequence}, lower score is better). Then it puts the starting board in the queue.

Threads build the tree from the queue, score the boards, and keep the best. We use thread::scope, which is how we borrow local vars, kind of like a thread manager. We give each thread a pointer to the shared resources. Each thread:
1. Grabs a node from the queue.
2. Makes its children.
3. Checks if the depth is enough. If it is, look at the score and see if it is better than best. If it's not deep enough yet, we push it back into the queue, counting it before adding it
4. We are done with this node now.

**Break condition:** Need to know when the worker can stop and the work queue is actually empty. The end of "work" for all the workers must be defined somehow, and not a magic number. If the queue is empty and nobody is working, we're done, so break. If someone's still working, check again, i.e. they are about to push their children, so we will have work in the future.

**plan_upcoming_moves:** runs the search and saves the winning keys into planned_keys.
- Build the next_pieces_list: [current, next, next-next, ...]
- Clone the bag so peeking doesn't modify the original one.
- If everything was invalid (everything piece the top), drop it. We are unable to do anything else.

**update_with:**
- Play it on our copy of the game.
- Planned key? Cross it off the list. Otherwise we will delete the plan and make a new one below.
- Make a new plan, since a new piece showed up.

### Scoring
- Tetris boards want to have flat tops or only single wells. Add 1 cost for each cell which would need to be filled in to make the top flat, ignoring the single deepest well.
- Tetris boards want to be solid. Add a bunch of cost for each enclosed empty cell.
- Tetris bots should want to clear lines. Add cost proportional to the row of the highest filled block.

### Sources
How Rotating Breaks Tetris: https://www.youtube.com/shorts/QbNSPibQaQk
Tetris Very Basic Guide to the SRS (Super Rotation System) for Beginners: https://www.youtube.com/watch?v=zZAOxM-Rh0w
- Super Rotation System, TetrisWiki: kick table

## Testing
Our two main goals: the bot clears 40+ lines without topping out, and does it fast (wall clock time).

- runt (`runt cli-tests`, `-d` for multiplayer): compares our output to the .expect files.
- game_engine_tests.rs: runs each single-player input through the engine and check the final board.
- parser_tests.rs: check the parsed wall kick table.
- bot_test.rs: the required bot tests. cost() tests on small hand-drawn boards, as well as a survival test where the bot places 40 pieces without topping out. 

We tried to profile our code using samply on the Google Cloud Compute - however it seems as through the workload wasn't expensive enough to get some valuable profiling done. I think in assignment 6 if we introduce some more complicated heuristics or expensive computation then we will be able to benefit from profiling a bit more.

The way we ranked a board was through an associated cost value that is determined by the number of holes, total area of wells (exluding the single deepest well), and how high the locked pieces got to on our board. A higher cost means a worse board. The weightings we used to determine how much the number of holes, total area of wells (excluding single deepest), and max height on the board affected our cost value was as follows: 5 points per hole, 2 points per block of well, and 1 point per block in max height.

Multiplayer runs one GameEngine instance per player, and all of them advance together from one frame to the next through a shared function call to advance_multiplayer_frame that is used by the CLI simulator, the bot testing harness, and bot themselves. When a player clears n lines they send `max(l-1, 0)` garbage lines to their opponent. Information about these garbage lines are put in a struct that store a timer value and block value. The timer value counts down from `garbage_queue_time` as set in our config file down to 0, which is when the garbage lines are then added to the opponent. The block value is the column number in our garbage line our hole is going to be in, recall lines loaded at the same time have the same hole value. The good bot leverages the tree search algorithm that was described previously, and the bad bot would randomly select a move to make from the action list. 
