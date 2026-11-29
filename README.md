# TwoScribe

Offline transcriber with two-speaker detection. Rust app wrapping sherpa-onnx.

- Speech recognition: NVIDIA Parakeet TDT 0.6B v2 (int8), English
- Speaker detection: pyannote segmentation 3.0 + NeMo TitaNet-small embeddings, number of speakers detected automatically (or fixed with --speakers N / the Speakers box)
- Models are downloaded on first start into the `models` folder next to the program and checked by SHA-256
- Uninstalling deletes the whole install folder, models included
- `twoscribe.exe` is the window app (pick or drop a file). `twoscribe-cli.exe file.mp3 [-o out.txt] [--srt] [--speakers N]` is the command-line version.
- Reads wav, mp3, m4a/aac, mp4, flac, ogg, mkv/webm audio.
