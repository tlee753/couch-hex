//! Game state and rules. All mutations go through `Game::apply`, which
//! validates the action and returns a human-readable error if it's illegal.

use crate::board::{self, Board, Resource, Terrain};
use rand::Rng;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub type Hand = [u32; 5];

/// Player colors in rainbow order: white, the spectrum, then neutrals and black.
const COLORS: [&str; 15] = [
    "#f0f0f0", // white
    "#d94141", // red
    "#ef8a1f", // orange
    "#f2d43a", // yellow
    "#9be04a", // lime
    "#1f8a4c", // green
    "#1fb5a8", // teal
    "#4fb3f0", // sky blue
    "#1e3a8a", // navy
    "#7b3fc4", // purple
    "#d63fb8", // magenta
    "#f59ac4", // pink
    "#7a4a24", // brown
    "#8a8f98", // gray
    "#1a1a1a", // black
];
const MAX_PLAYERS: usize = 4;
const WIN_VP: u32 = 10;
const COST_ROAD: Hand = [1, 1, 0, 0, 0];
const COST_SETTLEMENT: Hand = [1, 1, 1, 1, 0];
const COST_CITY: Hand = [0, 0, 0, 2, 3];
const COST_DEV: Hand = [0, 0, 1, 1, 1];

fn total(h: &Hand) -> u32 {
    h.iter().sum()
}

fn has(h: &Hand, cost: &Hand) -> bool {
    h.iter().zip(cost).all(|(a, b)| a >= b)
}

fn describe(h: &Hand) -> String {
    let parts: Vec<String> = Resource::ALL
        .iter()
        .filter(|r| h[r.idx()] > 0)
        .map(|r| format!("{} {}", h[r.idx()], r.name()))
        .collect();
    if parts.is_empty() {
        "nothing".into()
    } else {
        parts.join(", ")
    }
}

type R = Result<(), String>;

