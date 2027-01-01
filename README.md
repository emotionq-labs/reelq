# reelq

**English** · [한국어](README.ko.md)

Command-line client for the [LTX video API](https://docs.ltx.io/): generate, edit, finish and translate video from a
terminal, a script or an AI agent. Sibling of [masterq](https://github.com/emotionq-labs/masterq) and
[lyricq](https://github.com/emotionq-labs/lyricq). Unofficial: not made or endorsed by Lightricks.

- **Shows the price first.** Every paid command prints an estimate and asks. Scripts must pass `--yes`.
- **Does not pay twice.** Requests are recorded before they are sent and repeated under the same idempotency key, so an
  interrupted command can be continued with `reelq jobs wait`.
- **Made for scripts.** `--json` prints one object, exit codes tell failures apart, `--dry-run` sends nothing.

> Requests are checked against the published API description and a fake server. What has been tried against the real API
> is listed in [docs/HISTORY.md](docs/HISTORY.md).

## Install

Download a binary from [GitHub Releases](https://github.com/emotionq-labs/reelq/releases) or install from source with
Rust stable. `ffprobe` (part of ffmpeg) is used to measure inputs for the cost estimate.

```bash
cargo install --path crates/reelq-cli
reelq auth set        # paste a key from https://console.ltx.io/ (not shown)
```

`LTX_API_KEY` (or `LTXV_API_KEY`) in the environment takes precedence over the saved key.

## Use

```bash
reelq text "A lighthouse at dusk, slow push-in" -m ltx-2-3-fast -o lighthouse.mp4
reelq image cover.png "The hair moves in the wind" -r 1080p
reelq audio chorus.wav -i singer.png -p "She sings to the camera"
reelq extend clip.mp4 -d 5 --context 3
reelq reframe clip.mp4 -r 1080x1920
reelq translate run talk.mp4 --to ko,en
reelq jobs list
```

| Command | Result |
|---|---|
| `text`, `image`, `audio` | New video from a prompt, a first (and last) frame, or a soundtrack |
| `retake`, `extend`, `reframe`, `upscale` | Regenerated section, longer video, new aspect ratio, higher resolution |
| `hdr`, `matte`, `composite`, `shot-edit`, `render` | EXR + HLG, alpha matte + cutout, blended element, edit carried across a shot, 3D layout to render |
| `translate run` | Translated video and subtitles in one request |
| `translate project` / `transcript` / `generate` | The same with the dialogue exported as JSON, edited and applied in between |
| `jobs list` / `status` / `wait` / `download` | Jobs started on this computer |
| `models` | Resolutions, durations and prices (offline) |

`reelq <command> --help` explains every option. Inputs are local files, `https://` or `ltx://` addresses. **Local files
are uploaded to LTX**, which keeps them for 24 hours.

### Cost

Estimates use the [price list](https://docs.ltx.io/pricing) built into the program; `reelq models` shows its date. LTX
decides what is billed. When the cost cannot be estimated (a remote input, no `ffprobe`), `--yes` alone is not enough:
add `--allow-unknown-cost`.

### Interrupted jobs

Closing the terminal does not stop a job. `reelq jobs wait <name>` continues it, also when the connection broke before
LTX answered. Results can be downloaded for at most 24 hours. Do not simply run the command again: that is a new job.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | Other error (network, refused request) |
| 2 | Wrong arguments |
| 3 | API key missing or refused |
| 4 | The job failed, or some translation languages failed |
| 5 | Not enough credits |
| 6 | Confirmation needed (`--yes`) |
| 7 | Waiting timed out; the job keeps running |

### Files and variables

Job records (including prompts) and the key are stored in `~/Library/Application Support/reelq` (macOS),
`~/.local/share/reelq` (Linux) or `%APPDATA%\reelq` (Windows). On macOS and Linux only your user can read them.

| Variable | Meaning |
|---|---|
| `REELQ_HOME` | Other folder for records and key |
| `REELQ_FFPROBE` | Path of `ffprobe` |

## License

The code and contributions are available under either the [MIT License](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your choice. The LTX service and its models have their own terms.
