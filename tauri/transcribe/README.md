# clipping-transcribe

Command-line transcriber that ships with Clipping Studio. It runs the same whisper.cpp the
desktop app uses, shows each segment as soon as it is decoded, and asks before it stops.

```
clipping-transcribe talk.mp4 -o talk.srt               # language detected automatically
clipping-transcribe lagu.flac -l ja -o lirik.srt       # Japanese, no detection pass
clipping-transcribe wawancara.mp3 --translate -o en.vtt # speech translated into English
clipping-transcribe podcast.mp3 > transkrip.txt        # plain text on stdout
clipping-transcribe --list-languages
```

- **Languages:** `-l auto` (default) runs a short detection pass first and corrects whisper's
  frequent Malay-for-Indonesian mistake. Any of whisper's 100 language codes works with `-l`.
  `--translate` gives English. Whisper cannot translate into other languages; the desktop app
  does that with your AI agent.
- **Output:** `-o` picks the format from the extension: `.txt`, `.srt`, `.vtt` or `.json` (with
  `"complete": false` when the run was stopped). Without `-o` the transcript goes to stdout: with
  timestamps on a terminal, as plain lines through a pipe or into a file.
- **Model:** `-m small` (default), `medium` or `large-v3-turbo` are read from the app's model
  folder (download them in Clipping Studio → Settings). `-m /path/to/ggml-*.bin` uses any GGML
  model file.

## Stopping

| What happens | With a terminal | Without one (script, service, pipe) |
|---|---|---|
| Esc or Ctrl+C | whisper is paused and you are asked "Stop and save? [y/N]" | – |
| SIGINT / SIGTERM | same question (a second Ctrl+C or SIGTERM while asking means yes) | finished part saved, then exit |
| Terminal closed (SIGHUP), Windows console closed or shutdown | finished part saved, then exit (nobody can answer) | same |

On "yes" the finished segments are written to the `-o` file first, then the program exits.
"No", Enter or Esc resumes whisper. Exit codes: `0` done, `1` error, `130` stopped with
Ctrl+C/Esc/SIGINT, `143` stopped with SIGTERM, `129` terminal closed.

On Windows whisper keeps running while the question is on screen (there is no simple way to
pause another process there); everything else is the same.

## Where it finds things

1. whisper-cli: `--whisper`, `CLIPPING_STUDIO_WHISPER_CLI`, `clipping-whisper` next to this
   program (installed with the app), the app's downloaded copy, then `whisper-cli` on `PATH`.
2. ffmpeg: `--ffmpeg`, `CLIPPING_STUDIO_FFMPEG`, then `PATH`. Without ffmpeg only `.wav`,
   `.mp3`, `.flac` and `.ogg` can be read.
3. The app's data folder: `CLIPPING_STUDIO_DATA_DIR`, else the OS data folder +
   `com.clippingstudio.desktop`.

Installed with the desktop app it sits next to the app: on `PATH` on Linux (`/usr/bin`), in
`Clipping Studio.app/Contents/MacOS/` on macOS and in the install folder on Windows.

## Development

```
cargo test                      # unit tests + stop/save tests against a fake whisper-cli
cargo build && python3 tests/pty_test.py   # the interactive prompt on a real pseudo-terminal
python ../scripts/build_transcribe.py      # release build into src-tauri/binaries/
```
