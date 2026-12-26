# CC Switch

mOne includes code extracted and adapted from [CC Switch](https://github.com/farion1231/cc-switch/tree/3f612792e74c42127f9e8624b88ef751e1a4434f/src-tauri/src/proxy/providers) at revision `3f612792e74c42127f9e8624b88ef751e1a4434f`.

The Chat Completions and Anthropic Messages adapters and event builders in `src/codex/adapter` use parts of the following files under `src-tauri/src/proxy/providers`.

- `transform_codex_chat.rs`, `streaming_codex_chat.rs`, `codex_chat_common.rs`, `inline_think.rs`
- `transform_codex_anthropic.rs`, `streaming_codex_anthropic.rs`
- `codex_responses_sse.rs`

mOne adapts these conversions to its own per-turn transport, tool validation, bounded response handling and credential storage. No CC Switch installation is required.

## Upstream license

```text
MIT License

Copyright (c) 2025 Jason Young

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
