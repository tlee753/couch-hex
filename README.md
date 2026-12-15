# Couch Hex

A hex-tile resource trading game for the living room. A TV or tablet shows the
shared board; everyone plays from their phone.

![The table view on a TV](docs/screenshots/table-dark.png)

<p>
  <img src="docs/screenshots/player-phone-dark.png" alt="Player view on a phone, dark theme" width="300">
  <img src="docs/screenshots/player-phone-light.png" alt="Player view on a phone, light theme" width="300">
</p>

On a laptop or monitor, the player view puts the board on the left and your
hand and actions in a sidebar:

![The player view on a wide screen](docs/screenshots/player-wide-dark.png)

There's a light theme too (☀️/🌙 button on either screen):

![The table view in the light theme](docs/screenshots/table-light.png)

## Run

```sh
cargo run --release          # or PORT=8080 cargo run --release
```

The server prints two URLs:

- **Table**: `http://<your-lan-ip>:3000/` — open this on the TV/tablet.
- **Players**: `http://<your-lan-ip>:3000/play` — or scan the QR code on the TV.

Everyone has to be on the same network. Two to four players can join; press
**Start game** on the TV when everyone is in.

## Saving

The game saves itself to `couch-hex-save.json` (in the folder you run from)
a moment after every move, and again when you stop the server with Ctrl-C.
Start the server again and the game picks up where it left off. Phones
reconnect to their own seats automatically, hands and all.

- Use a different file (e.g. one per game night): `SAVE_FILE=friday.json cargo run --release`
- Start over: press **New game** on the TV, or delete the save file.
- If a save file can't be read, it's renamed to `*.json.bad` instead of being
  overwritten, and a fresh game starts.

## Undo

The TV shows **↩ Undo: <last move>**. Tap it to take that move back; tap again
to keep going back (up to 50 moves).

Dice rolls, buying a development card and stealing a card can't be undone,
because the result is already known and could just be re-tried. Each one acts
as a checkpoint: undo goes back as far as the most recent one. Undo history
isn't saved, so it starts fresh after a server restart.

## How it works

- `src/board.rs`: random board generation (terrain, number tokens with no
  adjacent 6/8, ports) and the vertex/edge graph.
- `src/game.rs`: all the rules. Every move goes through `Game::apply`, which
  checks it and returns an error message if it isn't allowed. `Game::view`
  builds the JSON each screen gets: public state for everyone, plus your own
  hand, dev cards and legal moves for your phone.
- `src/main.rs`: axum web server. One WebSocket per screen. After any change,
  every socket gets a fresh view.
- `static/`: plain HTML/JS, compiled into the binary (`include_str!`), so
  **rebuild after editing them**.

Phones remember their seat in `localStorage`, so reloading or locking the
phone just reconnects. If a phone dies, open `/play` on another device and tap
**I'm <name>** to take over the offline player's seat.

## Rules implemented

Setup in snake order (the second settlement collects resources), dice and
production with bank shortages, robber on 7 with discards and stealing,
roads, settlements, cities, piece limits, development cards (knight, victory
point, road building, year of plenty, monopoly; one per turn, not on the turn
you bought it), longest road (opponent buildings break it), largest army,
4:1 bank trades, 3:1 and 2:1 ports, open trade offers to other players, and a
win at 10 points.

## Test

```sh
cargo test --release
```

Random bots play 60 full games and check that every game finishes and no
resource cards are created or lost.

## License

GPL-3.0. See [LICENSE](LICENSE).