fn err<T>(msg: &str) -> Result<T, String> {
    Err(msg.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevCard {
    Knight,
    VictoryPoint,
    RoadBuilding,
    YearOfPlenty,
    Monopoly,
}

#[derive(Serialize, Deserialize)]
pub struct Player {
    pub name: String,
    pub color: String,
    pub token: String,
    pub hand: Hand,
    /// Cards that can be played (bought on an earlier turn).
    pub dev: Vec<DevCard>,
    /// Cards bought this turn; they move into `dev` when the turn ends.
    pub dev_new: Vec<DevCard>,
    pub knights: u32,
    pub roads_left: u32,
    pub settlements_left: u32,
    pub cities_left: u32,
}

impl Player {
    fn new(name: String, color: String, token: String) -> Self {
        let mut p = Player {
            name,
            color,
            token,
            hand: [0; 5],
            dev: vec![],
            dev_new: vec![],
            knights: 0,
            roads_left: 0,
            settlements_left: 0,
            cities_left: 0,
        };
        p.reset();
        p
    }

    fn reset(&mut self) {
        self.hand = [0; 5];
        self.dev.clear();
        self.dev_new.clear();
        self.knights = 0;
        self.roads_left = 15;
        self.settlements_left = 5;
        self.cities_left = 4;
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Building {
    pub owner: usize,
    pub city: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Phase {
    Lobby,
    /// Initial placement. `need_road_from` is the settlement just placed.
    Setup {
        round: u8,
        need_road_from: Option<usize>,
    },
    /// Normal turn; see `Game::rolled`.
    Turn,
    /// A 7 was rolled: per-player number of cards still to discard.
    Discard { pending: Vec<u32> },
    MoveRobber,
    Steal { candidates: Vec<usize> },
    RoadBuilding { left: u8 },
    GameOver { winner: usize },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Trade {
    pub from: usize,
    pub give: Hand,
    pub want: Hand,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Join {
        name: String,
        /// One of `COLORS`; omitted means "first free one".
        #[serde(default)]
        color: Option<String>,
    },
    /// Take over a disconnected player's seat (e.g. their phone died).
    Claim { seat: usize },
    Leave,
    Start,
    NewGame,
    Undo,
    Roll,
    BuildSettlement { vertex: usize },
    BuildRoad { edge: usize },
    BuildCity { vertex: usize },
    BuyDev,
    PlayKnight,
    PlayRoadBuilding,
    PlayYearOfPlenty { a: Resource, b: Resource },
    PlayMonopoly { resource: Resource },
    BankTrade { give: Resource, get: Resource },
    OfferTrade { give: Hand, want: Hand },
    AcceptTrade,
    CancelTrade,
    Discard { cards: Hand },
    MoveRobber { hex: usize },
    Steal { victim: usize },
    EndTurn,
}

#[derive(Serialize, Deserialize)]
pub struct Game {
    pub board: Board,
    pub players: Vec<Player>,
    pub phase: Phase,
    pub current: usize,
    setup_step: usize,
    pub rolled: bool,
    dev_played: bool,
    pub dice: Option<(u8, u8)>,
    pub robber: usize,
    pub buildings: Vec<Option<Building>>,
    pub roads: Vec<Option<usize>>,
    pub bank: Hand,
    dev_deck: Vec<DevCard>,
    pub longest_road: Option<usize>,
    pub largest_army: Option<usize>,
    pub trade: Option<Trade>,
    log: Vec<String>,
    /// Open websocket count per player token. Not saved: on load, everyone
    /// starts offline and their phones reconnect with their stored token.
    #[serde(skip)]
    pub online: HashMap<String, u32>,
    /// Snapshots taken before each undoable move, newest last. Not saved.
    #[serde(skip)]
    history: Vec<UndoEntry>,
    /// Set when a move revealed something random (dice, a dev card, a stolen
    /// card). Those can't be taken back, so they clear the undo history.
    #[serde(skip)]
    random_event: bool,
    /// Total log lines ever written, to find the lines a move added.
    #[serde(skip)]
    notes_written: usize,
}

const UNDO_LIMIT: usize = 50;

struct UndoEntry {
    /// What will be undone, e.g. "Alice built a road."
    label: String,
    /// The whole game as it was before that move.
    snapshot: String,
}

impl Game {
    pub fn new() -> Self {
        let mut g = Game {
            board: board::generate(),
            players: vec![],
            phase: Phase::Lobby,
            current: 0,
            setup_step: 0,
            rolled: false,
            dev_played: false,
            dice: None,
            robber: 0,
            buildings: vec![],
            roads: vec![],
            bank: [19; 5],
            dev_deck: vec![],
            longest_road: None,
            largest_army: None,
            trade: None,
            log: vec![],
            online: HashMap::new(),
            history: vec![],
            random_event: false,
            notes_written: 0,
        };
        g.reset();
        g.note("Waiting for players to join.");
        g
    }

    /// Fresh board and pieces; keeps the joined players.
    fn reset(&mut self) {
        self.board = board::generate();
        self.buildings = vec![None; self.board.vertices.len()];
        self.roads = vec![None; self.board.edges.len()];
        self.robber = self
            .board
            .hexes
            .iter()
            .position(|h| h.terrain == Terrain::Desert)
            .unwrap_or(0);
        self.bank = [19; 5];
        let mut deck = Vec::new();
        for (card, n) in [
            (DevCard::Knight, 14),
            (DevCard::VictoryPoint, 5),
            (DevCard::RoadBuilding, 2),
            (DevCard::YearOfPlenty, 2),
            (DevCard::Monopoly, 2),
        ] {
            deck.extend(std::iter::repeat_n(card, n));
        }
        deck.shuffle(&mut rand::rng());
        self.dev_deck = deck;
        self.phase = Phase::Lobby;
        self.current = 0;
        self.setup_step = 0;
        self.rolled = false;
        self.dev_played = false;
        self.dice = None;
        self.longest_road = None;
        self.largest_army = None;
        self.trade = None;
        for p in &mut self.players {
            p.reset();
        }
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        self.notes_written += 1;
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn name(&self, p: usize) -> String {
        self.players[p].name.clone()
    }

    pub fn set_online(&mut self, token: &str, delta: i32) {
        let n = self.online.entry(token.to_string()).or_insert(0);
        *n = (*n as i32 + delta).max(0) as u32;
    }

    // ---------------------------------------------------------------- actions

    pub fn apply(&mut self, token: Option<&str>, action: Action) -> R {
        let me = token.and_then(|t| self.players.iter().position(|p| p.token == t));
        match action {
            Action::Join { name, color } => {
                let Some(token) = token else {
                    return err("Only player devices can join");
                };
                let name: String = name.trim().chars().take(16).collect();
                if name.is_empty() {
                    return err("Enter a name");
                }
                let taken = |c: &str| {
                    self.players
                        .iter()
                        .enumerate()
                        .any(|(i, p)| Some(i) != me && p.color == c)
                };
                if let Some(c) = &color {
                    if !COLORS.contains(&c.as_str()) {
                        return err("That's not one of the colors");
                    }
                    if taken(c) {
                        return err("Someone else already has that color");
                    }
                }
                if let Some(i) = me {
                    if let Some(c) = color {
                        if !matches!(self.phase, Phase::Lobby) {
                            return err("Colors can only change before the game starts");
                        }
                        self.players[i].color = c;
                    }
                    self.players[i].name = name;
                    return Ok(());
                }
                if !matches!(self.phase, Phase::Lobby) {
                    return err("A game is already in progress");
                }
                if self.players.len() >= MAX_PLAYERS {
                    return err("The game is full");
                }
                let color = color.unwrap_or_else(|| {
                    COLORS
                        .iter()
                        .find(|c| !taken(c))
                        .copied()
                        .unwrap_or(COLORS[0])
                        .to_string()
                });
                self.note(format!("{name} joined."));
                self.players.push(Player::new(name, color, token.to_string()));
                Ok(())
            }
            Action::Claim { seat } => {
                let Some(token) = token else {
                    return err("Only player devices can take a seat");
                };
                if me.is_some() {
                    return err("You already have a seat");
                }
                let Some(pl) = self.players.get(seat) else {
                    return err("No such seat");
                };
                if self.online.get(&pl.token).copied().unwrap_or(0) > 0 {
                    return err("That player is still connected");
                }
                self.players[seat].token = token.to_string();
                let name = self.name(seat);
                self.note(format!("{name} reconnected on a new device."));
                Ok(())
            }
            Action::Leave => {
                let p = me.ok_or("You are not in this game")?;
                if !matches!(self.phase, Phase::Lobby) {
                    return err("You can only leave from the lobby");
                }
                let name = self.name(p);
                self.players.remove(p);
                self.note(format!("{name} left."));
                Ok(())
            }
            Action::Start => {
                if !matches!(self.phase, Phase::Lobby) {
                    return err("The game has already started");
                }
                if self.players.len() < 2 {
                    return err("Need at least 2 players");
                }
                self.players.shuffle(&mut rand::rng());
                self.history.clear();
                self.setup_step = 0;
                self.current = 0;
                self.phase = Phase::Setup {
                    round: 0,
                    need_road_from: None,
                };
                let order: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
                self.note(format!("Game on! Turn order: {}.", order.join(", ")));
                Ok(())
            }
            Action::NewGame => {
                // Players whose phones are gone don't carry over.
                let online = &self.online;
                self.players
                    .retain(|p| online.get(&p.token).copied().unwrap_or(0) > 0);
                self.reset();
                self.history.clear();
                self.note("New game: fresh board. Press Start when everyone's in.");
                Ok(())
            }
            Action::Undo => self.undo(),
            other => {
                let p = me.ok_or("You are not in this game")?;
                let snapshot = serde_json::to_string(&*self).expect("game serializes");
                let notes_before = self.notes_written;
                self.random_event = false;
                self.player_action(p, other)?;
                self.check_winner();
                if self.random_event {
                    self.history.clear();
                } else {
                    let added = self.notes_written - notes_before;
                    // The first log line this move wrote describes it.
                    let label = match self.log.len().checked_sub(added) {
                        Some(i) if added > 0 => self.log[i].clone(),
                        _ => "the last move".into(),
                    };
                    self.history.push(UndoEntry { label, snapshot });
                    if self.history.len() > UNDO_LIMIT {
                        self.history.remove(0);
                    }
                }
                Ok(())
            }
        }
    }

    fn my_turn(&self, p: usize) -> R {
        if self.current != p {
            return err("It's not your turn");
        }
        Ok(())
    }

    fn in_main(&self, p: usize) -> R {
        self.my_turn(p)?;
        if !matches!(self.phase, Phase::Turn) {
            return err("You can't do that right now");
        }
        if !self.rolled {
            return err("Roll the dice first");
        }
        Ok(())
    }

    fn pay(&mut self, p: usize, cost: &Hand) -> R {
        if !has(&self.players[p].hand, cost) {
            return err("You can't afford that");
        }
        for (i, c) in cost.iter().enumerate() {
            self.players[p].hand[i] -= c;
            self.bank[i] += c;
        }
        Ok(())
    }

    /// Remove a playable dev card, enforcing the one-per-turn rule.
    fn take_dev(&mut self, p: usize, card: DevCard) -> R {
        self.my_turn(p)?;
        if !matches!(self.phase, Phase::Turn) {
            return err("You can't play that right now");
        }
        if self.dev_played {
            return err("You already played a development card this turn");
        }
        let pos = self.players[p]
            .dev
            .iter()
            .position(|c| *c == card)
            .ok_or("You don't have a playable card of that type")?;
        self.players[p].dev.remove(pos);
        self.dev_played = true;
        Ok(())
    }

    fn player_action(&mut self, p: usize, action: Action) -> R {
        let name = self.name(p);
        match action {
            Action::Roll => {
                self.my_turn(p)?;
                if !matches!(self.phase, Phase::Turn) || self.rolled {
                    return err("You can't roll now");
                }
                let mut rng = rand::rng();
                let (a, b) = (rng.random_range(1..=6u8), rng.random_range(1..=6u8));
                self.dice = Some((a, b));
                self.random_event = true;
                self.rolled = true;
                let sum = a + b;
                self.note(format!("{name} rolled {sum}."));
                if sum == 7 {
                    let pending: Vec<u32> = self
                        .players
                        .iter()
                        .map(|pl| {
                            let t = total(&pl.hand);
                            if t > 7 { t / 2 } else { 0 }
                        })
                        .collect();
                    if pending.iter().any(|&n| n > 0) {
                        self.phase = Phase::Discard { pending };
                    } else {
                        self.phase = Phase::MoveRobber;
                    }
                } else {
                    self.distribute(sum);
                }
            }

            Action::BuildSettlement { vertex } => match self.phase.clone() {
                Phase::Setup {
                    round,
                    need_road_from: None,
                } => {
                    self.my_turn(p)?;
                    if !self.settlement_ok(vertex, None) {
                        return err("You can't build there");
                    }
                    self.place_settlement(p, vertex);
                    if round == 1 {
                        let mut got = [0u32; 5];
                        for &h in &self.board.vertices[vertex].hexes.clone() {
                            if let Some(r) = self.board.hexes[h].terrain.resource() {
                                if self.bank[r.idx()] > 0 {
                                    self.bank[r.idx()] -= 1;
                                    self.players[p].hand[r.idx()] += 1;
                                    got[r.idx()] += 1;
                                }
                            }
                        }
                        self.note(format!("{name} placed a settlement and took {}.", describe(&got)));
                    } else {
                        self.note(format!("{name} placed a settlement."));
                    }
                    self.phase = Phase::Setup {
                        round,
                        need_road_from: Some(vertex),
                    };
                }
                Phase::Turn => {
                    self.in_main(p)?;
                    if self.players[p].settlements_left == 0 {
                        return err("You have no settlements left");
                    }
                    if !self.settlement_ok(vertex, Some(p)) {
                        return err("You can't build there");
                    }
                    self.pay(p, &COST_SETTLEMENT)?;
                    self.place_settlement(p, vertex);
                    self.note(format!("{name} built a settlement."));
                    self.update_longest_road();
                }
                _ => return err("You can't build now"),
            },

            Action::BuildRoad { edge } => match self.phase.clone() {
                Phase::Setup {
                    need_road_from: Some(v),
                    ..
                } => {
                    self.my_turn(p)?;
                    if edge >= self.roads.len()
                        || self.roads[edge].is_some()
                        || !self.board.vertices[v].edges.contains(&edge)
                    {
                        return err("Place the road next to the settlement you just built");
                    }
                    self.roads[edge] = Some(p);
                    self.players[p].roads_left -= 1;
                    self.note(format!("{name} placed a road."));
                    self.advance_setup();
                }
                Phase::Turn => {
                    self.in_main(p)?;
                    if self.players[p].roads_left == 0 {
                        return err("You have no roads left");
                    }
                    if !self.road_ok(edge, p) {
                        return err("You can't build a road there");
                    }
                    self.pay(p, &COST_ROAD)?;
                    self.roads[edge] = Some(p);
                    self.players[p].roads_left -= 1;
                    self.note(format!("{name} built a road."));
                    self.update_longest_road();
                }
                Phase::RoadBuilding { left } => {
                    self.my_turn(p)?;
                    if !self.road_ok(edge, p) || self.players[p].roads_left == 0 {
                        return err("You can't build a road there");
                    }
                    self.roads[edge] = Some(p);
                    self.players[p].roads_left -= 1;
                    self.note(format!("{name} built a free road."));
                    let left = left - 1;
                    let more = left > 0
                        && self.players[p].roads_left > 0
                        && (0..self.roads.len()).any(|e| self.road_ok(e, p));
                    self.phase = if more {
                        Phase::RoadBuilding { left }
                    } else {
                        Phase::Turn
                    };
                    self.update_longest_road();
                }
                _ => return err("You can't build now"),
            },

            Action::BuildCity { vertex } => {
                self.in_main(p)?;
                if self.buildings.get(vertex).copied().flatten()
                    != Some(Building { owner: p, city: false })
                {
                    return err("Cities replace one of your settlements");
                }
                if self.players[p].cities_left == 0 {
                    return err("You have no cities left");
                }
                self.pay(p, &COST_CITY)?;
                self.buildings[vertex] = Some(Building { owner: p, city: true });
                self.players[p].cities_left -= 1;
                self.players[p].settlements_left += 1;
                self.note(format!("{name} upgraded to a city."));
            }

            Action::BuyDev => {
                self.in_main(p)?;
                if self.dev_deck.is_empty() {
                    return err("No development cards left");
                }
                self.pay(p, &COST_DEV)?;
                let card = self.dev_deck.pop().unwrap();
                self.players[p].dev_new.push(card);
                self.random_event = true;
                self.note(format!("{name} bought a development card."));
            }

            Action::PlayKnight => {
                self.take_dev(p, DevCard::Knight)?;
                self.players[p].knights += 1;
                self.note(format!("{name} played a knight."));
                self.update_largest_army(p);
                self.phase = Phase::MoveRobber;
            }

            Action::PlayRoadBuilding => {
                if self.players[p].roads_left == 0
                    || !(0..self.roads.len()).any(|e| self.road_ok(e, p))
                {
                    return err("You have nowhere to build a road");
                }
                self.take_dev(p, DevCard::RoadBuilding)?;
                self.note(format!("{name} played Road Building."));
                self.phase = Phase::RoadBuilding { left: 2 };
            }

            Action::PlayYearOfPlenty { a, b } => {
                let mut want = [0u32; 5];
                want[a.idx()] += 1;
                want[b.idx()] += 1;
                if !has(&self.bank, &want) {
                    return err("The bank doesn't have those");
                }
                self.take_dev(p, DevCard::YearOfPlenty)?;
                for (i, n) in want.iter().enumerate() {
                    self.bank[i] -= n;
                    self.players[p].hand[i] += n;
                }
                self.note(format!("{name} played Year of Plenty and took {}.", describe(&want)));
            }

            Action::PlayMonopoly { resource } => {
                self.take_dev(p, DevCard::Monopoly)?;
                let r = resource.idx();
                let mut taken = 0;
                for i in 0..self.players.len() {
                    if i != p {
                        taken += std::mem::take(&mut self.players[i].hand[r]);
                    }
                }
                self.players[p].hand[r] += taken;
                self.note(format!(
                    "{name} played Monopoly and took {taken} {}.",
                    resource.name()
                ));
            }

            Action::BankTrade { give, get } => {
                self.in_main(p)?;
                if give == get {
                    return err("Pick two different resources");
                }
                let ratio = self.ratio(p, give);
                if self.players[p].hand[give.idx()] < ratio {
                    return err(&format!("You need {ratio} {}", give.name()));
                }
                if self.bank[get.idx()] == 0 {
                    return err("The bank is out of that");
                }
                self.players[p].hand[give.idx()] -= ratio;
                self.bank[give.idx()] += ratio;
                self.bank[get.idx()] -= 1;
                self.players[p].hand[get.idx()] += 1;
                self.note(format!(
                    "{name} traded {ratio} {} to the bank for 1 {}.",
                    give.name(),
                    get.name()
                ));
            }

            Action::OfferTrade { give, want } => {
                self.in_main(p)?;
                if total(&give) == 0 || total(&want) == 0 {
                    return err("A trade needs something on both sides");
                }
                if !has(&self.players[p].hand, &give) {
                    return err("You don't have those cards");
                }
                self.trade = Some(Trade { from: p, give, want });
                self.note(format!(
                    "{name} offers {} for {}.",
                    describe(&give),
                    describe(&want)
                ));
            }

            Action::AcceptTrade => {
                let t = self.trade.clone().ok_or("There is no open trade")?;
                if t.from == p {
                    return err("You can't accept your own offer");
                }
                if !matches!(self.phase, Phase::Turn) {
                    return err("Trading is paused");
                }
                if !has(&self.players[p].hand, &t.want) {
                    return err("You don't have the cards they want");
                }
                if !has(&self.players[t.from].hand, &t.give) {
                    self.trade = None;
                    return err("They no longer have those cards");
                }
                for i in 0..5 {
                    self.players[t.from].hand[i] = self.players[t.from].hand[i] - t.give[i] + t.want[i];
                    self.players[p].hand[i] = self.players[p].hand[i] - t.want[i] + t.give[i];
                }
                self.trade = None;
                let from = self.name(t.from);
                self.note(format!("{name} accepted {from}'s trade."));
            }

            Action::CancelTrade => {
                if self.trade.as_ref().map(|t| t.from) != Some(p) {
                    return err("You have no open offer");
                }
                self.trade = None;
                self.note(format!("{name} withdrew their offer."));
            }

            Action::Discard { cards } => {
                let Phase::Discard { mut pending } = self.phase.clone() else {
                    return err("Nothing to discard");
                };
                if pending[p] == 0 {
                    return err("You don't need to discard");
                }
                if total(&cards) != pending[p] {
                    return err(&format!("Discard exactly {} cards", pending[p]));
                }
                if !has(&self.players[p].hand, &cards) {
                    return err("You don't have those cards");
                }
                for (i, n) in cards.iter().enumerate() {
                    self.players[p].hand[i] -= n;
                    self.bank[i] += n;
                }
                self.note(format!("{name} discarded {}.", pending[p]));
                pending[p] = 0;
                self.phase = if pending.iter().all(|&n| n == 0) {
                    Phase::MoveRobber
                } else {
                    Phase::Discard { pending }
                };
            }

            Action::MoveRobber { hex } => {
                self.my_turn(p)?;
                if !matches!(self.phase, Phase::MoveRobber) {
                    return err("You can't move the robber now");
                }
                if hex >= self.board.hexes.len() || hex == self.robber {
                    return err("Move the robber to a different hex");
                }
                self.robber = hex;
                self.note(format!("{name} moved the robber."));
                let mut candidates: Vec<usize> = vec![];
                for &v in &self.board.hexes[hex].vertices {
                    if let Some(b) = self.buildings[v] {
                        if b.owner != p
                            && total(&self.players[b.owner].hand) > 0
                            && !candidates.contains(&b.owner)
                        {
                            candidates.push(b.owner);
                        }
                    }
                }
                match candidates.len() {
                    0 => self.phase = Phase::Turn,
                    1 => {
                        self.steal(p, candidates[0]);
                        self.phase = Phase::Turn;
                    }
                    _ => self.phase = Phase::Steal { candidates },
                }
            }

            Action::Steal { victim } => {
                self.my_turn(p)?;
                let Phase::Steal { candidates } = &self.phase else {
                    return err("You can't steal now");
                };
                if !candidates.contains(&victim) {
                    return err("You can't steal from them");
                }
                self.steal(p, victim);
                self.phase = Phase::Turn;
            }

            Action::EndTurn => {
                self.in_main(p)?;
                let newly = std::mem::take(&mut self.players[p].dev_new);
                self.players[p].dev.extend(newly);
                self.current = (p + 1) % self.players.len();
                self.rolled = false;
                self.dev_played = false;
                self.trade = None;
                let next = self.name(self.current);
                self.note(format!("{next}'s turn."));
            }

            Action::Join { .. }
            | Action::Claim { .. }
            | Action::Leave
            | Action::Start
            | Action::NewGame
            | Action::Undo => unreachable!(),
        }
        Ok(())
    }

    /// Restore the game to just before the most recent undoable move.
    fn undo(&mut self) -> R {
        let entry = self.history.pop().ok_or("Nothing to undo")?;
        let mut restored: Game = serde_json::from_str(&entry.snapshot)
            .map_err(|e| format!("Undo failed: {e}"))?;
        // Who is connected, on which device, and under what name is not
        // part of the move being undone.
        for (r, cur) in restored.players.iter_mut().zip(&self.players) {
            r.token = cur.token.clone();
            r.name = cur.name.clone();
        }
        restored.online = std::mem::take(&mut self.online);
        restored.history = std::mem::take(&mut self.history);
        restored.notes_written = self.notes_written;
        *self = restored;
        self.note(format!("↩ Undid: {}", entry.label));
        Ok(())
    }

    fn place_settlement(&mut self, p: usize, v: usize) {
        self.buildings[v] = Some(Building { owner: p, city: false });
        self.players[p].settlements_left -= 1;
    }

    fn advance_setup(&mut self) {
        let n = self.players.len();
        self.setup_step += 1;
        if self.setup_step >= 2 * n {
            self.current = 0;
            self.rolled = false;
            self.phase = Phase::Turn;
            let first = self.name(0);
            self.note(format!("Setup done. {first}'s turn."));
        } else {
            let s = self.setup_step;
            self.current = if s < n { s } else { 2 * n - 1 - s };
            self.phase = Phase::Setup {
                round: if s < n { 0 } else { 1 },
                need_road_from: None,
            };
        }
    }

    fn distribute(&mut self, sum: u8) {
        let n = self.players.len();
        let mut owed = vec![[0u32; 5]; n];
        for (h, hex) in self.board.hexes.iter().enumerate() {
            if hex.number != Some(sum) || h == self.robber {
                continue;
            }
            let Some(res) = hex.terrain.resource() else { continue };
            for &v in &hex.vertices {
                if let Some(b) = self.buildings[v] {
                    owed[b.owner][res.idx()] += if b.city { 2 } else { 1 };
                }
            }
        }
        let mut got = vec![[0u32; 5]; n];
        for r in 0..5 {
            let want: u32 = owed.iter().map(|o| o[r]).sum();
            if want == 0 {
                continue;
            }
            let takers = owed.iter().filter(|o| o[r] > 0).count();
            if want <= self.bank[r] {
                for p in 0..n {
                    got[p][r] = owed[p][r];
                }
            } else if takers == 1 {
                let p = owed.iter().position(|o| o[r] > 0).unwrap();
                got[p][r] = self.bank[r];
            } else {
                self.note(format!(
                    "The bank ran short of {}: nobody gets any.",
                    Resource::ALL[r].name()
                ));
            }
        }
        let mut anyone = false;
        for p in 0..n {
            if total(&got[p]) == 0 {
                continue;
            }
            anyone = true;
            for r in 0..5 {
                self.bank[r] -= got[p][r];
                self.players[p].hand[r] += got[p][r];
            }
            let name = self.name(p);
            self.note(format!("{name} got {}.", describe(&got[p])));
        }
        if !anyone {
            self.note("Nobody produced anything.");
        }
    }

    fn steal(&mut self, thief: usize, victim: usize) {
        self.random_event = true;
        let hand = self.players[victim].hand;
        let t = total(&hand);
        if t == 0 {
            return;
        }
        let mut k = rand::rng().random_range(0..t);
        for r in 0..5 {
            if k < hand[r] {
                self.players[victim].hand[r] -= 1;
                self.players[thief].hand[r] += 1;
                break;
            }
            k -= hand[r];
        }
        let (a, b) = (self.name(thief), self.name(victim));
        self.note(format!("{a} stole a card from {b}."));
    }

    // ------------------------------------------------------------ rule checks

    fn settlement_ok(&self, v: usize, owner: Option<usize>) -> bool {
        if v >= self.buildings.len() || self.buildings[v].is_some() {
            return false;
        }
        let vx = &self.board.vertices[v];
        if vx.neighbors.iter().any(|&n| self.buildings[n].is_some()) {
            return false;
        }
        owner.is_none_or(|p| vx.edges.iter().any(|&e| self.roads[e] == Some(p)))
    }

    fn road_ok(&self, e: usize, p: usize) -> bool {
        if e >= self.roads.len() || self.roads[e].is_some() {
            return false;
        }
        let edge = &self.board.edges[e];
        [edge.a, edge.b].iter().any(|&v| match self.buildings[v] {
            Some(b) => b.owner == p,
            None => self.board.vertices[v]
                .edges
                .iter()
                .any(|&e2| e2 != e && self.roads[e2] == Some(p)),
        })
    }

    fn ratio(&self, p: usize, r: Resource) -> u32 {
        let mut best = 4;
        for (v, b) in self.buildings.iter().enumerate() {
            if b.is_some_and(|b| b.owner == p) {
                if let Some(pi) = self.board.vertices[v].port {
                    match self.board.ports[pi].resource {
                        None => best = best.min(3),
                        Some(x) if x == r => best = 2,
                        _ => {}
                    }
                }
            }
        }
        best
    }

    fn road_length(&self, p: usize) -> u32 {
        let mut used = vec![false; self.roads.len()];
        let mut best = 0;
        for v in 0..self.board.vertices.len() {
            best = best.max(self.road_dfs(p, v, &mut used));
        }
        best
    }

    fn road_dfs(&self, p: usize, v: usize, used: &mut Vec<bool>) -> u32 {
        let mut best = 0;
        for &e in &self.board.vertices[v].edges {
            if self.roads[e] != Some(p) || used[e] {
                continue;
            }
            let next = self.board.other_end(e, v);
            used[e] = true;
            let blocked = self.buildings[next].is_some_and(|b| b.owner != p);
            let len = 1 + if blocked { 0 } else { self.road_dfs(p, next, used) };
            used[e] = false;
            best = best.max(len);
        }
        best
    }

    fn update_longest_road(&mut self) {
        let lens: Vec<u32> = (0..self.players.len()).map(|p| self.road_length(p)).collect();
        let max = lens.iter().copied().max().unwrap_or(0);
        let prev = self.longest_road;
        let next = if max < 5 {
            None
        } else {
            match prev {
                Some(h) if lens[h] == max => Some(h),
                _ => {
                    let leaders: Vec<usize> = (0..lens.len()).filter(|&p| lens[p] == max).collect();
                    if leaders.len() == 1 { Some(leaders[0]) } else { None }
                }
            }
        };
        if next != prev {
            match next {
                Some(p) => {
                    let name = self.name(p);
                    self.note(format!("{name} now has the Longest Road ({max})."));
                }
                None => self.note("Nobody holds the Longest Road now."),
            }
        }
        self.longest_road = next;
    }

    fn update_largest_army(&mut self, p: usize) {
        let k = self.players[p].knights;
        if k >= 3
            && self.largest_army != Some(p)
            && self.largest_army.is_none_or(|h| k > self.players[h].knights)
        {
            self.largest_army = Some(p);
            let name = self.name(p);
            self.note(format!("{name} now has the Largest Army ({k})."));
        }
    }

    fn public_vp(&self, p: usize) -> u32 {
        let mut vp = 0;
        for b in self.buildings.iter().flatten() {
            if b.owner == p {
                vp += if b.city { 2 } else { 1 };
            }
        }
        if self.longest_road == Some(p) {
            vp += 2;
        }
        if self.largest_army == Some(p) {
            vp += 2;
        }
        vp
    }

    fn vp(&self, p: usize) -> u32 {
        let pl = &self.players[p];
        let hidden = pl
            .dev
            .iter()
            .chain(&pl.dev_new)
            .filter(|c| **c == DevCard::VictoryPoint)
            .count() as u32;
        self.public_vp(p) + hidden
    }

    fn check_winner(&mut self) {
        if !matches!(
            self.phase,
            Phase::Turn
                | Phase::Discard { .. }
                | Phase::MoveRobber
                | Phase::Steal { .. }
                | Phase::RoadBuilding { .. }
        ) {
            return;
        }
        let p = self.current;
        let vp = self.vp(p);
        if vp >= WIN_VP {
            self.phase = Phase::GameOver { winner: p };
            let name = self.name(p);
            self.note(format!("{name} wins with {vp} points!"));
        }
    }

    // ------------------------------------------------------------------ views

    fn legal(&self, p: usize) -> Value {
        let mine = self.current == p;
        let pl = &self.players[p];
        let nv = self.board.vertices.len();
        let ne = self.board.edges.len();
        let (mut settlements, mut roads, mut cities, mut robber) = (vec![], vec![], vec![], vec![]);
        match &self.phase {
            Phase::Setup { need_road_from, .. } if mine => match need_road_from {
                None => settlements = (0..nv).filter(|&v| self.settlement_ok(v, None)).collect(),
                Some(v) => {
                    roads = self.board.vertices[*v]
                        .edges
                        .iter()
                        .copied()
                        .filter(|&e| self.roads[e].is_none())
                        .collect()
                }
            },
            Phase::Turn if mine && self.rolled => {
                if pl.settlements_left > 0 {
                    settlements = (0..nv).filter(|&v| self.settlement_ok(v, Some(p))).collect();
                }
                if pl.roads_left > 0 {
                    roads = (0..ne).filter(|&e| self.road_ok(e, p)).collect();
                }
                if pl.cities_left > 0 {
                    cities = (0..nv)
                        .filter(|&v| self.buildings[v] == Some(Building { owner: p, city: false }))
                        .collect();
                }
            }
            Phase::RoadBuilding { .. } if mine => {
                roads = (0..ne).filter(|&e| self.road_ok(e, p)).collect();
            }
            Phase::MoveRobber if mine => {
                robber = (0..self.board.hexes.len()).filter(|&h| h != self.robber).collect();
            }
            _ => {}
        }
        json!({ "settlements": settlements, "roads": roads, "cities": cities, "robber": robber })
    }

    fn private_view(&self, p: usize) -> Value {
        let pl = &self.players[p];
        let can_play_dev =
            self.current == p && matches!(self.phase, Phase::Turn) && !self.dev_played;
        json!({
            "index": p,
            "hand": pl.hand,
            "dev": pl.dev,
            "dev_new": pl.dev_new,
            "vp": self.vp(p),
            "legal": self.legal(p),
            "discard": match &self.phase { Phase::Discard { pending } => pending[p], _ => 0 },
            "ratios": Resource::ALL.iter().map(|r| self.ratio(p, *r)).collect::<Vec<_>>(),
            "can_play_dev": can_play_dev,
            "afford": {
                "road": has(&pl.hand, &COST_ROAD),
                "settlement": has(&pl.hand, &COST_SETTLEMENT),
                "city": has(&pl.hand, &COST_CITY),
                "dev": has(&pl.hand, &COST_DEV) && !self.dev_deck.is_empty(),
            },
        })
    }

    pub fn view(&self, token: Option<&str>) -> Value {
        let me = token.and_then(|t| self.players.iter().position(|p| p.token == t));
        let game_over = matches!(self.phase, Phase::GameOver { .. });
        let players: Vec<Value> = self
            .players
            .iter()
            .enumerate()
            .map(|(i, p)| {
                json!({
                    "name": p.name,
                    "color": p.color,
                    "cards": total(&p.hand),
                    "dev_cards": p.dev.len() + p.dev_new.len(),
                    "knights": p.knights,
                    "vp": if game_over { self.vp(i) } else { self.public_vp(i) },
                    "road_length": self.road_length(i),
                    "connected": self.online.get(&p.token).copied().unwrap_or(0) > 0,
                    "roads_left": p.roads_left,
                    "settlements_left": p.settlements_left,
                    "cities_left": p.cities_left,
                })
            })
            .collect();
        let log_start = self.log.len().saturating_sub(40);
        json!({
            "type": "state",
            "board": self.board,
            "phase": self.phase,
            "current": self.current,
            "rolled": self.rolled,
            "dice": self.dice,
            "robber": self.robber,
            "buildings": self.buildings,
            "roads": self.roads,
            "players": players,
            "colors": COLORS,
            "bank": self.bank,
            "dev_left": self.dev_deck.len(),
            "longest_road": self.longest_road,
            "largest_army": self.largest_army,
            "trade": self.trade,
            "log": &self.log[log_start..],
            "me": me.map(|i| self.private_view(i)),
            "undo": self.history.last().map(|u| &u.label),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Random bots play whole games through the public API, using only the
    /// legal moves the view exposes. Catches panics and stuck states.
    #[test]
    fn random_games_finish() {
        let mut rng = rand::rng();
        for game_no in 0..60 {
            let n = 2 + game_no % 3;
            let mut g = Game::new();
            let tokens: Vec<String> = (0..n).map(|i| format!("t{i}")).collect();
            for (i, t) in tokens.iter().enumerate() {
                g.apply(Some(t), Action::Join { name: format!("P{i}"), color: None }).unwrap();
            }
            g.apply(None, Action::Start).unwrap();

            let mut steps = 0;
            while !matches!(g.phase, Phase::GameOver { .. }) {
                steps += 1;
                assert!(steps < 20_000, "game {game_no} did not finish");
                // Anyone owing a discard does it first.
                if let Phase::Discard { pending } = g.phase.clone() {
                    let p = pending.iter().position(|&x| x > 0).unwrap();
                    let mut cards = [0u32; 5];
                    let mut hand = g.players[p].hand;
                    for _ in 0..pending[p] {
                        let r = (0..5).find(|&r| hand[r] > 0).unwrap();
                        hand[r] -= 1;
                        cards[r] += 1;
                    }
                    g.apply(Some(&g.players[p].token.clone()), Action::Discard { cards }).unwrap();
                    continue;
                }
                // Sprinkle in undos from the TV.
                if rng.random_bool(0.03) {
                    let _ = g.apply(None, Action::Undo);
                    continue;
                }
                let p = g.current;
                let tok = g.players[p].token.clone();
                let v = g.view(Some(&tok));
                let me = &v["me"];
                let pick = |key: &str| -> Option<usize> {
                    let arr = me["legal"][key].as_array().unwrap();
                    if arr.is_empty() { None } else { Some(arr[rand::rng().random_range(0..arr.len())].as_u64().unwrap() as usize) }
                };
                let action = match g.phase.clone() {
                    Phase::Setup { need_road_from: None, .. } => Action::BuildSettlement { vertex: pick("settlements").unwrap() },
                    Phase::Setup { .. } => Action::BuildRoad { edge: pick("roads").unwrap() },
                    Phase::MoveRobber => Action::MoveRobber { hex: pick("robber").unwrap() },
                    Phase::Steal { candidates } => Action::Steal { victim: candidates[0] },
                    Phase::RoadBuilding { .. } => Action::BuildRoad { edge: pick("roads").unwrap() },
                    Phase::Turn if !g.rolled => {
                        if rng.random_bool(0.2) && g.players[p].dev.contains(&DevCard::Knight) && !g.dev_played {
                            Action::PlayKnight
                        } else {
                            Action::Roll
                        }
                    }
                    Phase::Turn => {
                        let a = &me["afford"];
                        let h = g.players[p].hand;
                        let options: Vec<Action> = [
                            a["city"].as_bool().unwrap().then(|| pick("cities").map(|v| Action::BuildCity { vertex: v })).flatten(),
                            a["settlement"].as_bool().unwrap().then(|| pick("settlements").map(|v| Action::BuildSettlement { vertex: v })).flatten(),
                            a["road"].as_bool().unwrap().then(|| pick("roads").map(|e| Action::BuildRoad { edge: e })).flatten(),
                            a["dev"].as_bool().unwrap().then_some(Action::BuyDev),
                            (!g.dev_played && g.players[p].dev.contains(&DevCard::Monopoly)).then_some(Action::PlayMonopoly { resource: Resource::Ore }),
                            (!g.dev_played && g.players[p].dev.contains(&DevCard::YearOfPlenty)).then_some(Action::PlayYearOfPlenty { a: Resource::Grain, b: Resource::Ore }),
                            (!g.dev_played && g.players[p].dev.contains(&DevCard::RoadBuilding)).then_some(Action::PlayRoadBuilding),
                            (0..5).find(|&r| h[r] >= 4).map(|r| Action::BankTrade { give: Resource::ALL[r], get: Resource::ALL[(r + 1 + rng.random_range(0..4)) % 5] }),
                        ].into_iter().flatten().collect();
                        if options.is_empty() || rng.random_bool(0.15) {
                            Action::EndTurn
                        } else {
                            let k = rng.random_range(0..options.len());
                            options.into_iter().nth(k).unwrap()
                        }
                    }
                    other => panic!("unexpected phase {:?}", serde_json::to_string(&other)),
                };
                // Illegal-but-plausible moves (e.g. bank empty) may be rejected; that's fine.
                let _ = g.apply(Some(&tok), action);
                // Conservation: bank + hands always total 19 of each resource.
                for r in 0..5 {
                    let held: u32 = g.players.iter().map(|pl| pl.hand[r]).sum();
                    assert_eq!(held + g.bank[r], 19, "resource {r} not conserved");
                }
            }
        }
    }

    /// Players can pick a free color, change it in the lobby, but not steal one.
    #[test]
    fn color_choice() {
        let mut g = Game::new();
        let join = |name: &str, c: Option<&str>| Action::Join { name: name.into(), color: c.map(String::from) };
        g.apply(Some("a"), join("A", Some("#d63fb8"))).unwrap();
        assert_eq!(g.players[0].color, "#d63fb8");
        assert!(g.apply(Some("b"), join("B", Some("#d63fb8"))).is_err());
        assert!(g.apply(Some("b"), join("B", Some("#123456"))).is_err());
        g.apply(Some("b"), join("B", None)).unwrap();
        assert_eq!(g.players[1].color, COLORS[0]);
        g.apply(Some("a"), join("A", Some("#1a1a1a"))).unwrap();
        assert_eq!(g.players[0].color, "#1a1a1a");
        g.apply(None, Action::Start).unwrap();
        assert!(g.apply(Some("a"), join("A", Some("#d63fb8"))).is_err());
    }

    /// A game saved mid-play loads back identically.
    #[test]
    fn save_round_trip() {
        let mut g = Game::new();
        for t in ["a", "b", "c"] {
            g.apply(Some(t), Action::Join { name: t.to_uppercase(), color: None }).unwrap();
        }
        g.apply(None, Action::Start).unwrap();
        // Play through setup so there are pieces, cards and log lines.
        while let Phase::Setup { need_road_from, .. } = g.phase.clone() {
            let tok = g.players[g.current].token.clone();
            let action = match need_road_from {
                None => Action::BuildSettlement {
                    vertex: (0..g.buildings.len()).find(|&v| g.settlement_ok(v, None)).unwrap(),
                },
                Some(v) => Action::BuildRoad {
                    edge: g.board.vertices[v].edges.iter().copied().find(|&e| g.roads[e].is_none()).unwrap(),
                },
            };
            g.apply(Some(&tok), action).unwrap();
        }
        g.players[0].dev.push(DevCard::Knight);
        let json = serde_json::to_string(&g).unwrap();
        let loaded: Game = serde_json::from_str(&json).unwrap();
        for t in [None, Some("a"), Some("b"), Some("c")] {
            // Undo history is deliberately not saved.
            assert_eq!(visible(&g, t), visible(&loaded, t));
        }
        assert_eq!(serde_json::to_string(&loaded).unwrap(), json);
    }

    /// Everything a screen shows, minus the log and the undo label.
    fn visible(g: &Game, token: Option<&str>) -> Value {
        let mut v = g.view(token);
        v.as_object_mut().unwrap().remove("log");
        v.as_object_mut().unwrap().remove("undo");
        v
    }

    #[test]
    fn undo_restores_and_respects_checkpoints() {
        let mut g = Game::new();
        for t in ["a", "b"] {
            g.apply(Some(t), Action::Join { name: t.to_uppercase(), color: None }).unwrap();
        }
        g.apply(None, Action::Start).unwrap();
        assert!(g.apply(None, Action::Undo).is_err(), "nothing to undo at start");

        // Undo a placement: everyone's view goes back exactly.
        let tok = g.players[g.current].token.clone();
        let before: Vec<Value> = [None, Some("a"), Some("b")].map(|t| visible(&g, t)).to_vec();
        let v = (0..g.buildings.len()).find(|&v| g.settlement_ok(v, None)).unwrap();
        g.apply(Some(&tok), Action::BuildSettlement { vertex: v }).unwrap();
        assert!(g.view(None)["undo"].as_str().unwrap().contains("placed a settlement"));
        g.apply(None, Action::Undo).unwrap();
        let after: Vec<Value> = [None, Some("a"), Some("b")].map(|t| visible(&g, t)).to_vec();
        assert_eq!(before, after);
        assert!(g.log.last().unwrap().starts_with("↩ Undid:"));

        // A phone that took over a seat keeps it through an undo.
        g.apply(Some(&tok), Action::BuildSettlement { vertex: v }).unwrap();
        let seat = g.current;
        g.apply(Some("new-phone"), Action::Claim { seat }).unwrap();
        g.apply(None, Action::Undo).unwrap();
        assert_eq!(g.players[seat].token, "new-phone");
        g.apply(Some("new-phone"), Action::BuildSettlement { vertex: v }).unwrap();

        // Finish setup, then roll: dice can't be taken back.
        while let Phase::Setup { need_road_from, .. } = g.phase.clone() {
            let tok = g.players[g.current].token.clone();
            let action = match need_road_from {
                None => Action::BuildSettlement {
                    vertex: (0..g.buildings.len()).find(|&v| g.settlement_ok(v, None)).unwrap(),
                },
                Some(v) => Action::BuildRoad {
                    edge: g.board.vertices[v].edges.iter().copied().find(|&e| g.roads[e].is_none()).unwrap(),
                },
            };
            g.apply(Some(&tok), action).unwrap();
        }
        let tok = g.players[g.current].token.clone();
        g.apply(Some(&tok), Action::Roll).unwrap();
        assert!(g.view(None)["undo"].is_null());
        assert!(g.apply(None, Action::Undo).is_err());
    }
}