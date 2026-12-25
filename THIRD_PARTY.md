# Work of others

This repository holds no files from Counter-Strike 2 or any other game. The program reads them from the copy of the game that is installed on the computer it runs on.

Counter-Strike, CS2, CS:GO, Source and Steam are trademarks of Valve Corporation. This project is not affiliated with, endorsed by or supported by Valve.

## Code in this repository

`parser/patches/lookup.patch` changes a part of [demoinfocs-golang](https://github.com/markus-wa/demoinfocs-golang) and quotes some of its lines:

```
MIT License

Copyright (c) 2017-2026 Markus Walther

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The colour curve of the quality "Realistic" (`photograph` in `native/shaders/final.frag`) is AgX by Troy Sobotka, in the approximation published by Benjamin Wrensch (MIT).

## Fetched while building

- Rust crates listed in `native/Cargo.toml` and `native/Cargo.lock`: MIT, Apache-2.0, BSD, Zlib, ISC, BSL-1.0, Unicode-3.0, and MPL-2.0 for `symphonia`.
- Go modules listed in `parser/go.mod`, demoinfocs-golang (MIT) among them.

`python release/licenses.py` writes the licences of all of these; a release holds them in `LICENSES.txt`.

## Used if it is there

- Films are written with [FFmpeg](https://ffmpeg.org), which has to be installed.

An earlier version of this program converted the game's files with [ValveResourceFormat](https://github.com/ValveResourceFormat/ValveResourceFormat) (MIT); this one reads them itself. Some features follow the example of [CS Demo Manager](https://github.com/akiver/cs-demo-manager) (MIT).
