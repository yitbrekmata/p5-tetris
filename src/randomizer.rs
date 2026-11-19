use rand::seq::SliceRandom;      // gives Vec the .shuffle() method
use rand::SeedableRng;           // gives from_seed() and the Seed type
use rand_xoshiro::Xoshiro128PlusPlus;

pub type RngAlgorithm = Xoshiro128PlusPlus; // Add a dependency for this

#[derive(Clone)]
pub struct BagRandomizer<T> {
    pub bag: Vec<T>,
    pub idx: usize,
    pub rng: RngAlgorithm,
}

impl<T> BagRandomizer<T> {
    /// Creates a `BagRandomizer` from an iterator of items to put in the bag
    /// and a seed for the underlying RNG.
    pub fn from_parts(
        bag: impl Iterator<Item = T>,
        seed: <RngAlgorithm as SeedableRng>::Seed,
    ) -> Self {
        let mut rng = RngAlgorithm::from_seed(seed);

        let mut bag: Vec<T> = bag.collect();
        bag.shuffle(&mut rng);

        Self { idx: 0, bag, rng }
    }

    /// Removes the current exposed value in the bag, cycling to the next
    /// random value.
    pub fn next(&mut self) {
        self.idx += 1;
        if self.idx >= self.bag.len() {
            self.bag.shuffle(&mut self.rng);
            self.idx = 0;
        }
    }

    /// Returns the current exposed value in the bag.
    pub fn cur(&self) -> &T {
        &self.bag[self.idx]
    }
}