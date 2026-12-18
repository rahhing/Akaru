# Qwen3 speech synthesis

The 0.6B and 1.7B checkpoints use Qwen's Apache-2.0 CustomVoice models. Each
includes nine speaker embeddings and its matching 12 Hz speech tokenizer.
A reader can select a preset without recording or supplying reference audio.
The prompt uses the speaker's native language and selects the Beijing or Sichuan
dialect for the corresponding presets.

The Rust tokenizer applies NFC, Qwen2 token splitting and byte-level BPE. The
talker samples the first code of each frame. Its code predictor samples another
15 codes conditioned on the talker's last hidden state. The decoder reconstructs
24 kHz mono audio with 1,920 samples per frame. Passages are bounded to 320
characters, preferring sentence and word boundaries. Decoder batches retain 25
frames of left context.

**Word timings are estimates.** The model supplies no word alignment. For each
passage, the reader distributes the generated duration among Unicode words in
proportion to their character counts. Text ranges are UTF-8 byte offsets into
the original request. Highlighting can drift during pauses and elongated words.

Playback speed multiplies the output sample rate. This changes pitch along with
duration. Timings use the adjusted rate. At normal speed the rate is 24,000 Hz.

CPU inference runs in the caller's Rayon pool. The talker holds bfloat16 weights
and accumulates in float32. Loading temporarily holds a second copy of the
checkpoint. The catalog budgets RAM for that peak and normal application use.
Disk requirements equal the sum of all eight pinned files for each size. The
thread and graphics memory recommendations are estimates for planning. Qwen's
model cards recommend reduced precision on GPU and provide no minimum CPU
thread count. CUDA and Metal are optional build features, disabled by default.
