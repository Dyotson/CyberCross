# Credits

CyberCross is built on, and learned from, other people's open-source work. No code from a
project without a compatible licence is used in this repository.

## Runs on

| Project | Licence | Role |
| --- | --- | --- |
| [RED4ext](https://github.com/wopss/RED4ext) and [RED4ext.SDK](https://github.com/wopss/RED4ext.SDK) by Octavian Dima | MIT | Plugin loader and SDK on Windows. The plugin's entry points and native function registration follow the SDK's examples. |
| [RED4ext-macos](https://github.com/codeman101/RED4ext-macos) and [RED4ext.SDK-macos](https://github.com/codeman101/RED4ext.SDK-macos) | MIT | The same on native macOS. |
| [redscript](https://github.com/jac3km4/redscript) by jekky | MIT | Compiler for the scripts. |
| [Codeware](https://github.com/psiberx/cp2077-codeware) by Pavel Siberx | MIT | Optional: its dynamic entity system is used to spawn the other players when installed. |

## Techniques

| Source | Licence | What CyberCross took from it |
| --- | --- | --- |
| [Cyberverse](https://github.com/TDUniverse/Cyberverse) by MeFisto94 and TDUniverse, and its fork [choomlink-core](https://github.com/FOX-cOSMIC/choomlink-core) | MIT | How to move a character that the game treats as an NPC (a teleport command through its AI controller, then forcing the AI tick), switching off its collider, and the neutral attitude group that keeps the player's weapons usable around it. The code here is written for CyberCross; the approach is theirs. |
| [RedLib](https://github.com/psiberx/cp2077-red-lib) by Pavel Siberx | MIT | The style of describing native function signatures with templates. |

## Libraries in the core

[snow](https://github.com/mcginty/snow) (Apache-2.0 or MIT) for the Noise handshake, and
the RustCrypto and dalek crates it uses: `chacha20poly1305`, `blake2`, `zeroize`
(Apache-2.0 or MIT), `curve25519-dalek` and `subtle` (BSD-3-Clause). `Cargo.lock` lists
exact versions.

## Thanks

To the people behind NightCoop, Cyberverse, ChoomLink, CyberMP and CyberpunkMP for showing
that Night City works with friends in it, and to everyone porting the modding tools to
macOS.
