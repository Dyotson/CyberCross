# cc-bot

A headless CyberCross player. It runs the same `cc-runtime` client the game loads, speaks the
real protocol, and moves along a pattern, so one copy of the game (or none) is enough to try
hosting, joining, the hub, movement and playback. It reports platform headless and game patch
0, which every host accepts.

```
cc-bot host [--name N] [--hub HOST[:PORT]] [--port P]
cc-bot join INVITE [--name N] [--hub HOST[:PORT]] [--pattern still|circle|line|follow]
                   [--radius R] [--speed S] [--at X,Y,Z]
```

`cc-bot --help` lists every option. Quote the invite in a shell: `#` starts a comment there.

## Patterns

| Pattern | Movement |
| --- | --- |
| `still` | stands at `--at` (default for `host`) |
| `circle` | walks a circle of `--radius` (5 m) around `--at` at `--speed` (3 m/s) |
| `line` | paces along the x axis within `--radius` of `--at` |
| `follow` | circles at `--radius` (3 m) around the position the other player reports, at `--speed` (2.5 m/s); default for `join` |

`follow` is meant as the easy way to see a second player in a real game without knowing
coordinates: join the game's host from the bot, and the bot circles a few metres around the
position the host reports. (That the game then shows it is not confirmed yet; nothing here has
run in a game.) When hosting it follows the first player that joined. Before the other
player's position is known it circles `--at`. A target that jumps (a teleport) is followed at
once and the bot sets the teleported flag for that frame, so receivers do not smooth the jump.

## Output

Events are printed as they arrive, with the seconds since start (an example; the numbers differ):

```
[    0.0s] state: JOINED
[    0.0s] path to #1: direct
[    0.0s] player #1 joined: Hostess (Linux, already here)
[    5.0s] status: JOINED | ping 1 ms | path direct | players 2 | in 912 B/s out 1034 B/s | Hostess #1 at (12.0, 3.5, 0.1)
```

A status line follows every five seconds (`--status SECONDS`, 0 for none): state, ping, whether
the host is reached directly or through the relay, the player count, traffic and where the
others are. `host` prints `invite: ...` first.

## Stopping

Type `q` and Enter to leave the session cleanly (the others see the bot leave). Any other
line you type is sent as chat. Rust's standard library has no signal handling, so Ctrl-C ends
the process at once, without saying goodbye: the other side notices after its 15 second
timeout. Closing standard input does not end the bot.

The exit status is 0 after `q` or when the host ended the session, 1 when joining or the
session failed (the reason is printed), and 2 for a usage error.

## Files

The settings and the log go in a temporary directory that is removed on exit, unless
`--data-dir DIR` names one. `--debug` writes debug detail to `cybercross.log` there and prints
its location. The bot's install id is new on every run with a temporary directory, so a host
that kicked it does not remember it next time.

## Tests

`cargo test -p cc-bot` covers the argument parser, the movement patterns and the event
formatting as unit tests, and runs the real binary against the runtime in the same process:
a hosting bot printing its invite and players, receiving chat and leaving on `q`; a joining
bot walking a circle of the right radius; a following bot settling on the host's position;
exit codes of `--help`, `--version` and bad input. Not covered: a real game, a hub across a
network, Ctrl-C.
