# Unicorn Speed Thing

A pixel-art platformer for speedrunners. Stick your horn in a wall, launch off it, and keep the speed.

**[Download the latest version](https://github.com/tjeffree/Unicorn-Speed-Thing/releases/latest)** for Windows 10 or
later. Unzip it and run `Unicorn Speed Thing.exe`; there is nothing to install. The game says when there is a new version,
and can update itself.

![A unicorn with a full rainbow tail flying down a hill](screenshots/rainbow.png)

| | |
| :-: | :-: |
| ![A pine forest](screenshots/pinelight.png) | ![Under the sea, watched by a large eye](screenshots/deep.png) |
| ![A snowy village at night](screenshots/hushbell.png) | ![Fired out of a cannon at the carnival](screenshots/carnival.png) |

- 45 levels in seven places, and a story run with gifts that change how your unicorn moves
- Time trials with medals, and your best run to race against
- A carnival of sixteen harder courses for those who finish, with two more places on their way
- A level builder, with levels and groups of levels you can share as a code
- Keyboard or controller

![Drawing a level in the snow while a unicorn tries it out](screenshots/builder.png)

## Controls

| | Keyboard | Controller |
| :-- | :-- | :-- |
| Move | A / D or arrows | Left stick or D-pad |
| Jump | Space (hold to go higher) | A |
| Blink up | Jump again in mid-air | A |
| Blink down | Down + jump | Down + A |
| Stick to a wall or ceiling | Hold Shift | Hold X or RB |
| Launch off it | Shift or Space | X, RB or A |
| Launch at once | Tap Shift as you touch it | Tap X or RB as you touch it |
| Restart | R | Back |
| Pause | Esc | Start |

If Windows offers to turn on Sticky Keys because of all the Shift, say no, or choose another key in
*Settings > Controls*.

## Building it

It is written in Rust. With the `x86_64-pc-windows-gnu` toolchain and [WinLibs](https://winlibs.com) on `PATH`:

```
cargo run --release
```

Credits are in [docs/CREDITS.md](docs/CREDITS.md).
