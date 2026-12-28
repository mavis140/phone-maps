# Maps

![Maps on the phone, upright](images/1.jpg)

| | |
|---|---|
| ![The route and next turn, with the phone on its side](images/2.jpg) | ![The map zoomed out, with icons and undiscovered places](images/3.jpg) |

The title's own 2D map, as an app on the in-title phone. A native Linux mod for
[PengVIn](https://git.gtahub.st/pengvin-community), for title build 1.0.2.1.

- **The same map**: land, water, roads and buildings in the shapes and colours of the title's 2D map,
  with its icons. New icons appear on the phone when they appear on the title's map.
- **Your route**: the waypoint and the way there, with the next turn and the distance at the top. The map
  follows you, and turns with you while you drive.
- **Waypoints**: set or clear them on the phone. It is the same waypoint as on the title's map.
- **Only what you have discovered**: the rest stays dark, as on the title's map.
- **Upright or on its side**: turn the phone and the map turns with it.

The title keeps running while you use it, and its own map stays as it is.

## First use

1. Switch the mod on in PengVIn's Mods page and start the title.
2. Open the title's own map once for about ten seconds, then close it. The title loads all of the map's
   land and water for it, and Maps keeps them.
3. Take out the phone and open **Maps**.

## Controls

Only while Maps is open. All but the last three rows can be changed under Settings > PengVIn > Mods > Maps,
where the scroll wheel can be reversed too.

| | Keyboard | Controller |
|---|---|---|
| Move the map | arrow keys | D-pad |
| Zoom in / out | Q / E | not set |
| Next zoom level | Tab | Y |
| Set or clear a waypoint at the ring | Enter | A |
| Back to your location | Space | X |
| Drag, zoom, set a waypoint | mouse: hold left, wheel, left click | |
| Turn the phone | R (PengVIn's key) | right stick click |
| Close | Esc, Backspace or right click | B |

## Known limits

- The title loads buildings and exact roads only near you. Where you haven't been since installing Maps
  there are simpler roads and no buildings; once seen, a place is kept.
- Not in it: the title's icon filters, place names and custom markers.
- Distances are in miles and feet.
- A few colours of the wild land are estimates.
- Tested with keyboard and mouse. A controller should work but is untested.
- Needs PengVIn 0.3.3 or newer (mod interface 1.9). On any other build of the title it stays off.

It uses no network. What it keeps is in `<mods>/.pengvin/data/phone-maps/`, which grows as you explore;
deleting it only means the map is read again.

## Building

```
cargo build --release --locked
cargo test --release --locked
```
